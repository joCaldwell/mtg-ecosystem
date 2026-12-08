//! CR 601.2c and 608.2b. Select distinct cards in the specified graveyards
//! and recheck the announced incarnations at resolution.
use super::*;

/// CR 601.2b-c: how a "mana value X or less" target term reads X.
#[derive(Clone, Copy, Debug)]
pub(super) enum XBound<'a> {
    /// Before X is announced, every other printed criterion applies.
    Unannounced,
    /// The stack entry's announced X; an entry without X admits no card.
    Entry(Option<&'a Quantity>),
}

impl RulesTxn {
    #[inline]
    pub(crate) fn player_graveyard_card(&self, object: &Object, player: PlayerId) -> bool {
        player_graveyard_card(self, object, player)
    }

    #[inline]
    pub(crate) fn graveyard_target_legal(
        &self,
        object: &Object,
        player: PlayerId,
        domain: &TargetDomain,
    ) -> bool {
        graveyard_target_legal(self, object, player, domain)
    }

    /// CR 205.2b, 601.2c, 608.2b: any printed type alternative may
    /// satisfy a card target, including a card's secondary type.
    #[inline]
    pub(super) fn graveyard_target_legal_for(
        &self,
        object: &Object,
        player: PlayerId,
        spec: &mtg_contracts::TargetSpec,
        x: XBound<'_>,
    ) -> bool {
        graveyard_target_legal_for(self, object, player, spec, x)
    }

    #[inline]
    pub(super) fn graveyard_mana_value(&self, object: ObjectId) -> Option<Quantity> {
        graveyard_mana_value(self, object)
    }
}

fn player_graveyard_card(txn: &RulesTxn, object: &Object, player: PlayerId) -> bool {
    object.zone == (Zone::Graveyard { owner: player })
        && !txn.state.rules.tokens.contains_key(&object.id.card)
        && txn
            .state
            .rules
            .cards
            .get(&object.id.card)
            .is_some_and(|c| c.owner == player)
}
fn graveyard_target_legal(
    txn: &RulesTxn,
    object: &Object,
    player: PlayerId,
    domain: &TargetDomain,
) -> bool {
    if let TargetDomain::GraveyardCard { opponents_only } = domain {
        return matches!(object.zone, Zone::Graveyard { owner } if (!opponents_only || owner != player) && txn.player_graveyard_card(object, owner));
    }
    txn.player_graveyard_card(object, player)
        && match domain {
            TargetDomain::OwnGraveyardCard => true,
            // CR 109.2a: a creature card in that graveyard, as its layer 4
            // reads (CR 611.3a).
            TargetDomain::OwnGraveyardCreatureCard => txn
                .structural_characteristics(object.id)
                .is_ok_and(|c| c.has_type(CardKind::Creature)),
            _ => false,
        }
}
fn graveyard_target_legal_for(
    txn: &RulesTxn,
    object: &Object,
    player: PlayerId,
    spec: &mtg_contracts::TargetSpec,
    x: XBound<'_>,
) -> bool {
    txn.graveyard_target_legal(object, player, &spec.domain)
        && spec.filter.as_ref().is_none_or(|filter| {
            (filter.types.is_empty()
                || txn
                    .structural_characteristics(object.id)
                    .is_ok_and(|facts| filter.types.iter().any(|kind| facts.has_type(*kind))))
                && filter.predicate.as_ref().is_none_or(|predicate| {
                    let facts = txn.object_facts(object);
                    predicate.0.iter().all(|atom| {
                        if mtg_contracts::kir::mana_value_at_most_announced_x(atom) {
                            match x {
                                XBound::Unannounced => true,
                                XBound::Entry(chosen) => chosen.is_some_and(|chosen| {
                                    txn.graveyard_mana_value(object.id)
                                        .is_some_and(|value| value <= *chosen)
                                }),
                            }
                        } else {
                            crate::query::matches_atom(&facts, player, atom).is_yes()
                        }
                    })
                })
        })
}
fn graveyard_mana_value(txn: &RulesTxn, object: ObjectId) -> Option<Quantity> {
    txn.card_definition(object.card)
        .ok()
        .map(|d| d.card_characteristics().printed_mana_value())
}
