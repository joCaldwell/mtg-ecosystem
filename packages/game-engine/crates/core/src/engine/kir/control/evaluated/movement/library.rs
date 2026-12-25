//! Library ordering questions, placement proposals, and library-order validation.

use mtg_contracts::kir::{Destination, LibraryOrder, LibraryPlace, Resolved, SetExpr, Verb};

use super::super::super::Task;
use super::origins::{picked_in_order, reads_filter, surviving_move_members};
use crate::engine::{
    LibraryEnd, LibraryOrdering, ObjectId, PlayerId, ProposedEvent, Reason, Rules, RulesTxn, Zone,
};

/// CR 401.4: an owner's members already in their library, in its current
/// order, for a move to the top or bottom of that library.
fn library_members(txn: &RulesTxn, owner: PlayerId, live: &[ObjectId]) -> Vec<ObjectId> {
    let library = txn.state.rules.libraries.get(&owner);
    library
        .into_iter()
        .flatten()
        .filter_map(|card| {
            live.iter().copied().find(|o| {
                o.card == *card
                    && txn.state.rules.cards[&o.card].owner == owner
                    && txn.zone(*o) == Some(Zone::Library { owner })
            })
        })
        .collect()
}

/// Each owner with the cards to order in their library, in APNAP order.
type LibraryOrders = Vec<(PlayerId, Vec<ObjectId>)>;

/// CR 401.4: who orders the cards that go to `owner`'s library together:
/// that owner, or the player the effect tells to. `None` once that player
/// has left the game (CR 800.4a): the cards keep the order they have.
pub(super) fn library_orderer(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
    owner: PlayerId,
) -> Result<Option<PlayerId>, String> {
    let player = match to.orderer() {
        None => owner,
        Some(player) => match txn.measured_player(task, player)? {
            Resolved::Present(player) => player,
            Resolved::Absent(_) => return Ok(None),
        },
    };
    Ok(txn.is_live(player).then_some(player))
}

/// CR 401.7: how far from the top of its owner's library `to` puts a card,
/// if it counts from there. The top is 1.
pub(super) fn library_depth(to: &Destination) -> Option<u32> {
    match to {
        Destination::Library {
            at: LibraryPlace::Top,
            ..
        } => Some(1),
        Destination::Library {
            at: LibraryPlace::Nth { depth },
            ..
        } => Some(*depth),
        _ => None,
    }
}

/// CR 401.4: put `live`, cards entering their owners' libraries at one
/// place, in the order each owner chose, as one event commits them: each
/// card counted from the top goes above the one before it, and each card
/// put on the bottom beneath it. A token's place is never seen (CR 111.7).
pub(super) fn order_library_entrants(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
    live: &mut Vec<ObjectId>,
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<(), String> {
    if live.len() < 2 || !to.orders() {
        return Ok(());
    }
    let mut entering = Vec::with_capacity(live.len());
    for owner in txn.apnap_players() {
        let mut cards = owned_cards(txn, owner, live);
        if cards.len() > 1 {
            cards = orders
                .iter()
                .find(|(answered, _)| *answered == owner)
                .map(|(_, ordered)| ordered)
                .filter(|ordered| RulesTxn::same_cards(&cards, ordered))
                .cloned()
                .map_or_else(
                    || match library_orderer(txn, task, to, owner)? {
                        None => Ok(cards),
                        Some(_) => Err("missing order of the cards entering a library".to_owned()),
                    },
                    Ok,
                )?;
        }
        entering.extend(cards);
    }
    live.retain(|o| !entering.contains(o));
    live.splice(0..0, entering);
    if library_depth(to).is_some() {
        live.reverse();
    }
    Ok(())
}

/// The cards among `live` that `owner` owns, without tokens.
fn owned_cards(txn: &RulesTxn, owner: PlayerId, live: &[ObjectId]) -> Vec<ObjectId> {
    live.iter()
        .copied()
        .filter(|o| {
            txn.state.rules.cards[&o.card].owner == owner
                && !txn.state.rules.tokens.contains_key(&o.card)
        })
        .collect()
}

/// The owners, in APNAP order, who order two or more cards for this move
/// (CR 401.4, 800.4a), with the cards to order: the ones already in their
/// library, or the ones that enter it. An enclosing choice may have ordered
/// them already.
fn library_orders_owed(
    txn: &RulesTxn,
    task: &Task,
    objects: &[ObjectId],
) -> Result<Option<(Reason<Rules>, LibraryOrders)>, String> {
    let (node, _) = txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb() else {
        return Err("missing admitted move".into());
    };
    if !to.orders() || picked_in_order(txn, task, what)? {
        return Ok(None);
    }
    if to.orderer().is_some() && library_orderer(txn, task, to, PlayerId(0))?.is_none() {
        return Ok(None);
    }
    let reason = if library_depth(to).is_some() {
        Reason::OrderLibraryTop
    } else {
        Reason::OrderLibraryBottom
    };
    let live = surviving_move_members(txn, task, what, objects)?;
    let cards = |owner| {
        let placed = library_members(txn, owner, &live);
        if placed.is_empty() {
            owned_cards(txn, owner, &live)
        } else {
            placed
        }
    };
    Ok(Some((
        reason,
        txn.apnap_players()
            .into_iter()
            .map(|owner| (owner, cards(owner)))
            .filter(|(_, cards)| cards.len() > 1)
            .collect(),
    )))
}

/// The library's owner, the cards to order in it, the question's reason and
/// the player asked.
pub(super) type LibraryOrderQuestion = (PlayerId, Vec<ObjectId>, Reason<Rules>, PlayerId);

/// The next owner's order question for this move, if any (CR 401.4).
pub(super) fn next_library_order(
    txn: &RulesTxn,
    task: &Task,
    objects: &[ObjectId],
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<Option<LibraryOrderQuestion>, String> {
    let Some((reason, owed)) = library_orders_owed(txn, task, objects)? else {
        return Ok(None);
    };
    let Some((owner, cards)) = owed
        .into_iter()
        .find(|(owner, _)| orders.iter().all(|(answered, _)| answered != owner))
    else {
        return Ok(None);
    };
    let Some(Verb::Move { to, .. }) = txn.node_at(task)?.0.verb() else {
        return Err("missing admitted move".into());
    };
    let orderer = library_orderer(txn, task, to, owner)?.ok_or("missing library orderer")?;
    Ok(Some((owner, cards, reason, orderer)))
}

/// CR 400.7, 401.4: members already in their owner's library become one
/// placement per owner, in APNAP order, and leave `live`. Members from
/// other zones keep their zone change.
pub(super) fn library_placements(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
    live: &mut Vec<ObjectId>,
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<Vec<ProposedEvent>, String> {
    let (end, random) = match to {
        Destination::Library {
            at: LibraryPlace::Top,
            ..
        } => (LibraryEnd::Top, false),
        Destination::Library {
            at: LibraryPlace::Bottom,
            order,
        } => (LibraryEnd::Bottom, *order == LibraryOrder::Random),
        _ => return Ok(vec![]),
    };
    let mut placements = Vec::new();
    for owner in txn.apnap_players() {
        let in_library = library_members(txn, owner, live);
        if in_library.is_empty() {
            continue;
        }
        if live
            .iter()
            .any(|o| txn.state.rules.cards[&o.card].owner == owner && !in_library.contains(o))
        {
            return Err("library placement mixed with a zone change".into());
        }
        let cards = if random {
            // The placement draws the random order once (CR 401.4).
            live.iter()
                .copied()
                .filter(|o| in_library.contains(o))
                .collect()
        } else if in_library.len() == 1 {
            in_library.clone()
        } else if let Some((_, ordered)) = orders.iter().find(|(answered, _)| *answered == owner) {
            if !RulesTxn::same_cards(&in_library, ordered) {
                return Err("stale library order".into());
            }
            ordered.clone()
        } else if library_orderer(txn, task, to, owner)?.is_none() {
            in_library.clone()
        } else {
            return Err("missing library order".into());
        };
        live.retain(|o| !in_library.contains(o));
        placements.push(ProposedEvent::PlaceInLibrary {
            owner,
            cards,
            end,
            order: if random {
                LibraryOrdering::Random
            } else if library_orderer(txn, task, to, owner)? == Some(owner) {
                LibraryOrdering::Owner
            } else {
                LibraryOrdering::Other
            },
        });
    }
    Ok(placements)
}

/// CR 401.4, 800.4a: the stored orders are the answers of a strict APNAP
/// prefix of the owners still in the game who owe one, each a permutation
/// of that owner's cards. A set is installed only to ask or to resume.
pub(super) fn validate_library_orders(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    objects: &[ObjectId],
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<(), String> {
    let invalid = || "invalid library order progress".to_owned();
    let owed = library_orders_owed(txn, task, objects)?
        .map(|(_, owed)| owed)
        .unwrap_or_default();
    let seat = |player: PlayerId| txn.apnap_seats().position(|p| p == player);
    if orders.iter().any(|(owner, _)| !txn.seating().has(*owner))
        || !orders
            .windows(2)
            .all(|pair| seat(pair[0].0) < seat(pair[1].0))
    {
        return Err(invalid());
    }
    let answered: Vec<_> = orders
        .iter()
        .filter(|(owner, _)| txn.is_live(*owner))
        .collect();
    if answered.len() > owed.len()
        || answered
            .iter()
            .zip(&owed)
            .any(|((owner, ordered), (expected, cards))| {
                owner != expected || !RulesTxn::same_cards(cards, ordered)
            })
        // Only a Matching set or an owed order makes this progress, unless
        // a member has since left the game with its owner (CR 800.4a).
        || (orders.is_empty()
            && owed.is_empty()
            && !reads_filter(what)
            && objects.iter().all(|object| txn.current(*object).is_ok()))
    {
        return Err(invalid());
    }
    Ok(())
}
