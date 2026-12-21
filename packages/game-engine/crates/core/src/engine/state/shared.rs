//! Copy-on-write ownership of one state table.
//!
//! A staged fork shares the table. The first exclusive access copies it for
//! that fork alone, so a rule step pays only for the tables it writes. The
//! wire form and equality are the table's own; sharing is never observable.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    fmt,
    ops::{Deref, DerefMut},
    sync::Arc,
};

#[derive(Default)]
pub struct Shared<T>(Arc<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(value))
    }
    /// True when both handles are the same allocation: the tables are equal
    /// and neither has been written since they were shared.
    pub fn same(a: &Self, b: &Self) -> bool {
        Arc::ptr_eq(&a.0, &b.0)
    }
}
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}
impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}
impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T: Clone> DerefMut for Shared<T> {
    /// Exclusive access. Copies the table first if a fork still shares it.
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}
impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        // `Eq` tables are reflexive, so a shared allocation proves equality.
        Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}
impl<T: Eq> Eq for Shared<T> {}
impl<T: PartialEq> PartialEq<T> for Shared<T> {
    fn eq(&self, other: &T) -> bool {
        *self.0 == *other
    }
}
impl<T: fmt::Debug> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl<T: Serialize> Serialize for Shared<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.as_ref().serialize(serializer)
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Shared<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::deserialize(deserializer).map(Self::new)
    }
}
impl<'a, T> IntoIterator for &'a Shared<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        self.0.as_ref().into_iter()
    }
}
impl<'a, T: Clone> IntoIterator for &'a mut Shared<T>
where
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        Arc::make_mut(&mut self.0).into_iter()
    }
}
impl<A, T: FromIterator<A>> FromIterator<A> for Shared<T> {
    fn from_iter<I: IntoIterator<Item = A>>(items: I) -> Self {
        Self::new(T::from_iter(items))
    }
}

/// Inline storage for the four viewer slots without a per-clone heap `Vec`,
/// while preserving arbitrary lengths from untrusted snapshot deserialization
/// so `validate_state` reports the same invariant violations.
#[derive(Clone, Debug)]
pub enum ViewerSlots {
    Four([Shared<crate::engine::publish::visibility::Knowledge>; 4]),
    Other(Vec<Shared<crate::engine::publish::visibility::Knowledge>>),
}
impl ViewerSlots {
    pub fn four(slots: [Shared<crate::engine::publish::visibility::Knowledge>; 4]) -> Self {
        Self::Four(slots)
    }
}
impl Default for ViewerSlots {
    fn default() -> Self {
        Self::Other(Vec::new())
    }
}
impl Deref for ViewerSlots {
    type Target = [Shared<crate::engine::publish::visibility::Knowledge>];
    #[inline]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Four(slots) => slots,
            Self::Other(vec) => vec,
        }
    }
}
impl DerefMut for ViewerSlots {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Four(slots) => slots,
            Self::Other(vec) => vec,
        }
    }
}
impl PartialEq for ViewerSlots {
    fn eq(&self, other: &Self) -> bool {
        self.as_ref() == other.as_ref()
    }
}
impl Eq for ViewerSlots {}
impl AsRef<[Shared<crate::engine::publish::visibility::Knowledge>]> for ViewerSlots {
    #[inline]
    fn as_ref(&self) -> &[Shared<crate::engine::publish::visibility::Knowledge>] {
        self
    }
}
impl<'a> IntoIterator for &'a ViewerSlots {
    type Item = &'a Shared<crate::engine::publish::visibility::Knowledge>;
    type IntoIter = std::slice::Iter<'a, Shared<crate::engine::publish::visibility::Knowledge>>;
    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
impl<'a> IntoIterator for &'a mut ViewerSlots {
    type Item = &'a mut Shared<crate::engine::publish::visibility::Knowledge>;
    type IntoIter = std::slice::IterMut<'a, Shared<crate::engine::publish::visibility::Knowledge>>;
    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl Serialize for ViewerSlots {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_ref().serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for ViewerSlots {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let vec = Vec::<Shared<crate::engine::publish::visibility::Knowledge>>::deserialize(
            deserializer,
        )?;
        match <[Shared<crate::engine::publish::visibility::Knowledge>; 4]>::try_from(vec) {
            Ok(four) => Ok(Self::Four(four)),
            Err(vec) => Ok(Self::Other(vec)),
        }
    }
}

/// Inline storage for up to 4 `PlayerId`s (`passes` / `passed`), avoiding heap
/// allocations on priority passes and `StoredPermittedView::with_header` while
/// falling back to `Vec` if untrusted deserialization supplies more than 4.
#[derive(Clone, Debug)]
pub enum SmallPlayers {
    Inline {
        len: u8,
        items: [crate::engine::PlayerId; 4],
    },
    Heap(Vec<crate::engine::PlayerId>),
}
impl Default for SmallPlayers {
    #[inline]
    fn default() -> Self {
        Self::Inline {
            len: 0,
            items: [crate::engine::PlayerId(0); 4],
        }
    }
}
impl SmallPlayers {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Inline { len, .. } => *len == 0,
            Self::Heap(vec) => vec.is_empty(),
        }
    }
    #[inline]
    pub fn from_slice(slice: &[crate::engine::PlayerId]) -> Self {
        if slice.len() <= 4 {
            let mut items = [crate::engine::PlayerId(0); 4];
            items[..slice.len()].copy_from_slice(slice);
            Self::Inline {
                len: slice.len() as u8,
                items,
            }
        } else {
            Self::Heap(slice.to_vec())
        }
    }
    #[inline]
    pub fn push(&mut self, player: crate::engine::PlayerId) {
        match self {
            Self::Inline { len, items } => {
                if (*len as usize) < 4 {
                    items[*len as usize] = player;
                    *len += 1;
                } else {
                    let mut vec = Vec::with_capacity(5);
                    vec.extend_from_slice(items);
                    vec.push(player);
                    *self = Self::Heap(vec);
                }
            }
            Self::Heap(vec) => vec.push(player),
        }
    }
    #[inline]
    pub fn clear(&mut self) {
        match self {
            Self::Inline { len, .. } => *len = 0,
            Self::Heap(vec) => vec.clear(),
        }
    }
    #[inline]
    pub fn retain(&mut self, mut f: impl FnMut(&crate::engine::PlayerId) -> bool) {
        match self {
            Self::Inline { len, items } => {
                let mut write = 0usize;
                for read in 0..(*len as usize) {
                    if f(&items[read]) {
                        items[write] = items[read];
                        write += 1;
                    }
                }
                *len = write as u8;
            }
            Self::Heap(vec) => vec.retain(f),
        }
    }
    #[inline]
    pub fn to_vec(&self) -> Vec<crate::engine::PlayerId> {
        self.as_ref().to_vec()
    }
}
impl From<Vec<crate::engine::PlayerId>> for SmallPlayers {
    #[inline]
    fn from(vec: Vec<crate::engine::PlayerId>) -> Self {
        if vec.len() <= 4 {
            Self::from_slice(&vec)
        } else {
            Self::Heap(vec)
        }
    }
}
impl FromIterator<crate::engine::PlayerId> for SmallPlayers {
    fn from_iter<I: IntoIterator<Item = crate::engine::PlayerId>>(iter: I) -> Self {
        let mut out = Self::new();
        for item in iter {
            out.push(item);
        }
        out
    }
}
impl Deref for SmallPlayers {
    type Target = [crate::engine::PlayerId];
    #[inline]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Inline { len, items } => &items[..(*len as usize)],
            Self::Heap(vec) => vec,
        }
    }
}
impl DerefMut for SmallPlayers {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Inline { len, items } => &mut items[..(*len as usize)],
            Self::Heap(vec) => vec,
        }
    }
}
impl AsRef<[crate::engine::PlayerId]> for SmallPlayers {
    #[inline]
    fn as_ref(&self) -> &[crate::engine::PlayerId] {
        self
    }
}
impl PartialEq for SmallPlayers {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.as_ref() == other.as_ref()
    }
}
impl Eq for SmallPlayers {}
impl PartialEq<Vec<crate::engine::PlayerId>> for SmallPlayers {
    #[inline]
    fn eq(&self, other: &Vec<crate::engine::PlayerId>) -> bool {
        self.as_ref() == other.as_slice()
    }
}
impl PartialEq<[crate::engine::PlayerId]> for SmallPlayers {
    #[inline]
    fn eq(&self, other: &[crate::engine::PlayerId]) -> bool {
        self.as_ref() == other
    }
}
impl Serialize for SmallPlayers {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_ref().serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for SmallPlayers {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::<crate::engine::PlayerId>::deserialize(deserializer).map(Self::from)
    }
}
