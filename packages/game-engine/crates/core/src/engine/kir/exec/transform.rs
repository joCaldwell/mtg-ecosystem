//! CR 701.27, 712.9-712.10, 712.18: a permanent's own ability transforms it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;

impl RulesTxn {
    /// Whether the invocation's source can transform now: it is still the
    /// same permanent on the battlefield, a transforming double-faced card,
    /// has not transformed since this ability was put onto the stack
    /// (CR 701.27f), and would not turn an instant or sorcery face up
    /// (CR 701.27c-d, 712.9-712.10).
    #[inline]
    pub(in crate::engine) fn source_transformable(
        &self,
        entry: &StackInstance,
    ) -> Result<bool, String> {
        source_transformable(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn kernel_change_source_face(
        &mut self,
        frame: Resolving,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_change_source_face(self, frame, source_block)
    }
}

fn source_transformable(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    if entry.kind.is_spell() {
        return Err("a spell has no transforming source".into());
    }
    let Ok(object) = txn.current(entry.source_id()?) else {
        return Ok(false);
    };
    let definition = txn.physical_definition(entry.source_id()?.card)?;
    Ok(object.present_on_battlefield()
        && !object.face_down
        && definition.supports_permanent_face_change()
        && object.transforms == entry.source_transforms
        && definition.face(object.face().other()).is_some_and(|face| {
            !matches!(
                face.characteristics.kind,
                CardKind::Instant | CardKind::Sorcery
            )
        }))
}
fn kernel_change_source_face(
    txn: &mut RulesTxn,
    frame: Resolving,
    source_block: u32,
) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    if txn.source_transformable(entry)? {
        let object = entry.source_id()?;
        txn.commit_batch(
            txn.instruction_cause(&frame, source_block)?,
            EventGroup::Occurrence {
                proposed: ProposedEvent::ChangeFace {
                    object,
                    change: mtg_contracts::kir::FaceChange::OtherPrintedFace,
                },
            },
        )?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}
