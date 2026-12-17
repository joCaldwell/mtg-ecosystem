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
    pub turn: TurnState,
    pub(in crate::engine) priority: Option<PlayerId>,
    pub(in crate::engine) passed: Vec<PlayerId>,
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
    turn: &'a TurnState,
    live_turn_order: &'a Vec<PlayerId>,
    commanders: &'a [VisibleCommander],
    priority: Option<PlayerId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    passed: &'a Vec<PlayerId>,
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
    turn: TurnState,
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
    Reused(Arc<SharedRows<StoredObject>>),
}
pub(in crate::engine) enum StoredPlayers {
    Fresh(Vec<StoredPlayer>),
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
                turn: flat.turn,
                priority: flat.priority,
                passed: flat.passed,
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
                turn,
                priority,
                passed,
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
        };
        let players = match (players, previous) {
            (StoredPlayers::Reused(shared), _) => shared,
            (StoredPlayers::Fresh(players), Some(old)) if old.players.rows == players => {
                old.data.body.players.clone()
            }
            (StoredPlayers::Fresh(players), _) => Arc::new(SharedRows::new(players)),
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
        Self {
            data: Arc::new(StoredViewData {
                choosing,
                turn,
                priority,
                passed,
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
        passed: &[PlayerId],
        turn: TurnState,
        choosing: Option<VisibleChoosing<super::StoredObjectHandle>>,
    ) -> Self {
        Self {
            data: Arc::new(StoredViewData {
                choosing,
                turn,
                priority,
                passed: passed.to_vec(),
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
            turn: turn.clone(),
            live_turn_order: live_turn_order.clone(),
            commanders: commanders.rows.clone(),
            priority: *priority,
            passed: passed.clone(),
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
        // TurnState fields in exact lexical order: lands_played, number, schedule, step.
        let TurnState {
            number,
            step,
            lands_played,
            schedule: mtg_view::PhaseSchedule { begun, to_come },
        } = turn;
        put(writer, &mut meta_len, b",\"turn\":{\"lands_played\":")?;
        put_u64(writer, &mut meta_len, u64::from(*lands_played))?;
        put(writer, &mut meta_len, b",\"number\":")?;
        put_u64(writer, &mut meta_len, *number)?;
        put(writer, &mut meta_len, b",\"schedule\":{\"begun\":[")?;
        for (i, entry) in begun.iter().enumerate() {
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
        put(writer, &mut meta_len, b"],\"to_come\":[")?;
        for (i, phase) in to_come.iter().enumerate() {
            if i != 0 {
                put(writer, &mut meta_len, b",")?;
            }
            put(writer, &mut meta_len, phase_json(*phase))?;
        }
        put(writer, &mut meta_len, b"]},\"step\":")?;
        put(writer, &mut meta_len, step_json(*step))?;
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
    fn cached_metadata_len(&self) -> usize {
        *self.data.metadata_len.get_or_init(|| {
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
            match self.stream_canonical(&mut sink, false) {
                Ok((len, _)) => len,
                Err(_) => {
                    let mut metadata = self.data.as_ref().clone();
                    let body = Arc::make_mut(&mut metadata.body);
                    body.objects = Arc::new(SharedRows::new(vec![]));
                    body.stack = StoredStack::default();
                    body.players = Arc::new(SharedRows::new(vec![]));
                    body.commanders = Arc::new(SharedCommanders::new(vec![]));
                    payload_charge(&metadata)
                }
            }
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
    if serde_json::to_writer(&mut count as &mut dyn Write, value).is_err() {
        return usize::MAX;
    }
    count.0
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
            write_turn_state(writer, n_turn)?;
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
