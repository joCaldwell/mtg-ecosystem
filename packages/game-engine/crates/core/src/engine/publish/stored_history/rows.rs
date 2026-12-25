//! Cached row wrappers, persistent stack, shared row collections, and JS safe-integer scan.

use std::{
    fmt,
    io::Write,
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

use mtg_contracts::canonical;
use mtg_view::{StackHandle, VisibleCommander, VisibleObject, VisiblePlayer, VisibleStackEntry};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::charge::payload_charge;
use crate::engine::publish::{HandleId, StoredObjectHandle};

/// JavaScript `Number.MAX_SAFE_INTEGER` (2^53 - 1).
pub(super) const JS_MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;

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
pub type StoredObject = StoredRow<VisibleObject<HandleId<b'o'>, HandleId<b'e'>>>;
impl From<VisibleObject> for StoredObject {
    fn from(object: VisibleObject) -> Self {
        Self::new(object.map_handles(|h| HandleId::from(&h), |h| HandleId::from(&h)))
    }
}
pub(in crate::engine) type StoredPlayer = StoredRow<VisiblePlayer<StoredObjectHandle>>;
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
    pub(super) tail: Option<Arc<StackNode>>,
    pub(super) len: usize,
}
pub(super) type StackRow = VisibleStackEntry<HandleId<b's'>, StoredObjectHandle>;
pub(super) struct StackNode {
    pub(super) value: StackRow,
    previous: StoredStack,
    bytes: OnceLock<CachedBytes>,
    charge: OnceLock<usize>,
    prefix_charge: OnceLock<usize>,
}
impl StackNode {
    pub(super) fn row_charge(&self) -> usize {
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
    pub(super) fn rows(&self) -> Vec<&StackNode> {
        let mut rows = Vec::with_capacity(self.len);
        let mut next = self.tail.as_deref();
        while let Some(node) = next {
            rows.push(node);
            next = node.previous.tail.as_deref();
        }
        rows.reverse();
        rows
    }
    pub(super) fn from_rows(rows: Vec<StackRow>, previous: Option<&Self>) -> Self {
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
    pub(super) fn to_public(&self) -> Vec<VisibleStackEntry> {
        self.rows()
            .into_iter()
            .map(|n| n.value.clone().map_handles(|h| StackHandle::from(&h)))
            .collect()
    }
    #[cfg(any(debug_assertions, test, feature = "testkit"))]
    pub(super) fn matches_public(&self, rows: &[VisibleStackEntry]) -> bool {
        self.len == rows.len()
            && self
                .rows()
                .iter()
                .zip(rows)
                .all(|(n, r)| n.value == r.clone().map_handles(|h| HandleId::from(&h)))
    }
    pub(super) fn standalone_charge(&self) -> usize {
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
    pub(super) fn write_canonical_checked(&self, writer: &mut dyn Write) -> Result<bool, String> {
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
    pub(super) fn write_canonical(&self, writer: &mut dyn Write) -> Result<(), String> {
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
    pub(super) bytes: OnceLock<CachedBytes>,
    pub(super) charge: OnceLock<usize>,
}
impl<T> SharedRows<T> {
    pub(super) fn new(rows: Vec<T>) -> Self {
        Self {
            rows,
            bytes: OnceLock::new(),
            charge: OnceLock::new(),
        }
    }
    pub(super) fn new_with_charge(rows: Vec<T>, charge: usize) -> Self {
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
    pub(super) fn bytes_and_safe(&self) -> Result<(&[u8], bool), String> {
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
    pub(super) bytes: OnceLock<CachedBytes>,
    pub(super) charge: OnceLock<usize>,
}
impl SharedCommanders {
    pub(super) fn new(rows: Vec<VisibleCommander>) -> Self {
        Self {
            rows,
            bytes: OnceLock::new(),
            charge: OnceLock::new(),
        }
    }
    pub(super) fn bytes_and_safe(&self) -> Result<(&[u8], bool), String> {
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
