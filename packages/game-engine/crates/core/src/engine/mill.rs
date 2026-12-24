//! CR701.17/400.7/608.2b-c/903.9a: fixed library-to-graveyard operations.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
impl RulesTxn {
    /// CR 701.17a, 614.1: `player` mills `count`, as many as replacement
    /// effects make of it.
    pub(super) fn mill_event(
        &self,
        player: PlayerId,
        count: &Quantity,
    ) -> Result<ProposedEvent, RuleError> {
        let member = replacement::QuantityMember::Mill { player };
        let settled = self.replace_quantity(member, count, true)?;
        Ok(ProposedEvent::Mill {
            player,
            count: count.clone(),
            cards: self.library_prefix(player, &settled.amount)?,
        })
    }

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
    // CR 701.17a, 701.25a, 613.7m: even a standalone mill or surveil
    // moves all members together. Reading the cursor reserves no time.
    let member_time = Some(movement.prior.unwrap_or(txn).state.rules.timestamps.next());
    let mut movements = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        if txn.current(*object)?.zone != (Zone::Library { owner: player }) {
            return Err("library movement source invariant".into());
        }
        let member = u32::try_from(index).map_err(|_| "library move member limit")?;
        movements.extend(txn.apply_move(
            *object,
            Zone::Graveyard { owner: player },
            (None, false),
            events::MoveContext {
                member,
                member_time,
                ..movement
            },
            Default::default(),
        )?);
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
    if !txn.is_live(player) || count <= &Quantity::zero() {
        return Err("invalid mill".into());
    }
    let prior = movement.prior.unwrap_or(txn);
    let settled = prior.replace_quantity(replacement::QuantityMember::Mill { player }, count, true);
    let settled = txn.defer_replacement(settled)?;
    if txn.library_prefix(player, &settled.amount)? != cards {
        return Err("invalid mill prefix".into());
    }
    txn.record_quantity(settled);
    let movements = txn.move_library_cards_to_graveyard(player, cards, movement)?;
    Ok(EventFacts {
        movements,
        action: Some(ZoneAction::Mill { player }),
        ..Default::default()
    })
}
