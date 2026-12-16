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
pub const OBJECT_CHUNK: usize = 32;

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

/// Chunks in ascending order of their first card index, without gaps for
/// unoccupied index ranges: physical cards are dense from zero and tokens are
/// dense from their own base, so both runs stay compact.
#[derive(Clone, Default)]
pub struct ObjectTable {
    chunks: Vec<(u32, Arc<Chunk>)>,
    len: usize,
}

fn slot(card: CardId) -> (u32, usize) {
    (card.0 / OBJECT_CHUNK as u32, card.0 as usize % OBJECT_CHUNK)
}

impl ObjectTable {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Position of the chunk numbered `chunk`, or where it would be inserted.
    fn position(&self, chunk: u32) -> Result<usize, usize> {
        // The run of physical cards starts at zero, so its chunk number is
        // its position.
        match self.chunks.get(chunk as usize) {
            Some((number, _)) if *number == chunk => Ok(chunk as usize),
            _ => self
                .chunks
                .binary_search_by_key(&chunk, |(number, _)| *number),
        }
    }
    pub fn get(&self, card: &CardId) -> Option<&Object> {
        let (chunk, offset) = slot(*card);
        self.chunks[self.position(chunk).ok()?].1.rows[offset].as_ref()
    }
    pub fn contains_key(&self, card: &CardId) -> bool {
        self.get(card).is_some()
    }
    /// Exclusive access to one row. Unshares that row's chunk only.
    pub fn get_mut(&mut self, card: &CardId) -> Option<&mut Object> {
        let (chunk, offset) = slot(*card);
        let position = self.position(chunk).ok()?;
        let chunk = &mut self.chunks[position].1;
        // An absent row must not unshare its chunk.
        chunk.rows[offset].as_ref()?;
        let chunk = Arc::make_mut(chunk);
        chunk.canonical.take();
        chunk.rows[offset].as_mut()
    }
    pub fn insert(&mut self, card: CardId, object: Object) -> Option<Object> {
        let (chunk, offset) = slot(card);
        let position = match self.position(chunk) {
            Ok(position) => position,
            Err(position) => {
                self.chunks
                    .insert(position, (chunk, Arc::new(Chunk::empty())));
                position
            }
        };
        let chunk = Arc::make_mut(&mut self.chunks[position].1);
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
        let chunk = &mut self.chunks[position].1;
        chunk.rows[offset].as_ref()?;
        let chunk = Arc::make_mut(chunk);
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
            chunks: &self.chunks,
            front,
            back: back.max(front),
        }
    }
    /// Rows in ascending `CardId` order.
    pub fn iter(&self) -> Iter<'_> {
        self.rows(0, self.chunks.len() * OBJECT_CHUNK)
    }
    pub fn keys(&self) -> Keys<'_> {
        Keys(self.iter())
    }
    pub fn values(&self) -> Values<'_> {
        Values(self.iter())
    }
    /// Exclusive access to every row. Unshares every occupied chunk.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Object> {
        self.chunks
            .iter_mut()
            .filter(|(_, chunk)| chunk.rows.iter().any(Option::is_some))
            .flat_map(|(_, chunk)| {
                let chunk = Arc::make_mut(chunk);
                chunk.canonical.take();
                chunk.rows.iter_mut().filter_map(Option::as_mut)
            })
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
            .partition_point(|(number, _)| u64::from(*number) < chunk);
        match self.chunks.get(position) {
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
        for (number, chunk) in &self.chunks {
            let old = before.position(*number).ok().map(|i| &before.chunks[i].1);
            if old.is_some_and(|old| Arc::ptr_eq(chunk, old)) {
                continue;
            }
            for (offset, row) in chunk.rows.iter().enumerate() {
                if row.as_ref() != old.and_then(|old| old.rows[offset].as_ref()) {
                    changed.insert(CardId(number * OBJECT_CHUNK as u32 + offset as u32));
                }
            }
        }
        for (number, old) in &before.chunks {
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
    pub(in crate::engine) fn write_canonical<W: Write>(
        &self,
        writer: &mut W,
    ) -> Result<(), String> {
        let mut entries: Vec<(&str, &[u8])> = Vec::with_capacity(self.len);
        for (number, chunk) in &self.chunks {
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
        self.chunks.len() == other.chunks.len()
            && self
                .chunks
                .iter()
                .zip(&other.chunks)
                .all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const CARDS: [u32; 10] = [
        0,
        1,
        31,
        32,
        33,
        399,
        9_999,
        1 << 31,
        (1 << 31) + 64,
        u32::MAX,
    ];

    fn obj(c: u32, inc: u32) -> Object {
        let s = format!(
            r#"{{"id":{{"card":{c},"incarnation":{inc}}},"controller":0,"default_controller":0,"zone":{{"zone":"exile"}},"tapped":false,"marked_damage":"0","loyalty_counters":"0","loyalty_used_turn":null,"attack_ready":false}}"#
        );
        serde_json::from_str(&s).unwrap()
    }
    fn check(t: &ObjectTable, m: &BTreeMap<CardId, Object>) {
        assert!(t.len() == m.len() && t.is_empty() == m.is_empty());
        assert_eq!(
            t.first_key_value(),
            m.first_key_value().map(|(c, o)| (*c, o))
        );
        assert!(
            t.iter().eq(m.iter().map(|(c, o)| (*c, o)))
                && t.iter().rev().eq(m.iter().rev().map(|(c, o)| (*c, o)))
        );
        assert!(t.keys().eq(m.keys().copied()) && t.values().eq(m.values()));
        for c in CARDS.into_iter().chain([2, 30, 34, 1 << 30]).map(CardId) {
            assert!(t.get(&c) == m.get(&c) && t.contains_key(&c) == m.contains_key(&c));
            for b in [
                (Bound::Included(c), Bound::Unbounded),
                (Bound::Excluded(c), Bound::Unbounded),
                (Bound::Unbounded, Bound::Included(c)),
                (Bound::Unbounded, Bound::Excluded(c)),
            ] {
                assert!(t.range(b).eq(m.range(b).map(|(k, o)| (*k, o))));
            }
        }
        let wire = serde_json::to_string(m).unwrap();
        assert!(
            serde_json::to_string(t).unwrap() == wire
                && &serde_json::from_str::<ObjectTable>(&wire).unwrap() == t
        );
    }

    #[test]
    fn object_table_matches_the_ordered_map_it_replaces() {
        let (mut t, mut m) = (ObjectTable::default(), BTreeMap::new());
        check(&t, &m);
        for (i, c) in CARDS.into_iter().rev().enumerate() {
            let r = obj(c, i as u32);
            assert_eq!(t.insert(CardId(c), r.clone()), m.insert(CardId(c), r));
        }
        assert_eq!(
            t.insert(CardId(32), obj(32, 77)),
            m.insert(CardId(32), obj(32, 77))
        );
        t.get_mut(&CardId(399)).unwrap().tapped = true;
        m.get_mut(&CardId(399)).unwrap().tapped = true;
        assert!(t.get_mut(&CardId(2)).is_none());
        t.values_mut().for_each(|r| r.attack_ready = true);
        m.values_mut().for_each(|r| r.attack_ready = true);
        check(&t, &m);
        for c in [0, 33, 1 << 31, u32::MAX, 5] {
            assert_eq!(t.remove(&CardId(c)), m.remove(&CardId(c)));
        }
        let moved = t.remove(&CardId(1)).unwrap();
        m.remove(&CardId(1));
        t.insert(CardId(99), moved.clone());
        m.insert(CardId(99), moved);
        check(&t, &m);
        t.clear();
        m.clear();
        check(&t, &m);
    }
}
