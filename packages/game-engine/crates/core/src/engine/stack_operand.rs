//! CR 115.1, 400.7, 608.2b, 608.2h, 707.10: a stack reference binds an
//! invocation; a cast event also carries the original spell's frozen facts.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Pred, Ref, StackPlace};

pub(super) struct StackOperand<'a> {
    pub id: StackId,
    pub holds: StackPlace,
    is: Pred,
    pub legal: bool,
    pub event_cast: Option<&'a CastOccurrence>,
    appearance: Option<ObjectId>,
    actor: Option<PlayerId>,
}

impl RulesTxn {
    #[inline]
    pub(super) fn stack_operand(
        &self,
        frame: &Resolving,
        reference: Ref,
    ) -> Result<StackOperand<'_>, String> {
        stack_operand(self, frame, reference)
    }

    #[inline]
    fn event_stack_operand<'a>(
        &self,
        entry: &'a StackInstance,
    ) -> Result<StackOperand<'a>, String> {
        event_stack_operand(self, entry)
    }

    #[inline]
    pub(super) fn live_stack_operand(
        &self,
        operand: &StackOperand<'_>,
        controller: PlayerId,
    ) -> Option<&StackInstance> {
        live_stack_operand(self, operand, controller)
    }

    #[inline]
    pub(super) fn event_stack_controller(&self, stack_id: StackId) -> Result<PlayerId, String> {
        event_stack_controller(self, stack_id)
    }
}

fn stack_operand<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
    reference: Ref,
) -> Result<StackOperand<'txn>, String> {
    let entry = txn.entry(frame.stack_id)?;
    match reference {
        Ref::Source if entry.kind.is_spell() => Ok(StackOperand {
            id: entry.id,
            holds: StackPlace::SPELLS,
            is: Pred::default(),
            legal: true,
            appearance: Some(entry.source_id()?),
            event_cast: None,
            actor: Some(entry.controller),
        }),
        Ref::Target { slot, member } => {
            let at = TargetUse { slot, member };
            let (holds, is) = (txn.program_for(entry)?.targets.get(slot as usize))
                .and_then(TargetSpec::stack)
                .ok_or("missing stack operand slot")?;
            let id = (entry.targets.stack(at)).ok_or("missing stack target")?;
            Ok(StackOperand {
                id,
                holds: *holds,
                is: is.clone(),
                legal: frame.legal(at),
                appearance: None,
                event_cast: None,
                actor: None,
            })
        }
        Ref::EventStackObject => txn.event_stack_operand(entry),
        _ => Err("missing bound stack operand".into()),
    }
}
fn event_stack_operand<'a>(
    _txn: &RulesTxn,
    entry: &'a StackInstance,
) -> Result<StackOperand<'a>, String> {
    if let StackKind::Triggered { event, witness, .. } = &entry.kind {
        return trigger_stack_operand(event, witness);
    }
    Err("invocation has no event stack object".into())
}

pub(super) fn trigger_stack_operand<'a>(
    event: &TriggerOccurrenceId,
    witness: &'a TriggerEventWitness,
) -> Result<StackOperand<'a>, String> {
    match (event, witness) {
        (
            TriggerOccurrenceId::Cast(CastOccurrenceId { cast: id })
            | TriggerOccurrenceId::ManaSpent(triggers::ManaSpentOccurrenceId { cast: id, .. }),
            TriggerEventWitness::SpellCast { cast },
        ) if *id == cast.stack_id => Ok(StackOperand {
            id: cast.stack_id,
            holds: StackPlace::SPELLS,
            is: Pred::default(),
            legal: true,
            appearance: Some(cast.spell.object),
            event_cast: Some(cast),
            actor: Some(cast.caster),
        }),
        (
            TriggerOccurrenceId::Target(occurrence),
            TriggerEventWitness::BecameTarget {
                actor, is_spell, ..
            },
        ) => Ok(StackOperand {
            id: occurrence.targeting,
            holds: if *is_spell {
                StackPlace::SPELLS
            } else {
                StackPlace::ABILITIES
            },
            is: Pred::default(),
            legal: true,
            appearance: None,
            event_cast: None,
            actor: Some(*actor),
        }),
        _ => Err("invocation has no event stack object".into()),
    }
}
fn live_stack_operand<'txn>(
    txn: &'txn RulesTxn,
    operand: &StackOperand<'_>,
    controller: PlayerId,
) -> Option<&'txn StackInstance> {
    if !operand.legal {
        return None;
    }
    txn.state.rules.stack.iter().find(|entry| {
        entry.id == operand.id
            && operand.appearance.is_none_or(|object| {
                entry.source == Some(object)
                    && txn.current(object).is_ok_and(|row| row.zone == Zone::Stack)
            })
            && txn.stack_object_is(entry, controller, &operand.holds, &operand.is)
    })
}
fn event_stack_controller(txn: &RulesTxn, stack_id: StackId) -> Result<PlayerId, String> {
    let entry = txn.entry(stack_id)?;
    let operand = txn.event_stack_operand(entry)?;
    txn.live_stack_operand(&operand, entry.controller)
        .map(|object| object.controller)
        .or(operand.actor)
        .ok_or_else(|| "event has no stack controller".into())
}
