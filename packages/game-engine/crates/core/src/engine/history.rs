//! Append-only histories share immutable entries and chunks across staging/forks.
//! Their wire format remains an ordinary ordered JSON array.
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeSeq};
use std::{
    fmt,
    ops::{Index, IndexMut},
    sync::{Arc, OnceLock},
};

pub const CHUNK: usize = 32;

// The memo is derived from an immutable entry, never part of history's wire
// format/equality. Complete-entry memo helpers serve append-only audit arrays;
// retained views use row/metadata segments in StoredPermittedView and PermittedHistory.
// No cache is consulted by Serialize or ordinary iteration.
pub struct HistoryEntry<T> {
    value: T,
    pub canonical: OnceLock<Result<Box<[u8]>, String>>,
}
impl<T: Clone> Clone for HistoryEntry<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            canonical: OnceLock::new(),
        }
    }
}
testkit_fields! {
    pub struct History<T> {
        chunks: Arc<Vec<Arc<Vec<Arc<HistoryEntry<T>>>>>>,
        tail: Vec<Arc<HistoryEntry<T>>>,
        len: usize,
    }
}
impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            chunks: Arc::new(vec![]),
            tail: vec![],
            len: 0,
        }
    }
}
impl<T: Clone> Clone for History<T> {
    fn clone(&self) -> Self {
        Self {
            chunks: Arc::clone(&self.chunks),
            tail: self.tail.clone(),
            len: self.len,
        }
    }
}
impl<T> History<T> {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn push(&mut self, value: T) {
        self.tail.push(Arc::new(HistoryEntry {
            value,
            canonical: OnceLock::new(),
        }));
        self.len = self
            .len
            .checked_add(1)
            .expect("history address-space limit");
        if self.tail.len() == CHUNK {
            Arc::make_mut(&mut self.chunks).push(Arc::new(std::mem::take(&mut self.tail)));
        }
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn last(&self) -> Option<&T> {
        self.len.checked_sub(1).map(|i| &self[i])
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        (0..self.len).map(|i| &self[i])
    }
    /// Compare an imported transcript without materializing this shared log.
    pub(super) fn is_prefix_of(&self, other: &[T]) -> bool
    where
        T: PartialEq,
    {
        self.len <= other.len() && self.iter().zip(other).all(|(a, b)| a == b)
    }
    pub fn contains(&self, value: &T) -> bool
    where
        T: PartialEq,
    {
        self.iter().any(|v| v == value)
    }
}
impl<T> History<T> {
    fn entry(&self, index: usize) -> &HistoryEntry<T> {
        assert!(index < self.len);
        let chunk = index / CHUNK;
        if chunk < self.chunks.len() {
            &self.chunks[chunk][index % CHUNK]
        } else {
            &self.tail[index % CHUNK]
        }
    }
    /// Stream canonical JSON array bytes using each immutable entry's cached
    /// canonical representation.
    pub fn write_canonical(&self, writer: &mut dyn std::io::Write) -> Result<(), String>
    where
        T: Serialize,
    {
        writer.write_all(b"[").map_err(|e| e.to_string())?;
        for index in 0..self.len {
            if index != 0 {
                writer.write_all(b",").map_err(|e| e.to_string())?;
            }
            let entry = self.entry(index);
            let bytes = entry
                .canonical
                .get_or_init(|| {
                    mtg_contracts::canonical(&entry.value)
                        .map(|text| text.into_bytes().into_boxed_slice())
                })
                .as_deref()
                .map_err(Clone::clone)?;
            writer.write_all(bytes).map_err(|e| e.to_string())?;
        }
        writer.write_all(b"]").map_err(|e| e.to_string())
    }
    /// Memoize complete canonical bytes for an immutable typed entry. The
    /// private initializer must emit the generic canonical oracle's exact
    /// bytes. A warm hit skips it entirely, including its local accelerator.
    #[cfg(feature = "testkit")]
    pub(crate) fn canonical_entry_bytes_with(
        &self,
        index: usize,
        initialize: impl FnOnce(&T) -> Result<Box<[u8]>, String>,
    ) -> Result<&[u8], String> {
        let entry = self.entry(index);
        entry
            .canonical
            .get_or_init(|| initialize(&entry.value))
            .as_deref()
            .map_err(Clone::clone)
    }
    /// Independent generic oracle for initializer and invalidation tests.
    #[cfg(feature = "testkit")]
    pub(crate) fn canonical_entry_bytes(&self, index: usize) -> Result<&[u8], String>
    where
        T: Serialize,
    {
        self.canonical_entry_bytes_with(index, |value| {
            mtg_contracts::canonical(value).map(|text| text.into_bytes().into_boxed_slice())
        })
    }
}
impl<T> Index<usize> for History<T> {
    type Output = T;
    fn index(&self, index: usize) -> &T {
        &self.entry(index).value
    }
}
impl<T: Clone> IndexMut<usize> for History<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        assert!(index < self.len);
        let chunk = index / CHUNK;
        let entry = if chunk < self.chunks.len() {
            Arc::make_mut(
                &mut Arc::make_mut(&mut Arc::make_mut(&mut self.chunks)[chunk])[index % CHUNK],
            )
        } else {
            Arc::make_mut(&mut self.tail[index % CHUNK])
        };
        // Arc::make_mut clones a shared entry with an empty memo; unique warm
        // entries still require explicit invalidation BEFORE exposing &mut T.
        entry.canonical.take();
        &mut entry.value
    }
}
impl<T: Eq> Eq for History<T> {}

impl<T: Eq> History<T> {
    /// Identity is a sufficient equality proof only for reflexive entries.
    /// Keep the generic PartialEq implementation below unchanged: NaN and
    /// arbitrary PartialEq-only users must still use complete value comparison.
    /// Called only by private StoredHistory; memos never participate in Eq.
    pub(crate) fn eq_reflexive(&self, other: &Self) -> bool {
        fn entries_equal<T: Eq>(
            left: &[Arc<HistoryEntry<T>>],
            right: &[Arc<HistoryEntry<T>>],
        ) -> bool {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| Arc::ptr_eq(left, right) || left.value == right.value)
        }
        self.len == other.len
            && (Arc::ptr_eq(&self.chunks, &other.chunks)
                || (self.chunks.len() == other.chunks.len()
                    && self
                        .chunks
                        .iter()
                        .zip(other.chunks.iter())
                        .all(|(left, right)| {
                            Arc::ptr_eq(left, right) || entries_equal(left, right)
                        })))
            && entries_equal(&self.tail, &other.tail)
    }
}
impl<T: PartialEq> PartialEq for History<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl<T: fmt::Debug> fmt::Debug for History<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}
impl<T: Serialize> Serialize for History<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.len))?;
        for value in self.iter() {
            seq.serialize_element(value)?;
        }
        seq.end()
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for History<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Entries<T> {
            type Value = History<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("ordered history array")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut history = History::default();
                while let Some(value) = seq.next_element::<T>()? {
                    history.push(value);
                }
                Ok(history)
            }
        }
        deserializer.deserialize_seq(Entries(std::marker::PhantomData))
    }
}
