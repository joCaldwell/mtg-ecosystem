//! CR 701.27, 712.7, 712.15: permanents turn their other printed face up.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::SetExpr;

impl RulesTxn {
    /// The members of `what` that turn over now, each once. One that can't
    /// (`faces::turned`, `faces::held`) is skipped. CR 701.27g: a permanent's own ability
    /// does nothing to it once it has turned since the ability was put onto
    /// the stack.
    #[inline]
    pub(in crate::engine) fn turning_members(
        &self,
        task: &Task,
        what: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        turning_members(self, task, what)
    }

    #[inline]
    pub(in crate::engine) fn kernel_change_faces(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_change_faces(self, frame, objects, source_block)
    }
}

fn turning_members(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<Vec<ObjectId>, String> {
    let Resolved::Present(objects) = txn.evaluated_objects(task, what)? else {
        return Ok(vec![]);
    };
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let mut members = BTreeSet::new();
    for id in objects {
        let Ok(object) = txn.current(id) else {
            continue;
        };
        let own = !entry.kind.is_spell() && entry.source == Some(id);
        if own && object.transforms != entry.source_transforms {
            continue;
        }
        if faces::turned(txn, object)?.is_some() && !faces::held(txn, id)? {
            members.insert(id);
        }
    }
    Ok(members.into_iter().collect())
}

/// CR 701.27a: the members turn over in one event.
fn kernel_change_faces(
    txn: &mut RulesTxn,
    frame: Resolving,
    objects: Vec<ObjectId>,
    source_block: u32,
) -> Result<(), String> {
    if !objects.is_empty() {
        let occurrences = objects
            .into_iter()
            .map(|object| ProposedEvent::ChangeFace {
                object,
                change: FaceChange::OtherPrintedFace,
                x: None,
            })
            .collect();
        txn.commit_batch(
            txn.instruction_cause(&frame, source_block)?,
            EventGroup::Simultaneous { occurrences },
        )?;
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}
