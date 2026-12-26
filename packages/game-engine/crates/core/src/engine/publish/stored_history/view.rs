//! Stored permitted view data, flat serde representation, conversion, sharing, and retention charge.

use std::{
    collections::BTreeMap,
    fmt,
    ops::Deref,
    sync::{Arc, OnceLock},
};

use mtg_view::{
    EffectHandle, KnownLibraryPosition, ObjectHandle, PermittedView, PlayerId, RandomOutcome,
    RevealedFaceDown, SeatList, VisibleAttacker, VisibleChoosing, VisibleCommander, VisibleEffect,
    VisibleEmblem, VisibleSetup, VisibleTurn, Vote,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{
    charge::payload_charge,
    rows::{SharedCommanders, SharedRows, StackRow, StoredObject, StoredPlayer, StoredStack},
};
use crate::engine::{
    Shared,
    publish::{HandleId, StoredObjectHandle},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredViewBody {
    pub(super) known_searched_hand: Vec<(PlayerId, String)>,
    pub(super) known_library_positions: Vec<KnownLibraryPosition>,
    pub(super) revealed_face_down: Vec<RevealedFaceDown>,
    pub(in crate::engine) setup: Option<VisibleSetup>,
    pub(in crate::engine) effects: Vec<VisibleEffect<HandleId<b'e'>, StoredObjectHandle>>,
    pub(super) random_outcomes: Vec<RandomOutcome>,
    pub(super) votes: Vec<Vote>,
    pub(super) emblems: Vec<VisibleEmblem>,
    pub(in crate::engine) combat: Vec<VisibleAttacker<StoredObjectHandle>>,
    pub(in crate::engine) links: Vec<mtg_view::VisibleLink<StoredObjectHandle>>,
    pub(in crate::engine) viewer: PlayerId,
    pub(in crate::engine) active: Option<PlayerId>,
    pub(in crate::engine) turn_owner: PlayerId,
    pub(in crate::engine) live_turn_order: Vec<PlayerId>,
    pub commanders: Arc<SharedCommanders>,
    pub players: Arc<SharedRows<StoredPlayer>>,
    pub objects: Arc<SharedRows<StoredObject>>,
    pub stack: StoredStack,
}
#[derive(Debug)]
pub struct StoredViewData {
    pub(in crate::engine) choosing: Option<VisibleChoosing<StoredObjectHandle>>,
    pub turn: Shared<VisibleTurn>,
    pub(in crate::engine) priority: Option<PlayerId>,
    pub(in crate::engine) passed: SeatList,
    pub body: Arc<StoredViewBody>,
    // Cached canonical metadata length (with empty shared collections).
    pub(super) metadata_len: OnceLock<usize>,
    // Cached standalone retention charge (`retention_charge(None)`), derived
    // only from view data so `check_history_capacity` never re-serializes views.
    pub(super) standalone_charge: OnceLock<usize>,
}
impl Clone for StoredViewData {
    fn clone(&self) -> Self {
        Self {
            choosing: self.choosing.clone(),
            turn: self.turn.clone(),
            priority: self.priority,
            passed: self.passed,
            body: self.body.clone(),
            metadata_len: OnceLock::new(),
            standalone_charge: OnceLock::new(),
        }
    }
}
impl PartialEq for StoredViewData {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority
            && self.passed == other.passed
            && self.turn == other.turn
            && self.choosing == other.choosing
            && (Arc::ptr_eq(&self.body, &other.body) || *self.body == *other.body)
    }
}
impl Eq for StoredViewData {}
impl Deref for StoredViewData {
    type Target = StoredViewBody;
    fn deref(&self) -> &StoredViewBody {
        &self.body
    }
}

#[derive(Serialize)]
struct FlatStoredViewRef<'a> {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    known_searched_hand: &'a Vec<(PlayerId, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    known_library_positions: &'a Vec<KnownLibraryPosition>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    revealed_face_down: &'a Vec<RevealedFaceDown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    choosing: &'a Option<VisibleChoosing<StoredObjectHandle>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    setup: &'a Option<VisibleSetup>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    effects: &'a Vec<VisibleEffect<HandleId<b'e'>, StoredObjectHandle>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    random_outcomes: &'a Vec<RandomOutcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    votes: &'a Vec<Vote>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    emblems: &'a Vec<VisibleEmblem>,
    combat: &'a Vec<VisibleAttacker<StoredObjectHandle>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    links: &'a Vec<mtg_view::VisibleLink<StoredObjectHandle>>,
    viewer: PlayerId,
    active: Option<PlayerId>,
    turn_owner: PlayerId,
    turn: &'a VisibleTurn,
    live_turn_order: &'a Vec<PlayerId>,
    commanders: &'a [VisibleCommander],
    priority: Option<PlayerId>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    passed: &'a SeatList,
    players: &'a [StoredPlayer],
    objects: &'a [StoredObject],
    stack: &'a StoredStack,
}

#[mtg_de::via_value]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlatStoredViewOwned {
    #[serde(default)]
    known_searched_hand: Vec<(PlayerId, String)>,
    #[serde(default)]
    known_library_positions: Vec<KnownLibraryPosition>,
    #[serde(default)]
    revealed_face_down: Vec<RevealedFaceDown>,
    #[serde(default)]
    choosing: Option<VisibleChoosing<StoredObjectHandle>>,
    #[serde(default)]
    setup: Option<VisibleSetup>,
    #[serde(default)]
    effects: Vec<VisibleEffect<HandleId<b'e'>, StoredObjectHandle>>,
    #[serde(default)]
    random_outcomes: Vec<RandomOutcome>,
    #[serde(default)]
    votes: Vec<Vote>,
    #[serde(default)]
    emblems: Vec<VisibleEmblem>,
    combat: Vec<VisibleAttacker<StoredObjectHandle>>,
    #[serde(default)]
    links: Vec<mtg_view::VisibleLink<StoredObjectHandle>>,
    viewer: PlayerId,
    active: Option<PlayerId>,
    turn_owner: PlayerId,
    turn: VisibleTurn,
    live_turn_order: Vec<PlayerId>,
    commanders: Vec<VisibleCommander>,
    priority: Option<PlayerId>,
    #[serde(default)]
    passed: SeatList,
    players: Vec<StoredPlayer>,
    objects: Vec<StoredObject>,
    stack: StoredStack,
}

impl Serialize for StoredViewData {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let body = self.body.as_ref();
        FlatStoredViewRef {
            known_searched_hand: &body.known_searched_hand,
            known_library_positions: &body.known_library_positions,
            revealed_face_down: &body.revealed_face_down,
            choosing: &self.choosing,
            setup: &body.setup,
            effects: &body.effects,
            random_outcomes: &body.random_outcomes,
            votes: &body.votes,
            emblems: &body.emblems,
            combat: &body.combat,
            links: &body.links,
            viewer: body.viewer,
            active: body.active,
            turn_owner: body.turn_owner,
            turn: &self.turn,
            live_turn_order: &body.live_turn_order,
            commanders: &body.commanders.rows,
            priority: self.priority,
            passed: &self.passed,
            players: &body.players.rows,
            objects: &body.objects.rows,
            stack: &body.stack,
        }
        .serialize(s)
    }
}

pub(in crate::engine) enum StoredObjects {
    Fresh(Vec<StoredObject>),
    FreshWithCharge(Vec<StoredObject>, usize),
    Reused(Arc<SharedRows<StoredObject>>),
}
pub(in crate::engine) enum StoredPlayers {
    Fresh(Vec<StoredPlayer>),
    FreshWithCharge(Vec<StoredPlayer>, usize),
    Reused(Arc<SharedRows<StoredPlayer>>),
}
pub(in crate::engine) enum StoredCommanders {
    Fresh(Vec<VisibleCommander>),
    Reused(Arc<SharedCommanders>),
}
#[derive(Clone)]
pub struct StoredPermittedView {
    pub data: Arc<StoredViewData>,
}
impl Deref for StoredPermittedView {
    type Target = StoredViewData;
    fn deref(&self) -> &StoredViewData {
        &self.data
    }
}
impl PartialEq for StoredPermittedView {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data) || *self.data == *other.data
    }
}
impl Eq for StoredPermittedView {}
impl fmt::Debug for StoredPermittedView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.data.fmt(f)
    }
}
impl Serialize for StoredPermittedView {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.data.serialize(s)
    }
}
impl<'de> Deserialize<'de> for StoredPermittedView {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        FlatStoredViewOwned::deserialize(d).map(|flat| Self {
            data: Arc::new(StoredViewData {
                choosing: flat.choosing,
                turn: Shared::new(flat.turn),
                priority: flat.priority,
                passed: flat.passed,
                body: Arc::new(StoredViewBody {
                    known_searched_hand: flat.known_searched_hand,
                    known_library_positions: flat.known_library_positions,
                    revealed_face_down: flat.revealed_face_down,
                    setup: flat.setup,
                    effects: flat.effects,
                    random_outcomes: flat.random_outcomes,
                    votes: flat.votes,
                    emblems: flat.emblems,
                    combat: flat.combat,
                    links: flat.links,
                    viewer: flat.viewer,
                    active: flat.active,
                    turn_owner: flat.turn_owner,
                    live_turn_order: flat.live_turn_order,
                    commanders: Arc::new(SharedCommanders::new(flat.commanders)),
                    players: Arc::new(SharedRows::new(flat.players)),
                    objects: Arc::new(SharedRows::new(flat.objects)),
                    stack: flat.stack,
                }),
                metadata_len: OnceLock::new(),
                standalone_charge: OnceLock::new(),
            }),
        })
    }
}
impl From<PermittedView> for StoredPermittedView {
    fn from(view: PermittedView) -> Self {
        let PermittedView {
            known_searched_hand,
            known_library_positions,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects,
            combat,
            links,
            viewer,
            active,
            turn_owner,
            turn,
            live_turn_order,
            commanders,
            priority,
            passed,
            players,
            objects,
            stack,
        } = view;
        // Deliberately allocate a fresh narrow row-slot vector. An owning
        // Vec<VisibleObject>::into_iter().map(...).collect::<Vec<StoredObject>>()
        // may reuse the wide source allocation as excess destination capacity
        // (Rust alloc/src/vec/in_place_collect.rs). Row sharing below cannot
        // release that per-view excess capacity. Preserve every value/order.
        let mut stored_objects = Vec::with_capacity(objects.len());
        for object in objects {
            stored_objects.push(StoredObject::from(object));
        }
        let mut stored_players = Vec::with_capacity(players.len());
        for player in players {
            stored_players.push(StoredPlayer::new(player.convert()));
        }
        Self {
            data: Arc::new(StoredViewData {
                choosing: choosing.as_ref().map(VisibleChoosing::convert),
                turn: Shared::new(turn),
                priority,
                passed: passed.into_iter().collect(),
                body: Arc::new(StoredViewBody {
                    known_searched_hand,
                    known_library_positions,
                    revealed_face_down,
                    random_outcomes,
                    votes,
                    emblems,
                    setup,
                    effects: effects
                        .into_iter()
                        .map(|e| e.map_handle(|h| HandleId::from(&h)))
                        .collect(),
                    combat: combat.into_iter().map(|a| a.convert()).collect(),
                    links: links.into_iter().map(|a| a.convert()).collect(),
                    viewer,
                    active,
                    turn_owner,
                    live_turn_order,
                    commanders: Arc::new(SharedCommanders::new(commanders)),
                    players: Arc::new(SharedRows::new(stored_players)),
                    objects: Arc::new(SharedRows::new(stored_objects)),
                    stack: StoredStack::from_rows(
                        stack
                            .into_iter()
                            .map(|row| row.map_handles(|h| HandleId::from(&h)))
                            .collect(),
                        None,
                    ),
                }),
                metadata_len: OnceLock::new(),
                standalone_charge: OnceLock::new(),
            }),
        }
    }
}

fn resolve_stored_objects(
    objects: StoredObjects,
    previous: Option<&StoredPermittedView>,
) -> Arc<SharedRows<StoredObject>> {
    match (objects, previous) {
        (StoredObjects::Reused(shared), _) => shared,
        (StoredObjects::Fresh(objects), Some(old)) if old.objects.rows == objects => {
            old.data.body.objects.clone()
        }
        (StoredObjects::Fresh(objects), _) => Arc::new(SharedRows::new(objects)),
        (StoredObjects::FreshWithCharge(objects, charge), Some(old))
            if old.objects.rows == objects =>
        {
            let _ = charge;
            old.data.body.objects.clone()
        }
        (StoredObjects::FreshWithCharge(objects, charge), _) => {
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                charge,
                objects
                    .iter()
                    .fold(objects.len().saturating_mul(8), |acc, row| acc
                        .saturating_add(row.charge()))
            );
            Arc::new(SharedRows::new_with_charge(objects, charge))
        }
    }
}

fn resolve_stored_players(
    players: StoredPlayers,
    previous: Option<&StoredPermittedView>,
) -> Arc<SharedRows<StoredPlayer>> {
    match (players, previous) {
        (StoredPlayers::Reused(shared), _) => shared,
        (StoredPlayers::Fresh(players), Some(old)) if old.players.rows == players => {
            old.data.body.players.clone()
        }
        (StoredPlayers::Fresh(players), _) => Arc::new(SharedRows::new(players)),
        (StoredPlayers::FreshWithCharge(players, charge), Some(old))
            if old.players.rows == players =>
        {
            let _ = charge;
            old.data.body.players.clone()
        }
        (StoredPlayers::FreshWithCharge(players, charge), _) => {
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                charge,
                players
                    .iter()
                    .fold(players.len().saturating_mul(8), |acc, row| acc
                        .saturating_add(row.charge()))
            );
            Arc::new(SharedRows::new_with_charge(players, charge))
        }
    }
}

impl StoredPermittedView {
    /// Builds a view as it is stored, from rows already in view order.
    /// `header` carries every field that is not a row collection. Each
    /// collection, and each row, that equals `previous`'s is that allocation:
    /// exactly the sharing `reuse_previous` gives a converted public view.
    pub(in crate::engine) fn from_rows(
        header: PermittedView<StoredObjectHandle>,
        effects: Vec<VisibleEffect<HandleId<b'e'>, StoredObjectHandle>>,
        commanders: StoredCommanders,
        players: StoredPlayers,
        objects: StoredObjects,
        stack: Vec<StackRow>,
        previous: Option<&Self>,
    ) -> Self {
        let PermittedView {
            known_searched_hand,
            known_library_positions,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects: _,
            combat,
            links,
            viewer,
            active,
            turn_owner,
            turn,
            live_turn_order,
            commanders: _,
            priority,
            passed,
            players: _,
            objects: _,
            stack: _,
        } = header;
        let previous = previous.filter(|previous| previous.viewer == viewer);
        let objects = resolve_stored_objects(objects, previous);
        let players = resolve_stored_players(players, previous);
        let commanders = match (commanders, previous) {
            (StoredCommanders::Reused(shared), _) => shared,
            (StoredCommanders::Fresh(commanders), Some(previous))
                if previous.data.body.commanders.rows == commanders =>
            {
                previous.data.body.commanders.clone()
            }
            (StoredCommanders::Fresh(commanders), _) => Arc::new(SharedCommanders::new(commanders)),
        };
        let stack = match previous {
            Some(previous)
                if previous.data.body.stack.len == stack.len()
                    && previous
                        .data
                        .body
                        .stack
                        .rows()
                        .iter()
                        .zip(&stack)
                        .all(|(n, r)| n.value == *r) =>
            {
                previous.data.body.stack.clone()
            }
            _ => StoredStack::from_rows(stack, previous.map(|p| &p.data.body.stack)),
        };
        let body = match previous {
            Some(old)
                if Arc::ptr_eq(&old.data.body.objects, &objects)
                    && Arc::ptr_eq(&old.data.body.players, &players)
                    && Arc::ptr_eq(&old.data.body.commanders, &commanders)
                    && old.data.body.stack == stack
                    && old.data.body.active == active
                    && old.data.body.turn_owner == turn_owner
                    && old.data.body.live_turn_order == live_turn_order
                    && old.data.body.combat == combat
                    && old.data.body.links == links
                    && old.data.body.effects == effects
                    && old.data.body.setup == setup
                    && old.data.body.emblems == emblems
                    && old.data.body.random_outcomes == random_outcomes
                    && old.data.body.votes == votes
                    && old.data.body.known_searched_hand == known_searched_hand
                    && old.data.body.known_library_positions == known_library_positions
                    && old.data.body.revealed_face_down == revealed_face_down =>
            {
                old.data.body.clone()
            }
            _ => Arc::new(StoredViewBody {
                known_searched_hand,
                known_library_positions,
                revealed_face_down,
                random_outcomes,
                votes,
                emblems,
                setup,
                effects,
                combat,
                links,
                viewer,
                active,
                turn_owner,
                live_turn_order,
                commanders,
                players,
                objects,
                stack,
            }),
        };
        let turn = match previous {
            Some(old) if *old.data.turn == turn => old.data.turn.clone(),
            _ => Shared::new(turn),
        };
        Self {
            data: Arc::new(StoredViewData {
                choosing,
                turn,
                priority,
                passed: passed.into_iter().collect(),
                body,
                metadata_len: OnceLock::new(),
                standalone_charge: OnceLock::new(),
            }),
        }
    }
    /// This view with its priority, passes, turn and `choosing` replaced. Every shared
    /// row collection, and the canonical bytes that follow one, stays shared.
    pub(in crate::engine) fn with_header(
        &self,
        priority: Option<PlayerId>,
        passed: SeatList,
        turn: Shared<VisibleTurn>,
        choosing: Option<VisibleChoosing<StoredObjectHandle>>,
    ) -> Self {
        Self {
            data: Arc::new(StoredViewData {
                choosing,
                turn,
                priority,
                passed,
                body: self.data.body.clone(),
                metadata_len: OnceLock::new(),
                standalone_charge: OnceLock::new(),
            }),
        }
    }
    pub fn to_public(&self) -> PermittedView {
        let StoredViewData {
            choosing,
            turn,
            priority,
            passed,
            body,
            metadata_len: _,
            standalone_charge: _,
        } = self.data.as_ref();
        let StoredViewBody {
            known_searched_hand,
            known_library_positions,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            setup,
            effects,
            combat,
            links,
            viewer,
            active,
            turn_owner,
            live_turn_order,
            commanders,
            players,
            objects,
            stack,
        } = body.as_ref();
        PermittedView {
            known_searched_hand: known_searched_hand.clone(),
            known_library_positions: known_library_positions.clone(),
            revealed_face_down: revealed_face_down.clone(),
            random_outcomes: random_outcomes.clone(),
            votes: votes.clone(),
            emblems: emblems.clone(),
            choosing: choosing.as_ref().map(VisibleChoosing::convert),
            setup: setup.clone(),
            effects: effects
                .iter()
                .cloned()
                .map(|e| e.map_handle(|h| EffectHandle::from(&h)))
                .collect(),
            combat: combat.iter().cloned().map(|a| a.convert()).collect(),
            links: links.iter().cloned().map(|a| a.convert()).collect(),
            viewer: *viewer,
            active: *active,
            turn_owner: *turn_owner,
            turn: (**turn).clone(),
            live_turn_order: live_turn_order.clone(),
            commanders: commanders.rows.clone(),
            priority: *priority,
            passed: passed.to_vec(),
            players: players.iter().map(|r| r.0.value.convert_ref()).collect(),
            objects: objects
                .iter()
                .map(|r| {
                    r.0.value
                        .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h))
                })
                .collect(),
            stack: stack.to_public(),
        }
    }
    #[cfg(debug_assertions)]
    pub(in crate::engine::publish) fn shares_data(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
    }
    /// Whether this stored view equals a public view, row for row.
    #[cfg(any(debug_assertions, test, feature = "testkit"))]
    pub fn matches_public(&self, view: &PermittedView) -> bool {
        let PermittedView {
            known_searched_hand,
            known_library_positions,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects,
            combat,
            links,
            viewer,
            active,
            turn_owner,
            turn,
            live_turn_order,
            commanders,
            priority,
            passed,
            players,
            objects,
            stack,
        } = view;
        let StoredViewData {
            choosing: sc,
            turn: t,
            priority: p,
            passed: passers,
            body,
            metadata_len: _,
            standalone_charge: _,
        } = self.data.as_ref();
        let StoredViewBody {
            known_searched_hand: searched,
            known_library_positions: positions,
            revealed_face_down: departed,
            random_outcomes: flips,
            votes: polls,
            emblems: stored_emblems,
            setup: s,
            effects: e,
            combat: c,
            links: stored_links,
            viewer: v,
            active: a,
            turn_owner: o,
            live_turn_order: l,
            commanders: d,
            players: u,
            objects: r,
            stack: k,
        } = body.as_ref();
        searched == known_searched_hand
            && positions == known_library_positions
            && departed == revealed_face_down
            && flips == random_outcomes
            && polls == votes
            && stored_emblems == emblems
            && sc.as_ref().map(|c| c.convert::<ObjectHandle>()) == *choosing
            && s == setup
            && e.len() == effects.len()
            && e.iter().zip(effects).all(|(stored, public)| {
                *stored == public.clone().map_handle(|h| HandleId::from(&h))
            })
            && c.iter()
                .cloned()
                .map(|a| a.convert())
                .eq(combat.iter().cloned())
            && stored_links
                .iter()
                .cloned()
                .map(|link| link.convert())
                .eq(links.iter().cloned())
            && v == viewer
            && a == active
            && o == turn_owner
            && t == turn
            && l == live_turn_order
            && d.rows == *commanders
            && p == priority
            && passers == passed
            && u.len() == players.len()
            && u.iter()
                .zip(players)
                .all(|(r, p)| r.0.value == p.clone().convert())
            && k.matches_public(stack)
            && r.len() == objects.len()
            && r.iter().zip(objects).all(|(r, o)| {
                r.0.value
                    == o.clone()
                        .map_handles(|h| HandleId::from(&h), |h| HandleId::from(&h))
            })
    }
    pub fn reuse_previous(&mut self, previous: Option<&Self>) {
        let Some(previous) = previous.filter(|p| p.viewer == self.viewer) else {
            return;
        };
        let data = Arc::make_mut(&mut self.data);
        let body = Arc::make_mut(&mut data.body);
        body.stack = if body.stack == previous.data.body.stack {
            previous.data.body.stack.clone()
        } else {
            StoredStack::from_rows(
                body.stack
                    .rows()
                    .iter()
                    .map(|node| node.value.clone())
                    .collect(),
                Some(&previous.data.body.stack),
            )
        };
        // Complete ordered typed equality, never a hash or handle-only test.
        // All shared element types are Eq; pointer identity cannot bypass an
        // irreflexive PartialEq value. Sharing is ONLY this same-viewer predecessor.
        if Arc::ptr_eq(&body.players, &previous.data.body.players) {
            // Already shared with the predecessor.
        } else if body.players.rows == previous.data.body.players.rows {
            body.players = previous.data.body.players.clone();
        } else {
            let mut rows = previous
                .players
                .iter()
                .map(|r| (r.player, r))
                .collect::<BTreeMap<_, _>>();
            let shared = Arc::make_mut(&mut body.players);
            for row in &mut shared.rows {
                if let Some(old) = rows.remove(&row.player)
                    && old == row
                {
                    *row = old.clone();
                }
            }
            shared.bytes.take();
            shared.charge.take();
        }
        if Arc::ptr_eq(&body.commanders, &previous.data.body.commanders)
            || body.commanders.rows == previous.data.body.commanders.rows
        {
            body.commanders = previous.data.body.commanders.clone();
        }
        if Arc::ptr_eq(&body.objects, &previous.data.body.objects) {
            // Already shared with the predecessor.
        } else if body.objects.rows == previous.data.body.objects.rows {
            body.objects = previous.data.body.objects.clone();
        } else {
            // Consume each previous handle at most once: malformed duplicate
            // rows still serialize individually, in their original exact order.
            let mut rows = previous
                .objects
                .iter()
                .map(|r| (&r.handle, r))
                .collect::<BTreeMap<_, _>>();
            let shared = Arc::make_mut(&mut body.objects);
            for row in &mut shared.rows {
                if let Some(old) = rows.remove(&row.handle)
                    && *old == *row
                {
                    *row = old.clone();
                }
            }
            shared.bytes.take();
            shared.charge.take();
        }
    }
    /// Rare deliberate historical edits are explicit. A mutable public value
    /// is detached from caches before exposure; even panic leaves self intact.
    /// Reintern only against this SAME viewer, after the complete edit.
    #[cfg(feature = "testkit")]
    pub fn update_public(&mut self, edit: impl FnOnce(&mut PermittedView)) {
        let mut public = self.to_public();
        edit(&mut public);
        let mut replacement = Self::from(public);
        replacement.reuse_previous(Some(self));
        *self = replacement;
    }
}

impl StoredPermittedView {
    pub(in crate::engine) fn standalone_retention_charge(&self) -> usize {
        *self.data.standalone_charge.get_or_init(|| {
            let metadata_len = self.cached_metadata_len();
            let players = *self.players.charge.get_or_init(|| {
                self.players
                    .iter()
                    .fold(self.players.len().saturating_mul(8), |acc, row| {
                        acc.saturating_add(row.charge())
                    })
            });
            let commanders = *self.commanders.charge.get_or_init(|| {
                if let Some(Ok((bytes, _))) = self.commanders.bytes.get() {
                    #[cfg(debug_assertions)]
                    debug_assert_eq!(bytes.len(), payload_charge(&self.commanders.rows));
                    bytes.len()
                } else {
                    payload_charge(&self.commanders.rows)
                }
            });
            let objects = *self.objects.charge.get_or_init(|| {
                self.objects
                    .iter()
                    .fold(self.objects.len().saturating_mul(8), |acc, row| {
                        acc.saturating_add(row.charge())
                    })
            });
            metadata_len
                .saturating_add(256)
                .saturating_add(players)
                .saturating_add(commanders)
                .saturating_add(objects)
                .saturating_add(self.stack.standalone_charge())
        })
    }
    pub(super) fn retention_charge(&self, previous: Option<&Self>) -> usize {
        let Some(previous) = previous.filter(|p| p.viewer == self.viewer) else {
            return self.standalone_retention_charge();
        };
        let metadata_len = self.cached_metadata_len();
        // Fixed policy overhead for the view/history slots and metadata memo.
        // Deliberately independent of target pointer width and Rust layout.
        let mut charge = metadata_len.saturating_add(256);
        // New collection slots cost a fixed eight policy bytes each on ALL
        // targets; this is a reference allowance, never size_of::<Arc<_>>().
        if !Arc::ptr_eq(&self.players, &previous.players) {
            charge = charge.saturating_add(self.players.len().saturating_mul(8));
            let mut old = previous
                .players
                .iter()
                .map(|r| (r.player, r))
                .collect::<BTreeMap<_, _>>();
            for row in self.players.iter() {
                if !old
                    .remove(&row.player)
                    .is_some_and(|r| Arc::ptr_eq(&r.0, &row.0))
                {
                    charge = charge.saturating_add(row.charge());
                }
            }
        }
        if !Arc::ptr_eq(&self.commanders, &previous.commanders) {
            let commanders = *self.commanders.charge.get_or_init(|| {
                if let Some(Ok((bytes, _))) = self.commanders.bytes.get() {
                    bytes.len()
                } else {
                    payload_charge(&self.commanders.rows)
                }
            });
            charge = charge.saturating_add(commanders);
        }
        if !Arc::ptr_eq(&self.objects, &previous.objects) {
            charge = charge.saturating_add(self.objects.len().saturating_mul(8));
            let old = previous
                .objects
                .iter()
                .map(|r| (&r.handle, r))
                .collect::<BTreeMap<_, _>>();
            for row in self.objects.iter() {
                if !old
                    .get(&row.handle)
                    .is_some_and(|r| Arc::ptr_eq(&r.0, &row.0))
                {
                    charge = charge.saturating_add(row.charge());
                }
            }
        }
        let old = previous.stack.rows();
        for (i, row) in self.stack.rows().into_iter().enumerate() {
            if !old.get(i).is_some_and(|r| std::ptr::eq(*r, row)) {
                charge = charge.saturating_add(row.row_charge());
            }
        }
        charge
    }
}
