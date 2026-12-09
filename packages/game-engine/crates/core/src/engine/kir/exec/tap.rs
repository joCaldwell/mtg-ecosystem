//! Tap, untap and phase-out effects settle the evaluated battlefield
//! members together. CR 400.7, 608.2b/h, 609.3, 701.26 and 702.26.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn kernel_tap_objects(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        tap: bool,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_tap_objects(self, frame, objects, tap, source_block)
    }
}

fn kernel_tap_objects(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    tap: bool,
    source_block: u32,
) -> Result<(), String> {
    let mut occurrences = Vec::new();
    for object in objects {
        let Ok(current) = txn.current(object) else {
            continue;
        };
        if current.present_on_battlefield() && current.tapped != tap {
            occurrences.push(if tap {
                ProposedEvent::Tap { object }
            } else {
                ProposedEvent::Untap { object }
            });
        }
    }
    if !occurrences.is_empty() {
        txn.commit_batch(
            txn.instruction_cause(&frame, source_block)?,
            EventGroup::Simultaneous { occurrences },
        )?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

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
