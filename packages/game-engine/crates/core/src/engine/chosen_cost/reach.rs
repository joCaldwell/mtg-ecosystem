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
    cost: &ChosenObjectCost,
    now: Vec<ObjectId>,
    kept: Option<ObjectId>,
) -> Result<bool, String> {
    let least = cost.least_count();
    // A total power is short of creatures to tap, and no cost brings those.
    Ok(cost.minimum_power.is_none()
        && now.len() < least
        && with_objects_to_come(txn, player, cost, now, kept)?.len() >= least)
}

/// The objects `now` where `cost` takes them from, and the cards that the
/// costs of `player`'s mana abilities would put there.
pub(super) fn with_objects_to_come(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ChosenObjectCost,
    now: Vec<ObjectId>,
    kept: Option<ObjectId>,
) -> Result<Vec<ObjectId>, String> {
    let brings = |action| match cost.action {
        Exile {
            from: CostCardZone::Graveyard | CostCardZone::BattlefieldOrGraveyard,
        } => matches!(action, Sacrifice | Discard),
        Discard
        | Reveal
        | Exile {
            from: CostCardZone::Hand,
        } => action == ReturnToHand,
        // No cost puts a permanent onto the battlefield or untaps one.
        Tap
        | Sacrifice
        | ReturnToHand
        | Exile {
            from: CostCardZone::Battlefield,
        } => false,
    };
    // CR 111.7, 400.3: a token is no card, and a card goes to its owner's zone.
    let fits = |id: &ObjectId| {
        Ok::<_, String>(
            txn.state.rules.cards[&id.card].owner == player
                && !txn.state.rules.tokens.contains_key(&id.card)
                && matches_pred(
                    &CharacteristicsFacts(&txn.physical_definition(id.card)?.characteristics),
                    player,
                    &cost.filter,
                ) != Tri::No,
        )
    };
    let mut pool: BTreeSet<_> = now.into_iter().collect();
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield() || object.controller != player {
            continue;
        }
        for (slot, ability) in txn.current_mana_abilities(object.id)? {
            // How many objects each term takes in the whole payment, and which.
            let mut taken = vec![];
            for term in &ability.costs.0 {
                match term {
                    CostTerm::Object {
                        cost: ObjectCost::Source { action },
                    } if brings(*action) => taken.push((1, vec![object.id])),
                    CostTerm::Object {
                        cost: ObjectCost::Chosen(own),
                    } if brings(own.action) => {
                        let taps = ability.taps_source();
                        let uses = if taps || ability.costs.moves_source() {
                            Some(1)
                        } else {
                            txn.mana_uses_left(object.id, slot, &ability)
                        };
                        let most = match (uses, own.fixed_count()) {
                            (Some(uses), Some(count)) => uses.saturating_mul(count) as usize,
                            _ => usize::MAX,
                        };
                        let from = txn.eligible_cost_objects(player, object.id, own, taps, true)?;
                        taken.push((most, from));
                    }
                    _ => {}
                }
            }
            // CR 602.5: one with a timing of its own waits for the payment
            // to end.
            if taken.is_empty()
                || ability.timing.is_some()
                || (txn.validate_permanent_mana_costs(player, object.id, slot)).is_err()
            {
                continue;
            }
            for (mut most, from) in taken {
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
    Ok(pool.into_iter().collect())
}
