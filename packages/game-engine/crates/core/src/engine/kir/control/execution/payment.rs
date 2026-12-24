//! Resolution payments, cost settlement, and decision recording.

use mtg_contracts::kir::{Node, PlayerExpr, StepDecision};

use super::super::{Task, evaluated};
use crate::engine::{CommittedBatch, Quantity, RulesTxn, StackKind, payment, triggers};

impl RulesTxn {
    /// CR 118.3, 118.12: goes on from the paid, declined or impossible
    /// payment of the step `task` performs.
    pub(in crate::engine) fn finish_paying(
        &mut self,
        task: &Task,
        payment: Result<Option<CommittedBatch>, StepDecision>,
    ) -> Result<(), String> {
        let node = self.node_at(task)?.0.clone();
        match payment {
            Ok(batch) => paid(self, task.clone(), &node, batch.as_ref()),
            Err(why) => self.decide(task.clone(), &node, why != StepDecision::Unable, false),
        }
    }

    /// CR 118.3, 118.12, 608.2d: settle one decision step, one player's
    /// optional action or a resolution payment, and continue. The one place
    /// a decision is recorded for a later sibling's "if you do/don't"
    /// (`Cond::Decision`). `able` is whether the player could start the
    /// action or payment (CR 118.3): a player who couldn't recorded "can't",
    /// whatever they answered. `accepted` is whether they chose to; a
    /// replacement of what they then did doesn't change it (CR 118.11-12).
    /// An optional action and `IfPays` perform their node when accepted,
    /// `UnlessPays` when not (CR 118.12a).
    #[inline]
    pub(in crate::engine::kir::control) fn decide(
        &mut self,
        task: Task,
        node: &Node,
        able: bool,
        accepted: bool,
    ) -> Result<(), String> {
        decide(self, task, node, able, accepted)
    }
}

pub(super) fn step_payment_node(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    payer: &PlayerExpr,
) -> Result<(), String> {
    // CR 800.4a: a payer who has left the game pays nothing.
    let Some(player) = txn.chooser(&task, payer)? else {
        return txn.decide(task, node, false, false);
    };
    if matches!(node, Node::IfPays { .. }) && action_spent(txn)? {
        return txn.decide(task, node, true, false);
    }
    payment::paying::begin(txn, task, player)
}

/// CR 118.12: the payer paid `node`'s cost by `batch`. CR 603.12: "When
/// you do" is that payment, the event of the original ability, so its
/// reflexive body triggers here, once (CR 603.12a).
fn paid(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    batch: Option<&CommittedBatch>,
) -> Result<(), String> {
    if let Some((_, payment, _)) = node.reflexive_payment() {
        let batch = batch.ok_or("reflexive payment without its event")?;
        // CR 107.3f: what the payer chose for X.
        let x = match node {
            Node::IfPays { x: Some(paid), .. } => {
                Some(super::super::bound_number(&task, paid.var)?)
            }
            _ => None,
        };
        txn.collect_reflexive_payment(payment, x, batch)?;
    }
    txn.decide(task, node, true, true)
}

/// CR 603.2h, 603.3: the resolving trigger's allowance as stored when it
/// triggered, for the ability's controller.
fn resolving_action(txn: &RulesTxn) -> Result<Option<triggers::ActionUse>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(match &entry.kind {
        StackKind::Triggered {
            action_use: Some(used),
            ..
        } => Some(triggers::ActionUse {
            player: entry.controller,
            ..*used
        }),
        _ => None,
    })
}

/// CR 603.2h: an action limited to once each turn that the ability's
/// controller already took this turn is declined.
pub(super) fn action_spent(txn: &RulesTxn) -> Result<bool, String> {
    Ok(resolving_action(txn)?.is_some_and(|used| txn.state.rules.action_uses.contains(&used)))
}

/// CR 608.2c: the mana of one "pay any amount of mana", for its own name or
/// added to its loop's.
fn record_paid(txn: &mut RulesTxn, task: &Task, node: &Node, paid: bool) -> Result<(), String> {
    let amount = match node {
        Node::IfPays { x: Some(x), .. } if paid => super::super::bound_number(task, x.var)?,
        _ => Quantity::zero(),
    };
    let mut around = task.clone();
    around.path.pop();
    if task.path.is_empty() || !txn.node_at(&around)?.0.pays_any() {
        return evaluated::record_number(txn, task, amount);
    }
    around.iterations.pop();
    evaluated::add_number(txn, &around, &amount)
}

fn decide(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    able: bool,
    accepted: bool,
) -> Result<(), String> {
    let decision = match (able, accepted) {
        (false, _) => StepDecision::Unable,
        (true, true) => StepDecision::Accepted,
        (true, false) => StepDecision::Declined,
    };
    let perform = match node {
        Node::Optional { .. } | Node::Attempt { .. } | Node::IfPays { .. } => {
            decision == StepDecision::Accepted
        }
        Node::UnlessPays { .. } => decision != StepDecision::Accepted,
        _ => return Err("invalid kernel decision node".into()),
    };
    txn.record_decision(&task, decision)?;
    if node.pays_any() {
        record_paid(txn, &task, node, perform)?;
    }
    // CR 603.2h: taking the indicated action spends the turn's allowance
    // before the action is performed. A payment has been made by now; a
    // trigger its own events caused is declined as it resolves.
    if perform
        && matches!(node, Node::Optional { .. } | Node::IfPays { .. })
        && let Some(used) = resolving_action(txn)?
    {
        txn.rules_mut().action_uses.insert(used);
    }
    if perform {
        txn.install_kernel(task.child(0));
        Ok(())
    } else {
        txn.return_kernel(task.resume)
    }
}
