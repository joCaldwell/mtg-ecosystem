//! Resolution payments and decision recording.

use mtg_contracts::kir::{Node, Pay, StepDecision, requires_target, target_uses};

use super::super::{Task, evaluated};
use crate::engine::{CommittedBatch, PlayerId, Quantity, RulesTxn, StackKind, payment, triggers};

/// CR 118.12: a settled payment.
pub(in crate::engine) struct Paid {
    pub(in crate::engine) payers: Vec<PlayerId>,
    /// Whether a later step asks who paid.
    pub(in crate::engine) each: bool,
    pub(in crate::engine) batch: Option<CommittedBatch>,
    /// CR 107.3: its X, or how often it was paid.
    pub(in crate::engine) number: Option<Quantity>,
}

impl RulesTxn {
    /// CR 118.12: what was paid, as the entry of the step `task`.
    pub(in crate::engine) fn record_paid(&mut self, task: &Task, paid: Paid) -> Result<(), String> {
        let number = paid.number.clone();
        evaluated::record_payment(self, task, paid)?;
        add_paid(self, task, number)?;
        spend_action(self)
    }

    /// CR 118.3, 118.12: records what was done about the payment `task` asks
    /// for, once everyone was asked, and continues.
    pub(in crate::engine) fn finish_paying(
        &mut self,
        task: &Task,
        decision: StepDecision,
    ) -> Result<(), String> {
        if decision != StepDecision::Accepted {
            let node = self.node_at(task)?.0;
            if matches!(node, Node::Pay(pay) if pay.has_number()) {
                // CR 608.2h: "that much" is 0 for one who paid nothing.
                evaluated::record_number(self, task, Quantity::zero())?;
                add_paid(self, task, Some(Quantity::zero()))?;
            } else if node.projects_players() {
                // CR 118.12a: everyone declined or was unable to pay. The
                // empty set still answers "who didn't" for this step.
                evaluated::record_players(self, task, vec![])?;
            }
        }
        self.record_decision(task, decision)?;
        self.return_kernel(task.resume)
    }

    /// CR 118.3, 118.12, 608.2d: settle one player's optional or required
    /// action, and continue. `able` is whether the player could start it
    /// (CR 118.3): a player who couldn't recorded "can't", whatever they
    /// answered. `accepted` is whether they chose to; a replacement of what
    /// they then did doesn't change it (CR 118.11-12).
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

pub(super) fn step_pay(txn: &mut RulesTxn, task: Task, pay: &Pay) -> Result<(), String> {
    if prevents_nothing(txn, &task)? {
        return txn.finish_paying(&task, StepDecision::Unable);
    }
    if action_spent(txn)? {
        return txn.finish_paying(&task, StepDecision::Declined);
    }
    // CR 101.4, 800.4a: a payer who has left the game pays nothing.
    let who = txn.control_players(&task, &pay.who)?;
    let payers = txn
        .apnap_seats()
        .filter(|seat| who.contains(seat))
        .collect();
    payment::paying::begin(txn, task, payers)
}

/// CR 118.12a, 608.2b: whether the payment at `task` would only prevent an
/// action whose target is now illegal, which can't happen anyway.
fn prevents_nothing(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    let frame = txn.kernel_root()?;
    let Some((_, false, body)) = txn.bought_at(task)? else {
        return Ok(false);
    };
    Ok((target_uses(body).into_iter())
        .any(|target| !frame.legal(target) && requires_target(body, target)))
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
pub(in crate::engine::kir::control) fn action_spent(txn: &RulesTxn) -> Result<bool, String> {
    Ok(resolving_action(txn)?.is_some_and(|used| txn.state.rules.action_uses.contains(&used)))
}

/// CR 603.2h: taking the indicated action spends the turn's allowance before
/// it is performed. A payment has been made by now; a trigger its own events
/// caused is declined as it resolves.
pub(in crate::engine::kir::control) fn spend_action(txn: &mut RulesTxn) -> Result<(), String> {
    if let Some(used) = resolving_action(txn)? {
        txn.rules_mut().action_uses.insert(used);
    }
    Ok(())
}

/// CR 608.2c: adds what one payer of "any amount" paid to the number of
/// the loop that asks each of them.
fn add_paid(txn: &mut RulesTxn, task: &Task, paid: Option<Quantity>) -> Result<(), String> {
    let (Some(paid), Some(_)) = (paid, task.path.last()) else {
        return Ok(());
    };
    let mut around = task.clone();
    around.path.pop();
    if !txn.node_at(&around)?.0.pays_amount() {
        return Ok(());
    }
    around.iterations.pop();
    evaluated::add_number(txn, &around, &paid)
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
    if !matches!(node, Node::Optional { .. } | Node::Attempt { .. }) {
        return Err("invalid kernel decision node".into());
    }
    let perform = accepted && (able || matches!(node, Node::Attempt { .. }));
    txn.record_decision(&task, decision)?;
    if perform && matches!(node, Node::Optional { .. }) {
        spend_action(txn)?;
    }
    if perform {
        txn.install_kernel(task.child(0));
        Ok(())
    } else {
        txn.return_kernel(task.resume)
    }
}
