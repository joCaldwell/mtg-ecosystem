//! CR 701.14a–d: check both current creatures, then prepare one noncombat
//! damage group from their powers. A creature fighting itself deals one
//! occurrence for twice its power.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::engine::*;
use mtg_contracts::kir::{Past, Ref, StepRole};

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

impl RulesTxn {
    #[inline]
    fn fight_participant(
        &self,
        frame: &Resolving,
        fighter: &Ref,
    ) -> Result<Option<ObjectId>, String> {
        fight_participant(self, frame, fighter)
    }

    #[inline]
    pub(in crate::engine) fn execute_fight(
        &mut self,
        frame: Resolving,
        first: &Ref,
        second: &Ref,
        block: u32,
    ) -> Result<(), String> {
        execute_fight(self, frame, first, second, block)
    }

    #[inline]
    pub(in crate::engine) fn validate_fight_damage(
        &self,
        tx: &DamageGroup,
        cause: &BatchCause,
        frame: &Resolving,
        first: &Ref,
        second: &Ref,
        block: u32,
    ) -> Result<(), String> {
        validate_fight_damage(self, tx, cause, frame, first, second, block)
    }
}

fn fight_participant(
    txn: &RulesTxn,
    frame: &Resolving,
    fighter: &Ref,
) -> Result<Option<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    Ok(match fighter {
        Ref::Source => Some(entry.source_id()?),
        Ref::Target { slot } if frame.legal_targets.get(*slot as usize) == Some(&true) => {
            txn.bound_object_target(entry, *slot as usize).copied()
        }
        Ref::Target { .. } => None,
        Ref::AttachedTo => txn.source_host(entry)?,
        Ref::EventObject { role } => entry.kind.event_binding()?.live_object(txn, *role)?,
        // CR 400.7j, 603.7c: the permanent an earlier step left, or a created
        // trigger took.
        Ref::Past {
            of: Past::Kept { id },
            role: StepRole::Objects,
            ..
        } => txn.earlier_permanent(frame, *id)?,
        _ => return Err("unsupported fight participant".into()),
    })
}
fn execute_fight(
    txn: &mut RulesTxn,
    mut frame: Resolving,
    first: &Ref,
    second: &Ref,
    block: u32,
) -> Result<(), String> {
    // CR 701.14b: a fighter that left the battlefield or isn't a creature stops the fight.
    let current_creature = |fighter| {
        Ok::<_, String>(match txn.fight_participant(&frame, fighter)? {
            Some(object) if txn.is_battlefield_creature(object)? => Some(object),
            _ => None,
        })
    };
    let (Some(first), Some(second)) = (current_creature(first)?, current_creature(second)?) else {
        return txn.finish_instruction(frame, InstructionOutcome::Damage { actual: None });
    };
    let fighters = Box::new([txn.object_before(first)?, txn.object_before(second)?]);
    let mut entries = vec![];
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
        });
    }
    if entries.is_empty() {
        return txn.finish_instruction(frame, InstructionOutcome::Damage { actual: None });
    }
    let cause = txn.instruction_cause(&frame, block)?;
    frame.fight = Some(fighters);
    txn.propose_damage(
        DamageKind::Noncombat,
        entries,
        cause,
        BatchCompletion::Fight {
            frame: Box::new(frame),
        },
    )
}
fn validate_fight_damage(
    txn: &RulesTxn,
    tx: &DamageGroup,
    cause: &BatchCause,
    frame: &Resolving,
    first: &Ref,
    second: &Ref,
    block: u32,
) -> Result<(), String> {
    let fighters = frame
        .fight
        .as_ref()
        .ok_or("missing frozen fight participants")?;
    for (reference, frozen) in [first, second].into_iter().zip(fighters.iter()) {
        // CR 701.14a-b: each fighter is a creature on the battlefield.
        if txn.fight_participant(frame, reference)? != Some(frozen.object)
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
        if let Ok(current) = txn.object_before(frozen.object)
            && !txn.frozen_damage_source_matches(frozen, current.clone())
            && !tx.entries.iter().any(|d| {
                &d.source == frozen && txn.prepared_damage_source_matches(d, current.clone())
            })
        {
            return Err("changed fight participant".into());
        }
    }
    if fighters[0].object == fighters[1].object && fighters[0] != fighters[1] {
        return Err("inconsistent self-fight participant".into());
    }
    let expected = strikes(fighters).collect::<Vec<_>>();
    if *cause != txn.instruction_cause(frame, block)?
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
                    || d.source_handles.iter().enumerate().any(|(viewer, handle)| {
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
