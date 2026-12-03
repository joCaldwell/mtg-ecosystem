//! CR701.17/400.7/608.2b-c/903.9a: fixed library-to-graveyard operations.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
impl RulesTxn {
    #[inline]
    pub(super) fn move_library_cards_to_graveyard(
        &mut self,
        player: PlayerId,
        objects: &[ObjectId],
        before: Option<&PreEventFacts>,
    ) -> Result<Vec<MoveOutcome>, String> {
        move_library_cards_to_graveyard(self, player, objects, before)
    }

    #[inline]
    pub(super) fn apply_mill(
        &mut self,
        player: PlayerId,
        count: &Quantity,
        cards: &[ObjectId],
        before: Option<&PreEventFacts>,
    ) -> Result<EventFacts, String> {
        apply_mill(self, player, count, cards, before)
    }
}

fn move_library_cards_to_graveyard(
    txn: &mut RulesTxn,
    player: PlayerId,
    objects: &[ObjectId],
    before: Option<&PreEventFacts>,
) -> Result<Vec<MoveOutcome>, String> {
    let mut movements = Vec::with_capacity(objects.len());
    for object in objects {
        if txn.current(*object)?.zone != (Zone::Library { owner: player }) {
            return Err("library movement source invariant".into());
        }
        let actual = txn.apply_occurrence_with_prior(
            &ProposedEvent::Move {
                object: *object,
                destination: Zone::Graveyard { owner: player },
            },
            before,
        )?;
        let EventFacts {
            movement: Some(movement),
            ..
        } = actual
        else {
            return Err("library graveyard movement invariant".into());
        };
        movements.push(movement);
    }
    // These exact successors are now public. Allocation follows the public move
    // order, never hidden physical IDs; the enclosing staged batch owns rollback.
    for movement in &movements {
        txn.capture_trigger_source_handles(movement.successor)?;
    }
    Ok(movements)
}
fn apply_mill(
    txn: &mut RulesTxn,
    player: PlayerId,
    count: &Quantity,
    cards: &[ObjectId],
    before: Option<&PreEventFacts>,
) -> Result<EventFacts, String> {
    if !txn.is_live(player)
        || count <= &Quantity::zero()
        || txn.library_prefix(player, count)? != cards
    {
        return Err("invalid mill prefix".into());
    }
    let movements = txn.move_library_cards_to_graveyard(player, cards, before)?;
    Ok(EventFacts {
        movements,
        action: Some(ZoneAction::Mill { player }),
        ..Default::default()
    })
}
