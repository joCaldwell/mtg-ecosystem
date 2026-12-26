//! CR 701.20a-b, 701.20e: an inspection shows cards in place, to every
//! player (a reveal) or only to its viewer (a look), and binds them for its
//! body. What each player saw is remembered as knowledge of where those
//! cards are, in the seat that saw them. A search shows whole zones, which no
//! seat may remember by place (CR 401.2, 701.23a).
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{InspectSource, SearchZone};

/// The inspected cards and, for a reveal "until", the found ones.
type Inspected = (PlayerId, Vec<ObjectId>, Vec<ObjectId>, Option<u32>);

impl RulesTxn {
    /// The cards `source` shows now and the viewer, or `None` when the
    /// inspected or viewing player is absent or gone (CR 608.2b, 800.4a).
    #[inline]
    pub(super) fn inspected_cards(
        &self,
        task: &Task,
        viewer: &PlayerExpr,
        source: &InspectSource,
    ) -> Result<Option<Inspected>, String> {
        inspected_cards_impl(self, task, viewer, source)
    }

    /// CR 701.20a, 701.20e: a live `viewer` sees the cards revealed to every
    /// player or looked at by them alone for as long as the inspection's
    /// body is performed, wherever those cards are.
    #[inline]
    pub(in crate::engine) fn inspection_visible(&self, viewer: PlayerId, object: ObjectId) -> bool {
        inspection_visible(self, viewer, object)
    }

    /// Whether `viewer` sees inspected cards: their own look or a reveal.
    #[inline]
    pub(in crate::engine) fn inspection_viewer(&self, viewer: PlayerId) -> bool {
        inspection_viewer(self, viewer)
    }

    /// The cards shown to this seat in an order it may know.
    #[inline]
    pub(in crate::engine) fn visible_inspected_cards(
        &self,
        viewer: PlayerId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        visible_inspected_cards(self, viewer)
    }

    /// Remember what each seat saw: a reveal in every seat, a look in the
    /// viewer's alone.
    #[inline]
    pub(super) fn remember_inspection(
        &mut self,
        task: &Task,
        cards: &[ObjectId],
        shown: Shown,
        source: Option<ObjectId>,
    ) -> Result<(), String> {
        remember_inspection_impl(self, task, cards, shown, source)
    }
}

fn inspected_cards_impl(
    txn: &RulesTxn,
    task: &Task,
    viewer: &PlayerExpr,
    source: &InspectSource,
) -> Result<Option<Inspected>, String> {
    inspected_cards(txn, task, viewer, source)
}
// The inspection stays in effect while a replacement question raised by
// one of its body's events is asked (CR 616.1), so a request built in the
// kernel frame and rebuilt under that question shows the same objects.
fn inspection_visible(txn: &RulesTxn, viewer: PlayerId, object: ObjectId) -> bool {
    txn.active_kernel_task().is_some_and(|task| {
        txn.is_live(viewer)
            && (txn.state.rules.cards.get(&object.card))
                .is_some_and(|card| task.inspection_shows(viewer, object, card.owner))
    })
}
fn inspection_viewer(txn: &RulesTxn, viewer: PlayerId) -> bool {
    txn.active_kernel_task()
        .is_some_and(|task| txn.is_live(viewer) && task.inspected_by(viewer))
}

fn visible_inspected_cards(
    txn: &RulesTxn,
    viewer: PlayerId,
) -> impl Iterator<Item = ObjectId> + '_ {
    txn.active_kernel_task()
        .filter(move |_| txn.is_live(viewer))
        .into_iter()
        .flat_map(|task| task.bindings.values())
        .filter_map(move |binding| match binding {
            Binding::Inspected {
                cards,
                shown_to,
                searched: false,
            } if *shown_to == Shown::All || *shown_to == Shown::Only(viewer) => Some(cards),
            _ => None,
        })
        .flatten()
        .copied()
}

fn remember_inspection_impl(
    txn: &mut RulesTxn,
    task: &Task,
    cards: &[ObjectId],
    shown: Shown,
    source: Option<ObjectId>,
) -> Result<(), String> {
    remember_inspection(txn, task, cards, shown, source)
}

fn inspected_cards(
    txn: &RulesTxn,
    task: &Task,
    viewer: &PlayerExpr,
    source: &InspectSource,
) -> Result<Option<Inspected>, String> {
    // CR 701.23a, 800.4a: a player who left searches nothing, and nothing of
    // theirs is searched. Players who search their own zones do so at once.
    if let InspectSource::Search { of, zones } = source {
        let mut owners = txn.control_players(task, of)?;
        owners.retain(|&owner| txn.is_live(owner));
        let viewer = match viewer {
            viewer if viewer.is_group() => owners.first().copied(),
            viewer => match txn.measured_player(task, viewer)? {
                Resolved::Present(viewer) if txn.is_live(viewer) => Some(viewer),
                _ => None,
            },
        };
        let (Some(viewer), false) = (viewer, owners.is_empty()) else {
            return Ok(None);
        };
        let within = |zone: Zone| match zone {
            Zone::Library { owner } => {
                zones.contains(&SearchZone::Library) && owners.contains(&owner)
            }
            Zone::Hand { owner } => zones.contains(&SearchZone::Hand) && owners.contains(&owner),
            Zone::Graveyard { owner } => {
                zones.contains(&SearchZone::Graveyard) && owners.contains(&owner)
            }
            _ => false,
        };
        // CR 111.6: a token put there is not a card.
        let rules = &txn.state.rules;
        let cards = (rules.objects.values())
            .filter(|object| within(object.zone) && !rules.tokens.contains_key(&object.id.card));
        let cards = actuals::unordered_visibility_order(txn, cards.map(|object| object.id))?;
        return Ok(Some((viewer, cards, vec![], None)));
    }
    let Resolved::Present(viewer) = txn.measured_player(task, viewer)? else {
        return Ok(None);
    };
    if !txn.is_live(viewer) {
        return Ok(None);
    }
    let inspected = |player| -> Result<Option<PlayerId>, String> {
        Ok(match txn.measured_player(task, player)? {
            Resolved::Present(player) if txn.is_live(player) => Some(player),
            _ => None,
        })
    };
    match source {
        // CR 400.11: admission excluded every registered supply. No in-game
        // object, inspection binding or event exists for an unavailable card.
        InspectSource::Outside { .. } => Ok(None),
        InspectSource::LibraryTop {
            player,
            count,
            until,
        } => {
            // CR 608.2e, 701.20a: a group reveals as one action, each member
            // until their own library shows enough cards.
            let players = txn.live_in_turn_order(task, player)?;
            if players.is_empty() {
                return Ok(None);
            }
            // CR 701.20b: inspecting leaves each card in its place. A token
            // that was put in the library is not a card (111.6).
            // CR 701.20a: "until" reveals through the `count`th matching
            // card, or the whole library when fewer match.
            // CR 608.2h, 107.1b: counted once, as the inspection begins; a
            // number that is absent, zero or less shows nothing.
            let count = match txn.number(task, count)? {
                Resolved::Present(count) if count.is_positive() => {
                    count.to_u32().map_or(usize::MAX, |count| count as usize)
                }
                _ => 0,
            };
            // CR 608.2h: what it is compared with is read before the first card
            // is revealed.
            let binder = Binder::resolving(txn, txn.kernel_root()?, Some(task))?;
            let sought = until
                .as_ref()
                .map(|until| binder.bind(txn, &until.filter))
                .transpose()?;
            let (mut cards, mut found) = (vec![], vec![]);
            for player in players {
                let mut enough = 0;
                for &card in &txn.state.rules.libraries[&player] {
                    if enough >= count {
                        break;
                    }
                    if txn.state.rules.tokens.contains_key(&card) {
                        continue;
                    }
                    let object = txn
                        .object_id(card)
                        .ok_or("missing inspected library card")?;
                    cards.push(object);
                    let Some(sought) = &sought else {
                        enough += 1;
                        continue;
                    };
                    let Resolved::Present(sought) = sought else {
                        continue;
                    };
                    if !sought.held_by(txn, &txn.object_before(object)?)? {
                        continue;
                    }
                    found.push(object);
                    enough += 1;
                }
            }
            Ok(Some((
                viewer,
                cards,
                found,
                until.as_ref().map(|u| u.found),
            )))
        }
        InspectSource::Hand { player } => {
            let Some(player) = inspected(player)? else {
                return Ok(None);
            };
            let hand = txn
                .state
                .rules
                .objects
                .values()
                .filter(|object| object.zone == Zone::Hand { owner: player });
            let cards = actuals::unordered_visibility_order(txn, hand.map(|object| object.id))?;
            Ok(Some((viewer, cards, vec![], None)))
        }
        // CR 701.20a: cards an enclosing inspection bound, still where it
        // showed them.
        InspectSource::Objects { set } => {
            let cards = txn
                .control_objects(task, set)?
                .into_iter()
                .filter(|object| {
                    txn.current(*object).is_ok_and(|current| {
                        matches!(
                            current.zone,
                            Zone::Library { .. } | Zone::Hand { .. } | Zone::Graveyard { .. }
                        )
                    })
                })
                .collect();
            Ok(Some((viewer, cards, vec![], None)))
        }
        InspectSource::Search { .. } => unreachable!("read above"),
    }
}

fn remember_inspection(
    txn: &mut RulesTxn,
    task: &Task,
    cards: &[ObjectId],
    shown: Shown,
    source: Option<ObjectId>,
) -> Result<(), String> {
    if shown == Shown::Nobody {
        return Ok(());
    }
    // Each zone in the order it was shown: a group's libraries in turn order.
    let mut zones = Vec::<(PlayerId, Zone, Vec<ObjectId>)>::new();
    let mut found = zones.clone();
    for &object in cards {
        let zone = txn.current(object)?.zone;
        // CR 400.2: everyone sees a card found in a graveyard already.
        if matches!(zone, Zone::Graveyard { .. }) {
            continue;
        }
        let (Zone::Hand { owner } | Zone::Library { owner }) = zone else {
            return Err("inspected card outside a hidden zone".into());
        };
        // CR 401.2, 701.20e, 701.23a: a card found by searching, or picked
        // from cards only some players saw, is shown by name; nobody learns
        // where in the library it is.
        if matches!(zone, Zone::Library { .. })
            && (task.searches_for(object) || shown == Shown::All && task.looks_among(object))
        {
            match found.iter_mut().find(|(_, shown, _)| *shown == zone) {
                Some((_, _, cards)) => cards.push(object),
                None => found.push((owner, zone, vec![object])),
            }
            continue;
        }
        match zones.iter_mut().find(|(_, shown, _)| *shown == zone) {
            Some((_, _, cards)) => cards.push(object),
            None => zones.push((owner, zone, vec![object])),
        }
    }
    // CR 701.20a, 701.20e: one table event per shown zone; a player's own
    // look already shows them the cards.
    for (owner, zone, cards) in zones.iter().chain(&found) {
        if shown != Shown::Only(*owner) && shown != Shown::Own {
            publish::table_events::push_reveal(txn, shown, *owner, *zone, cards, source)?;
        }
    }
    for (owner, zone, cards) in zones {
        let hand = matches!(zone, Zone::Hand { .. });
        match shown {
            Shown::All if hand => txn.remember_revealed_hand_cards(owner, &cards)?,
            Shown::All => cards
                .iter()
                .for_each(|object| txn.remember_revealed_library_top(*object)),
            // CR 402.3: a player's own hand is always known to them.
            Shown::Only(viewer) if hand && viewer == owner => {}
            Shown::Only(viewer) if hand => txn.remember_looked_hand_cards(viewer, owner, &cards)?,
            // CR 701.20e: a look need not open a prompt. Retain the visible
            // positions for the viewer, including their own library.
            Shown::Only(viewer) => {
                if viewer == owner {
                    txn.remember_library_order(owner, &cards)?;
                }
                txn.remember_looked_library_cards(viewer, &cards);
            }
            // CR 402.3: each saw only their own.
            Shown::Own if hand => {}
            Shown::Own | Shown::Nobody => unreachable!("an unshown inspection remembers nothing"),
        }
    }
    Ok(())
}
