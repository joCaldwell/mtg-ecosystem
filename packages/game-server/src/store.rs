//! Private single-writer durable ledger. No transport acknowledgment is emitted
//! here: callers publish/replace their candidate Game only after commit succeeds.
//!
//! - `commit`: batched and single-transaction durable writes, execution updates, and WAL commit paths.
//! - `format`: canonical durable-record formatting, execution-status JSON, and deferred record staging.
//! - `open`: private match-directory locking, SQLite schema setup, and bootstrap initialization.
//! - `read`: read-only SQLite queries for committed heads, publications, commands, records, and snapshots.
mod commit;
mod format;
mod open;
mod read;

pub(crate) use format::{
    PreparedCommandCommit, WorkerTransition, durable_record_bound_len, execution_status_json,
    initial_execution_status_json,
};
pub use read::head_record;
pub(crate) use read::{publication_kind, resume_publications};

use crate::file_lock::FileLock;
use crate::protocol::{
    CommandEnvelope, CommandExecutionStatus, Counter, ExecutionStatus, LimitStop, ResumeState,
    RulesResult, SubmissionResult,
};
use format::DeferredRecord;
use mtg_core::{Seating, Seats};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_RECORD_BYTES: usize = 131_072;
/// Commands taken and not yet processed: a decision and a concession at each
/// seat of the largest game.
pub(crate) const MAX_OUTSTANDING: usize = 2 * mtg_core::PlayerCount::MAX;
/// The match's saved start and its identities.
pub const MAX_BOOTSTRAP_BYTES: usize = crate::start::MAX_START_BYTES + MAX_RECORD_BYTES;
/// One seat's full view. A four-player board near turn 140 is ~64 KiB
/// (~420 bytes per object), so this leaves room for thousands of objects.
pub const MAX_VIEW_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_PUBLICATIONS_PER_SEAT: usize = 2;
/// A late four-player game's snapshot is well under 1 MiB; a larger one is
/// not stored and recovery replays from the previous one.
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Head {
    pub sequence: u64,
    pub boundary: u64,
    /// None inside a broker step: only a step's last record binds its digest.
    pub state_sha256: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DurableRecord {
    pub head: Head,
    pub before_boundary: u64,
    pub before_state_sha256: Option<String>,
    pub record: Value,
}
/// The newest state snapshot (`Game::snapshot`) at a step's last record, so
/// recovery replays only the records after it. `commands` counts each seat's
/// idempotency rows at that record.
pub struct Snapshot {
    pub sequence: u64,
    pub commands: Seats<u64>,
    pub body: String,
}
pub struct CommandCommit {
    pub seat: u8,
    pub request: CommandEnvelope,
    pub result: SubmissionResult,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionUpdate {
    pub seat: u8,
    pub command_id: String,
    pub status: CommandExecutionStatus,
}
pub struct Transition {
    pub expected: Head,
    pub next_boundary: u64,
    pub state_sha256: Option<String>,
    pub record: Value,
    pub command: Option<CommandCommit>,
    pub publications: Seats<Vec<crate::views::Encoded>>,
    pub execution_updates: Vec<ExecutionUpdate>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum CommitResult {
    Committed(Head),
    ExistingSubmission(SubmissionResult),
}

pub struct CommittedPublications {
    pub next: Counter,
    pub state: ResumeState,
    pub lifecycle: Option<ExecutionStatus>,
    pub stop: Option<LimitStop>,
    pub outcome: Option<RulesResult>,
}

/// Ready-only private pins. A read never creates a writer generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[doc(hidden)]
pub struct ReadDescriptor {
    pub generation: u64,
    pub bootstrap_sha256: String,
}

pub struct MatchStore {
    connection: Connection,
    seating: Seating,
    wal: std::path::PathBuf,
    /// Tracks whether SQLite `PRAGMA synchronous` is currently FULL (`true`) or NORMAL (`false`).
    sync_full: bool,
    /// Inside a batch, commits share one SQLite transaction and skip fsync;
    /// `end_batch` writes the deferred rows, commits and syncs once.
    batch: bool,
    unsynced: bool,
    /// Authoritative in-batch head and viewer cursors (validated once at `begin_batch`
    /// under `BEGIN IMMEDIATE` and flushed once in `end_batch`).
    batch_head: Option<Head>,
    batch_cursors: Seats<i64>,
    batch_cursors_dirty: Seats<bool>,
    /// Accepted commands inserted during the current batch whose execution status
    /// is still `Pending`, avoiding a SELECT+JSON decode on immediate consumption.
    batch_pending_commands: Vec<(u8, String)>,
    /// The batch's newest record, written by the next commit or, carrying the
    /// step's state digest, by `end_batch`.
    deferred: Option<DeferredRecord>,
    /// Each seat's newest publication of each kind in this batch, by cursor.
    latest: std::collections::BTreeMap<(u8, &'static str), (i64, crate::views::LatestPayload)>,
    // Drop the SQLite connection before releasing ownership.
    _owner_lock: FileLock,
    generation: u64,
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn hash_valid(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn integer(value: u64) -> Result<i64, String> {
    i64::try_from(value).map_err(|_| "durable sequence exhausted; resource pause required".into())
}
fn head(connection: &Connection) -> Result<Head, String> {
    connection
        .prepare_cached("SELECT sequence,boundary,state_sha FROM head WHERE singleton=1")
        .map_err(error)?
        .query_row([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(error)
        .and_then(|(sequence, boundary, state_sha256)| {
            Ok(Head {
                sequence: u64::try_from(sequence).map_err(error)?,
                boundary: boundary.parse::<u64>().map_err(error)?,
                state_sha256,
            })
        })
}
