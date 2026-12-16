//! Internal retained observations. All public JSON values/order remain complete.
//! Sharing is previous-view-only, same-viewer, handle+full typed equality.
use super::*;
use serde::{
    Deserializer, Serializer,
    de::{SeqAccess, Visitor},
};
use std::{
    fmt,
    io::Write,
    ops::{Deref, DerefMut, Index, IndexMut},
    sync::OnceLock,
};

/// JavaScript `Number.MAX_SAFE_INTEGER` (2^53 - 1).
const JS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

/// Returns `true` iff every JSON integer in valid JSON `bytes` lies within
/// JavaScript's exact safe-integer range (`[-JS_MAX_SAFE_INTEGER, JS_MAX_SAFE_INTEGER]`).
pub fn json_integers_js_safe(bytes: &[u8]) -> bool {
    let mut i = 0;
    let len = bytes.len();
    while i < len {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < len {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = i;
                if bytes[i] == b'-' {
                    i += 1;
                }
                let digits_start = i;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let digits = i - digits_start;
                let mut is_float = false;
                while i < len && matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-' | b'0'..=b'9')
                {
                    if matches!(bytes[i], b'.' | b'e' | b'E') {
                        is_float = true;
                    }
                    i += 1;
                }
                if !is_float && digits >= 16 {
                    let unsafe_int = std::str::from_utf8(&bytes[start..i])
                        .ok()
                        .and_then(|s| s.parse::<i128>().ok())
                        .is_none_or(|v| {
                            v > i128::from(JS_MAX_SAFE_INTEGER)
                                || v < -i128::from(JS_MAX_SAFE_INTEGER)
                        });
                    if unsafe_int {
                        return false;
                    }
                }
            }
            _ => i += 1,
        }
    }
    true
}

type CachedBytes = Result<(Box<[u8]>, bool), String>;

#[derive(Debug)]
pub struct Row<T> {
    pub value: T,
    bytes: OnceLock<CachedBytes>,
    charge: OnceLock<usize>,
}
impl<T: Clone> Clone for Row<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            bytes: OnceLock::new(),
            charge: OnceLock::new(),
        }
    }
}
#[derive(Clone)]
pub struct StoredRow<T>(pub Arc<Row<T>>);
pub type StoredObject = StoredRow<VisibleObject<super::HandleId<b'o'>, super::HandleId<b'e'>>>;
impl From<VisibleObject> for StoredObject {
    fn from(object: VisibleObject) -> Self {
        Self::new(object.map_handles(|h| super::HandleId::from(&h), |h| super::HandleId::from(&h)))
    }
}
pub(in crate::engine) type StoredPlayer = StoredRow<VisiblePlayer<super::StoredObjectHandle>>;
impl<T: Serialize> StoredRow<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(Row {
            value,
            bytes: OnceLock::new(),
            charge: OnceLock::new(),
        }))
    }
    pub fn bytes_and_safe(&self) -> Result<(&[u8], bool), String> {
        let (bytes, safe) = self
            .0
            .bytes
            .get_or_init(|| {
                canonical(&self.0.value).map(|s| {
                    let boxed = s.into_bytes().into_boxed_slice();
                    let safe = json_integers_js_safe(&boxed);
                    (boxed, safe)
                })
            })
            .as_ref()
            .map_err(Clone::clone)?;
        Ok((bytes, *safe))
    }
    pub fn bytes(&self) -> Result<&[u8], String> {
        self.bytes_and_safe().map(|(bytes, _)| bytes)
    }
    pub(crate) fn payload_charge(&self) -> usize {
        if let Some(Ok((bytes, _))) = self.0.bytes.get() {
            return bytes.len();
        }
        *self.0.charge.get_or_init(|| payload_charge(&self.0.value))
    }
}
impl<T> Deref for StoredRow<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0.value
    }
}
impl<T: Clone> DerefMut for StoredRow<T> {
    fn deref_mut(&mut self) -> &mut T {
        let row = Arc::make_mut(&mut self.0);
        row.bytes.take();
        row.charge.take();
        &mut row.value
    }
}
impl<T: Eq> PartialEq for StoredRow<T> {
    fn eq(&self, other: &Self) -> bool {
        // The row type implements Eq. A shared Row therefore proves reflexive
        // value equality; separately allocated rows compare EVERY typed field.
        // The OnceLock is derived bytes, excluded from both sides of equality.
        Arc::ptr_eq(&self.0, &other.0) || self.0.value == other.0.value
    }
}
impl<T: Eq> Eq for StoredRow<T> {}
impl<T: fmt::Debug> fmt::Debug for StoredRow<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.value.fmt(f)
    }
}
impl<T: Serialize> Serialize for StoredRow<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.value.serialize(s)
    }
}
impl<'de, T: Deserialize<'de> + Serialize> Deserialize<'de> for StoredRow<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        T::deserialize(d).map(Self::new)
    }
}

// Persistent bottom-prefix stack. A push allocates one node; a pop retains
// its predecessor. Priority-only views retain the same root. Nodes never cross
// viewers. Full typed prefix equality is required, including order/duplicates.
#[derive(Clone, Default)]
pub struct StoredStack {
    tail: Option<Arc<StackNode>>,
    len: usize,
}
type StackRow = VisibleStackEntry<super::HandleId<b's'>, super::StoredObjectHandle>;
struct StackNode {
    value: StackRow,
    previous: StoredStack,
    bytes: OnceLock<CachedBytes>,
    charge: OnceLock<usize>,
}
impl StackNode {
    fn payload_charge(&self) -> usize {
        if let Some(Ok((bytes, _))) = self.bytes.get() {
            return bytes.len();
        }
        *self.charge.get_or_init(|| payload_charge(&self.value))
    }
}
impl Drop for StoredStack {
    fn drop(&mut self) {
        // Deep legal stacks must not recurse through Arc destructors.
        while let Some(tail) = self.tail.take() {
            let Ok(mut node) = Arc::try_unwrap(tail) else {
                break;
            };
            self.tail = node.previous.tail.take();
        }
    }
}
impl StoredStack {
    fn rows(&self) -> Vec<&StackNode> {
        let mut rows = Vec::with_capacity(self.len);
        let mut next = self.tail.as_deref();
        while let Some(node) = next {
            rows.push(node);
            next = node.previous.tail.as_deref();
        }
        rows.reverse();
        rows
    }
    fn from_rows(rows: Vec<StackRow>, previous: Option<&Self>) -> Self {
        let old = previous.map(Self::rows).unwrap_or_default();
        let mut stack = Self::default();
        let mut prefix = true;
        for (i, value) in rows.into_iter().enumerate() {
            if prefix && old.get(i).is_some_and(|n| n.value == value) {
                // The next node's predecessor owns precisely this prefix.
                stack = if i + 1 < old.len() {
                    old[i + 1].previous.clone()
                } else {
                    previous.unwrap().clone()
                };
            } else {
                prefix = false;
                stack = Self {
                    len: stack.len + 1,
                    tail: Some(Arc::new(StackNode {
                        value,
                        previous: stack,
                        bytes: OnceLock::new(),
                        charge: OnceLock::new(),
                    })),
                };
            }
        }
        stack
    }
    fn to_public(&self) -> Vec<VisibleStackEntry> {
        self.rows()
            .into_iter()
            .map(|n| n.value.clone().map_handles(|h| StackHandle::from(&h)))
            .collect()
    }
    #[cfg(any(debug_assertions, test, feature = "testkit"))]
    fn matches_public(&self, rows: &[VisibleStackEntry]) -> bool {
        self.len == rows.len()
            && self
                .rows()
                .iter()
                .zip(rows)
                .all(|(n, r)| n.value == r.clone().map_handles(|h| super::HandleId::from(&h)))
    }
    fn write_canonical_checked<W: Write>(&self, writer: &mut W) -> Result<bool, String> {
        let mut all_safe = true;
        for (i, row) in self.rows().into_iter().enumerate() {
            if i != 0 {
                writer.write_all(b",").map_err(|e| e.to_string())?;
            }
            let (bytes, safe) = row
                .bytes
                .get_or_init(|| {
                    canonical(&row.value).map(|s| {
                        let boxed = s.into_bytes().into_boxed_slice();
                        let safe = json_integers_js_safe(&boxed);
                        (boxed, safe)
                    })
                })
                .as_ref()
                .map_err(Clone::clone)?;
            all_safe &= *safe;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        Ok(all_safe)
    }
    fn write_canonical<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        self.write_canonical_checked(writer).map(|_| ())
    }
}
impl PartialEq for StoredStack {
    fn eq(&self, other: &Self) -> bool {
        if self.len != other.len {
            return false;
        }
        let (mut a, mut b) = (&self.tail, &other.tail);
        loop {
            match (a, b) {
                (Some(x), Some(y)) => {
                    if Arc::ptr_eq(x, y) {
                        return true;
                    }
                    if x.value != y.value {
                        return false;
                    }
                    (a, b) = (&x.previous.tail, &y.previous.tail);
                }
                (None, None) => return true,
                _ => return false,
            }
        }
    }
}
impl Eq for StoredStack {}
impl fmt::Debug for StoredStack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_public().fmt(f)
    }
}
impl Serialize for StoredStack {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = s.serialize_seq(Some(self.len))?;
        for row in self.rows() {
            seq.serialize_element(&row.value)?;
        }
        seq.end()
    }
}
impl<'de> Deserialize<'de> for StoredStack {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Vec::<StackRow>::deserialize(d).map(|rows| Self::from_rows(rows, None))
    }
}

// Same serialized field order and serde omission rules as public PermittedView;
// exhaustive conversions below force future public fields to be accounted for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredViewData {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    known_searched_hand: Vec<(PlayerId, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    known_library_positions: Vec<KnownLibraryPosition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    revealed_library_cards: Vec<(PlayerId, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    revealed_face_down: Vec<RevealedFaceDown>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) choosing: Option<VisibleChoosing<super::StoredObjectHandle>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) setup: Option<VisibleSetup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) effects:
        Vec<VisibleEffect<super::HandleId<b'e'>, super::StoredObjectHandle>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    random_outcomes: Vec<RandomOutcome>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    votes: Vec<Vote>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    emblems: Vec<VisibleEmblem>,
    pub(in crate::engine) combat: Vec<VisibleAttacker<super::StoredObjectHandle>>,
    pub(in crate::engine) viewer: PlayerId,
    pub(in crate::engine) active: Option<PlayerId>,
    pub(in crate::engine) turn_owner: PlayerId,
    pub turn: TurnState,
    pub(in crate::engine) live_turn_order: Vec<PlayerId>,
    #[serde(with = "shared_vec")]
    pub commanders: Arc<Vec<VisibleCommander>>,
    pub(in crate::engine) priority: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(in crate::engine) passed: Vec<PlayerId>,
    #[serde(with = "shared_vec")]
    pub players: Arc<Vec<StoredPlayer>>,
    #[serde(with = "shared_vec")]
    pub objects: Arc<Vec<StoredObject>>,
    pub stack: StoredStack,
}
// Private ownership only: no Arc marker/identity is added to the public array.
// Keep serde's workspace feature set unchanged (no generic rc feature needed).
mod shared_vec {
    use super::*;
    pub(in crate::engine) fn serialize<T: Serialize, S: Serializer>(
        value: &Arc<Vec<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.as_ref().serialize(serializer)
    }
    pub(in crate::engine) fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<Vec<T>>, D::Error> {
        Vec::<T>::deserialize(deserializer).map(Arc::new)
    }
}
#[derive(Clone, Copy)]
pub enum StreamedRows {
    Commanders,
    Objects,
    Players,
    Stack,
}
pub struct Segments {
    pub parts: Vec<(Box<[u8]>, StreamedRows)>,
    pub after: Box<[u8]>,
    pub safe_ints: bool,
}
impl Segments {
    fn metadata_len(&self) -> usize {
        let prefix: usize = self.parts.iter().map(|(bytes, _)| bytes.len()).sum();
        prefix.saturating_add(self.after.len())
    }
}
type CollectionBytes = Arc<OnceLock<CachedBytes>>;
pub struct StoredPermittedView {
    pub data: StoredViewData,
    // Metadata excludes every shared collection. Collection canonical bytes
    // follow the same immutable allocation as their typed values.
    segments: Arc<OnceLock<Result<Segments, String>>>,
    pub commanders_bytes: CollectionBytes,
    pub objects_bytes: CollectionBytes,
    pub players_bytes: CollectionBytes,
    // Cached standalone retention charge (`retention_charge(None)`), derived
    // only from `data` so `check_history_capacity` never re-serializes views.
    standalone_charge: OnceLock<usize>,
}
impl Clone for StoredPermittedView {
    fn clone(&self) -> Self {
        Self {
            data: self.data.clone(),
            segments: self.segments.clone(),
            commanders_bytes: self.commanders_bytes.clone(),
            objects_bytes: self.objects_bytes.clone(),
            players_bytes: self.players_bytes.clone(),
            standalone_charge: OnceLock::new(),
        }
    }
}
impl Deref for StoredPermittedView {
    type Target = StoredViewData;
    fn deref(&self) -> &StoredViewData {
        &self.data
    }
}
impl PartialEq for StoredPermittedView {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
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
        StoredViewData::deserialize(d).map(|data| Self {
            data,
            segments: Arc::new(OnceLock::new()),
            commanders_bytes: Arc::new(OnceLock::new()),
            objects_bytes: Arc::new(OnceLock::new()),
            players_bytes: Arc::new(OnceLock::new()),
            standalone_charge: OnceLock::new(),
        })
    }
}
impl From<PermittedView> for StoredPermittedView {
    fn from(view: PermittedView) -> Self {
        let PermittedView {
            known_searched_hand,
            known_library_positions,
            revealed_library_cards,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects,
            combat,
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
            data: StoredViewData {
                known_searched_hand,
                known_library_positions,
                revealed_library_cards,
                revealed_face_down,
                random_outcomes,
                votes,
                emblems,
                choosing: choosing.as_ref().map(VisibleChoosing::convert),
                setup,
                effects: effects
                    .into_iter()
                    .map(|e| e.map_handle(|h| super::HandleId::from(&h)))
                    .collect(),
                combat: combat.into_iter().map(|a| a.convert()).collect(),
                viewer,
                active,
                turn_owner,
                turn,
                live_turn_order,
                commanders: Arc::new(commanders),
                priority,
                passed,
                players: Arc::new(stored_players),
                objects: Arc::new(stored_objects),
                stack: StoredStack::from_rows(
                    stack
                        .into_iter()
                        .map(|row| row.map_handles(|h| super::HandleId::from(&h)))
                        .collect(),
                    None,
                ),
            },
            segments: Arc::new(OnceLock::new()),
            commanders_bytes: Arc::new(OnceLock::new()),
            objects_bytes: Arc::new(OnceLock::new()),
            players_bytes: Arc::new(OnceLock::new()),
            standalone_charge: OnceLock::new(),
        }
    }
}
impl StoredPermittedView {
    /// Builds a view as it is stored, from rows already in view order.
    /// `header` carries every field that is not a row collection. Each
    /// collection, and each row, that equals `previous`'s is that allocation:
    /// exactly the sharing `reuse_previous` gives a converted public view.
    pub(in crate::engine) fn from_rows(
        header: PermittedView<super::StoredObjectHandle>,
        effects: Vec<VisibleEffect<super::HandleId<b'e'>, super::StoredObjectHandle>>,
        players: Vec<VisiblePlayer<super::StoredObjectHandle>>,
        objects: Vec<StoredObject>,
        stack: Vec<StackRow>,
        previous: Option<&Self>,
    ) -> Self {
        let PermittedView {
            known_searched_hand,
            known_library_positions,
            revealed_library_cards,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects: _,
            combat,
            viewer,
            active,
            turn_owner,
            turn,
            live_turn_order,
            commanders,
            priority,
            passed,
            players: _,
            objects: _,
            stack: _,
        } = header;
        let previous = previous.filter(|previous| previous.viewer == viewer);
        let (objects, objects_bytes) = match previous {
            Some(old) if *old.objects == objects => {
                (old.objects.clone(), old.objects_bytes.clone())
            }
            _ => (Arc::new(objects), Arc::new(OnceLock::new())),
        };
        let (players, players_bytes) = match previous {
            Some(previous)
                if previous.players.len() == players.len()
                    && previous
                        .players
                        .iter()
                        .zip(&players)
                        .all(|(old, new)| old.0.value == *new) =>
            {
                (
                    previous.data.players.clone(),
                    previous.players_bytes.clone(),
                )
            }
            _ => {
                let mut old = previous
                    .map(|p| {
                        p.players
                            .iter()
                            .map(|row| (row.player, row))
                            .collect::<BTreeMap<_, _>>()
                    })
                    .unwrap_or_default();
                let mut stored = Vec::with_capacity(players.len());
                for player in players {
                    match old.remove(&player.player) {
                        Some(row) if row.0.value == player => stored.push(row.clone()),
                        _ => stored.push(StoredPlayer::new(player)),
                    }
                }
                (Arc::new(stored), Arc::new(OnceLock::new()))
            }
        };
        let (commanders, commanders_bytes) = match previous {
            Some(previous) if *previous.data.commanders == commanders => (
                previous.data.commanders.clone(),
                previous.commanders_bytes.clone(),
            ),
            _ => (Arc::new(commanders), Arc::new(OnceLock::new())),
        };
        let stack = match previous {
            Some(previous)
                if previous.data.stack.len == stack.len()
                    && previous
                        .data
                        .stack
                        .rows()
                        .iter()
                        .zip(&stack)
                        .all(|(n, r)| n.value == *r) =>
            {
                previous.data.stack.clone()
            }
            _ => StoredStack::from_rows(stack, previous.map(|p| &p.data.stack)),
        };
        Self {
            data: StoredViewData {
                known_searched_hand,
                known_library_positions,
                revealed_library_cards,
                revealed_face_down,
                random_outcomes,
                votes,
                emblems,
                choosing,
                setup,
                effects,
                combat,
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
            },
            segments: Arc::new(OnceLock::new()),
            commanders_bytes,
            objects_bytes,
            players_bytes,
            standalone_charge: OnceLock::new(),
        }
    }
    /// This view with its priority, passes, turn and `choosing` replaced. Every shared
    /// row collection, and the canonical bytes that follow one, stays shared.
    pub(in crate::engine) fn with_header(
        &self,
        priority: Option<PlayerId>,
        passed: &[PlayerId],
        turn: TurnState,
        choosing: Option<VisibleChoosing<super::StoredObjectHandle>>,
    ) -> Self {
        let mut data = self.data.clone();
        data.priority = priority;
        data.choosing = choosing;
        passed.clone_into(&mut data.passed);
        data.turn = turn;
        Self {
            data,
            segments: Arc::new(OnceLock::new()),
            commanders_bytes: self.commanders_bytes.clone(),
            objects_bytes: self.objects_bytes.clone(),
            players_bytes: self.players_bytes.clone(),
            standalone_charge: OnceLock::new(),
        }
    }
    pub fn to_public(&self) -> PermittedView {
        let StoredViewData {
            known_searched_hand,
            known_library_positions,
            revealed_library_cards,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects,
            combat,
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
        } = &self.data;
        PermittedView {
            known_searched_hand: known_searched_hand.clone(),
            known_library_positions: known_library_positions.clone(),
            revealed_library_cards: revealed_library_cards.clone(),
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
            viewer: *viewer,
            active: *active,
            turn_owner: *turn_owner,
            turn: turn.clone(),
            live_turn_order: live_turn_order.clone(),
            commanders: commanders.as_ref().clone(),
            priority: *priority,
            passed: passed.clone(),
            players: players
                .iter()
                .map(|r| r.0.value.clone().convert())
                .collect(),
            objects: objects
                .iter()
                .map(|r| {
                    r.0.value
                        .clone()
                        .map_handles(|h| ObjectHandle::from(&h), |h| EffectHandle::from(&h))
                })
                .collect(),
            stack: stack.to_public(),
        }
    }
    /// Whether this stored view equals a public view, row for row.
    #[cfg(any(debug_assertions, test, feature = "testkit"))]
    pub fn matches_public(&self, view: &PermittedView) -> bool {
        let PermittedView {
            known_searched_hand,
            known_library_positions,
            revealed_library_cards,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            choosing,
            setup,
            effects,
            combat,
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
            known_searched_hand: searched,
            known_library_positions: positions,
            revealed_library_cards: revealed,
            revealed_face_down: departed,
            random_outcomes: flips,
            votes: polls,
            emblems: stored_emblems,
            choosing: sc,
            setup: s,
            effects: e,
            combat: c,
            viewer: v,
            active: a,
            turn_owner: o,
            turn: t,
            live_turn_order: l,
            commanders: d,
            priority: p,
            passed: passers,
            players: u,
            objects: r,
            stack: k,
        } = &self.data;
        searched == known_searched_hand
            && positions == known_library_positions
            && revealed == revealed_library_cards
            && departed == revealed_face_down
            && flips == random_outcomes
            && polls == votes
            && stored_emblems == emblems
            && sc.as_ref().map(|c| c.convert::<ObjectHandle>()) == *choosing
            && s == setup
            && e.len() == effects.len()
            && e.iter().zip(effects).all(|(stored, public)| {
                *stored == public.clone().map_handle(|h| super::HandleId::from(&h))
            })
            && c.iter()
                .cloned()
                .map(|a| a.convert())
                .eq(combat.iter().cloned())
            && v == viewer
            && a == active
            && o == turn_owner
            && t == turn
            && l == live_turn_order
            && d.as_ref() == commanders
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
                        .map_handles(|h| super::HandleId::from(&h), |h| super::HandleId::from(&h))
            })
    }
    pub fn reuse_previous(&mut self, previous: Option<&Self>) {
        let Some(previous) = previous.filter(|p| p.viewer == self.viewer) else {
            return;
        };
        self.data.stack = if self.data.stack == previous.data.stack {
            previous.data.stack.clone()
        } else {
            StoredStack::from_rows(
                self.data
                    .stack
                    .rows()
                    .iter()
                    .map(|node| node.value.clone())
                    .collect(),
                Some(&previous.data.stack),
            )
        };
        // Complete ordered typed equality, never a hash or handle-only test.
        // All shared element types are Eq; pointer identity cannot bypass an
        // irreflexive PartialEq value. Sharing is ONLY this same-viewer predecessor.
        if Arc::ptr_eq(&self.data.players, &previous.data.players) {
            self.players_bytes = previous.players_bytes.clone();
        } else if self.data.players.as_ref() == previous.data.players.as_ref() {
            self.data.players = previous.data.players.clone();
            self.players_bytes = previous.players_bytes.clone();
        } else {
            let mut rows = previous
                .players
                .iter()
                .map(|r| (r.player, r))
                .collect::<BTreeMap<_, _>>();
            for row in Arc::make_mut(&mut self.data.players) {
                if let Some(old) = rows.remove(&row.player)
                    && old == row
                {
                    *row = old.clone();
                }
            }
            self.players_bytes = Arc::new(OnceLock::new());
        }
        if Arc::ptr_eq(&self.data.commanders, &previous.data.commanders)
            || self.data.commanders.as_ref() == previous.data.commanders.as_ref()
        {
            self.data.commanders = previous.data.commanders.clone();
            self.commanders_bytes = previous.commanders_bytes.clone();
        }
        if Arc::ptr_eq(&self.data.objects, &previous.data.objects) {
            self.objects_bytes = previous.objects_bytes.clone();
        } else if self.data.objects.as_ref() == previous.data.objects.as_ref() {
            self.data.objects = previous.data.objects.clone();
            self.objects_bytes = previous.objects_bytes.clone();
        } else {
            // Consume each previous handle at most once: malformed duplicate
            // rows still serialize individually, in their original exact order.
            let mut rows = previous
                .objects
                .iter()
                .map(|r| (&r.handle, r))
                .collect::<BTreeMap<_, _>>();
            for row in Arc::make_mut(&mut self.data.objects) {
                if let Some(old) = rows.remove(&row.handle)
                    && *old == *row
                {
                    *row = old.clone();
                }
            }
            self.objects_bytes = Arc::new(OnceLock::new());
        }
    }
    pub fn metadata_segments(&self) -> Result<&Segments, String> {
        self.segments
            .get_or_init(|| {
                let segments = build_metadata_segments(&self.data)?;
                #[cfg(debug_assertions)]
                {
                    let reference = build_metadata_segments_reference(&self.data)?;
                    assert_eq!(
                        segments.parts.len(),
                        reference.parts.len(),
                        "metadata_segments part count mismatch"
                    );
                    for ((a, _), (b, _)) in segments.parts.iter().zip(&reference.parts) {
                        assert_eq!(a, b, "metadata_segments prefix mismatch");
                    }
                    assert_eq!(
                        segments.after, reference.after,
                        "metadata_segments suffix mismatch"
                    );
                }
                Ok(segments)
            })
            .as_ref()
            .map_err(Clone::clone)
    }
    pub fn write_canonical<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        self.write_canonical_checked(writer).map(|_| ())
    }
    pub fn write_canonical_checked<W: Write>(&self, writer: &mut W) -> Result<bool, String> {
        fn collection<W: Write, T: Serialize>(
            writer: &mut W,
            rows: &[T],
            memo: &CollectionBytes,
        ) -> Result<bool, String> {
            let (bytes, safe) = memo
                .get_or_init(|| {
                    canonical(&rows).map(|s| {
                        let boxed = s.into_bytes().into_boxed_slice();
                        let safe = json_integers_js_safe(&boxed);
                        (boxed, safe)
                    })
                })
                .as_ref()
                .map_err(Clone::clone)?;
            // Metadata supplies the array brackets, including for empty arrays.
            writer
                .write_all(&bytes[1..bytes.len() - 1])
                .map_err(|e| e.to_string())?;
            Ok(*safe)
        }
        fn stored_rows<W: Write, T: Serialize>(
            writer: &mut W,
            rows: &[StoredRow<T>],
            memo: &CollectionBytes,
        ) -> Result<bool, String> {
            let (bytes, safe) = memo
                .get_or_init(|| {
                    let mut total = rows.len().saturating_sub(1);
                    let mut all_safe = true;
                    for row in rows {
                        let (b, s) = row.bytes_and_safe()?;
                        total += b.len();
                        all_safe &= s;
                    }
                    let mut out = Vec::with_capacity(total);
                    for (index, row) in rows.iter().enumerate() {
                        if index != 0 {
                            out.push(b',');
                        }
                        let (b, _) = row.bytes_and_safe()?;
                        out.extend_from_slice(b);
                    }
                    Ok((out.into_boxed_slice(), all_safe))
                })
                .as_ref()
                .map_err(Clone::clone)?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
            Ok(*safe)
        }
        let segments = self.metadata_segments()?;
        let mut all_safe = segments.safe_ints;
        for (prefix, rows) in &segments.parts {
            writer.write_all(prefix).map_err(|e| e.to_string())?;
            match rows {
                StreamedRows::Commanders => {
                    all_safe &=
                        collection(writer, self.commanders.as_slice(), &self.commanders_bytes)?;
                }
                StreamedRows::Players => {
                    all_safe &= stored_rows(writer, self.players.as_slice(), &self.players_bytes)?;
                }
                StreamedRows::Stack => {
                    all_safe &= self.stack.write_canonical_checked(writer)?;
                }
                StreamedRows::Objects => {
                    all_safe &= stored_rows(writer, self.objects.as_slice(), &self.objects_bytes)?;
                }
            }
        }
        writer
            .write_all(&segments.after)
            .map_err(|e| e.to_string())?;
        Ok(all_safe)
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

// Canonical serialized length is a platform-independent policy unit, not RSS.
// Key sorting changes order but not encoded length; the streaming serde writer
// uses the same JSON escaping/number encoding as canonical(), without a buffer.
// Charge new retained content only. Allocator/memo warmth never selects a fault.
pub fn payload_charge(value: &impl Serialize) -> usize {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    if serde_json::to_writer(&mut count, value).is_err() {
        return usize::MAX;
    }
    count.0
}
impl StoredPermittedView {
    pub(in crate::engine) fn standalone_retention_charge(&self) -> usize {
        *self
            .standalone_charge
            .get_or_init(|| self.retention_charge(None))
    }
    fn retention_charge(&self, previous: Option<&Self>) -> usize {
        let previous = previous.filter(|p| p.viewer == self.viewer);
        // Fixed policy overhead for the view/history slots and metadata memo.
        // Deliberately independent of target pointer width and Rust layout.
        let metadata_len = if let Some(Ok(segments)) = self.segments.get() {
            segments.metadata_len()
        } else {
            let mut metadata = self.data.clone();
            metadata.objects = Arc::new(vec![]);
            metadata.stack = StoredStack::default();
            metadata.players = Arc::new(vec![]);
            metadata.commanders = Arc::new(vec![]);
            payload_charge(&metadata)
        };
        let mut charge = metadata_len.saturating_add(256);
        // New collection slots cost a fixed eight policy bytes each on ALL
        // targets; this is a reference allowance, never size_of::<Arc<_>>().
        if !previous.is_some_and(|p| Arc::ptr_eq(&self.players, &p.players)) {
            charge = charge.saturating_add(self.players.len().saturating_mul(8));
            if let Some(p) = previous {
                let mut old = p
                    .players
                    .iter()
                    .map(|r| (r.player, r))
                    .collect::<BTreeMap<_, _>>();
                for row in self.players.iter() {
                    if !old
                        .remove(&row.player)
                        .is_some_and(|r| Arc::ptr_eq(&r.0, &row.0))
                    {
                        charge = charge.saturating_add(row.payload_charge());
                    }
                }
            } else {
                for row in self.players.iter() {
                    charge = charge.saturating_add(row.payload_charge());
                }
            }
        }
        if !previous.is_some_and(|p| Arc::ptr_eq(&self.commanders, &p.commanders)) {
            let cmd_charge = if let Some(Ok((bytes, _))) = self.commanders_bytes.get() {
                bytes.len()
            } else {
                payload_charge(self.commanders.as_ref())
            };
            charge = charge.saturating_add(cmd_charge);
        }
        if !previous.is_some_and(|p| Arc::ptr_eq(&self.objects, &p.objects)) {
            charge = charge.saturating_add(self.objects.len().saturating_mul(8));
            if let Some(p) = previous {
                let old = p
                    .objects
                    .iter()
                    .map(|r| (&r.handle, r))
                    .collect::<BTreeMap<_, _>>();
                for row in self.objects.iter() {
                    if !old
                        .get(&row.handle)
                        .is_some_and(|r| Arc::ptr_eq(&r.0, &row.0))
                    {
                        charge = charge.saturating_add(row.payload_charge());
                    }
                }
            } else {
                for row in self.objects.iter() {
                    charge = charge.saturating_add(row.payload_charge());
                }
            }
        }
        if let Some(p) = previous {
            let old = p.stack.rows();
            for (i, row) in self.stack.rows().into_iter().enumerate() {
                if !old.get(i).is_some_and(|r| std::ptr::eq(*r, row)) {
                    charge = charge.saturating_add(row.payload_charge());
                }
            }
        } else {
            for row in self.stack.rows() {
                charge = charge.saturating_add(row.payload_charge());
            }
        }
        charge
    }
}

#[derive(Clone, Debug, Default)]
pub struct StoredHistory(History<StoredPermittedView>, usize);
impl PartialEq for StoredHistory {
    fn eq(&self, other: &Self) -> bool {
        // StoredPermittedView is Eq, with complete typed fallback for entries
        // that do not share immutable allocation identity. Public History<T>
        // PartialEq remains available, unchanged, even when T is not Eq.
        self.0.eq_reflexive(&other.0)
    }
}
impl Eq for StoredHistory {}
impl StoredHistory {
    #[cfg(feature = "testkit")]
    pub fn retention_charge(&self) -> usize {
        self.1
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    #[cfg(feature = "testkit")]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn last(&self) -> Option<&StoredPermittedView> {
        self.0.last()
    }
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = &StoredPermittedView> + ExactSizeIterator {
        self.0.iter()
    }
    pub fn push(&mut self, mut view: StoredPermittedView) {
        view.reuse_previous(self.last());
        self.1 = self.1.saturating_add(view.retention_charge(self.last()));
        self.0.push(view);
    }
    pub fn push_public(&mut self, view: PermittedView) {
        self.push(view.into());
    }
    #[cfg(feature = "testkit")]
    pub fn canonical_entry_bytes(&self, index: usize) -> Result<Vec<u8>, String> {
        let mut bytes = vec![];
        self[index].write_canonical(&mut bytes)?;
        Ok(bytes)
    }
}
impl Index<usize> for StoredHistory {
    type Output = StoredPermittedView;
    fn index(&self, index: usize) -> &StoredPermittedView {
        &self.0[index]
    }
}
impl IndexMut<usize> for StoredHistory {
    fn index_mut(&mut self, index: usize) -> &mut StoredPermittedView {
        &mut self.0[index]
    }
}
impl Serialize for StoredHistory {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}
impl<'de> Deserialize<'de> for StoredHistory {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = StoredHistory;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("complete ordered permitted history array")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut history = StoredHistory::default();
                // One view is decoded directly into per-row Arc wrappers; no
                // Vec<PermittedView> or second full public-history buffer.
                // Once viewer is known, compact only against its immediate predecessor.
                while let Some(view) = seq.next_element::<StoredPermittedView>()? {
                    history.push(view);
                }
                Ok(history)
            }
        }
        d.deserialize_seq(Entries)
    }
}

pub fn is_zero_charge(n: &usize) -> bool {
    *n == 0
}

fn write_opt_player<W: Write>(out: &mut W, player: Option<PlayerId>) -> Result<(), String> {
    match player {
        Some(p) => write!(out, "{}", p.0),
        None => out.write_all(b"null"),
    }
    .map_err(|e| e.to_string())
}

fn write_player_slice<W: Write>(out: &mut W, players: &[PlayerId]) -> Result<(), String> {
    out.write_all(b"[").map_err(|e| e.to_string())?;
    for (i, p) in players.iter().enumerate() {
        if i != 0 {
            out.write_all(b",").map_err(|e| e.to_string())?;
        }
        write!(out, "{}", p.0).map_err(|e| e.to_string())?;
    }
    out.write_all(b"]").map_err(|e| e.to_string())
}

fn write_turn_state<W: Write>(out: &mut W, turn: &TurnState) -> Result<(), String> {
    write!(
        out,
        "{{\"lands_played\":{},\"number\":{},\"schedule\":{{\"begun\":[",
        turn.lands_played, turn.number
    )
    .map_err(|e| e.to_string())?;
    for (i, tp) in turn.schedule.begun.iter().enumerate() {
        if i != 0 {
            out.write_all(b",").map_err(|e| e.to_string())?;
        }
        write!(out, "{{\"added\":{},\"phase\":", tp.added).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut *out, &tp.phase).map_err(|e| e.to_string())?;
        out.write_all(b"}").map_err(|e| e.to_string())?;
    }
    out.write_all(b"],\"to_come\":[")
        .map_err(|e| e.to_string())?;
    for (i, phase) in turn.schedule.to_come.iter().enumerate() {
        if i != 0 {
            out.write_all(b",").map_err(|e| e.to_string())?;
        }
        serde_json::to_writer(&mut *out, phase).map_err(|e| e.to_string())?;
    }
    out.write_all(b"]},\"step\":").map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut *out, &turn.step).map_err(|e| e.to_string())?;
    out.write_all(b"}").map_err(|e| e.to_string())
}

fn write_canonical_field<W: Write, T: Serialize>(out: &mut W, value: &T) -> Result<(), String> {
    mtg_contracts::canonical_write(value, out)
}

fn build_metadata_segments(data: &StoredViewData) -> Result<Segments, String> {
    let StoredViewData {
        active,
        choosing,
        combat,
        commanders: _,
        effects,
        emblems,
        known_library_positions,
        known_searched_hand,
        live_turn_order,
        objects: _,
        passed,
        players: _,
        priority,
        random_outcomes,
        revealed_face_down,
        revealed_library_cards,
        setup,
        stack: _,
        turn,
        turn_owner,
        viewer,
        votes,
    } = data;

    let mut out = Vec::with_capacity(256);
    let mut parts = Vec::with_capacity(4);
    out.extend_from_slice(br#"{"active":"#);
    write_opt_player(&mut out, *active)?;
    if let Some(choosing) = choosing {
        out.extend_from_slice(br#","choosing":"#);
        write_canonical_field(&mut out, choosing)?;
    }
    out.extend_from_slice(br#","combat":"#);
    if combat.is_empty() {
        out.extend_from_slice(b"[]");
    } else {
        write_canonical_field(&mut out, combat)?;
    }
    out.extend_from_slice(br#","commanders":["#);
    parts.push((
        std::mem::take(&mut out).into_boxed_slice(),
        StreamedRows::Commanders,
    ));
    out.push(b']');
    if !effects.is_empty() {
        out.extend_from_slice(br#","effects":"#);
        write_canonical_field(&mut out, effects)?;
    }
    if !emblems.is_empty() {
        out.extend_from_slice(br#","emblems":"#);
        write_canonical_field(&mut out, emblems)?;
    }
    if !known_library_positions.is_empty() {
        out.extend_from_slice(br#","known_library_positions":"#);
        write_canonical_field(&mut out, known_library_positions)?;
    }
    if !known_searched_hand.is_empty() {
        out.extend_from_slice(br#","known_searched_hand":"#);
        write_canonical_field(&mut out, known_searched_hand)?;
    }
    out.extend_from_slice(br#","live_turn_order":"#);
    write_player_slice(&mut out, live_turn_order)?;
    out.extend_from_slice(br#","objects":["#);
    parts.push((
        std::mem::take(&mut out).into_boxed_slice(),
        StreamedRows::Objects,
    ));
    out.push(b']');
    if !passed.is_empty() {
        out.extend_from_slice(br#","passed":"#);
        write_player_slice(&mut out, passed)?;
    }
    out.extend_from_slice(br#","players":["#);
    parts.push((
        std::mem::take(&mut out).into_boxed_slice(),
        StreamedRows::Players,
    ));
    out.push(b']');
    out.extend_from_slice(br#","priority":"#);
    write_opt_player(&mut out, *priority)?;
    if !random_outcomes.is_empty() {
        out.extend_from_slice(br#","random_outcomes":"#);
        write_canonical_field(&mut out, random_outcomes)?;
    }
    if !revealed_face_down.is_empty() {
        out.extend_from_slice(br#","revealed_face_down":"#);
        write_canonical_field(&mut out, revealed_face_down)?;
    }
    if !revealed_library_cards.is_empty() {
        out.extend_from_slice(br#","revealed_library_cards":"#);
        write_canonical_field(&mut out, revealed_library_cards)?;
    }
    if let Some(setup) = setup {
        out.extend_from_slice(br#","setup":"#);
        write_canonical_field(&mut out, setup)?;
    }
    out.extend_from_slice(br#","stack":["#);
    parts.push((
        std::mem::take(&mut out).into_boxed_slice(),
        StreamedRows::Stack,
    ));
    out.extend_from_slice(br#"],"turn":"#);
    write_turn_state(&mut out, turn)?;
    write!(
        out,
        r#","turn_owner":{},"viewer":{}"#,
        turn_owner.0, viewer.0
    )
    .map_err(|e| e.to_string())?;
    if !votes.is_empty() {
        out.extend_from_slice(br#","votes":"#);
        write_canonical_field(&mut out, votes)?;
    }
    out.push(b'}');
    let after = out.into_boxed_slice();
    let safe_ints = parts
        .iter()
        .all(|(prefix, _)| json_integers_js_safe(prefix))
        && json_integers_js_safe(&after);
    Ok(Segments {
        parts,
        after,
        safe_ints,
    })
}

#[cfg(debug_assertions)]
fn build_metadata_segments_reference(data: &StoredViewData) -> Result<Segments, String> {
    let mut skeleton = data.clone();
    skeleton.objects = Arc::new(vec![]);
    skeleton.stack = StoredStack::default();
    skeleton.players = Arc::new(vec![]);
    skeleton.commanders = Arc::new(vec![]);
    let value = serde_json::to_value(&skeleton).map_err(|e| e.to_string())?;
    let map = value.as_object().ok_or("stored View metadata object")?;
    let mut entries = map.iter().collect::<Vec<_>>();
    entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
    let mut out = vec![b'{'];
    let mut parts = vec![];
    for (index, (key, value)) in entries.into_iter().enumerate() {
        if index != 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut out, key).map_err(|e| e.to_string())?;
        out.push(b':');
        let stream = match key.as_str() {
            "commanders" => Some(StreamedRows::Commanders),
            "objects" => Some(StreamedRows::Objects),
            "players" => Some(StreamedRows::Players),
            "stack" => Some(StreamedRows::Stack),
            _ => None,
        };
        if let Some(stream) = stream {
            if !value.as_array().is_some_and(Vec::is_empty) {
                return Err("stored metadata contains shared rows".into());
            }
            out.push(b'[');
            parts.push((std::mem::take(&mut out).into_boxed_slice(), stream));
            out.push(b']');
        } else {
            serde_json::to_writer(&mut out, value).map_err(|e| e.to_string())?;
        }
    }
    if parts.len() != 4 {
        return Err("stored metadata missing shared collections".into());
    }
    out.push(b'}');
    let after = out.into_boxed_slice();
    let safe_ints = parts
        .iter()
        .all(|(prefix, _)| json_integers_js_safe(prefix))
        && json_integers_js_safe(&after);
    Ok(Segments {
        parts,
        after,
        safe_ints,
    })
}

/// A viewer's committed observation backed by the engine's Arc-shared
/// `StoredPermittedView` and its cached per-row canonical JSON bytes.
/// Enables canonical serialization and same-turn view diffs without
/// materializing intermediate `serde_json::Value` trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedObservation {
    pub(in crate::engine) view: StoredPermittedView,
    pub decision: Option<Decision<Viewer>>,
    pub decision_context: Option<DecisionContext>,
    pub observation_version: u32,
}

impl CommittedObservation {
    pub fn from_observation(observation: Observation) -> Self {
        Self {
            view: StoredPermittedView::from(observation.view),
            decision: observation.decision,
            decision_context: observation.decision_context,
            observation_version: observation.observation_version,
        }
    }

    pub fn viewer(&self) -> PlayerId {
        self.view.viewer
    }

    pub fn turn_number(&self) -> u64 {
        self.view.turn.number
    }

    pub fn turn_owner(&self) -> PlayerId {
        self.view.turn_owner
    }

    pub fn turn_step(&self) -> TurnStep {
        self.view.turn.step
    }

    pub fn stack_is_empty(&self) -> bool {
        self.view.stack.len == 0
    }

    pub fn to_observation(&self) -> Observation {
        Observation {
            observation_version: self.observation_version,
            decision_context: self.decision_context.clone(),
            view: self.view.to_public(),
            decision: self.decision.clone(),
        }
    }

    /// Streams exact canonical lexical-key JSON for `Observation`.
    pub fn write_canonical<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        writer
            .write_all(br#"{"decision":"#)
            .map_err(|e| e.to_string())?;
        match &self.decision {
            Some(decision) => write_canonical_field(writer, decision)?,
            None => writer.write_all(b"null").map_err(|e| e.to_string())?,
        }
        if let Some(context) = &self.decision_context {
            writer
                .write_all(br#","decision_context":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, context)?;
        }
        write!(
            writer,
            r#","observation_version":{},"view":"#,
            self.observation_version
        )
        .map_err(|e| e.to_string())?;
        self.view.write_canonical(writer)?;
        writer.write_all(b"}").map_err(|e| e.to_string())
    }

    /// Streams exact canonical lexical-key JSON into `buf` and returns whether
    /// every integer in the output is within JavaScript's safe-integer range,
    /// reusing per-row and metadata cached safety flags.
    pub fn write_canonical_checked(&self, buf: &mut Vec<u8>) -> Result<bool, String> {
        let mut all_safe = true;
        buf.extend_from_slice(br#"{"decision":"#);
        match &self.decision {
            Some(decision) => {
                let start = buf.len();
                write_canonical_field(buf, decision)?;
                all_safe &= json_integers_js_safe(&buf[start..]);
            }
            None => buf.extend_from_slice(b"null"),
        }
        if let Some(context) = &self.decision_context {
            buf.extend_from_slice(br#","decision_context":"#);
            let start = buf.len();
            write_canonical_field(buf, context)?;
            all_safe &= json_integers_js_safe(&buf[start..]);
        }
        write!(
            buf,
            r#","observation_version":{},"view":"#,
            self.observation_version
        )
        .map_err(|e| e.to_string())?;
        all_safe &= self.view.write_canonical_checked(buf)?;
        buf.push(b'}');
        Ok(all_safe)
    }

    /// Streams the `ViewChanges` JSON object from `previous` to `self` when
    /// both observations belong to the same turn. Returns `Ok(false)` when a
    /// full view should be sent (turn changed).
    pub fn write_view_changes<W: Write>(
        &self,
        previous: &Self,
        writer: &mut W,
    ) -> Result<bool, String> {
        if previous.view.turn.number != self.view.turn.number {
            return Ok(false);
        }
        writer.write_all(b"{").map_err(|e| e.to_string())?;
        let mut wrote_section = false;
        let sep = |w: &mut W, flag: &mut bool| -> Result<(), String> {
            if *flag {
                w.write_all(b",").map_err(|e| e.to_string())?;
            }
            *flag = true;
            Ok(())
        };

        // 1. Top-level Observation `set` and `remove` (excluding `view`).
        let decision_changed = previous.decision != self.decision;
        let ctx_removed = previous.decision_context.is_some() && self.decision_context.is_none();
        let ctx_set =
            self.decision_context.is_some() && previous.decision_context != self.decision_context;
        let version_changed = previous.observation_version != self.observation_version;
        if decision_changed || ctx_set || version_changed {
            sep(writer, &mut wrote_section)?;
            writer.write_all(br#""set":{"#).map_err(|e| e.to_string())?;
            let mut first = true;
            if decision_changed {
                first = false;
                writer
                    .write_all(br#""decision":"#)
                    .map_err(|e| e.to_string())?;
                match &self.decision {
                    Some(d) => write_canonical_field(writer, d)?,
                    None => writer.write_all(b"null").map_err(|e| e.to_string())?,
                }
            }
            if ctx_set {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                first = false;
                writer
                    .write_all(br#""decision_context":"#)
                    .map_err(|e| e.to_string())?;
                write_canonical_field(writer, self.decision_context.as_ref().unwrap())?;
            }
            if version_changed {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                write!(
                    writer,
                    r#""observation_version":{}"#,
                    self.observation_version
                )
                .map_err(|e| e.to_string())?;
            }
            writer.write_all(b"}").map_err(|e| e.to_string())?;
        }
        if ctx_removed {
            sep(writer, &mut wrote_section)?;
            writer
                .write_all(br#""remove":["decision_context"]"#)
                .map_err(|e| e.to_string())?;
        }

        // 2. Compare `objects` (keyed by unique handle).
        let prev_objs = &previous.view.data.objects;
        let next_objs = &self.view.data.objects;
        let mut keyed_objects = true;
        let mut changed_objs: Vec<&StoredObject> = Vec::new();
        let mut removed_objs: Vec<&super::StoredObjectHandle> = Vec::new();
        let mut reorder_objs = false;
        let mut objects_changed_unkeyed = false;
        if !Arc::ptr_eq(prev_objs, next_objs) {
            let old_map: BTreeMap<&super::StoredObjectHandle, &StoredObject> =
                prev_objs.iter().map(|o| (&o.handle, o)).collect();
            let new_map: BTreeMap<&super::StoredObjectHandle, &StoredObject> =
                next_objs.iter().map(|o| (&o.handle, o)).collect();
            if old_map.len() != prev_objs.len() || new_map.len() != next_objs.len() {
                keyed_objects = false;
                objects_changed_unkeyed = prev_objs != next_objs;
            } else {
                for row in next_objs.iter() {
                    if old_map.get(&row.handle).is_none_or(|old| *old != row) {
                        changed_objs.push(row);
                    }
                }
                for row in prev_objs.iter() {
                    if !new_map.contains_key(&row.handle) {
                        removed_objs.push(&row.handle);
                    }
                }
                let applied = prev_objs
                    .iter()
                    .filter(|o| new_map.contains_key(&o.handle))
                    .chain(
                        next_objs
                            .iter()
                            .filter(|o| !old_map.contains_key(&o.handle)),
                    )
                    .map(|o| &o.handle);
                reorder_objs = !applied.eq(next_objs.iter().map(|o| &o.handle));
            }
        }

        // 3. `view_set` and `view_remove` over all StoredViewData fields in lexical order.
        let p = &previous.view.data;
        let n = &self.view.data;
        let StoredViewData {
            active: n_active,
            choosing: n_choosing,
            combat: n_combat,
            commanders: n_commanders,
            effects: n_effects,
            emblems: n_emblems,
            known_library_positions: n_known_lib,
            known_searched_hand: n_known_hand,
            live_turn_order: n_live_order,
            objects: _,
            passed: n_passed,
            players: n_players,
            priority: n_priority,
            random_outcomes: n_random,
            revealed_face_down: n_rev_fd,
            revealed_library_cards: n_rev_lib,
            setup: n_setup,
            stack: n_stack,
            turn: n_turn,
            turn_owner: n_turn_owner,
            viewer: n_viewer,
            votes: n_votes,
        } = n;

        let mut view_remove: Vec<&'static str> = Vec::new();
        let mut view_set_started = false;
        let start_vs = |w: &mut W,
                        wrote_sec: &mut bool,
                        started: &mut bool,
                        key: &str|
         -> Result<(), String> {
            if !*started {
                if *wrote_sec {
                    w.write_all(b",").map_err(|e| e.to_string())?;
                }
                *wrote_sec = true;
                w.write_all(br#""view_set":{"#).map_err(|e| e.to_string())?;
                *started = true;
            } else {
                w.write_all(b",").map_err(|e| e.to_string())?;
            }
            write!(w, r#""{key}":"#).map_err(|e| e.to_string())
        };

        if p.active != *n_active {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "active")?;
            write_opt_player(writer, *n_active)?;
        }
        if p.choosing != *n_choosing {
            if let Some(v) = n_choosing {
                start_vs(
                    writer,
                    &mut wrote_section,
                    &mut view_set_started,
                    "choosing",
                )?;
                write_canonical_field(writer, v)?;
            } else {
                view_remove.push("choosing");
            }
        }
        if p.combat != *n_combat {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "combat")?;
            if n_combat.is_empty() {
                writer.write_all(b"[]").map_err(|e| e.to_string())?;
            } else {
                write_canonical_field(writer, n_combat)?;
            }
        }
        if !Arc::ptr_eq(&p.commanders, n_commanders) && p.commanders != *n_commanders {
            start_vs(
                writer,
                &mut wrote_section,
                &mut view_set_started,
                "commanders",
            )?;
            let (bytes, _) = self
                .view
                .commanders_bytes
                .get_or_init(|| {
                    canonical(n_commanders.as_ref()).map(|s| {
                        let boxed = s.into_bytes().into_boxed_slice();
                        let safe = json_integers_js_safe(&boxed);
                        (boxed, safe)
                    })
                })
                .as_ref()
                .map_err(Clone::clone)?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        if p.effects != *n_effects {
            if !n_effects.is_empty() {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "effects")?;
                write_canonical_field(writer, n_effects)?;
            } else {
                view_remove.push("effects");
            }
        }
        if p.emblems != *n_emblems {
            if !n_emblems.is_empty() {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "emblems")?;
                write_canonical_field(writer, n_emblems)?;
            } else {
                view_remove.push("emblems");
            }
        }
        if p.known_library_positions != *n_known_lib {
            if !n_known_lib.is_empty() {
                start_vs(
                    writer,
                    &mut wrote_section,
                    &mut view_set_started,
                    "known_library_positions",
                )?;
                write_canonical_field(writer, n_known_lib)?;
            } else {
                view_remove.push("known_library_positions");
            }
        }
        if p.known_searched_hand != *n_known_hand {
            if !n_known_hand.is_empty() {
                start_vs(
                    writer,
                    &mut wrote_section,
                    &mut view_set_started,
                    "known_searched_hand",
                )?;
                write_canonical_field(writer, n_known_hand)?;
            } else {
                view_remove.push("known_searched_hand");
            }
        }
        if p.live_turn_order != *n_live_order {
            start_vs(
                writer,
                &mut wrote_section,
                &mut view_set_started,
                "live_turn_order",
            )?;
            write_player_slice(writer, n_live_order)?;
        }
        if !keyed_objects && objects_changed_unkeyed {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "objects")?;
            writer.write_all(b"[").map_err(|e| e.to_string())?;
            for (i, row) in next_objs.iter().enumerate() {
                if i != 0 {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                writer.write_all(row.bytes()?).map_err(|e| e.to_string())?;
            }
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
        if p.passed != *n_passed {
            if !n_passed.is_empty() {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "passed")?;
                write_player_slice(writer, n_passed)?;
            } else {
                view_remove.push("passed");
            }
        }
        if !Arc::ptr_eq(&p.players, n_players) && p.players != *n_players {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "players")?;
            writer.write_all(b"[").map_err(|e| e.to_string())?;
            for (i, row) in n_players.iter().enumerate() {
                if i != 0 {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                writer.write_all(row.bytes()?).map_err(|e| e.to_string())?;
            }
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
        if p.priority != *n_priority {
            start_vs(
                writer,
                &mut wrote_section,
                &mut view_set_started,
                "priority",
            )?;
            write_opt_player(writer, *n_priority)?;
        }
        if p.random_outcomes != *n_random {
            if !n_random.is_empty() {
                start_vs(
                    writer,
                    &mut wrote_section,
                    &mut view_set_started,
                    "random_outcomes",
                )?;
                write_canonical_field(writer, n_random)?;
            } else {
                view_remove.push("random_outcomes");
            }
        }
        if p.revealed_face_down != *n_rev_fd {
            if !n_rev_fd.is_empty() {
                start_vs(
                    writer,
                    &mut wrote_section,
                    &mut view_set_started,
                    "revealed_face_down",
                )?;
                write_canonical_field(writer, n_rev_fd)?;
            } else {
                view_remove.push("revealed_face_down");
            }
        }
        if p.revealed_library_cards != *n_rev_lib {
            if !n_rev_lib.is_empty() {
                start_vs(
                    writer,
                    &mut wrote_section,
                    &mut view_set_started,
                    "revealed_library_cards",
                )?;
                write_canonical_field(writer, n_rev_lib)?;
            } else {
                view_remove.push("revealed_library_cards");
            }
        }
        if p.setup != *n_setup {
            if let Some(v) = n_setup {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "setup")?;
                write_canonical_field(writer, v)?;
            } else {
                view_remove.push("setup");
            }
        }
        if p.stack != *n_stack {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "stack")?;
            writer.write_all(b"[").map_err(|e| e.to_string())?;
            n_stack.write_canonical(writer)?;
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
        if p.turn != *n_turn {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "turn")?;
            write_turn_state(writer, n_turn)?;
        }
        if p.turn_owner != *n_turn_owner {
            start_vs(
                writer,
                &mut wrote_section,
                &mut view_set_started,
                "turn_owner",
            )?;
            write!(writer, "{}", n_turn_owner.0).map_err(|e| e.to_string())?;
        }
        if p.viewer != *n_viewer {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "viewer")?;
            write!(writer, "{}", n_viewer.0).map_err(|e| e.to_string())?;
        }
        if p.votes != *n_votes {
            if !n_votes.is_empty() {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "votes")?;
                write_canonical_field(writer, n_votes)?;
            } else {
                view_remove.push("votes");
            }
        }
        if view_set_started {
            writer.write_all(b"}").map_err(|e| e.to_string())?;
        }

        if !view_remove.is_empty() {
            sep(writer, &mut wrote_section)?;
            writer
                .write_all(br#""view_remove":["#)
                .map_err(|e| e.to_string())?;
            for (i, key) in view_remove.iter().enumerate() {
                if i != 0 {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                write!(writer, r#""{key}""#).map_err(|e| e.to_string())?;
            }
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }

        // 4. `objects`, `removed_objects`, `object_order` (when keyed).
        if keyed_objects {
            if !changed_objs.is_empty() {
                sep(writer, &mut wrote_section)?;
                writer
                    .write_all(br#""objects":["#)
                    .map_err(|e| e.to_string())?;
                for (i, row) in changed_objs.iter().enumerate() {
                    if i != 0 {
                        writer.write_all(b",").map_err(|e| e.to_string())?;
                    }
                    writer.write_all(row.bytes()?).map_err(|e| e.to_string())?;
                }
                writer.write_all(b"]").map_err(|e| e.to_string())?;
            }
            if !removed_objs.is_empty() {
                sep(writer, &mut wrote_section)?;
                writer
                    .write_all(br#""removed_objects":["#)
                    .map_err(|e| e.to_string())?;
                for (i, h) in removed_objs.iter().enumerate() {
                    if i != 0 {
                        writer.write_all(b",").map_err(|e| e.to_string())?;
                    }
                    serde_json::to_writer(&mut *writer, h).map_err(|e| e.to_string())?;
                }
                writer.write_all(b"]").map_err(|e| e.to_string())?;
            }
            if reorder_objs {
                sep(writer, &mut wrote_section)?;
                writer
                    .write_all(br#""object_order":["#)
                    .map_err(|e| e.to_string())?;
                for (i, o) in next_objs.iter().enumerate() {
                    if i != 0 {
                        writer.write_all(b",").map_err(|e| e.to_string())?;
                    }
                    serde_json::to_writer(&mut *writer, &o.handle).map_err(|e| e.to_string())?;
                }
                writer.write_all(b"]").map_err(|e| e.to_string())?;
            }
        }

        writer.write_all(b"}").map_err(|e| e.to_string())?;
        Ok(true)
    }
}
