//! CR 301.5, 701.3b, 702.6a: an unchanged host keeps its timestamp.
use super::super::*;
impl RulesTxn {
    pub(in crate::engine) fn kernel_equip(
        &mut self,
        frame: Resolving,
        source_block: u32,
    ) -> Result<(), String> {
        let entry = self.entry(frame.stack_id)?;
        let source = entry.source_id()?;
        let target = *entry.targets.first().ok_or("missing equip target")?;
        let actual = if frame.legal_targets.first() == Some(&true) {
            self.attach_during_resolution(&frame, source, target, source_block)?
        } else {
            None
        };
        self.finish_instruction(frame, InstructionOutcome::Effect { actual })
    }

    pub(in crate::engine::kir) fn attach_during_resolution(
        &mut self,
        frame: &Resolving,
        source: ObjectId,
        target: ObjectId,
        source_block: u32,
    ) -> Result<Option<EventFacts>, String> {
        if self.resolution_attachment_legal(source, target)?
            && self.current(source)?.attached_to != Some(AttachmentHost::Object(target))
        {
            self.commit(
                ProposedEvent::Attach {
                    object: source,
                    target: Some(target),
                },
                self.instruction_cause(frame, source_block)?,
            )
            .map(Some)
        } else {
            Ok(None)
        }
    }

    /// CR 608.2d, 701.3a: only an eligible host may be chosen. An
    /// untargeted attachment still follows protection and type legality.
    pub(in crate::engine::kir) fn resolution_attachment_legal(
        &self,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<bool, String> {
        let present = |object| {
            self.current(object)
                .is_ok_and(|row| row.present_on_battlefield() && self.is_live(row.controller))
        };
        Ok(source != target
            && present(source)
            && present(target)
            && self.attachment_target_type_valid(source, target)?
            && !self.protected_from(target, self.color_layer(source)?.as_ref())?)
    }
}
