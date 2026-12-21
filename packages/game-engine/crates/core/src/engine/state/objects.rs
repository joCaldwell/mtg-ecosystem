//! The object table: one row per physical card, dense by `CardId`.
//!
//! Rows live in fixed chunks behind `Arc`, so a staged fork shares every
//! chunk and a write copies only the chunk it touches. A reader holding the
//! chunks of an earlier state can tell exactly which rows may have changed by
//! comparing chunk identities. The wire form, equality and iteration order
//! are those of the ordered `CardId -> Object` map this replaces.
use crate::engine::{CardId, Object};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{MapAccess, Visitor},
    ser::SerializeMap,
};
use std::{
    fmt,
    io::Write,
    ops::{Bound, Index, RangeBounds},
    sync::{Arc, OnceLock},
};

/// Rows per chunk. A write clones one chunk of this many rows.
pub const OBJECT_CHUNK: usize = 8;

type CanonicalEntry = (String, Box<[u8]>);
type CanonicalEntries = Result<Vec<CanonicalEntry>, String>;

struct Chunk {
    rows: [Option<Object>; OBJECT_CHUNK],
    /// Cached canonical `(card_id_str, canonical_object_json)` for each occupied
    /// row in this chunk. Reset when `Arc::make_mut` clones the chunk for a write.
    canonical: OnceLock<CanonicalEntries>,
}
impl Clone for Chunk {
    fn clone(&self) -> Self {
        Self {
            rows: self.rows.clone(),
            canonical: OnceLock::new(),
        }
    }
}
impl Chunk {
    fn empty() -> Self {
        Self {
            rows: std::array::from_fn(|_| None),
            canonical: OnceLock::new(),
        }
    }
    fn canonical_entries(&self, chunk_number: u32) -> Result<&[CanonicalEntry], String> {
        self.canonical
            .get_or_init(|| {
                let mut entries = Vec::new();
                for (offset, row) in self.rows.iter().enumerate() {
                    if let Some(object) = row {
                        let card = chunk_number * OBJECT_CHUNK as u32 + offset as u32;
                        let key = card.to_string();
                        let bytes = mtg_contracts::canonical(object)?
                            .into_bytes()
                            .into_boxed_slice();
                        entries.push((key, bytes));
                    }
                }
                Ok(entries)
            })
            .as_deref()
            .map_err(Clone::clone)
    }
}

#[derive(Default)]
struct ObjectChunks {
    list: Vec<(u32, Arc<Chunk>)>,
    battlefield: OnceLock<Arc<[CardId]>>,
    outside_libraries: OnceLock<Arc<[CardId]>>,
}
impl Clone for ObjectChunks {
    fn clone(&self) -> Self {
        Self {
            list: self.list.clone(),
            battlefield: OnceLock::new(),
            outside_libraries: OnceLock::new(),
        }
    }
}
impl ObjectChunks {
    #[inline]
    fn invalidate_zone_caches(&mut self) {
        self.battlefield.take();
        self.outside_libraries.take();
    }
}

/// Chunks in ascending order of their first card index, without gaps for
/// unoccupied index ranges: physical cards are dense from zero and tokens are
/// dense from their own base, so both runs stay compact.
#[derive(Clone, Default)]
pub struct ObjectTable {
    chunks: crate::engine::state::Shared<ObjectChunks>,
    len: usize,
}

#[inline]
fn slot(card: CardId) -> (u32, usize) {
    (card.0 / OBJECT_CHUNK as u32, card.0 as usize % OBJECT_CHUNK)
}

impl ObjectTable {
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Position of the chunk numbered `chunk`, or where it would be inserted.
    #[inline]
    fn position(&self, chunk: u32) -> Result<usize, usize> {
        // The run of physical cards starts at zero, so its chunk number is
        // its position.
        match self.chunks.list.get(chunk as usize) {
            Some((number, _)) if *number == chunk => Ok(chunk as usize),
            _ => self
                .chunks
                .list
                .binary_search_by_key(&chunk, |(number, _)| *number),
        }
    }
    #[inline]
    pub fn get(&self, card: &CardId) -> Option<&Object> {
        let (chunk, offset) = slot(*card);
        self.chunks.list[self.position(chunk).ok()?].1.rows[offset].as_ref()
    }
    #[inline]
    pub fn contains_key(&self, card: &CardId) -> bool {
        self.get(card).is_some()
    }
    /// Cards currently on the battlefield in ascending `CardId` order, cached
    /// per `ObjectTable` version so non-object mutations keep it warm.
    #[inline]
    pub(in crate::engine) fn battlefield_cards(&self) -> &[CardId] {
        self.chunks
            .battlefield
            .get_or_init(|| {
                let mut cards = Vec::with_capacity(32);
                for (number, chunk) in &self.chunks.list {
                    let base = number * OBJECT_CHUNK as u32;
                    for (offset, row) in chunk.rows.iter().enumerate() {
                        if let Some(o) = row
                            && o.zone == crate::engine::Zone::Battlefield
                        {
                            cards.push(CardId(base + offset as u32));
                        }
                    }
                }
                cards.into()
            })
            .as_ref()
    }
    /// Cards currently outside any library in ascending `CardId` order, cached
    /// per `ObjectTable` version.
    #[inline]
    pub(in crate::engine) fn outside_libraries(&self) -> &[CardId] {
        self.chunks
            .outside_libraries
            .get_or_init(|| {
                let mut cards = Vec::with_capacity(96);
                for (number, chunk) in &self.chunks.list {
                    let base = number * OBJECT_CHUNK as u32;
                    for (offset, row) in chunk.rows.iter().enumerate() {
                        if let Some(o) = row
                            && !matches!(o.zone, crate::engine::Zone::Library { .. })
                        {
                            cards.push(CardId(base + offset as u32));
                        }
                    }
                }
                cards.into()
            })
            .as_ref()
    }
    /// Exclusive access to one row. Unshares that row's chunk only.
    pub fn get_mut(&mut self, card: &CardId) -> Option<&mut Object> {
        let (chunk, offset) = slot(*card);
        let position = self.position(chunk).ok()?;
        // An absent row must not unshare the chunk table or chunk.
        self.chunks.list[position].1.rows[offset].as_ref()?;
        let chunks = &mut *self.chunks;
        chunks.invalidate_zone_caches();
        let chunk = Arc::make_mut(&mut chunks.list[position].1);
        chunk.canonical.take();
        chunk.rows[offset].as_mut()
    }
    pub fn insert(&mut self, card: CardId, object: Object) -> Option<Object> {
        let (chunk, offset) = slot(card);
        let position = match self.position(chunk) {
            Ok(position) => position,
            Err(position) => {
                self.chunks
                    .list
                    .insert(position, (chunk, Arc::new(Chunk::empty())));
                position
            }
        };
        let chunks = &mut *self.chunks;
        chunks.invalidate_zone_caches();
        let chunk = Arc::make_mut(&mut chunks.list[position].1);
        chunk.canonical.take();
        let previous = chunk.rows[offset].replace(object);
        if previous.is_none() {
            self.len += 1;
        }
        previous
    }
    pub fn remove(&mut self, card: &CardId) -> Option<Object> {
        let (chunk, offset) = slot(*card);
        let position = self.position(chunk).ok()?;
        self.chunks.list[position].1.rows[offset].as_ref()?;
        let chunks = &mut *self.chunks;
        chunks.invalidate_zone_caches();
        let chunk = Arc::make_mut(&mut chunks.list[position].1);
        chunk.canonical.take();
        let previous = chunk.rows[offset].take();
        self.len -= 1;
        previous
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    fn rows(&self, front: usize, back: usize) -> Iter<'_> {
        Iter {
            chunks: &self.chunks.list,
            front,
            back: back.max(front),
        }
    }
    /// Rows in ascending `CardId` order.
    pub fn iter(&self) -> Iter<'_> {
        self.rows(0, self.chunks.list.len() * OBJECT_CHUNK)
    }
    pub fn keys(&self) -> Keys<'_> {
        Keys(self.iter())
    }
    pub fn values(&self) -> Values<'_> {
        Values(self.iter())
    }
    /// Exclusive access to every row. Unshares every occupied chunk.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        let chunks = &mut *self.chunks;
        chunks.invalidate_zone_caches();
        chunks
            .list
            .iter_mut()
            .filter(|(_, chunk)| chunk.rows.iter().any(Option::is_some))
            .flat_map(|(_, chunk)| {
                let chunk = Arc::make_mut(chunk);
                chunk.canonical.take();
                chunk.rows.iter_mut().filter_map(Option::as_mut)
            })
    }
    /// Mutates only rows matching `pred`, scanning chunks read-only so
    /// untouched chunks (and the chunk table when nothing matches) stay shared.
    pub fn mutate_where(
        &mut self,
        mut pred: impl FnMut(&Object) -> bool,
        mut edit: impl FnMut(&mut Object),
    ) {
        let len = self.chunks.list.len();
        for idx in 0..len {
            let needs_edit = self.chunks.list[idx]
                .1
                .rows
                .iter()
                .any(|slot| slot.as_ref().is_some_and(&mut pred));
            if !needs_edit {
                continue;
            }
            let chunks = &mut *self.chunks;
            chunks.invalidate_zone_caches();
            let chunk = Arc::make_mut(&mut chunks.list[idx].1);
            chunk.canonical.take();
            for slot in &mut chunk.rows {
                if let Some(object) = slot.as_mut()
                    && pred(object)
                {
                    edit(object);
                }
            }
        }
    }
    pub fn first_key_value(&self) -> Option<(CardId, &Object)> {
        self.iter().next()
    }
    /// The cursor position of the first row whose card index is at least
    /// `index` (a 33-bit value, so one past the last card is representable).
    fn cursor(&self, index: u64) -> usize {
        let chunk = index / OBJECT_CHUNK as u64;
        let position = self
            .chunks
            .list
            .partition_point(|(number, _)| u64::from(*number) < chunk);
        match self.chunks.list.get(position) {
            Some((number, _)) if u64::from(*number) == chunk => {
                position * OBJECT_CHUNK + (index % OBJECT_CHUNK as u64) as usize
            }
            _ => position * OBJECT_CHUNK,
        }
    }
    /// Rows whose `CardId` lies in `range`, ascending.
    pub fn range(&self, range: impl RangeBounds<CardId>) -> Iter<'_> {
        let start = match range.start_bound() {
            Bound::Included(card) => u64::from(card.0),
            Bound::Excluded(card) => u64::from(card.0) + 1,
            Bound::Unbounded => 0,
        };
        let stop = match range.end_bound() {
            Bound::Included(card) => u64::from(card.0) + 1,
            Bound::Excluded(card) => u64::from(card.0),
            Bound::Unbounded => u64::from(u32::MAX) + 1,
        };
        self.rows(self.cursor(start), self.cursor(stop))
    }
    /// Changed card keys, including retired rows. Shared chunks require no row reads.
    pub(in crate::engine) fn changed_cards(
        &self,
        before: &Self,
    ) -> std::collections::BTreeSet<CardId> {
        let mut changed = std::collections::BTreeSet::new();
        if crate::engine::state::Shared::same(&self.chunks, &before.chunks) {
            return changed;
        }
        for (number, chunk) in self.chunks.list.iter() {
            let old = before
                .position(*number)
                .ok()
                .map(|i| &before.chunks.list[i].1);
            if old.is_some_and(|old| Arc::ptr_eq(chunk, old)) {
                continue;
            }
            for (offset, row) in chunk.rows.iter().enumerate() {
                if row.as_ref() != old.and_then(|old| old.rows[offset].as_ref()) {
                    changed.insert(CardId(number * OBJECT_CHUNK as u32 + offset as u32));
                }
            }
        }
        for (number, old) in before.chunks.list.iter() {
            if self.position(*number).is_err() {
                for (offset, row) in old.rows.iter().enumerate() {
                    if row.is_some() {
                        changed.insert(CardId(number * OBJECT_CHUNK as u32 + offset as u32));
                    }
                }
            }
        }
        changed
    }

    /// Streams canonical lexical-key JSON (`{"0":...,"1":...,"10":...}`) using
    /// per-chunk cached canonical bytes.
    pub(in crate::engine) fn write_canonical(&self, writer: &mut dyn Write) -> Result<(), String> {
        let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(self.len);
        for (number, chunk) in self.chunks.list.iter() {
            for (key, bytes) in chunk.canonical_entries(*number)? {
                entries.push((key.as_str(), bytes.as_ref()));
            }
        }
        entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
        writer.write_all(b"{").map_err(|e| e.to_string())?;
        for (index, (key, bytes)) in entries.into_iter().enumerate() {
            if index != 0 {
                writer.write_all(b",").map_err(|e| e.to_string())?;
            }
            writer.write_all(b"\"").map_err(|e| e.to_string())?;
            writer
                .write_all(key.as_bytes())
                .map_err(|e| e.to_string())?;
            writer.write_all(b"\":").map_err(|e| e.to_string())?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        writer.write_all(b"}").map_err(|e| e.to_string())
    }

    /// True when both tables share every chunk: no row can differ.
    pub fn shares_rows(&self, other: &Self) -> bool {
        crate::engine::state::Shared::same(&self.chunks, &other.chunks)
            || (self.chunks.list.len() == other.chunks.list.len()
                && self
                    .chunks
                    .list
                    .iter()
                    .zip(other.chunks.list.iter())
                    .all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1)))
    }
}

/// Occupied rows in ascending `CardId` order. A plain cursor with no
/// destructor, so a loop may return through `&mut` access to the game.
#[derive(Clone)]
pub struct Iter<'a> {
    chunks: &'a [(u32, Arc<Chunk>)],
    front: usize,
    back: usize,
}
impl<'a> Iter<'a> {
    fn row(&self, cursor: usize) -> Option<(CardId, &'a Object)> {
        let (number, chunk): &'a (u32, Arc<Chunk>) = &self.chunks[cursor / OBJECT_CHUNK];
        let offset = cursor % OBJECT_CHUNK;
        // Rows exist only at indices that came from a `CardId`.
        let card = CardId(number * OBJECT_CHUNK as u32 + offset as u32);
        Some((card, chunk.rows[offset].as_ref()?))
    }
}
impl<'a> Iterator for Iter<'a> {
    type Item = (CardId, &'a Object);
    fn next(&mut self) -> Option<Self::Item> {
        while self.front < self.back {
            let cursor = self.front;
            self.front += 1;
            if let Some(row) = self.row(cursor) {
                return Some(row);
            }
        }
        None
    }
}
impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        while self.front < self.back {
            self.back -= 1;
            if let Some(row) = self.row(self.back) {
                return Some(row);
            }
        }
        None
    }
}
#[derive(Clone)]
pub struct Keys<'a>(Iter<'a>);
impl Iterator for Keys<'_> {
    type Item = CardId;
    fn next(&mut self) -> Option<CardId> {
        self.0.next().map(|(card, _)| card)
    }
}
impl DoubleEndedIterator for Keys<'_> {
    fn next_back(&mut self) -> Option<CardId> {
        self.0.next_back().map(|(card, _)| card)
    }
}
#[derive(Clone)]
pub struct Values<'a>(Iter<'a>);
impl<'a> Iterator for Values<'a> {
    type Item = &'a Object;
    fn next(&mut self) -> Option<&'a Object> {
        self.0.next().map(|(_, object)| object)
    }
}
impl DoubleEndedIterator for Values<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.0.next_back().map(|(_, object)| object)
    }
}

impl Index<&CardId> for ObjectTable {
    type Output = Object;
    fn index(&self, card: &CardId) -> &Object {
        self.get(card).expect("no object row for this card")
    }
}

impl<'a> IntoIterator for &'a ObjectTable {
    type Item = (CardId, &'a Object);
    type IntoIter = Iter<'a>;
    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

impl FromIterator<(CardId, Object)> for ObjectTable {
    fn from_iter<I: IntoIterator<Item = (CardId, Object)>>(rows: I) -> Self {
        let mut table = Self::default();
        for (card, object) in rows {
            table.insert(card, object);
        }
        table
    }
}

impl PartialEq for ObjectTable {
    fn eq(&self, other: &Self) -> bool {
        // An emptied chunk is not a row: compare the occupied rows.
        self.len == other.len
            && (self.shares_rows(other)
                || self
                    .iter()
                    .zip(other.iter())
                    .all(|(a, b)| a.0 == b.0 && a.1 == b.1))
    }
}
impl Eq for ObjectTable {}

impl fmt::Debug for ObjectTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl Serialize for ObjectTable {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.len))?;
        for (card, object) in self.iter() {
            map.serialize_entry(&card, object)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for ObjectTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Rows;
        impl<'de> Visitor<'de> for Rows {
            type Value = ObjectTable;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map from card to object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ObjectTable, A::Error> {
                let mut table = ObjectTable::default();
                // As for the ordered map this replaces, a later duplicate key
                // replaces the earlier row.
                while let Some((card, object)) = map.next_entry::<CardId, Object>()? {
                    table.insert(card, object);
                }
                Ok(table)
            }
        }
        deserializer.deserialize_map(Rows)
    }
}
