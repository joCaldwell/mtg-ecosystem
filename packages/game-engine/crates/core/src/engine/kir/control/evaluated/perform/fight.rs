//! CR 701.14a–d: check both current creatures, then prepare one noncombat
//! damage group from their powers. A creature fighting itself deals one
//! occurrence for twice its power.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{Ref, Resolved, Verb};

use super::super::super::{Stage, Task};
use super::super::StepProgress;
use crate::engine::*;

fn strikes(
    fighters: &[ObjectBefore; 2],
) -> impl Iterator<Item = (&ObjectBefore, ObjectId, Quantity)> {
    let [first, second] = fighters;
    [(first, second.object), (second, first.object)]
        .into_iter()
        .take(if first.object == second.object { 1 } else { 2 })
        .filter_map(|(source, target)| {
            let mut amount = source.characteristics.power.as_ref()?.clone();
            if amount <= Quantity::zero() {
                return None;
            }
            if source.object == target {
                amount.add(&amount.clone());
            }
            Some((source, target, amount))
        })
}

/// CR 701.14b: a fighter that left the battlefield or isn't a creature stops
/// the fight.
pub(in crate::engine::kir::control) fn fighters(
    txn: &RulesTxn,
    task: &Task,
    fighters: [&Ref; 2],
) -> Result<Option<(ObjectId, ObjectId)>, String> {
    let creature = |fighter| {
        Ok::<_, String>(match txn.evaluated_object(task, fighter)? {
            Resolved::Present(object) if txn.is_battlefield_creature(object)? => Some(object),
            _ => None,
        })
    };
    let [first, second] = fighters;
    Ok(creature(first)?.zip(creature(second)?))
}

pub(in crate::engine::kir::control) fn perform(
    txn: &mut RulesTxn,
    mut task: Task,
    first: &Ref,
    second: &Ref,
    block: u32,
) -> Result<(), String> {
    let mut entries = vec![];
    let Some((first, second)) = fighters(txn, &task, [first, second])? else {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Damage { actual: None }]);
    };
    let fighters = Box::new([txn.object_before(first)?, txn.object_before(second)?]);
    for (source, target, amount) in strikes(&fighters) {
        entries.push(effects::PreparedDamage {
            source_appearance: None,
            source_handles: txn.capture_trigger_source_handles(source.object)?,
            id: DamageId(entries.len() as u32),
            source: source.clone(),
            controller: source.controller,
            original_recipient: DamageRecipient::Permanent { object: target },
            recipient: DamageRecipient::Permanent { object: target },
            original_amount: amount.clone(),
            amount,
            applied: vec![],
            unpreventable: false,
        });
    }
    if entries.is_empty() {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Damage { actual: None }]);
    }
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    task.stage = Stage::Step(StepProgress::Fight { fighters });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    txn.propose_damage(
        DamageKind::Noncombat,
        entries,
        cause,
        BatchCompletion::Evaluated { resume },
    )
}

pub(super) fn validate(
    txn: &RulesTxn,
    tx: &DamageGroup,
    cause: &BatchCause,
    task: &Task,
    fighters: &[ObjectBefore; 2],
) -> Result<(), String> {
    let (node, block) = txn.node_at(task)?;
    let Some(Verb::Fight { first, second }) = node.verb() else {
        return Err("fight damage requires a fight instruction".into());
    };
    for (reference, frozen) in [first, second].into_iter().zip(fighters.iter()) {
        // CR 701.14a-b: each fighter is a creature on the battlefield.
        if txn.evaluated_object(task, reference)? != Resolved::Present(frozen.object)
            || frozen.zone != Zone::Battlefield
            || !frozen.characteristics.has_type(CardKind::Creature)
            || frozen.characteristics.power.is_none()
            || txn
                .state
                .rules
                .cards
                .get(&frozen.object.card)
                .is_none_or(|c| c.owner != frozen.owner)
        {
            return Err("invalid frozen fight participant".into());
        }
        txn.validate_fact_identity(frozen)?;
        // CR 800.4a: a player's leaving can change who controls a fighter. One
        // that deals no damage has no prepared source to say so.
        if let Ok(current) = txn.object_before(frozen.object)
            && !txn.frozen_damage_source_matches(frozen, current.clone())
            && match tx.entries.iter().find(|d| &d.source == frozen) {
                Some(d) => !txn.prepared_damage_source_matches(d, current),
                None => !txn.someone_left(),
            }
        {
            return Err("changed fight participant".into());
        }
    }
    if fighters[0].object == fighters[1].object && fighters[0] != fighters[1] {
        return Err("inconsistent self-fight participant".into());
    }
    let expected = strikes(fighters).collect::<Vec<_>>();
    if *cause != txn.instruction_cause(txn.kernel_root()?, block)?
        || tx.entries.len() != expected.len()
        || tx
            .entries
            .iter()
            .zip(expected)
            .any(|(d, (source, target, amount))| {
                &d.source != source
                    || d.original_recipient != (DamageRecipient::Permanent { object: target })
                    || d.original_amount != amount
                    || d.controller != source.controller
                    // CR 800.4a: a fighter that left is no longer seen.
                    || txn.current(source.object).is_ok()
                        && d.source_handles.iter().enumerate().any(|(viewer, handle)| {
                            txn.object_handle_id(PlayerId(viewer as u8), source.object)
                                .ok()
                                != Some(handle)
                        })
            })
    {
        return Err("unbound fight damage transaction".into());
    }
    Ok(())
}
