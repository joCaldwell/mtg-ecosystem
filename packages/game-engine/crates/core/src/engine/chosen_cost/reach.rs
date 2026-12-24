//! CR 601.2g-h, 602.2b, 605.3a: what the mana abilities used in a payment
//! could still bring to a cost that takes objects.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::query::mana_steps::{steps_bring_objects, steps_move_source};
use crate::query::{CharacteristicsFacts, Tri, matches_pred};

/// Whether `cost` has too few objects in `now`, and those mana abilities could
/// make up the rest. For a payment that asks for mana, and keeps `tapping` to
/// tap it.
pub(in crate::engine) fn count_in_reach(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ChosenObjectCost,
    now: Vec<ObjectId>,
    tapping: Option<ObjectId>,
) -> Result<bool, String> {
    let least = cost.least_count();
    // A total power is short of creatures to tap, and no cost brings those.
    let counted = cost.minimum_power.is_none();
    if counted && now.len() >= least {
        return Ok(false);
    }
    let pool = with_objects_to_come(txn, player, cost, now, tapping)?;
    Ok(pool.is_none_or(|pool| counted && pool.len() >= least))
}

/// The objects `now` where `cost` takes them from, and the cards that a mana
/// ability `player` can activate would put there as its own cost. `None` when
/// the steps of one may bring any number.
pub(super) fn with_objects_to_come(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ChosenObjectCost,
    now: Vec<ObjectId>,
    tapping: Option<ObjectId>,
) -> Result<Option<Vec<ObjectId>>, String> {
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
            let unbounded = steps_bring_objects(&ability);
            let mut taken = vec![];
            for term in &ability.costs.0 {
                match term {
                    CostTerm::Object {
                        cost: ObjectCost::Source { action },
                    } if brings(*action) => taken.push(object.id),
                    CostTerm::Object {
                        cost: ObjectCost::Chosen(own),
                    } if brings(own.action) => {
                        let taps = ability.taps_source();
                        taken
                            .extend(txn.eligible_cost_objects(player, object.id, own, taps, true)?);
                    }
                    _ => {}
                }
            }
            if brings(Sacrifice) && steps_move_source(&ability) {
                taken.push(object.id);
            }
            taken.retain(|id| Some(*id) != tapping);
            if !unbounded && taken.is_empty()
                || (txn.validate_permanent_mana_costs(player, object.id, slot)).is_err()
            {
                continue;
            }
            if unbounded {
                return Ok(None);
            }
            for id in taken {
                for &card in txn.current(id)?.components() {
                    if fits(&card)? {
                        pool.insert(card);
                    }
                }
            }
        }
    }
    Ok(Some(pool.into_iter().collect()))
}
