//! Tap and untap effects settle the evaluated battlefield members together.
//! CR 400.7, 608.2b/h, 609.3 and 701.26.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
