//! CR701.17/400.7/608.2b-c/903.9a: fixed library-to-graveyard operations.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
impl RulesTxn {
    #[inline]
    pub(super) fn move_library_cards_to_graveyard(
        &mut self,
        player: PlayerId,
        objects: &[ObjectId],
        movement: events::MoveContext<'_>,
    ) -> Result<Vec<MoveOutcome>, String> {
        move_library_cards_to_graveyard(self, player, objects, movement)
    }

    #[inline]
    pub(super) fn apply_mill(
        &mut self,
        player: PlayerId,
        count: &Quantity,
        cards: &[ObjectId],
        movement: events::MoveContext<'_>,
    ) -> Result<EventFacts, String> {
        apply_mill(self, player, count, cards, movement)
    }
}

fn move_library_cards_to_graveyard(
    txn: &mut RulesTxn,
    player: PlayerId,
    objects: &[ObjectId],
    movement: events::MoveContext<'_>,
) -> Result<Vec<MoveOutcome>, String> {
    let mut movements = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        if txn.current(*object)?.zone != (Zone::Library { owner: player }) {
            return Err("library movement source invariant".into());
        }
        let member = u32::try_from(index).map_err(|_| "library move member limit")?;
        movements.push(txn.apply_move(
            *object,
            Zone::Graveyard { owner: player },
            (None, false),
            events::MoveContext { member, ..movement },
            Default::default(),
        )?);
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
    movement: events::MoveContext<'_>,
) -> Result<EventFacts, String> {
    if !txn.is_live(player)
        || count <= &Quantity::zero()
        || txn.library_prefix(player, count)? != cards
    {
        return Err("invalid mill prefix".into());
    }
    let movements = txn.move_library_cards_to_graveyard(player, cards, movement)?;
    Ok(EventFacts {
        movements,
        action: Some(ZoneAction::Mill { player }),
        ..Default::default()
    })
}
