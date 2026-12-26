//! The movement outside the evaluated zone change: the resolving spell's
//! own exile, or move to its owner's library or hand (CR 400.3, 608.2n).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;

impl RulesTxn {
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

    /// CR 608.2n, 701.24c: move the resolving spell itself to exile, its
    /// owner's hand or their library (applying its stack-departure replacement if any, then
    /// shuffling), and finish resolution.
    #[inline]
    pub(in crate::engine) fn move_resolving_spell(
        &mut self,
        frame: Resolving,
        source_block: u32,
        destination: &Destination,
        host: Option<ObjectId>,
    ) -> Result<(), String> {
        move_resolving_spell(self, frame, source_block, destination, host)
    }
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
        EventGroup::move_and_shuffle(object, destination, player),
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
fn move_resolving_spell(
    txn: &mut RulesTxn,
    frame: Resolving,
    source_block: u32,
    destination: &Destination,
    host: Option<ObjectId>,
) -> Result<(), String> {
    let entry = txn.entry(frame.stack_id)?;
    let program = txn.program_for(entry)?;
    if !entry.kind.is_spell() || frame.cursor as usize + 1 != program.instructions.len() {
        return Err("resolving spell departure is not its final instruction".into());
    }
    if let Some(index) = txn.resolving_entry_index(entry.id)? {
        let object = entry.source_id()?;
        let cause = txn.instruction_cause(&frame, source_block)?;
        match destination {
            to if to.shuffles().is_some() => {
                let owner = txn.state.rules.cards[&object.card].owner;
                txn.move_and_shuffle_owner_library(object, Zone::Library { owner }, cause)?;
            }
            Destination::Exile {
                counters,
                face_down: false,
            } => {
                let batch = commit_exile_moves(
                    txn,
                    cause,
                    EventGroup::Occurrence {
                        proposed: ProposedEvent::Move {
                            object,
                            destination: Zone::Exile,
                        },
                    },
                    &[object],
                    counters,
                    &BTreeMap::new(),
                )?;
                if let Some(host) = host {
                    for row in &batch.occurrences {
                        if let Some(moved) = &row.actual.movement
                            && moved.previous == object
                            && moved.destination == Zone::Exile
                        {
                            txn.join_exile(
                                mtg_contracts::kir::LinkKind::Encoded,
                                moved.successor,
                                host,
                                Some(row.id.clone()),
                            );
                        }
                    }
                }
            }
            to @ (Destination::OwnerHand | Destination::Library { .. }) => {
                let moving = txn.moving_event(object, to)?;
                txn.commit(moving, cause)?;
            }
            _ => return Err("resolving spell departure has no audited destination".into()),
        }
        txn.unstack(index).map_err(|e| e.to_string())?;
    }
    txn.complete_spell_resolution(frame.stack_id, true)
        .map_err(|e| e.to_string())
}
