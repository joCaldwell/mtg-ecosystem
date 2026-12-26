use super::*;
use super::{HandleId, stored_history::StoredPermittedView};
use mtg_contracts::kir::{LookAudience, Pred};

mod access;
mod dirty;
mod handles;
mod index;
mod knowledge;
mod object_core;
mod object_project;
mod publish_full;
mod stack;
mod view;

/// Domain separator for the per-viewer rolling SHA-256 view-history chain.
pub const VIEW_HISTORY_DOMAIN: &[u8] = b"mtg-view-history\0";

pub(super) use access::any_face_down_unseen;
use access::{LibraryTop, tops_for, visible_tops};
use dirty::{
    compute_board_clean, compute_dirty_cards, compute_player_clean, frame_clean,
    reuse_object_cores, stack_clean,
};
pub(in crate::engine) use handles::disclosed_object_handles;
pub(super) use index::ProjectionCache;
pub use index::ProjectionIndex;
use index::static_source_unchanged_for_others;
use knowledge::scoped;
pub use knowledge::{Knowledge, ObjectHandles, OpenDecklist, SearchContext, next_history_digest};
use object_core::{ObjectCore, ObjectCores, cached_object_core, visible_exile_permission};
use object_project::project_or_reuse_stored_object;
pub(in crate::engine) use object_project::reserve_battlefield_arrivals;
pub(in crate::engine) use stack::{
    AbilitySource, borrowing_key, key_source, stack_ability_source, stack_card,
};
pub(super) use stack::{event_reads, stack_identity};
use view::ViewReuse;
