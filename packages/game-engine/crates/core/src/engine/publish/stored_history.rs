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
    pub fn charge(&self) -> usize {
        if let Some(Ok((bytes, _))) = self.0.bytes.get() {
            #[cfg(debug_assertions)]
            debug_assert_eq!(bytes.len(), payload_charge(&self.0.value));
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
    prefix_charge: OnceLock<usize>,
}
impl StackNode {
    fn row_charge(&self) -> usize {
        if let Some(Ok((bytes, _))) = self.bytes.get() {
            #[cfg(debug_assertions)]
            debug_assert_eq!(bytes.len(), payload_charge(&self.value));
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
                        prefix_charge: OnceLock::new(),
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
    fn standalone_charge(&self) -> usize {
        let Some(tail) = self.tail.as_deref() else {
            return 0;
        };
        if let Some(&cached) = tail.prefix_charge.get() {
            return cached;
        }
        let mut uncached = Vec::new();
        let mut cursor = Some(tail);
        let mut total = 0usize;
        while let Some(node) = cursor {
            if let Some(&cached) = node.prefix_charge.get() {
                total = cached;
                break;
            }
            uncached.push(node);
            cursor = node.previous.tail.as_deref();
        }
        for node in uncached.into_iter().rev() {
            total = total.saturating_add(node.row_charge());
            let _ = node.prefix_charge.set(total);
        }
        total
    }
    fn write_canonical_checked(&self, writer: &mut dyn Write) -> Result<bool, String> {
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
    fn write_canonical(&self, writer: &mut dyn Write) -> Result<(), String> {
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
#[derive(Debug)]
pub struct SharedRows<T> {
    pub rows: Vec<T>,
    bytes: OnceLock<CachedBytes>,
    charge: OnceLock<usize>,
}
impl<T> SharedRows<T> {
    fn new(rows: Vec<T>) -> Self {
        Self {
            rows,
            bytes: OnceLock::new(),
            charge: OnceLock::new(),
        }
    }
    fn new_with_charge(rows: Vec<T>, charge: usize) -> Self {
        let cell = OnceLock::new();
        let _ = cell.set(charge);
        Self {
            rows,
            bytes: OnceLock::new(),
            charge: cell,
        }
    }
    pub(in crate::engine) fn cached_charge(&self) -> Option<usize> {
        self.charge.get().copied()
    }
}
impl<T: Serialize> SharedRows<StoredRow<T>> {
    fn bytes_and_safe(&self) -> Result<(&[u8], bool), String> {
        let (bytes, safe) = self
            .bytes
            .get_or_init(|| {
                let mut total = self.rows.len().saturating_sub(1);
                let mut all_safe = true;
                for row in &self.rows {
                    let (b, s) = row.bytes_and_safe()?;
                    total += b.len();
                    all_safe &= s;
                }
                let mut out = Vec::with_capacity(total);
                for (index, row) in self.rows.iter().enumerate() {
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
        Ok((bytes, *safe))
    }
}
impl<T: Clone> Clone for SharedRows<T> {
    fn clone(&self) -> Self {
        Self::new(self.rows.clone())
    }
}
impl<T> Deref for SharedRows<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.rows
    }
}
impl<'a, T> IntoIterator for &'a SharedRows<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.iter()
    }
}
impl<T: PartialEq> PartialEq for SharedRows<T> {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}
impl<T: Eq> Eq for SharedRows<T> {}
impl<T: Serialize> Serialize for SharedRows<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.rows.serialize(s)
    }
}

#[derive(Debug)]
pub struct SharedCommanders {
    pub rows: Vec<VisibleCommander>,
    bytes: OnceLock<CachedBytes>,
    charge: OnceLock<usize>,
}
impl SharedCommanders {
    fn new(rows: Vec<VisibleCommander>) -> Self {
        Self {
            rows,
            bytes: OnceLock::new(),
            charge: OnceLock::new(),
        }
    }
    fn bytes_and_safe(&self) -> Result<(&[u8], bool), String> {
        let (bytes, safe) = self
            .bytes
            .get_or_init(|| {
                canonical(&self.rows.as_slice()).map(|s| {
                    let boxed = s.into_bytes().into_boxed_slice();
                    let safe = json_integers_js_safe(&boxed);
                    (boxed, safe)
                })
            })
            .as_ref()
            .map_err(Clone::clone)?;
        Ok((bytes, *safe))
    }
}
impl Clone for SharedCommanders {
    fn clone(&self) -> Self {
        Self::new(self.rows.clone())
    }
}
impl Deref for SharedCommanders {
    type Target = Vec<VisibleCommander>;
    fn deref(&self) -> &Vec<VisibleCommander> {
        &self.rows
    }
}
impl<'a> IntoIterator for &'a SharedCommanders {
    type Item = &'a VisibleCommander;
    type IntoIter = std::slice::Iter<'a, VisibleCommander>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.iter()
    }
}
impl PartialEq for SharedCommanders {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}
impl Eq for SharedCommanders {}
impl Serialize for SharedCommanders {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.rows.serialize(s)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredViewBody {
    known_searched_hand: Vec<(PlayerId, String)>,
    known_library_positions: Vec<KnownLibraryPosition>,
    revealed_library_cards: Vec<(PlayerId, String)>,
    revealed_face_down: Vec<RevealedFaceDown>,
    pub(in crate::engine) setup: Option<VisibleSetup>,
    pub(in crate::engine) effects:
        Vec<VisibleEffect<super::HandleId<b'e'>, super::StoredObjectHandle>>,
    random_outcomes: Vec<RandomOutcome>,
    votes: Vec<Vote>,
    emblems: Vec<VisibleEmblem>,
    pub(in crate::engine) combat: Vec<VisibleAttacker<super::StoredObjectHandle>>,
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
    pub(in crate::engine) choosing: Option<VisibleChoosing<super::StoredObjectHandle>>,
    pub turn: Shared<VisibleTurn>,
    pub(in crate::engine) priority: Option<PlayerId>,
    pub(in crate::engine) passed: SmallPlayers,
    pub body: Arc<StoredViewBody>,
    // Cached canonical metadata length (with empty shared collections).
    metadata_len: OnceLock<usize>,
    // Cached standalone retention charge (`retention_charge(None)`), derived
    // only from view data so `check_history_capacity` never re-serializes views.
    standalone_charge: OnceLock<usize>,
}
impl Clone for StoredViewData {
    fn clone(&self) -> Self {
        Self {
            choosing: self.choosing.clone(),
            turn: self.turn.clone(),
            priority: self.priority,
            passed: self.passed.clone(),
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
    revealed_library_cards: &'a Vec<(PlayerId, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    revealed_face_down: &'a Vec<RevealedFaceDown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    choosing: &'a Option<VisibleChoosing<super::StoredObjectHandle>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    setup: &'a Option<VisibleSetup>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    effects: &'a Vec<VisibleEffect<super::HandleId<b'e'>, super::StoredObjectHandle>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    random_outcomes: &'a Vec<RandomOutcome>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    votes: &'a Vec<Vote>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    emblems: &'a Vec<VisibleEmblem>,
    combat: &'a Vec<VisibleAttacker<super::StoredObjectHandle>>,
    viewer: PlayerId,
    active: Option<PlayerId>,
    turn_owner: PlayerId,
    turn: &'a VisibleTurn,
    live_turn_order: &'a Vec<PlayerId>,
    commanders: &'a [VisibleCommander],
    priority: Option<PlayerId>,
    #[serde(skip_serializing_if = "SmallPlayers::is_empty")]
    passed: &'a SmallPlayers,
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
    revealed_library_cards: Vec<(PlayerId, String)>,
    #[serde(default)]
    revealed_face_down: Vec<RevealedFaceDown>,
    #[serde(default)]
    choosing: Option<VisibleChoosing<super::StoredObjectHandle>>,
    #[serde(default)]
    setup: Option<VisibleSetup>,
    #[serde(default)]
    effects: Vec<VisibleEffect<super::HandleId<b'e'>, super::StoredObjectHandle>>,
    #[serde(default)]
    random_outcomes: Vec<RandomOutcome>,
    #[serde(default)]
    votes: Vec<Vote>,
    #[serde(default)]
    emblems: Vec<VisibleEmblem>,
    combat: Vec<VisibleAttacker<super::StoredObjectHandle>>,
    viewer: PlayerId,
    active: Option<PlayerId>,
    turn_owner: PlayerId,
    turn: VisibleTurn,
    live_turn_order: Vec<PlayerId>,
    commanders: Vec<VisibleCommander>,
    priority: Option<PlayerId>,
    #[serde(default)]
    passed: Vec<PlayerId>,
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
            revealed_library_cards: &body.revealed_library_cards,
            revealed_face_down: &body.revealed_face_down,
            choosing: &self.choosing,
            setup: &body.setup,
            effects: &body.effects,
            random_outcomes: &body.random_outcomes,
            votes: &body.votes,
            emblems: &body.emblems,
            combat: &body.combat,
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
                passed: SmallPlayers::from(flat.passed),
                body: Arc::new(StoredViewBody {
                    known_searched_hand: flat.known_searched_hand,
                    known_library_positions: flat.known_library_positions,
                    revealed_library_cards: flat.revealed_library_cards,
                    revealed_face_down: flat.revealed_face_down,
                    setup: flat.setup,
                    effects: flat.effects,
                    random_outcomes: flat.random_outcomes,
                    votes: flat.votes,
                    emblems: flat.emblems,
                    combat: flat.combat,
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
            data: Arc::new(StoredViewData {
                choosing: choosing.as_ref().map(VisibleChoosing::convert),
                turn: Shared::new(turn),
                priority,
                passed: SmallPlayers::from(passed),
                body: Arc::new(StoredViewBody {
                    known_searched_hand,
                    known_library_positions,
                    revealed_library_cards,
                    revealed_face_down,
                    random_outcomes,
                    votes,
                    emblems,
                    setup,
                    effects: effects
                        .into_iter()
                        .map(|e| e.map_handle(|h| super::HandleId::from(&h)))
                        .collect(),
                    combat: combat.into_iter().map(|a| a.convert()).collect(),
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
                            .map(|row| row.map_handles(|h| super::HandleId::from(&h)))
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
fn sync_visible_player_in_place(
    old: &VisiblePlayer<super::StoredObjectHandle>,
    new: &VisiblePlayer<super::StoredObjectHandle>,
    target: &mut VisiblePlayer,
) {
    let VisiblePlayer {
        temptations,
        monarch,
        citys_blessing,
        exile,
        graveyard,
        library_shuffles,
        counters,
        player,
        status,
        lost,
        lost_to_oracle_id,
        life,
        mana,
        hand_count,
        library_count,
        cant_lose_life,
        keywords,
    } = new;
    target.monarch = *monarch;
    target.citys_blessing = *citys_blessing;
    target.library_shuffles = *library_shuffles;
    target.player = *player;
    target.status = *status;
    target.lost = *lost;
    target.hand_count = *hand_count;
    target.library_count = *library_count;
    target.cant_lose_life = *cant_lose_life;
    if old.lost_to_oracle_id != *lost_to_oracle_id {
        target.lost_to_oracle_id.clone_from(lost_to_oracle_id);
    }
    if old.temptations != *temptations {
        target.temptations.clone_from(temptations);
    }
    if old.counters != *counters {
        target.counters.clone_from(counters);
    }
    if old.life != *life {
        target.life.clone_from(life);
    }
    if old.exile != *exile {
        target.exile.clear();
        target.exile.extend(exile.iter().map(ObjectHandle::from));
    }
    if old.graveyard != *graveyard {
        target.graveyard.clear();
        target
            .graveyard
            .extend(graveyard.iter().map(ObjectHandle::from));
    }
    if old.mana != *mana {
        target.mana.clone_from(mana);
    }
    if old.keywords != *keywords {
        target.keywords.clone_from(keywords);
    }
}

fn sync_visible_object_in_place(
    old: &VisibleObject<super::HandleId<b'o'>, super::HandleId<b'e'>>,
    new: &VisibleObject<super::HandleId<b'o'>, super::HandleId<b'e'>>,
    target: &mut VisibleObject,
) {
    let VisibleObject {
        faces,
        merged,
        face_down,
        exiled_by,
        exiled_until_it_leaves,
        exile_permission,
        phased_out,
        entry_selection,
        entered_this_turn,
        mana_ability_used,
        limited_abilities,
        attached_to,
        attached_player,
        attachments,
        keywords,
        face_down_abilities,
        protection_qualities,
        keyword_changes,
        printed_abilities_lost,
        basic_land_types_set,
        granted_abilities,
        statics,
        gained_abilities,
        copy_exceptions,
        restrictions,
        activation_ban,
        token,
        mana_text,
        plus_one_counters,
        loyalty_counters,
        loyalty_used_this_turn,
        permission_used_this_turn,
        counters,
        characteristics,
        names,
        marked_damage,
        attack_ready,
        handle: _,
        oracle_id,
        copied_oracle_id,
        owner,
        controller,
        zone,
        designations,
        tapped,
    } = new;
    target.face_down = *face_down;
    target.exiled_until_it_leaves = *exiled_until_it_leaves;
    target.exile_permission = *exile_permission;
    target.phased_out = *phased_out;
    target.printed_abilities_lost = *printed_abilities_lost;
    target.basic_land_types_set = *basic_land_types_set;
    target.entered_this_turn = *entered_this_turn;
    target.mana_ability_used = *mana_ability_used;
    target.mana_text = *mana_text;
    target.attached_player = *attached_player;
    target.loyalty_used_this_turn = *loyalty_used_this_turn;
    target.permission_used_this_turn = *permission_used_this_turn;
    target.attack_ready = *attack_ready;
    target.owner = *owner;
    target.controller = *controller;
    target.zone = *zone;
    target.tapped = *tapped;
    if old.plus_one_counters != *plus_one_counters {
        target.plus_one_counters.clone_from(plus_one_counters);
    }
    if old.loyalty_counters != *loyalty_counters {
        target.loyalty_counters.clone_from(loyalty_counters);
    }
    if old.marked_damage != *marked_damage {
        target.marked_damage.clone_from(marked_damage);
    }
    if old.faces != *faces {
        target.faces.clone_from(faces);
    }
    if old.merged != *merged {
        target.merged.clone_from(merged);
    }
    if old.exiled_by != *exiled_by {
        target.exiled_by = exiled_by.as_ref().map(ObjectHandle::from);
    }
    if old.entry_selection != *entry_selection {
        target.entry_selection.clone_from(entry_selection);
    }
    if old.attached_to != *attached_to {
        target.attached_to = attached_to.as_ref().map(ObjectHandle::from);
    }
    if old.attachments != *attachments {
        target.attachments.clear();
        target
            .attachments
            .extend(attachments.iter().map(ObjectHandle::from));
    }
    if old.keywords != *keywords {
        target.keywords.clone_from(keywords);
    }
    if old.face_down_abilities != *face_down_abilities {
        target.face_down_abilities.clone_from(face_down_abilities);
    }
    if old.protection_qualities != *protection_qualities {
        target.protection_qualities.clone_from(protection_qualities);
    }
    if old.keyword_changes != *keyword_changes {
        target.keyword_changes.clone_from(keyword_changes);
    }
    if old.granted_abilities != *granted_abilities {
        target.granted_abilities = granted_abilities
            .iter()
            .map(|g| g.map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)))
            .collect();
    }
    if old.statics != *statics {
        target.statics.clone_from(statics);
    }
    if old.limited_abilities != *limited_abilities {
        target.limited_abilities.clone_from(limited_abilities);
    }
    if old.gained_abilities != *gained_abilities {
        target.gained_abilities.clone_from(gained_abilities);
    }
    if old.copy_exceptions != *copy_exceptions {
        target.copy_exceptions.clone_from(copy_exceptions);
    }
    if old.restrictions != *restrictions {
        target.restrictions.clone_from(restrictions);
    }
    if old.activation_ban != *activation_ban {
        target.activation_ban.clone_from(activation_ban);
    }
    if old.token != *token {
        target.token.clone_from(token);
    }
    if old.counters != *counters {
        target.counters.clone_from(counters);
    }
    if old.characteristics != *characteristics {
        target.characteristics.clone_from(characteristics);
    }
    if old.names != *names {
        target.names.clone_from(names);
    }
    if old.oracle_id != *oracle_id {
        target.oracle_id.clone_from(oracle_id);
    }
    if old.copied_oracle_id != *copied_oracle_id {
        target.copied_oracle_id.clone_from(copied_oracle_id);
    }
    if old.designations != *designations {
        target.designations.clone_from(designations);
    }
}

fn sync_visible_objects(
    old: &[StoredObject],
    new: &[StoredObject],
    target: &mut Vec<VisibleObject>,
) {
    if target.len() != old.len() {
        target.clear();
        target.extend(new.iter().map(|r| {
            r.0.value
                .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h))
        }));
        return;
    }
    let common = old.len().min(new.len());
    let mut prefix = 0;
    while prefix < common && Arc::ptr_eq(&old[prefix].0, &new[prefix].0) {
        prefix += 1;
    }
    if prefix == old.len() {
        if new.len() > old.len() {
            target.reserve(new.len() - old.len());
            for row in &new[old.len()..] {
                target.push(
                    row.0
                        .value
                        .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)),
                );
            }
        }
        return;
    }
    if new.len() >= old.len()
        && old[prefix..]
            .iter()
            .zip(&new[prefix..old.len()])
            .all(|(a, b)| a.handle == b.handle)
    {
        for i in prefix..old.len() {
            if !Arc::ptr_eq(&old[i].0, &new[i].0) {
                sync_visible_object_in_place(&old[i].0.value, &new[i].0.value, &mut target[i]);
            }
        }
        if new.len() > old.len() {
            target.reserve(new.len() - old.len());
            for row in &new[old.len()..] {
                target.push(
                    row.0
                        .value
                        .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)),
                );
            }
        }
        return;
    }
    // Leave `target[0..prefix]` untouched in place and merge only the tail.
    let old_tail: Vec<_> = target.drain(prefix..).collect();
    let mut old_iter = old[prefix..].iter().zip(old_tail).peekable();
    if new.len() > target.capacity() {
        target.reserve(new.len() - target.len());
    }
    for new_row in &new[prefix..] {
        while old_iter
            .peek()
            .is_some_and(|(old_row, _)| old_row.handle < new_row.handle)
        {
            old_iter.next();
        }
        if let Some((old_row, mut old_vis)) =
            old_iter.next_if(|(old_row, _)| old_row.handle == new_row.handle)
        {
            if !Arc::ptr_eq(&old_row.0, &new_row.0) {
                sync_visible_object_in_place(&old_row.0.value, &new_row.0.value, &mut old_vis);
            }
            target.push(old_vis);
        } else {
            target.push(
                new_row
                    .0
                    .value
                    .map_handles_ref(|h| ObjectHandle::from(h), |h| EffectHandle::from(h)),
            );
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
        commanders: StoredCommanders,
        players: StoredPlayers,
        objects: StoredObjects,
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
            commanders: _,
            priority,
            passed,
            players: _,
            objects: _,
            stack: _,
        } = header;
        let previous = previous.filter(|previous| previous.viewer == viewer);
        let objects = match (objects, previous) {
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
        };
        let players = match (players, previous) {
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
        };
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
                    && old.data.body.effects == effects
                    && old.data.body.setup == setup
                    && old.data.body.emblems == emblems
                    && old.data.body.random_outcomes == random_outcomes
                    && old.data.body.votes == votes
                    && old.data.body.known_searched_hand == known_searched_hand
                    && old.data.body.known_library_positions == known_library_positions
                    && old.data.body.revealed_library_cards == revealed_library_cards
                    && old.data.body.revealed_face_down == revealed_face_down =>
            {
                old.data.body.clone()
            }
            _ => Arc::new(StoredViewBody {
                known_searched_hand,
                known_library_positions,
                revealed_library_cards,
                revealed_face_down,
                random_outcomes,
                votes,
                emblems,
                setup,
                effects,
                combat,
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
                passed: SmallPlayers::from(passed),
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
        passed: SmallPlayers,
        turn: Shared<VisibleTurn>,
        choosing: Option<VisibleChoosing<super::StoredObjectHandle>>,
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
            revealed_library_cards,
            revealed_face_down,
            random_outcomes,
            votes,
            emblems,
            setup,
            effects,
            combat,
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
    /// Incrementally updates `target` (which must match `previous.to_public()`)
    /// to equal `self.to_public()`, reusing unchanged rows by `Arc::ptr_eq`.
    pub(in crate::engine) fn sync_public_view(&self, previous: &Self, target: &mut PermittedView) {
        if Arc::ptr_eq(&self.data, &previous.data) {
            return;
        }
        let StoredViewData {
            choosing,
            turn,
            priority,
            passed,
            body,
            metadata_len: _,
            standalone_charge: _,
        } = self.data.as_ref();
        let old = previous.data.as_ref();
        if *choosing != old.choosing {
            target.choosing = choosing.as_ref().map(VisibleChoosing::convert);
        }
        if *turn != old.turn {
            target.turn = (**turn).clone();
        }
        target.priority = *priority;
        if *passed != old.passed {
            target.passed.clear();
            target.passed.extend_from_slice(passed);
        }
        if !Arc::ptr_eq(body, &old.body) {
            let StoredViewBody {
                known_searched_hand,
                known_library_positions,
                revealed_library_cards,
                revealed_face_down,
                setup,
                effects,
                random_outcomes,
                votes,
                emblems,
                combat,
                viewer,
                active,
                turn_owner,
                live_turn_order,
                commanders,
                players,
                objects,
                stack,
            } = body.as_ref();
            let ob = old.body.as_ref();
            if *known_searched_hand != ob.known_searched_hand {
                target.known_searched_hand.clone_from(known_searched_hand);
            }
            if *known_library_positions != ob.known_library_positions {
                target
                    .known_library_positions
                    .clone_from(known_library_positions);
            }
            if *revealed_library_cards != ob.revealed_library_cards {
                target
                    .revealed_library_cards
                    .clone_from(revealed_library_cards);
            }
            if *revealed_face_down != ob.revealed_face_down {
                target.revealed_face_down.clone_from(revealed_face_down);
            }
            if *random_outcomes != ob.random_outcomes {
                target.random_outcomes.clone_from(random_outcomes);
            }
            if *votes != ob.votes {
                target.votes.clone_from(votes);
            }
            if *emblems != ob.emblems {
                target.emblems.clone_from(emblems);
            }
            if *setup != ob.setup {
                target.setup.clone_from(setup);
            }
            if *effects != ob.effects {
                target.effects = effects
                    .iter()
                    .cloned()
                    .map(|e| e.map_handle(|h| EffectHandle::from(&h)))
                    .collect();
            }
            if *combat != ob.combat {
                target.combat = combat.iter().cloned().map(|a| a.convert()).collect();
            }
            target.viewer = *viewer;
            target.active = *active;
            target.turn_owner = *turn_owner;
            if *live_turn_order != ob.live_turn_order {
                target.live_turn_order.clone_from(live_turn_order);
            }
            if !Arc::ptr_eq(commanders, &ob.commanders) {
                target.commanders.clone_from(&commanders.rows);
            }
            if !Arc::ptr_eq(players, &ob.players) {
                if players.len() == ob.players.len() && target.players.len() == players.len() {
                    for i in 0..players.len() {
                        if !Arc::ptr_eq(&players[i].0, &ob.players[i].0) {
                            sync_visible_player_in_place(
                                &ob.players[i].0.value,
                                &players[i].0.value,
                                &mut target.players[i],
                            );
                        }
                    }
                } else {
                    let mut old_players = std::mem::take(&mut target.players).into_iter();
                    let mut next_players = Vec::with_capacity(players.len());
                    for (i, new_row) in players.iter().enumerate() {
                        let reused = old_players.next().filter(|_| {
                            ob.players
                                .get(i)
                                .is_some_and(|old_row| Arc::ptr_eq(&old_row.0, &new_row.0))
                        });
                        next_players.push(reused.unwrap_or_else(|| new_row.0.value.convert_ref()));
                    }
                    target.players = next_players;
                }
            }
            if !Arc::ptr_eq(objects, &ob.objects) {
                sync_visible_objects(&ob.objects, objects, &mut target.objects);
            }
            let same_stack = stack.len == ob.stack.len
                && match (&stack.tail, &ob.stack.tail) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
            if !same_stack {
                target.stack = stack.to_public();
            }
        }
        #[cfg(debug_assertions)]
        debug_assert_eq!(*target, self.to_public());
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
            revealed_library_cards: revealed,
            revealed_face_down: departed,
            random_outcomes: flips,
            votes: polls,
            emblems: stored_emblems,
            setup: s,
            effects: e,
            combat: c,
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
                        .map_handles(|h| super::HandleId::from(&h), |h| super::HandleId::from(&h))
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
    fn stream_canonical(
        &self,
        writer: &mut dyn Write,
        include_rows: bool,
    ) -> Result<(usize, bool), String> {
        // Exhaustive destructure: adding a field to `StoredViewData`/`StoredViewBody`
        // requires placing it in exact lexical key order below.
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
            revealed_library_cards,
            revealed_face_down,
            setup,
            effects,
            random_outcomes,
            votes,
            emblems,
            combat,
            viewer,
            active,
            turn_owner,
            live_turn_order,
            commanders: _,
            players: _,
            objects: _,
            stack: _,
        } = body.as_ref();

        #[inline]
        fn put(w: &mut dyn Write, len: &mut usize, bytes: &[u8]) -> Result<(), String> {
            w.write_all(bytes).map_err(|e| e.to_string())?;
            *len = len.saturating_add(bytes.len());
            Ok(())
        }
        #[inline]
        fn put_u64(w: &mut dyn Write, len: &mut usize, mut n: u64) -> Result<(), String> {
            let mut buf = [0u8; 20];
            let mut i = 20usize;
            loop {
                i -= 1;
                buf[i] = b'0' + (n % 10) as u8;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            put(w, len, &buf[i..])
        }
        #[inline]
        fn put_opt_player(
            w: &mut dyn Write,
            len: &mut usize,
            player: Option<PlayerId>,
        ) -> Result<(), String> {
            match player {
                None => put(w, len, b"null"),
                Some(p) => put_u64(w, len, u64::from(p.0)),
            }
        }
        #[inline]
        fn put_players(
            w: &mut dyn Write,
            len: &mut usize,
            list: &[PlayerId],
        ) -> Result<(), String> {
            put(w, len, b"[")?;
            for (i, p) in list.iter().enumerate() {
                if i != 0 {
                    put(w, len, b",")?;
                }
                put_u64(w, len, u64::from(p.0))?;
            }
            put(w, len, b"]")
        }
        #[inline]
        fn put_canonical<T: Serialize>(
            w: &mut dyn Write,
            len: &mut usize,
            all_safe: &mut bool,
            value: &T,
        ) -> Result<(), String> {
            let encoded = canonical(value)?;
            *all_safe &= json_integers_js_safe(encoded.as_bytes());
            put(w, len, encoded.as_bytes())
        }
        #[inline]
        fn put_json<T: Serialize>(
            w: &mut dyn Write,
            len: &mut usize,
            all_safe: &mut bool,
            value: &T,
        ) -> Result<(), String> {
            let encoded = serde_json::to_vec(value).map_err(|e| e.to_string())?;
            *all_safe &= json_integers_js_safe(&encoded);
            put(w, len, &encoded)
        }
        #[inline]
        fn phase_json(phase: mtg_view::Phase) -> &'static [u8] {
            match phase {
                mtg_view::Phase::Beginning => b"\"beginning\"",
                mtg_view::Phase::PrecombatMain => b"\"precombat_main\"",
                mtg_view::Phase::Combat => b"\"combat\"",
                mtg_view::Phase::PostcombatMain => b"\"postcombat_main\"",
                mtg_view::Phase::Ending => b"\"ending\"",
            }
        }
        #[inline]
        fn step_json(step: TurnStep) -> &'static [u8] {
            match step {
                TurnStep::Untap => b"\"untap\"",
                TurnStep::Upkeep => b"\"upkeep\"",
                TurnStep::Draw => b"\"draw\"",
                TurnStep::PrecombatMain => b"\"precombat_main\"",
                TurnStep::BeginningCombat => b"\"beginning_combat\"",
                TurnStep::DeclareAttackers => b"\"declare_attackers\"",
                TurnStep::DeclareBlockers => b"\"declare_blockers\"",
                TurnStep::FirstStrikeDamage => b"\"first_strike_damage\"",
                TurnStep::CombatDamage => b"\"combat_damage\"",
                TurnStep::EndCombat => b"\"end_combat\"",
                TurnStep::PostcombatMain => b"\"postcombat_main\"",
                TurnStep::End => b"\"end\"",
                TurnStep::Cleanup => b"\"cleanup\"",
            }
        }

        let mut meta_len = 0usize;
        let mut all_safe = turn.number <= JS_MAX_SAFE_INTEGER;
        put(writer, &mut meta_len, b"{\"active\":")?;
        put_opt_player(writer, &mut meta_len, *active)?;
        if let Some(choosing) = choosing {
            put(writer, &mut meta_len, b",\"choosing\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, choosing)?;
        }
        put(writer, &mut meta_len, b",\"combat\":")?;
        if combat.is_empty() {
            put(writer, &mut meta_len, b"[]")?;
        } else {
            put_canonical(writer, &mut meta_len, &mut all_safe, combat)?;
        }
        put(writer, &mut meta_len, b",\"commanders\":[")?;
        if include_rows {
            let (bytes, safe) = self.commanders.bytes_and_safe()?;
            all_safe &= safe;
            writer
                .write_all(&bytes[1..bytes.len() - 1])
                .map_err(|e| e.to_string())?;
        }
        put(writer, &mut meta_len, b"]")?;
        if !effects.is_empty() {
            put(writer, &mut meta_len, b",\"effects\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, effects)?;
        }
        if !emblems.is_empty() {
            put(writer, &mut meta_len, b",\"emblems\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, emblems)?;
        }
        if !known_library_positions.is_empty() {
            put(writer, &mut meta_len, b",\"known_library_positions\":")?;
            put_canonical(
                writer,
                &mut meta_len,
                &mut all_safe,
                known_library_positions,
            )?;
        }
        if !known_searched_hand.is_empty() {
            put(writer, &mut meta_len, b",\"known_searched_hand\":")?;
            put_json(writer, &mut meta_len, &mut all_safe, known_searched_hand)?;
        }
        put(writer, &mut meta_len, b",\"live_turn_order\":")?;
        put_players(writer, &mut meta_len, live_turn_order)?;
        put(writer, &mut meta_len, b",\"objects\":[")?;
        if include_rows {
            let (bytes, safe) = self.objects.bytes_and_safe()?;
            all_safe &= safe;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        put(writer, &mut meta_len, b"]")?;
        if !passed.is_empty() {
            put(writer, &mut meta_len, b",\"passed\":")?;
            put_players(writer, &mut meta_len, passed)?;
        }
        put(writer, &mut meta_len, b",\"players\":[")?;
        if include_rows {
            let (bytes, safe) = self.players.bytes_and_safe()?;
            all_safe &= safe;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        put(writer, &mut meta_len, b"]")?;
        put(writer, &mut meta_len, b",\"priority\":")?;
        put_opt_player(writer, &mut meta_len, *priority)?;
        if !random_outcomes.is_empty() {
            put(writer, &mut meta_len, b",\"random_outcomes\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, random_outcomes)?;
        }
        if !revealed_face_down.is_empty() {
            put(writer, &mut meta_len, b",\"revealed_face_down\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, revealed_face_down)?;
        }
        if !revealed_library_cards.is_empty() {
            put(writer, &mut meta_len, b",\"revealed_library_cards\":")?;
            put_json(writer, &mut meta_len, &mut all_safe, revealed_library_cards)?;
        }
        if let Some(setup) = setup {
            put(writer, &mut meta_len, b",\"setup\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, setup)?;
        }
        put(writer, &mut meta_len, b",\"stack\":[")?;
        if include_rows {
            all_safe &= self.stack.write_canonical_checked(writer)?;
        }
        put(writer, &mut meta_len, b"]")?;
        // VisibleTurn fields in exact lexical order: coming, day_night, extra, lands_played, number, round,
        // schedule, skips, step, without.
        let VisibleTurn {
            number,
            round,
            step,
            lands_played,
            schedule: mtg_view::PhaseSchedule { begun, to_come },
            extra,
            day_night,
            coming,
            skips,
            without,
        } = &**turn;
        put(writer, &mut meta_len, b",\"turn\":{")?;
        if !coming.is_empty() {
            put(writer, &mut meta_len, b"\"coming\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, coming)?;
            put(writer, &mut meta_len, b",")?;
        }
        if let Some(now) = day_night {
            put(writer, &mut meta_len, day_night_field(*now))?;
        }
        if *extra {
            put(writer, &mut meta_len, b"\"extra\":true,")?;
        }
        put(writer, &mut meta_len, b"\"lands_played\":")?;
        put_u64(writer, &mut meta_len, u64::from(*lands_played))?;
        put(writer, &mut meta_len, b",\"number\":")?;
        put_u64(writer, &mut meta_len, *number)?;
        put(writer, &mut meta_len, b",\"round\":")?;
        put_u64(writer, &mut meta_len, *round)?;
        put(writer, &mut meta_len, b",\"schedule\":")?;
        for (key, entries) in [
            (b"{\"begun\":[".as_slice(), begun),
            (b"],\"to_come\":[", to_come),
        ] {
            put(writer, &mut meta_len, key)?;
            for (i, entry) in entries.iter().enumerate() {
                if i != 0 {
                    put(writer, &mut meta_len, b",")?;
                }
                let mtg_view::TurnPhase { phase, added } = entry;
                put(
                    writer,
                    &mut meta_len,
                    if *added {
                        b"{\"added\":true,\"phase\":"
                    } else {
                        b"{\"added\":false,\"phase\":"
                    },
                )?;
                put(writer, &mut meta_len, phase_json(*phase))?;
                put(writer, &mut meta_len, b"}")?;
            }
        }
        put(writer, &mut meta_len, b"]}")?;
        if !skips.is_empty() {
            put(writer, &mut meta_len, b",\"skips\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, skips)?;
        }
        put(writer, &mut meta_len, b",\"step\":")?;
        put(writer, &mut meta_len, step_json(*step))?;
        if !without.is_empty() {
            put(writer, &mut meta_len, b",\"without\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, without)?;
        }
        put(writer, &mut meta_len, b"},\"turn_owner\":")?;
        put_u64(writer, &mut meta_len, u64::from(turn_owner.0))?;
        put(writer, &mut meta_len, b",\"viewer\":")?;
        put_u64(writer, &mut meta_len, u64::from(viewer.0))?;
        if !votes.is_empty() {
            put(writer, &mut meta_len, b",\"votes\":")?;
            put_canonical(writer, &mut meta_len, &mut all_safe, votes)?;
        }
        put(writer, &mut meta_len, b"}")?;
        Ok((meta_len, all_safe))
    }
    fn metadata_len_direct(&self) -> usize {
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
            revealed_library_cards,
            revealed_face_down,
            setup,
            effects,
            random_outcomes,
            votes,
            emblems,
            combat,
            viewer,
            active,
            turn_owner,
            live_turn_order,
            commanders: _,
            players: _,
            objects: _,
            stack: _,
        } = body.as_ref();

        #[inline]
        fn u64_len(n: u64) -> usize {
            if n < 10 {
                1
            } else if n < 100 {
                2
            } else if n < 1_000 {
                3
            } else if n < 10_000 {
                4
            } else {
                (n.ilog10() as usize) + 1
            }
        }
        #[inline]
        fn opt_player_len(player: Option<PlayerId>) -> usize {
            match player {
                None => 4, // "null"
                Some(p) => u64_len(u64::from(p.0)),
            }
        }
        #[inline]
        fn players_len(list: &[PlayerId]) -> usize {
            let mut len = 2usize; // "[]"
            for (i, p) in list.iter().enumerate() {
                if i != 0 {
                    len += 1;
                }
                len += u64_len(u64::from(p.0));
            }
            len
        }
        #[inline]
        fn phase_len(phase: mtg_view::Phase) -> usize {
            match phase {
                mtg_view::Phase::Beginning => 11,      // "\"beginning\""
                mtg_view::Phase::PrecombatMain => 16,  // "\"precombat_main\""
                mtg_view::Phase::Combat => 8,          // "\"combat\""
                mtg_view::Phase::PostcombatMain => 17, // "\"postcombat_main\""
                mtg_view::Phase::Ending => 8,          // "\"ending\""
            }
        }
        #[inline]
        fn step_len(step: TurnStep) -> usize {
            match step {
                TurnStep::Untap => 7,
                TurnStep::Upkeep => 8,
                TurnStep::Draw => 6,
                TurnStep::PrecombatMain => 16,
                TurnStep::BeginningCombat => 18,
                TurnStep::DeclareAttackers => 19,
                TurnStep::DeclareBlockers => 18,
                TurnStep::FirstStrikeDamage => 21,
                TurnStep::CombatDamage => 15,
                TurnStep::EndCombat => 12,
                TurnStep::PostcombatMain => 17,
                TurnStep::End => 5,
                TurnStep::Cleanup => 9,
            }
        }

        // Fixed scaffolding (always-present keys, brackets, colons, commas, closing brace):
        // `{"active":` (10)
        // `,"combat":` (10)
        // `,"commanders":[]` (16)
        // `,"live_turn_order":` (19)
        // `,"objects":[]` (13)
        // `,"players":[]` (13)
        // `,"priority":` (12)
        // `,"stack":[]` (11)
        // `,"turn":{"lands_played":` (24)
        // `,"number":` (10)
        // `,"round":` (9)
        // `,"schedule":{"begun":[` (22)
        // `],"to_come":[` (13)
        // `]},"step":` (10)
        // `},"turn_owner":` (15)
        // `,"viewer":` (10)
        // `}` (1)
        // Total fixed = 218 bytes.
        let mut len = 218usize;
        len = len.saturating_add(opt_player_len(*active));
        if let Some(choosing) = choosing {
            len = len
                .saturating_add(12) // `,"choosing":`
                .saturating_add(payload_charge(choosing));
        }
        if combat.is_empty() {
            len = len.saturating_add(2); // `[]`
        } else {
            len = len.saturating_add(payload_charge(combat));
        }
        if !effects.is_empty() {
            len = len
                .saturating_add(11) // `,"effects":`
                .saturating_add(payload_charge(effects));
        }
        if !emblems.is_empty() {
            len = len
                .saturating_add(11) // `,"emblems":`
                .saturating_add(payload_charge(emblems));
        }
        if !known_library_positions.is_empty() {
            len = len
                .saturating_add(27) // `,"known_library_positions":`
                .saturating_add(payload_charge(known_library_positions));
        }
        if !known_searched_hand.is_empty() {
            len = len
                .saturating_add(23) // `,"known_searched_hand":`
                .saturating_add(payload_charge(known_searched_hand));
        }
        len = len.saturating_add(players_len(live_turn_order));
        if !passed.is_empty() {
            len = len
                .saturating_add(10) // `,"passed":`
                .saturating_add(players_len(passed));
        }
        len = len.saturating_add(opt_player_len(*priority));
        if !random_outcomes.is_empty() {
            len = len
                .saturating_add(19) // `,"random_outcomes":`
                .saturating_add(payload_charge(random_outcomes));
        }
        if !revealed_face_down.is_empty() {
            len = len
                .saturating_add(22) // `,"revealed_face_down":`
                .saturating_add(payload_charge(revealed_face_down));
        }
        if !revealed_library_cards.is_empty() {
            len = len
                .saturating_add(26) // `,"revealed_library_cards":`
                .saturating_add(payload_charge(revealed_library_cards));
        }
        if let Some(setup) = setup {
            len = len
                .saturating_add(9) // `,"setup":`
                .saturating_add(payload_charge(setup));
        }
        let VisibleTurn {
            number,
            round,
            step,
            lands_played,
            schedule: mtg_view::PhaseSchedule { begun, to_come },
            extra,
            day_night,
            coming,
            skips,
            without,
        } = &**turn;
        len = len
            .saturating_add(u64_len(u64::from(*lands_played)))
            .saturating_add(u64_len(*number))
            .saturating_add(u64_len(*round));
        if !coming.is_empty() {
            len = len
                .saturating_add(10) // `"coming":,`
                .saturating_add(payload_charge(coming));
        }
        if let Some(now) = day_night {
            len = len.saturating_add(day_night_field(*now).len());
        }
        if *extra {
            len = len.saturating_add(13); // `"extra":true,`
        }
        if !skips.is_empty() {
            len = len
                .saturating_add(9) // `,"skips":`
                .saturating_add(payload_charge(skips));
        }
        if !without.is_empty() {
            len = len
                .saturating_add(11) // `,"without":`
                .saturating_add(payload_charge(without));
        }
        for entries in [begun, to_come] {
            for (i, entry) in entries.iter().enumerate() {
                if i != 0 {
                    len = len.saturating_add(1);
                }
                // `{"added":true,"phase":` (22) or `{"added":false,"phase":` (23) + `}` (1)
                let prefix = if entry.added { 23 } else { 24 };
                len = len
                    .saturating_add(prefix)
                    .saturating_add(phase_len(entry.phase));
            }
        }
        len = len
            .saturating_add(step_len(*step))
            .saturating_add(u64_len(u64::from(turn_owner.0)))
            .saturating_add(u64_len(u64::from(viewer.0)));
        if !votes.is_empty() {
            len = len
                .saturating_add(9) // `,"votes":`
                .saturating_add(payload_charge(votes));
        }
        len
    }
    fn cached_metadata_len(&self) -> usize {
        *self.data.metadata_len.get_or_init(|| {
            let direct = self.metadata_len_direct();
            #[cfg(debug_assertions)]
            {
                struct Sink;
                impl Write for Sink {
                    #[inline]
                    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                        Ok(buf.len())
                    }
                    #[inline]
                    fn flush(&mut self) -> std::io::Result<()> {
                        Ok(())
                    }
                }
                let mut sink = Sink;
                if let Ok((streamed, _)) = self.stream_canonical(&mut sink, false) {
                    debug_assert_eq!(
                        direct, streamed,
                        "metadata_len_direct diverged from stream_canonical"
                    );
                }
            }
            direct
        })
    }
    pub fn write_canonical(&self, writer: &mut dyn Write) -> Result<(), String> {
        self.write_canonical_checked(writer).map(|_| ())
    }
    pub fn write_canonical_checked(&self, writer: &mut dyn Write) -> Result<bool, String> {
        #[cfg(debug_assertions)]
        if self.data.metadata_len.get().is_none() {
            let mut actual = Vec::with_capacity(256);
            self.stream_canonical(&mut actual, false)?;
            let mut skeleton = self.data.as_ref().clone();
            let body = Arc::make_mut(&mut skeleton.body);
            body.objects = Arc::new(SharedRows::new(vec![]));
            body.stack = StoredStack::default();
            body.players = Arc::new(SharedRows::new(vec![]));
            body.commanders = Arc::new(SharedCommanders::new(vec![]));
            let expected = canonical(&skeleton)?;
            debug_assert_eq!(
                actual,
                expected.as_bytes(),
                "direct canonical stream diverged from canonical skeleton"
            );
        }
        let (meta_len, all_safe) = self.stream_canonical(writer, true)?;
        let _ = self.data.metadata_len.set(meta_len);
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

#[derive(Debug)]
struct LenErr;

impl fmt::Display for LenErr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("payload charge error")
    }
}
impl std::error::Error for LenErr {}
impl serde::ser::Error for LenErr {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self
    }
}

#[inline]
fn json_str_len(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut len = bytes.len().saturating_add(2);
    for &b in bytes {
        if b < 0x20 {
            len = len.saturating_add(match b {
                b'\x08' | b'\x0c' | b'\n' | b'\r' | b'\t' => 1,
                _ => 5,
            });
        } else if b == b'"' || b == b'\\' {
            len = len.saturating_add(1);
        }
    }
    len
}

#[inline]
fn u64_dec_len(v: u64) -> usize {
    if v < 10 {
        1
    } else if v < 100 {
        2
    } else if v < 1_000 {
        3
    } else if v < 10_000 {
        4
    } else {
        (v.ilog10() + 1) as usize
    }
}

#[inline]
fn u128_dec_len(v: u128) -> usize {
    if v == 0 { 1 } else { (v.ilog10() + 1) as usize }
}

struct JsonLenSerializer {
    len: usize,
}

impl JsonLenSerializer {
    #[inline]
    fn add(&mut self, n: usize) {
        self.len = self.len.saturating_add(n);
    }
}

struct SeqLen<'a> {
    ser: &'a mut JsonLenSerializer,
    first: bool,
    closing: usize,
}

impl serde::ser::SerializeSeq for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        if !self.first {
            self.ser.add(1);
        }
        self.first = false;
        value.serialize(&mut *self.ser)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        self.ser.add(self.closing);
        Ok(())
    }
}

impl serde::ser::SerializeTuple for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl serde::ser::SerializeTupleStruct for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::end(self)
    }
}

impl serde::ser::SerializeTupleVariant for SeqLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::serialize_element(self, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeSeq::end(self)
    }
}

struct MapKeyLenSerializer<'a> {
    ser: &'a mut JsonLenSerializer,
}

impl Serializer for MapKeyLenSerializer<'_> {
    type Ok = ();
    type Error = LenErr;
    type SerializeSeq = serde::ser::Impossible<(), LenErr>;
    type SerializeTuple = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleVariant = serde::ser::Impossible<(), LenErr>;
    type SerializeMap = serde::ser::Impossible<(), LenErr>;
    type SerializeStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeStructVariant = serde::ser::Impossible<(), LenErr>;

    fn serialize_bool(self, v: bool) -> Result<(), LenErr> {
        self.ser.add(if v { 6 } else { 7 });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    fn serialize_i16(self, v: i16) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    fn serialize_i32(self, v: i32) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    fn serialize_i64(self, v: i64) -> Result<(), LenErr> {
        self.ser
            .add(2 + usize::from(v < 0) + u64_dec_len(v.unsigned_abs()));
        Ok(())
    }
    fn serialize_i128(self, v: i128) -> Result<(), LenErr> {
        self.ser
            .add(2 + usize::from(v < 0) + u128_dec_len(v.unsigned_abs()));
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(u64::from(v)));
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(u64::from(v)));
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(u64::from(v)));
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> Result<(), LenErr> {
        self.ser.add(2 + u64_dec_len(v));
        Ok(())
    }
    fn serialize_u128(self, v: u128) -> Result<(), LenErr> {
        self.ser.add(2 + u128_dec_len(v));
        Ok(())
    }
    fn serialize_f32(self, _v: f32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_f64(self, _v: f64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_char(self, v: char) -> Result<(), LenErr> {
        let mut buf = [0u8; 4];
        self.serialize_str(v.encode_utf8(&mut buf))
    }
    fn serialize_str(self, v: &str) -> Result<(), LenErr> {
        self.ser.add(json_str_len(v));
        Ok(())
    }
    fn serialize_bytes(self, _v: &[u8]) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_none(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), LenErr> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), LenErr> {
        self.ser.add(json_str_len(variant));
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, LenErr> {
        Err(LenErr)
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, LenErr> {
        Err(LenErr)
    }
    fn collect_str<T: ?Sized + fmt::Display>(self, value: &T) -> Result<(), LenErr> {
        struct FmtLen<'a>(&'a mut JsonLenSerializer);
        impl fmt::Write for FmtLen<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.0.add(json_str_len(s) - 2);
                Ok(())
            }
        }
        self.ser.add(2);
        fmt::Write::write_fmt(&mut FmtLen(self.ser), format_args!("{value}")).map_err(|_| LenErr)
    }
}

struct RawStrLenSerializer<'a> {
    ser: &'a mut JsonLenSerializer,
}

impl Serializer for RawStrLenSerializer<'_> {
    type Ok = ();
    type Error = LenErr;
    type SerializeSeq = serde::ser::Impossible<(), LenErr>;
    type SerializeTuple = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeTupleVariant = serde::ser::Impossible<(), LenErr>;
    type SerializeMap = serde::ser::Impossible<(), LenErr>;
    type SerializeStruct = serde::ser::Impossible<(), LenErr>;
    type SerializeStructVariant = serde::ser::Impossible<(), LenErr>;

    fn serialize_str(self, v: &str) -> Result<(), LenErr> {
        self.ser.add(v.len());
        Ok(())
    }
    fn serialize_bool(self, _: bool) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i8(self, _: i8) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i16(self, _: i16) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i32(self, _: i32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_i64(self, _: i64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u8(self, _: u8) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u16(self, _: u16) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u32(self, _: u32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_u64(self, _: u64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_f32(self, _: f32) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_f64(self, _: f64) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_char(self, _: char) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_none(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit(self) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: &T,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<(), LenErr> {
        Err(LenErr)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, LenErr> {
        Err(LenErr)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, LenErr> {
        Err(LenErr)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, LenErr> {
        Err(LenErr)
    }
}

struct MapLen<'a> {
    ser: &'a mut JsonLenSerializer,
    first: bool,
    closing: usize,
    raw_token: bool,
}

impl serde::ser::SerializeMap for MapLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), LenErr> {
        if !self.first {
            self.ser.add(1);
        }
        self.first = false;
        key.serialize(MapKeyLenSerializer {
            ser: &mut *self.ser,
        })
    }
    #[inline]
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), LenErr> {
        self.ser.add(1);
        value.serialize(&mut *self.ser)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        self.ser.add(self.closing);
        Ok(())
    }
}

impl serde::ser::SerializeStruct for MapLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        if self.raw_token {
            return value.serialize(RawStrLenSerializer {
                ser: &mut *self.ser,
            });
        }
        if !self.first {
            self.ser.add(1);
        }
        self.first = false;
        self.ser.add(json_str_len(key) + 1);
        value.serialize(&mut *self.ser)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        self.ser.add(self.closing);
        Ok(())
    }
}

impl serde::ser::SerializeStructVariant for MapLen<'_> {
    type Ok = ();
    type Error = LenErr;
    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        serde::ser::SerializeStruct::serialize_field(self, key, value)
    }
    #[inline]
    fn end(self) -> Result<(), LenErr> {
        serde::ser::SerializeStruct::end(self)
    }
}

impl<'a> Serializer for &'a mut JsonLenSerializer {
    type Ok = ();
    type Error = LenErr;
    type SerializeSeq = SeqLen<'a>;
    type SerializeTuple = SeqLen<'a>;
    type SerializeTupleStruct = SeqLen<'a>;
    type SerializeTupleVariant = SeqLen<'a>;
    type SerializeMap = MapLen<'a>;
    type SerializeStruct = MapLen<'a>;
    type SerializeStructVariant = MapLen<'a>;

    #[inline]
    fn serialize_bool(self, v: bool) -> Result<(), LenErr> {
        self.add(if v { 4 } else { 5 });
        Ok(())
    }
    #[inline]
    fn serialize_i8(self, v: i8) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    #[inline]
    fn serialize_i16(self, v: i16) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    #[inline]
    fn serialize_i32(self, v: i32) -> Result<(), LenErr> {
        self.serialize_i64(i64::from(v))
    }
    #[inline]
    fn serialize_i64(self, v: i64) -> Result<(), LenErr> {
        self.add(usize::from(v < 0) + u64_dec_len(v.unsigned_abs()));
        Ok(())
    }
    #[inline]
    fn serialize_i128(self, v: i128) -> Result<(), LenErr> {
        self.add(usize::from(v < 0) + u128_dec_len(v.unsigned_abs()));
        Ok(())
    }
    #[inline]
    fn serialize_u8(self, v: u8) -> Result<(), LenErr> {
        self.add(u64_dec_len(u64::from(v)));
        Ok(())
    }
    #[inline]
    fn serialize_u16(self, v: u16) -> Result<(), LenErr> {
        self.add(u64_dec_len(u64::from(v)));
        Ok(())
    }
    #[inline]
    fn serialize_u32(self, v: u32) -> Result<(), LenErr> {
        self.add(u64_dec_len(u64::from(v)));
        Ok(())
    }
    #[inline]
    fn serialize_u64(self, v: u64) -> Result<(), LenErr> {
        self.add(u64_dec_len(v));
        Ok(())
    }
    #[inline]
    fn serialize_u128(self, v: u128) -> Result<(), LenErr> {
        self.add(u128_dec_len(v));
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<(), LenErr> {
        let len = payload_charge_serde_json(&v);
        if len == usize::MAX {
            return Err(LenErr);
        }
        self.add(len);
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> Result<(), LenErr> {
        let len = payload_charge_serde_json(&v);
        if len == usize::MAX {
            return Err(LenErr);
        }
        self.add(len);
        Ok(())
    }
    #[inline]
    fn serialize_char(self, v: char) -> Result<(), LenErr> {
        let mut buf = [0u8; 4];
        self.serialize_str(v.encode_utf8(&mut buf))
    }
    #[inline]
    fn serialize_str(self, v: &str) -> Result<(), LenErr> {
        self.add(json_str_len(v));
        Ok(())
    }
    #[inline]
    fn serialize_bytes(self, v: &[u8]) -> Result<(), LenErr> {
        self.add(2);
        for (i, &b) in v.iter().enumerate() {
            if i != 0 {
                self.add(1);
            }
            self.add(u64_dec_len(u64::from(b)));
        }
        Ok(())
    }
    #[inline]
    fn serialize_none(self) -> Result<(), LenErr> {
        self.add(4);
        Ok(())
    }
    #[inline]
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), LenErr> {
        value.serialize(self)
    }
    #[inline]
    fn serialize_unit(self) -> Result<(), LenErr> {
        self.add(4);
        Ok(())
    }
    #[inline]
    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), LenErr> {
        self.add(4);
        Ok(())
    }
    #[inline]
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
    ) -> Result<(), LenErr> {
        self.add(json_str_len(variant));
        Ok(())
    }
    #[inline]
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        value.serialize(self)
    }
    #[inline]
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), LenErr> {
        self.add(1 + json_str_len(variant) + 1);
        value.serialize(&mut *self)?;
        self.add(1);
        Ok(())
    }
    #[inline]
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, LenErr> {
        self.add(1);
        Ok(SeqLen {
            ser: self,
            first: true,
            closing: 1,
        })
    }
    #[inline]
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, LenErr> {
        self.serialize_seq(None)
    }
    #[inline]
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, LenErr> {
        self.serialize_seq(None)
    }
    #[inline]
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, LenErr> {
        self.add(1 + json_str_len(variant) + 2);
        Ok(SeqLen {
            ser: self,
            first: true,
            closing: 2,
        })
    }
    #[inline]
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, LenErr> {
        self.add(1);
        Ok(MapLen {
            ser: self,
            first: true,
            closing: 1,
            raw_token: false,
        })
    }
    #[inline]
    fn serialize_struct(
        self,
        name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, LenErr> {
        if name == "$serde_json::private::Number" || name == "$serde_json::private::RawValue" {
            return Ok(MapLen {
                ser: self,
                first: true,
                closing: 0,
                raw_token: true,
            });
        }
        self.add(1);
        Ok(MapLen {
            ser: self,
            first: true,
            closing: 1,
            raw_token: false,
        })
    }
    #[inline]
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, LenErr> {
        self.add(1 + json_str_len(variant) + 2);
        Ok(MapLen {
            ser: self,
            first: true,
            closing: 2,
            raw_token: false,
        })
    }
    #[inline]
    fn collect_str<T: ?Sized + fmt::Display>(self, value: &T) -> Result<(), LenErr> {
        struct FmtLen<'a>(&'a mut JsonLenSerializer);
        impl fmt::Write for FmtLen<'_> {
            fn write_str(&mut self, s: &str) -> fmt::Result {
                self.0.add(json_str_len(s) - 2);
                Ok(())
            }
        }
        self.add(2);
        fmt::Write::write_fmt(&mut FmtLen(self), format_args!("{value}")).map_err(|_| LenErr)
    }
}

fn payload_charge_serde_json(value: &impl Serialize) -> usize {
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

// Canonical serialized length is a platform-independent policy unit, not RSS.
// Key sorting changes order but not encoded length; the direct length
// serializer counts the exact compact serde_json encoding without formatting
// or virtual I/O dispatch.
// Charge new retained content only. Allocator/memo warmth never selects a fault.
pub fn payload_charge(value: &impl Serialize) -> usize {
    let mut ser = JsonLenSerializer { len: 0 };
    let len = if value.serialize(&mut ser).is_err() {
        usize::MAX
    } else {
        ser.len
    };
    #[cfg(debug_assertions)]
    debug_assert_eq!(len, payload_charge_serde_json(value));
    len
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
    fn retention_charge(&self, previous: Option<&Self>) -> usize {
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

/// `VisibleTurn::day_night` as the canonical JSON has it.
fn day_night_field(now: mtg_contracts::kir::DayNight) -> &'static [u8] {
    match now {
        mtg_contracts::kir::DayNight::Day => b"\"day_night\":\"day\",",
        mtg_contracts::kir::DayNight::Night => b"\"day_night\":\"night\",",
    }
}
fn write_turn<W: Write>(out: &mut W, turn: &VisibleTurn) -> Result<(), String> {
    let VisibleTurn {
        number,
        round,
        step,
        lands_played,
        schedule: mtg_view::PhaseSchedule { begun, to_come },
        extra,
        day_night,
        coming,
        skips,
        without,
    } = turn;
    out.write_all(b"{").map_err(|e| e.to_string())?;
    if !coming.is_empty() {
        out.write_all(b"\"coming\":").map_err(|e| e.to_string())?;
        write_canonical_field(out, coming)?;
        out.write_all(b",").map_err(|e| e.to_string())?;
    }
    if let Some(now) = day_night {
        out.write_all(day_night_field(*now))
            .map_err(|e| e.to_string())?;
    }
    if *extra {
        out.write_all(b"\"extra\":true,")
            .map_err(|e| e.to_string())?;
    }
    write!(
        out,
        "\"lands_played\":{lands_played},\"number\":{number},\"round\":{round},\"schedule\":"
    )
    .map_err(|e| e.to_string())?;
    for (key, entries) in [("{\"begun\":[", begun), ("],\"to_come\":[", to_come)] {
        out.write_all(key.as_bytes()).map_err(|e| e.to_string())?;
        for (i, tp) in entries.iter().enumerate() {
            if i != 0 {
                out.write_all(b",").map_err(|e| e.to_string())?;
            }
            write!(out, "{{\"added\":{},\"phase\":", tp.added).map_err(|e| e.to_string())?;
            serde_json::to_writer(&mut *out, &tp.phase).map_err(|e| e.to_string())?;
            out.write_all(b"}").map_err(|e| e.to_string())?;
        }
    }
    out.write_all(b"]}").map_err(|e| e.to_string())?;
    if !skips.is_empty() {
        out.write_all(b",\"skips\":").map_err(|e| e.to_string())?;
        write_canonical_field(out, skips)?;
    }
    out.write_all(b",\"step\":").map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut *out, step).map_err(|e| e.to_string())?;
    if !without.is_empty() {
        out.write_all(b",\"without\":").map_err(|e| e.to_string())?;
        write_canonical_field(out, without)?;
    }
    out.write_all(b"}").map_err(|e| e.to_string())
}

fn write_canonical_field<W: Write, T: Serialize>(out: &mut W, value: &T) -> Result<(), String> {
    mtg_contracts::canonical_write(value, out)
}

/// Per-seat reusable `Observation` buffer that incrementally syncs from each
/// viewer's Arc-shared `StoredPermittedView`, avoiding full `VisibleObject`
/// clones on every decision in headless simulation.
#[derive(Default)]
pub struct PublicViewCache {
    seats: [Option<CachedSeatObservation>; 4],
}

struct CachedSeatObservation {
    stored: StoredPermittedView,
    observation: Observation,
}

impl PublicViewCache {
    pub(in crate::engine) fn update_seat(
        &mut self,
        viewer: PlayerId,
        stored: &StoredPermittedView,
        decision: Option<Decision<Viewer>>,
        decision_context: Option<DecisionContext>,
        observation_version: u32,
    ) -> &Observation {
        let slot = &mut self.seats[viewer.0 as usize];
        if slot.as_ref().is_some_and(|c| c.stored.viewer == viewer) {
            let cached = slot.as_mut().expect("checked above");
            stored.sync_public_view(&cached.stored, &mut cached.observation.view);
            cached.stored = stored.clone();
            cached.observation.combat_forecast.clear();
            cached.observation.decision = decision;
            cached.observation.decision_context = decision_context;
            cached.observation.observation_version = observation_version;
            return &cached.observation;
        }
        let inserted = slot.insert(CachedSeatObservation {
            stored: stored.clone(),
            observation: Observation {
                card_looks: Default::default(),
                combat_forecast: vec![],
                observation_version,
                decision_context,
                view: stored.to_public(),
                decision,
            },
        });
        &inserted.observation
    }
}

/// A viewer's committed observation backed by the engine's Arc-shared
/// `StoredPermittedView` and its cached per-row canonical JSON bytes.
/// Enables canonical serialization and same-turn view diffs without
/// materializing intermediate `serde_json::Value` trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommittedObservation {
    pub(in crate::engine) view: StoredPermittedView,
    /// `Observation::card_looks`, which only the host sets and writes out.
    pub card_looks: Arc<BTreeMap<ObjectHandle, String>>,
    pub combat_forecast: Vec<CombatForecast>,
    pub decision: Option<Decision<Viewer>>,
    pub decision_context: Option<DecisionContext>,
    pub observation_version: u32,
}

impl CommittedObservation {
    pub fn from_observation(observation: Observation) -> Self {
        Self {
            view: StoredPermittedView::from(observation.view),
            card_looks: Arc::new(observation.card_looks),
            combat_forecast: observation.combat_forecast,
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

    /// What a policy or the autopilot reads: no looks, so none can depend on one.
    pub fn to_observation(&self) -> Observation {
        Observation {
            card_looks: Default::default(),
            combat_forecast: self.combat_forecast.clone(),
            observation_version: self.observation_version,
            decision_context: self.decision_context.clone(),
            view: self.view.to_public(),
            decision: self.decision.clone(),
        }
    }

    /// Streams exact canonical lexical-key JSON for `Observation`.
    pub fn write_canonical<W: Write>(&self, writer: &mut W) -> Result<(), String> {
        writer.write_all(b"{").map_err(|e| e.to_string())?;
        if !self.card_looks.is_empty() {
            writer
                .write_all(br#""card_looks":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, &*self.card_looks)?;
            writer.write_all(b",").map_err(|e| e.to_string())?;
        }
        if !self.combat_forecast.is_empty() {
            writer
                .write_all(br#""combat_forecast":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, &self.combat_forecast)?;
            writer.write_all(b",").map_err(|e| e.to_string())?;
        }
        writer
            .write_all(br#""decision":"#)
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
        buf.push(b'{');
        if !self.card_looks.is_empty() {
            buf.extend_from_slice(br#""card_looks":"#);
            write_canonical_field(buf, &*self.card_looks)?;
            buf.push(b',');
        }
        if !self.combat_forecast.is_empty() {
            buf.extend_from_slice(br#""combat_forecast":"#);
            let start = buf.len();
            write_canonical_field(buf, &self.combat_forecast)?;
            all_safe &= json_integers_js_safe(&buf[start..]);
            buf.push(b',');
        }
        buf.extend_from_slice(br#""decision":"#);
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
        let looks_changed = previous.card_looks != self.card_looks;
        let looks_removed = looks_changed && self.card_looks.is_empty();
        let looks_set = looks_changed && !looks_removed;
        let forecast_changed = previous.combat_forecast != self.combat_forecast;
        let forecast_removed = forecast_changed && self.combat_forecast.is_empty();
        let forecast_set = forecast_changed && !forecast_removed;
        let decision_changed = previous.decision != self.decision;
        let ctx_removed = previous.decision_context.is_some() && self.decision_context.is_none();
        let ctx_set =
            self.decision_context.is_some() && previous.decision_context != self.decision_context;
        let version_changed = previous.observation_version != self.observation_version;
        if looks_set || forecast_set || decision_changed || ctx_set || version_changed {
            sep(writer, &mut wrote_section)?;
            writer.write_all(br#""set":{"#).map_err(|e| e.to_string())?;
            let mut first = true;
            if looks_set {
                first = false;
                writer
                    .write_all(br#""card_looks":"#)
                    .map_err(|e| e.to_string())?;
                write_canonical_field(writer, &*self.card_looks)?;
            }
            if forecast_set {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
                first = false;
                writer
                    .write_all(br#""combat_forecast":"#)
                    .map_err(|e| e.to_string())?;
                write_canonical_field(writer, &self.combat_forecast)?;
            }
            if decision_changed {
                if !first {
                    writer.write_all(b",").map_err(|e| e.to_string())?;
                }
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
        let mut removed = vec![];
        for (gone, key) in [
            (looks_removed, "card_looks"),
            (forecast_removed, "combat_forecast"),
            (ctx_removed, "decision_context"),
        ] {
            if gone {
                removed.push(key);
            }
        }
        if !removed.is_empty() {
            sep(writer, &mut wrote_section)?;
            writer
                .write_all(br#""remove":"#)
                .map_err(|e| e.to_string())?;
            write_canonical_field(writer, &removed)?;
        }

        // 2. Compare `objects` (keyed by unique handle).
        let p = previous.view.data.as_ref();
        let n = self.view.data.as_ref();
        let same_body = Arc::ptr_eq(&p.body, &n.body);
        let prev_objs = &p.body.objects;
        let next_objs = &n.body.objects;
        let mut keyed_objects = true;
        let mut changed_objs: Vec<&StoredObject> = Vec::new();
        let mut removed_objs: Vec<&super::StoredObjectHandle> = Vec::new();
        let mut reorder_objs = false;
        let mut objects_changed_unkeyed = false;
        if !same_body && !Arc::ptr_eq(prev_objs, next_objs) {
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

        // 3. `view_set` and `view_remove` over all StoredViewData/StoredViewBody fields in lexical order.
        let StoredViewData {
            choosing: n_choosing,
            turn: n_turn,
            priority: n_priority,
            passed: n_passed,
            body: n_body,
            metadata_len: _,
            standalone_charge: _,
        } = n;
        let StoredViewBody {
            active: n_active,
            combat: n_combat,
            commanders: n_commanders,
            effects: n_effects,
            emblems: n_emblems,
            known_library_positions: n_known_lib,
            known_searched_hand: n_known_hand,
            live_turn_order: n_live_order,
            objects: _,
            players: n_players,
            random_outcomes: n_random,
            revealed_face_down: n_rev_fd,
            revealed_library_cards: n_rev_lib,
            setup: n_setup,
            stack: n_stack,
            turn_owner: n_turn_owner,
            viewer: n_viewer,
            votes: n_votes,
        } = n_body.as_ref();
        let pb = p.body.as_ref();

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

        if !same_body && pb.active != *n_active {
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
        if !same_body && pb.combat != *n_combat {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "combat")?;
            if n_combat.is_empty() {
                writer.write_all(b"[]").map_err(|e| e.to_string())?;
            } else {
                write_canonical_field(writer, n_combat)?;
            }
        }
        if !same_body
            && !Arc::ptr_eq(&pb.commanders, n_commanders)
            && pb.commanders != *n_commanders
        {
            start_vs(
                writer,
                &mut wrote_section,
                &mut view_set_started,
                "commanders",
            )?;
            let (bytes, _) = n_commanders.bytes_and_safe()?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        if !same_body && pb.effects != *n_effects {
            if !n_effects.is_empty() {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "effects")?;
                write_canonical_field(writer, n_effects)?;
            } else {
                view_remove.push("effects");
            }
        }
        if !same_body && pb.emblems != *n_emblems {
            if !n_emblems.is_empty() {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "emblems")?;
                write_canonical_field(writer, n_emblems)?;
            } else {
                view_remove.push("emblems");
            }
        }
        if !same_body && pb.known_library_positions != *n_known_lib {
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
        if !same_body && pb.known_searched_hand != *n_known_hand {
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
        if !same_body && pb.live_turn_order != *n_live_order {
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
            let (bytes, _) = next_objs.bytes_and_safe()?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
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
        if !same_body && !Arc::ptr_eq(&pb.players, n_players) && pb.players != *n_players {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "players")?;
            writer.write_all(b"[").map_err(|e| e.to_string())?;
            let (bytes, _) = n_players.bytes_and_safe()?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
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
        if !same_body && pb.random_outcomes != *n_random {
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
        if !same_body && pb.revealed_face_down != *n_rev_fd {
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
        if !same_body && pb.revealed_library_cards != *n_rev_lib {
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
        if !same_body && pb.setup != *n_setup {
            if let Some(v) = n_setup {
                start_vs(writer, &mut wrote_section, &mut view_set_started, "setup")?;
                write_canonical_field(writer, v)?;
            } else {
                view_remove.push("setup");
            }
        }
        if !same_body && pb.stack != *n_stack {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "stack")?;
            writer.write_all(b"[").map_err(|e| e.to_string())?;
            n_stack.write_canonical(writer)?;
            writer.write_all(b"]").map_err(|e| e.to_string())?;
        }
        if p.turn != *n_turn {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "turn")?;
            write_turn(writer, n_turn)?;
        }
        if !same_body && pb.turn_owner != *n_turn_owner {
            start_vs(
                writer,
                &mut wrote_section,
                &mut view_set_started,
                "turn_owner",
            )?;
            write!(writer, "{}", n_turn_owner.0).map_err(|e| e.to_string())?;
        }
        if !same_body && pb.viewer != *n_viewer {
            start_vs(writer, &mut wrote_section, &mut view_set_started, "viewer")?;
            write!(writer, "{}", n_viewer.0).map_err(|e| e.to_string())?;
        }
        if !same_body && pb.votes != *n_votes {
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
