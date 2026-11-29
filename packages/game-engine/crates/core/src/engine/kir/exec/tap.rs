//! Tap and untap effects settle the evaluated battlefield members together.
//! CR 400.7, 608.2b/h, 609.3 and 701.26.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;

impl RulesTxn {
    pub(in crate::engine) fn kernel_tap_objects(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        tap: bool,
        source_block: u32,
    ) -> Result<(), String> {
        let mut occurrences = Vec::new();
        for object in objects {
            let Ok(current) = self.current(object) else {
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
            self.commit_batch(
                self.instruction_cause(&frame, source_block)?,
                EventGroup::Simultaneous { occurrences },
            )?;
        }
        self.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
    }
}
