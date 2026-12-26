//! Internal retained observations. All public JSON values/order remain complete.
//! Sharing is previous-view-only, same-viewer, handle+full typed equality.
//!
//! Children:
//! - `canonical`: direct canonical JSON streaming and metadata byte-length measurement
//! - `charge`: zero-allocation JSON byte-length serializer (`payload_charge`)
//! - `observation`: `PublicViewCache`, `CommittedObservation`, and same-turn `ViewChanges` diffs
//! - `rows`: cached rows, persistent stack, shared row collections, and JS safe-integer scan
//! - `sync`: incremental in-place sync from stored views into live `PermittedView`
//! - `view`: stored view types, flat serde, conversion, sharing, and retention charge

use std::{
    fmt,
    ops::{Index, IndexMut},
};

use mtg_view::PermittedView;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{SeqAccess, Visitor},
};

use crate::engine::History;

mod canonical;
mod charge;
mod observation;
mod rows;
mod sync;
mod view;

pub use charge::{is_zero_charge, payload_charge};
pub use observation::{CommittedObservation, PublicViewCache};
pub(in crate::engine) use rows::StoredPlayer;
pub use rows::{
    Row, SharedCommanders, SharedRows, StoredObject, StoredRow, StoredStack, json_integers_js_safe,
};
pub(in crate::engine) use view::{StoredCommanders, StoredObjects, StoredPlayers};
pub use view::{StoredPermittedView, StoredViewBody, StoredViewData};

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
