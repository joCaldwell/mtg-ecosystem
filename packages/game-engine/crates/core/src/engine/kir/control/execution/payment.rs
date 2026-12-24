//! Resolution payments and decision recording.

use mtg_contracts::kir::{Node, Pay, StepDecision, requires_target, target_uses};

use super::super::{Task, evaluated};
use crate::engine::{CommittedBatch, PlayerId, Quantity, RulesTxn, StackKind, payment, triggers};

/// CR 118.12: a settled payment.
pub(in crate::engine) struct Paid {
    pub(in crate::engine) payer: PlayerId,
    pub(in crate::engine) batch: Option<CommittedBatch>,
    /// CR 107.3: its X, or how often it was paid.
    pub(in crate::engine) number: Option<Quantity>,
}

impl RulesTxn {
    /// CR 118.3, 118.12: records what the payer did about the payment `task`
    /// asks for, or why they paid nothing.
    pub(in crate::engine) fn finish_paying(
        &mut self,
        task: &Task,
        payment: Result<Paid, StepDecision>,
    ) -> Result<(), String> {
        let any_amount = self.node_at(task)?.0.pays_any();
        let decision = match payment {
            Ok(Paid {
                payer,
                batch,
                number,
            }) => {
                let paid = number.clone().filter(|_| any_amount);
                evaluated::record_payment(self, task, payer, batch.as_ref(), number)?;
                add_paid(self, task, paid)?;
                spend_action(self)?;
                StepDecision::Accepted
            }
            Err(why) => {
                if any_amount {
                    evaluated::record_number(self, task, Quantity::zero())?;
                    add_paid(self, task, Some(Quantity::zero()))?;
                }
                why
            }
        };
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
    // CR 800.4a: a payer who has left the game pays nothing.
    let player = match prevents_nothing(txn, &task)? {
        true => None,
        false => txn.chooser(&task, &pay.who)?,
    };
    let Some(player) = player else {
        return txn.finish_paying(&task, Err(StepDecision::Unable));
    };
    if action_spent(txn)? {
        return txn.finish_paying(&task, Err(StepDecision::Declined));
    }
    payment::paying::begin(txn, task, player)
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
pub(super) fn action_spent(txn: &RulesTxn) -> Result<bool, String> {
    Ok(resolving_action(txn)?.is_some_and(|used| txn.state.rules.action_uses.contains(&used)))
}

/// CR 603.2h: taking the indicated action spends the turn's allowance before
/// it is performed. A payment has been made by now; a trigger its own events
/// caused is declined as it resolves.
fn spend_action(txn: &mut RulesTxn) -> Result<(), String> {
    if let Some(used) = resolving_action(txn)? {
        txn.rules_mut().action_uses.insert(used);
    }
    Ok(())
}

/// CR 608.2c: adds the mana of one payer's "any amount" to the number of
/// the loop that asks each of them.
fn add_paid(txn: &mut RulesTxn, task: &Task, paid: Option<Quantity>) -> Result<(), String> {
    let (Some(paid), Some(_)) = (paid, task.path.last()) else {
        return Ok(());
    };
    let mut around = task.clone();
    around.path.pop();
    if !txn.node_at(&around)?.0.pays_any() {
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
    let perform = decision == StepDecision::Accepted;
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
