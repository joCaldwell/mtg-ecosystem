//! Kernel verb step helpers for marks, counter removal, and distributed results.

use mtg_contracts::kir::{Amount, CounterPick, SetExpr, Verb};

use super::super::{Task, evaluated};
use crate::engine::{
    EventGroup, InstructionOutcome, PlayerId, Quantity, RulesTxn, counter_placement, marks,
};

pub(super) fn step_mark(
    txn: &mut RulesTxn,
    task: Task,
    verb: &Verb,
    block: u32,
) -> Result<(), String> {
    // CR 608.2c: "those creatures" are all it acted on, also one that was
    // this already.
    let (mut occurrences, acted_on) = marks::proposed(txn, &task, verb)?;
    let group = match occurrences.len() {
        0 => None,
        1 => occurrences
            .pop()
            .map(|proposed| EventGroup::Occurrence { proposed }),
        _ => Some(EventGroup::Simultaneous { occurrences }),
    };
    if let Some(group) = group {
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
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
    from: &SetExpr,
    counter: &CounterPick,
    amount: Option<&Amount>,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    // CR 400.7, 609.3: one that is gone has nothing to lose.
    let mut objects = txn.control_objects(&task, from)?;
    objects.retain(|&object| txn.current(object).is_ok());
    // CR 608.2f: one batch; only a single recipient has one actual count.
    let mut removed = Quantity::zero();
    let mut events = vec![];
    let actual = match counter_placement::counter_removal(txn, &task, from, counter, amount)? {
        None => None,
        Some(group) => {
            let single = matches!(group, EventGroup::Occurrence { .. });
            let (batch, journal) = txn.with_actual_journal(|txn| txn.commit_batch(cause, group))?;
            for actual in &journal.actuals {
                if let Some(change) = actual.counters() {
                    removed.subtract(&change.delta());
                    if events.last() != Some(&actual.id.occurrence) {
                        events.push(actual.id.occurrence.clone());
                    }
                }
            }
            single.then(|| batch.result(&[]).cloned()).flatten()
        }
    };
    // CR 608.2c, 609.3: a later step reads the number really removed.
    evaluated::record_removed(txn, &task, &objects, events, removed)?;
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

/// CR 701.49a-d. A specified quality governs only a player who began outside.
/// At the bottom, complete before asking, even with a room on the stack.
pub(super) fn venture(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &mtg_contracts::kir::Node,
    block: u32,
) -> Result<(), String> {
    use super::{AskKind, Stage};
    use crate::engine::{Candidate, ProposedEvent, dungeons};
    use mtg_contracts::kir::Node;
    let Node::Do(Verb::Venture { player, into }) = node else {
        return Err("invalid route".into());
    };
    let answering = matches!(task.stage, Stage::Ask(AskKind::Route { .. }));
    let Some(player) = txn
        .control_players(&task, player)?
        .first()
        .copied()
        .filter(|p| txn.is_live(*p))
    else {
        return txn.return_kernel(task.resume);
    };
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let current = txn.state.rules.players[player.0 as usize].dungeon;
    if let Some(d) = current
        && d.current().is_some_and(|room| room.exits.is_empty())
    {
        txn.commit(
            ProposedEvent::CompleteDungeon {
                player,
                dungeon: d.name,
            },
            cause.clone(),
        )?;
    }
    let start = if current.is_none() && !answering {
        *into
    } else {
        None
    };
    let options = dungeons::destinations(txn, player, start);
    let destination = if answering {
        let input = txn.rules_mut().pending.take().ok_or("missing route")?;
        let Candidate::Instruction { index } = input.one()? else {
            return Err("invalid route choice".into());
        };
        *options.get(*index as usize).ok_or("unavailable room")?
    } else if let [only] = options.as_slice() {
        *only
    } else {
        task.stage = Stage::Ask(AskKind::Route { chooser: player });
        txn.install_kernel(task);
        return Ok(());
    };
    txn.commit(
        ProposedEvent::Venture {
            player,
            destination,
        },
        cause,
    )?;
    txn.kernel_results()?
        .push(InstructionOutcome::Effect { actual: None });
    txn.return_kernel(task.resume)
}
