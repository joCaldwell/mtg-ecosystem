//! Kernel verb step helpers for designations, counter removal, and distributed results.

use mtg_contracts::kir::{CounterKind, Node, SetExpr, Verb};

use super::super::{Task, evaluated};
use crate::engine::{
    Actual, EventGroup, InstructionOutcome, PlayerId, Quantity, RulesTxn, counter_placement,
};

pub(super) fn step_designation(txn: &mut RulesTxn, task: Task, verb: &Verb) -> Result<(), String> {
    // CR 608.2c: "those creatures" are all it acted on, also one the
    // designation changes nothing about.
    let acted_on = match verb {
        Verb::DesignateObjects { on, .. } => txn.control_objects(&task, on)?,
        _ => vec![],
    };
    if let Some((cause, group)) = txn.designation_batch()? {
        txn.commit_batch(cause, group)?;
    }
    evaluated::record_acted_on(txn, &task, acted_on)?;
    txn.kernel_results()?
        .push(InstructionOutcome::Effect { actual: None });
    txn.return_kernel(task.resume)
}

pub(super) fn step_remove_counters(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    from: &SetExpr,
    counter: Option<&CounterKind>,
    amount: Option<&Quantity>,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    // CR 608.2f: one batch; only a single recipient has one actual count.
    let mut removed = Quantity::zero();
    let actual = match counter_placement::counter_removal(txn, &task, from, counter, amount)? {
        None => None,
        Some(group) => {
            let single = matches!(group, EventGroup::Occurrence { .. });
            let (batch, journal) = txn.with_actual_journal(|txn| txn.commit_batch(cause, group))?;
            for change in journal.actuals.iter().filter_map(Actual::counters) {
                removed.subtract(&change.delta());
            }
            single.then(|| batch.result(&[]).cloned()).flatten()
        }
    };
    // CR 608.2c, 609.3: a later step reads the number really removed.
    if node
        .verb()
        .and_then(mtg_contracts::kir::producer_signature)
        .is_some()
    {
        evaluated::record_number(txn, &task, removed)?;
    }
    txn.kernel_results()?
        .push(InstructionOutcome::Effect { actual });
    txn.return_kernel(task.resume)
}

pub(super) fn step_member_result(
    txn: &mut RulesTxn,
    task: Task,
    id: u32,
    members: Vec<(PlayerId, Task)>,
) -> Result<(), String> {
    let mut actions = Vec::new();
    for (_, member) in members {
        if !txn.kept_objects(&member, id)?.is_empty() {
            actions.push(member);
        }
    }
    txn.schedule(task.resume, actions.into_iter())
}
