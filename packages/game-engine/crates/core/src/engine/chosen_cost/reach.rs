//! CR 601.2g-h, 602.2b, 605.3a: what the mana abilities used in a payment
//! could still bring to a cost that takes objects.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::{CharacteristicsFacts, Tri, matches_pred};

/// Whether `cost` has too few objects in `now`, and those mana abilities could
/// make up the rest. For a payment that asks for mana; `kept` is what it needs
/// where it is.
pub(in crate::engine) fn count_in_reach(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &Things,
    now: Vec<ObjectId>,
    kept: Option<ObjectId>,
) -> Result<bool, String> {
    let least = cost.least_count();
    // A total power is short of creatures to tap, and no cost brings those.
    Ok(cost.together.is_none()
        && now.len() < least
        && with_objects_to_come(txn, player, cost, now, kept, true)?
            .is_some_and(|pool| pool.len() >= least))
}

/// The objects `now` where `cost` takes them from, and the cards that the
/// costs of `player`'s mana abilities would put there. `None`, unless `hand`
/// may be read: which cards those are would tell something of it (CR 402.3).
pub(super) fn with_objects_to_come(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &Things,
    now: Vec<ObjectId>,
    kept: Option<ObjectId>,
    hand: bool,
) -> Result<Option<Vec<ObjectId>>, String> {
    // No cost puts a permanent onto the battlefield or untaps one.
    let brings = |action| {
        (cost.any_of.iter()).any(|part| match part.zone {
            CostCardZone::Graveyard
            | CostCardZone::AnyGraveyard
            | CostCardZone::BattlefieldOrGraveyard => {
                matches!(action, Sacrifice | Act::Discard)
            }
            CostCardZone::Hand => action == Return,
            CostCardZone::Battlefield => false,
        })
    };
    // CR 111.7, 400.3: a token is no card, and a card goes to its owner's zone.
    let fits = |id: &ObjectId| {
        Ok::<_, String>(
            txn.state.rules.cards[&id.card].owner == player
                && !txn.state.rules.tokens.contains_key(&id.card)
                && {
                    let card = &txn.physical_definition(id.card)?.characteristics;
                    (cost.filters())
                        .any(|f| matches_pred(&CharacteristicsFacts(card), player, f) != Tri::No)
                },
        )
    };
    let holds_more = (txn.state.rules.objects.values()).any(|object| {
        object.zone == Zone::Hand { owner: player }
            && kept.is_none_or(|kept| kept.card != object.id.card)
    });
    let mut pool: BTreeSet<_> = now.into_iter().collect();
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield() || object.controller != player {
            continue;
        }
        for (slot, ability) in txn.current_mana_abilities(object.id)? {
            // CR 602.5: an ability with its own timing cannot be used here,
            // even when reading the hand would otherwise be necessary.
            if ability.timing.is_some() {
                continue;
            }
            let of_hand = |own: &Things| own.takes_hand_cards() && brings(own.act);
            if !hand && holds_more && ability.cost().terms.all_things().any(of_hand) {
                return Ok(None);
            }
            // How many objects each term takes in the whole payment, and which.
            let mut taken = vec![];
            for term in &ability.cost().terms {
                match term {
                    CostTerm::The { act, .. } if brings(*act) => taken.push((1, vec![object.id])),
                    CostTerm::Things(own) if brings(own.act) => {
                        let taps = ability.taps_source();
                        let uses = if taps || ability.cost().terms.moves_source() {
                            Some(1)
                        } else {
                            txn.mana_uses_left(object.id, slot, &ability)
                        };
                        let most = match (uses, own.count()) {
                            (Some(uses), Some(count)) => uses.saturating_mul(count) as usize,
                            _ => usize::MAX,
                        };
                        let from = txn.eligible_cost_objects(player, object.id, own, taps)?;
                        taken.push((most, from));
                    }
                    _ => {}
                }
            }
            if taken.is_empty() || (txn.validate_new_mana_costs(player, object.id, slot)).is_err() {
                continue;
            }
            for (mut most, mut from) in taken {
                // A limited discard or sacrifice may bring the highest-value
                // cards. Project the same order for every graveyard cost.
                if most < from.len() && cost.only_from(CostCardZone::Graveyard) {
                    let mut values = std::collections::BTreeMap::new();
                    for &id in &from {
                        let mut value = Quantity::zero();
                        for &card in txn.current(id)?.components() {
                            if fits(&card)? && !pool.contains(&card) {
                                let face = txn.physical_definition(card.card)?;
                                value.add(&face.characteristics.printed_mana_value());
                            }
                        }
                        values.insert(id, std::cmp::Reverse(value));
                    }
                    from.sort_by_key(|id| values[id].clone());
                }
                for id in from {
                    if most == 0 {
                        break;
                    }
                    if kept.is_some_and(|kept| kept.card == id.card) {
                        continue;
                    }
                    let mut more = false;
                    for &card in txn.current(id)?.components() {
                        more |= fits(&card)? && pool.insert(card);
                    }
                    most -= usize::from(more);
                }
            }
        }
    }
    Ok(Some(pool.into_iter().collect()))
}
