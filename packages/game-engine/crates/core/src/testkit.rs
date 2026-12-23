//! Integration-test harness surface, enabled only by the non-default `testkit`
//! feature. Test-only crates (`crates/core/tests`, `crates/witness`) enable it;
//! production crates never do (`scripts/engine-structure-check.py`). It exposes
//! the engine namespace that in-source tests previously saw through
//! `use super::*`, so scenario and witness binaries build outside `--lib`.
//!
//! Child modules:
//! - `board`: frozen fixture catalogs and fresh private boards.
//! - `driver`: trusted-input decision driver and snapshot/journal recovery checks.
//! - `fixtures`: prebuilt four-seat scenario board configurations (`ScenarioConfig`).
//! - `game_api`: white-box `GameTestkit` forwarding trait for crate-private `Game` methods.
//! - `play`: composable game queries, action drivers, and turn/combat stepping.
//! - `scenario`: catalog preparation, witness scenario builders, and scoped harness hooks.
//! - `traits`: white-box forwarding traits for non-`Game` engine types.

use std::collections::BTreeMap;

pub use crate::engine::events::{FactKey, independent_footprints};
pub use crate::engine::history_query::HistoryContext;
pub use crate::engine::layers::types::apply_type_change;
pub use crate::engine::match_admission::BANNED_LISTS;
pub use crate::engine::publish::handles::{HYPOTHESIS, HandleId};
pub use crate::engine::search::projection::CopyOrigins;
pub use crate::engine::spell_copy::{
    AnnouncedTarget, freeze_spell_announcement, freeze_target_tuple, valid_target_tuple,
};
pub use crate::engine::state_digest::write_state;
pub use crate::engine::triggers::collect::BlockingChanges;
pub use crate::engine::triggers::{AttackDestination, DeclaredAttacker};
pub use crate::engine::*;
pub use crate::{build_id, formats, query};
pub use mtg_contracts::kir::{Amount, Context, EventPlayerRole, PlayerExpr, Ref, SetExpr, Verb};
pub use mtg_contracts::*;

mod board;
mod driver;
mod fixtures;
mod game_api;
mod play;
mod scenario;
mod traits;

pub use board::*;
pub use driver::{
    Driver, JournalCase, assert_recoverable, assert_recoverable_pending, assert_restorable,
    restore_snapshot,
};
pub use game_api::GameTestkit;
pub use play::*;
pub(crate) use scenario::sacrifice_replacement_subject;
pub use scenario::{
    PreparedCatalog, ValidatedDefinition, limit_stack, projection_timestamps, restored_object,
    turn_history, unadmitted_definition, with_fixture_entry_allowed, with_sacrifice_replacement,
    witness_scenario,
};
pub use traits::{
    BudgetTestkit, CommanderLedgerTestkit, HistoryTestkit, MatchRandomTestkit,
    PermittedHistoryTestkit, SnapshotVerifierTestkit, WorkTestkit,
};
