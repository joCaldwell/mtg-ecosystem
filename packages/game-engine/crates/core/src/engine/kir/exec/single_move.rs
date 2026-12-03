//! The movements outside the evaluated zone change: a resolution choice's
//! object to hand and the resolving spell's own shuffle (CR 400.3, 608.2n).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;

impl RulesTxn {
    /// CR 400.3, 608.2c, 903.9b: the object a resolution choice selected
    /// returns to its owner's hand; a commander's owner may choose the
    /// command zone instead.
    #[inline]
    pub(in crate::engine) fn return_chosen_to_owner_hand(
        &mut self,
        frame: Resolving,
        target: ObjectId,
        source_block: u32,
    ) -> Result<(), String> {
        return_chosen_to_owner_hand(self, frame, target, source_block)
    }

    /// CR 701.24c: the movement and shuffle are ordered in one transaction.
    /// The object's owner shuffles even if a replacement diverted the move.
    #[inline]
    pub(in crate::engine) fn move_and_shuffle_owner_library(
        &mut self,
        object: ObjectId,
        destination: Zone,
        cause: BatchCause,
    ) -> Result<MoveOutcome, String> {
        move_and_shuffle_owner_library(self, object, destination, cause)
    }

    /// CR 608.2n, 701.24c: move the resolving spell itself, applying its
    /// stack-departure replacement if any, then shuffle and finish resolution.
    #[inline]
    pub(in crate::engine) fn shuffle_resolving_spell(
        &mut self,
        frame: Resolving,
        source_block: u32,
    ) -> Result<(), String> {
        shuffle_resolving_spell(self, frame, source_block)
    }
}

fn return_chosen_to_owner_hand(
    txn: &mut RulesTxn,
    frame: Resolving,
    target: ObjectId,
    source_block: u32,
) -> Result<(), String> {
    let owner = txn.state.rules.cards[&target.card].owner;
    let destination = Zone::Hand { owner };
    if txn.state.rules.commanders.history(target.card).is_some() {
        txn.rules_mut().frame = Frame::CommanderReturn {
            object: target,
            destination,
            continuation: CommanderContinuation::SpellMove {
                frame,
                source_block,
            },
        };
        return Ok(());
    }
    let cause = txn.instruction_cause(&frame, source_block)?;
    let movement = txn.move_instruction_object(target, destination, cause)?;
    txn.finish_instruction(frame, InstructionOutcome::Moved { movement })
}
fn move_and_shuffle_owner_library(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    cause: BatchCause,
) -> Result<MoveOutcome, String> {
    let player = txn.state.rules.cards[&object.card].owner;
    let batch = txn.commit_batch(
        cause,
        EventGroup::Ordered {
            children: vec![
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Move {
                        object,
                        destination,
                    },
                },
                EventGroup::Occurrence {
                    proposed: ProposedEvent::ShuffleLibrary { player },
                },
            ],
        },
    )?;
    let Some(EventFacts {
        movement: Some(movement),
        ..
    }) = batch.result(&[0])
    else {
        return Err("missing movement before library shuffle".into());
    };
    Ok(movement.clone())
}
fn shuffle_resolving_spell(
    txn: &mut RulesTxn,
    frame: Resolving,
    source_block: u32,
) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let program = txn.program_for(entry)?;
    if !entry.kind.is_spell() || frame.cursor as usize + 1 != program.instructions.len() {
        return Err("resolving spell shuffle is not its final instruction".into());
    }
    if let Some(index) = txn.resolving_entry_index(entry.id)? {
        let object = entry.source_id()?;
        let owner = txn.state.rules.cards[&object.card].owner;
        let destination = txn.stack_departure(entry, Zone::Library { owner });
        txn.move_and_shuffle_owner_library(
            object,
            destination,
            txn.instruction_cause(&frame, source_block)?,
        )?;
        txn.unstack(index).map_err(|e| e.to_string())?;
    }
    txn.complete_spell_resolution(frame.stack_id, true)
        .map_err(|e| e.to_string())
}
