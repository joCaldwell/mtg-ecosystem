//! CR 301.5, 701.3b, 702.6a: an unchanged host keeps its timestamp.
use super::super::*;
impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn kernel_equip(
        &mut self,
        frame: Resolving,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_equip(self, frame, source_block)
    }

    #[inline]
    pub(in crate::engine::kir) fn attach_during_resolution(
        &mut self,
        frame: &Resolving,
        source: ObjectId,
        target: ObjectId,
        source_block: u32,
    ) -> Result<Option<EventFacts>, String> {
        attach_during_resolution(self, frame, source, target, source_block)
    }

    /// CR 608.2d, 701.3a: only an eligible host may be chosen. An
    /// untargeted attachment still follows protection and type legality.
    #[inline]
    pub(in crate::engine::kir) fn resolution_attachment_legal(
        &self,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<bool, String> {
        resolution_attachment_legal(self, source, target)
    }
}

fn kernel_equip(txn: &mut RulesTxn, frame: Resolving, source_block: u32) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let source = entry.source_id()?;
    let target = *entry.targets.first().ok_or("missing equip target")?;
    let actual = if frame.legal_targets.first() == Some(&true) {
        txn.attach_during_resolution(&frame, source, target, source_block)?
    } else {
        None
    };
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual })
}
fn attach_during_resolution(
    txn: &mut RulesTxn,
    frame: &Resolving,
    source: ObjectId,
    target: ObjectId,
    source_block: u32,
) -> Result<Option<EventFacts>, String> {
    if txn.resolution_attachment_legal(source, target)?
        && txn.current(source)?.attached_to != Some(AttachmentHost::Object(target))
    {
        txn.commit(
            ProposedEvent::Attach {
                object: source,
                target: Some(target),
            },
            txn.instruction_cause(frame, source_block)?,
        )
        .map(Some)
    } else {
        Ok(None)
    }
}
fn resolution_attachment_legal(
    txn: &RulesTxn,
    source: ObjectId,
    target: ObjectId,
) -> Result<bool, String> {
    let present = |object| {
        txn.current(object)
            .is_ok_and(|row| row.present_on_battlefield() && txn.is_live(row.controller))
    };
    Ok(source != target
        && present(source)
        && present(target)
        && txn.attachment_target_type_valid(source, target)?
        && !txn.protected_from(target, txn.color_layer(source)?.as_ref())?)
}
