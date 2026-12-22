//! Phase out evaluated battlefield members, or remove them from combat,
//! together (CR 702.26, 506.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn kernel_phase_out(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_phase_out(self, frame, objects, source_block)
    }
    #[inline]
    pub(in crate::engine) fn kernel_remove_from_combat(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_remove_from_combat(self, frame, objects, source_block)
    }
}

/// CR 702.26b, 608.2b: the members still present and phased in phase out
/// as one event; a member that left, phased out already or is a stale
/// incarnation is dropped here, and the event's apply refuses any such
/// member.
///
/// No admitted wording damages and phases out the same object in one
/// effect. Admitting one re-checks the readers that assume it can't:
/// `Frozen::phased_out` (triggers.rs), the damage-match recipient in
/// triggers/witness.rs, the source appearance in resolution_triggers.rs,
/// and the battlefield deathtouch assertion in combat.rs.
fn kernel_phase_out(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    source_block: u32,
) -> Result<(), String> {
    let objects: Vec<ObjectId> = objects
        .into_iter()
        .filter(|&object| {
            txn.current(object)
                .is_ok_and(Object::present_on_battlefield)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !objects.is_empty() {
        txn.commit_batch(
            txn.instruction_cause(&frame, source_block)?,
            EventGroup::Simultaneous {
                occurrences: vec![ProposedEvent::PhaseOut { objects }],
            },
        )?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

/// CR 506.4, 608.2b: the members still in combat leave it as one event.
fn kernel_remove_from_combat(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    source_block: u32,
) -> Result<(), String> {
    let occurrences: Vec<_> = objects
        .into_iter()
        .filter(|&object| combat::in_combat(txn, object))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|object| ProposedEvent::RemoveFromCombat { object })
        .collect();
    if !occurrences.is_empty() {
        txn.commit_batch(
            txn.instruction_cause(&frame, source_block)?,
            EventGroup::Simultaneous { occurrences },
        )?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}
