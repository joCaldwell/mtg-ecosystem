//! CR 701.27, 708, 712.7, 712.15: permanents turn over: their other printed
//! face up, face down, or face up again.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{FaceTurn, SetExpr};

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
        to: &FaceTurn,
    ) -> Result<Vec<ObjectId>, String> {
        turning_members(self, task, what, to)
    }

    #[inline]
    pub(in crate::engine) fn kernel_change_faces(
        &mut self,
        frame: Resolving,
        objects: Vec<ObjectId>,
        to: &FaceTurn,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_change_faces(self, frame, objects, to, source_block)
    }
}

fn turning_members(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &FaceTurn,
) -> Result<Vec<ObjectId>, String> {
    let Resolved::Present(objects) = txn.evaluated_objects(task, what)? else {
        return Ok(vec![]);
    };
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let mut members = BTreeSet::new();
    for id in objects {
        let Ok(object) = txn.current(id) else {
            continue;
        };
        let turns = match to {
            FaceTurn::Other => faces::turned(txn, object)?.is_some() && !faces::held(txn, id)?,
            // An instant or sorcery card is revealed instead.
            FaceTurn::Up => object.present_on_battlefield() && object.face_down.is_some(),
            FaceTurn::Down(_) => face_down::turns_down(txn, object)?,
        };
        let own = *to == FaceTurn::Other && !entry.kind.is_spell() && entry.source == Some(id);
        if own && object.transforms != entry.source_transforms {
            continue;
        }
        if turns {
            members.insert(id);
        }
    }
    Ok(members.into_iter().collect())
}

/// CR 701.27a, 708: the members turn over in one event.
fn kernel_change_faces(
    txn: &mut RulesTxn,
    frame: Resolving,
    mut objects: Vec<ObjectId>,
    to: &FaceTurn,
    source_block: u32,
) -> Result<(), String> {
    let change = match to {
        FaceTurn::Other => FaceChange::OtherPrintedFace,
        FaceTurn::Up => FaceChange::TurnUp,
        FaceTurn::Down(entry) => FaceChange::TurnDown {
            origin: face_down::entry_origin(txn, entry)?,
        },
    };
    if *to == FaceTurn::Up {
        // CR 701.40g, 701.58g, 731.2g: its controller reveals it and leaves
        // it face down.
        let mut turning = vec![];
        for object in objects {
            let held = txn.current(object)?;
            if face_down::turns_up(txn, held)? {
                turning.push(object);
                continue;
            }
            let (controller, cards) = (held.controller, held.components().to_vec());
            publish::table_events::push_reveal(
                txn,
                crate::engine::kir::Shown::All,
                controller,
                Zone::Battlefield,
                &cards,
                Some(object),
            )?;
        }
        objects = turning;
    }
    if !objects.is_empty() {
        let occurrences = objects
            .into_iter()
            .map(|object| ProposedEvent::ChangeFace {
                object,
                change,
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
