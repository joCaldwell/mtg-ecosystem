//! Private single-writer durable ledger. No transport acknowledgment is emitted
//! here: callers publish/replace their candidate Game only after commit succeeds.
use crate::codec::exact as strict_read;
use crate::file_lock::FileLock;
use crate::protocol::{
    CommandEnvelope, CommandExecution, CommandExecutionStatus, Counter, ExecutionStatus, LimitStop,
    Publication, RejectionReason, ResumeState, RulesResult, StreamEntry, SubmissionResult,
};
use mtg_contracts::{canonical, sha256};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    path::Path,
    time::Duration,
};

pub const MAX_RECORD_BYTES: usize = 131_072;
/// The match's saved start and its identities.
pub const MAX_BOOTSTRAP_BYTES: usize = crate::start::MAX_START_BYTES + MAX_RECORD_BYTES;
/// One seat's full view. A four-player board near turn 140 is ~64 KiB
/// (~420 bytes per object), so this leaves room for thousands of objects.
pub const MAX_VIEW_BYTES: usize = 6 * 1024 * 1024;
pub const MAX_PUBLICATIONS_PER_SEAT: usize = 2;
/// A late four-player game's snapshot is well under 1 MiB; a larger one is
/// not stored and recovery replays from the previous one.
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
const MAX_RECORD_PAGE: u32 = 128;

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
    pub commands: [u64; 4],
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
    pub publications: [Vec<crate::views::Encoded>; 4],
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

/// The committed head's worker record, from one caller-owned snapshot; None
/// before the first commit.
#[doc(hidden)]
pub fn head_record(connection: &Connection) -> Result<Option<Value>, String> {
    let sequence = head(connection)?.sequence;
    if sequence == 0 {
        return Ok(None);
    }
    let mut stmt = connection
        .prepare_cached("SELECT CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?2 THEN body ELSE NULL END FROM records WHERE sequence=?1")
        .map_err(error)?;
    let body: Option<String> = stmt
        .query_row(params![integer(sequence)?, MAX_RECORD_BYTES as i64], |r| {
            r.get(0)
        })
        .map_err(error)?;
    let durable: DurableRecord = strict_read(&body.ok_or("head record type or byte bound")?)?;
    Ok(Some(durable.record))
}

/// One seat's stored latest publication of each kind, ordered by cursor and
/// bounded in SQL before a corrupt body is materialized.
fn latest_entries(connection: &Connection, seat: u8) -> Result<(u64, Vec<StreamEntry>), String> {
    if seat >= 4 {
        return Err("invalid resume seat".into());
    }
    let head: i64 = connection
        .prepare_cached("SELECT cursor FROM viewer_heads WHERE seat=?1")
        .map_err(error)?
        .query_row([seat], |r| r.get(0))
        .map_err(error)?;
    let head = u64::try_from(head).map_err(error)?;
    let mut query = connection
        .prepare_cached("SELECT kind,cursor,CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?2 THEN body ELSE NULL END FROM latest WHERE seat=?1 ORDER BY cursor")
        .map_err(error)?;
    let rows = query
        .query_map(params![seat, MAX_VIEW_BYTES as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(error)?;
    let mut entries = vec![];
    for row in rows {
        let (kind, cursor, body) = row.map_err(error)?;
        let cursor = u64::try_from(cursor).map_err(error)?;
        if cursor == 0 || cursor > head {
            return Err("invalid resume publication".into());
        }
        let publication: Publication =
            strict_read(&body.ok_or("resume publication exceeds bound")?)?;
        if kind != publication_kind(&publication)
            || matches!(&publication, Publication::ViewReplaced { observation, .. } if observation.view.viewer.0 != seat)
        {
            return Err("invalid resume publication kind or viewer".into());
        }
        entries.push(StreamEntry {
            cursor: Counter::new(cursor),
            publication,
        });
    }
    Ok((head, entries))
}
pub(crate) fn publication_kind(publication: &Publication) -> &'static str {
    match publication {
        Publication::ViewReplaced { .. } => "view_replaced",
        Publication::ViewChanged { .. } => "view_changed",
        Publication::Lifecycle { .. } => "lifecycle",
        Publication::Outcome { .. } => "outcome",
    }
}

/// Assemble from one caller-owned snapshot; never open a second transaction.
pub(crate) fn resume_publications(
    connection: &Connection,
    seat: u8,
) -> Result<CommittedPublications, String> {
    let (head, entries) = latest_entries(connection, seat)?;
    let mut state = ResumeState::Pending;
    let (mut lifecycle, mut stop) = (None, None);
    let mut outcome = None;
    for entry in entries {
        match entry.publication {
            Publication::ViewReplaced { observation, .. } => {
                state = ResumeState::Available { observation }
            }
            Publication::Lifecycle { status, stop: told } => {
                (lifecycle, stop) = (Some(status), told);
            }
            Publication::Outcome { result } => outcome = Some(result),
            Publication::ViewChanged { .. } => return Err("resume row holds changes".into()),
        }
    }
    Ok(CommittedPublications {
        next: Counter::new(head),
        state,
        lifecycle,
        // The advance that ends a game also gets past its limit.
        stop: stop.filter(|_| outcome.is_none()),
        outcome,
    })
}

pub(crate) struct PreparedCommandCommit {
    pub seat: u8,
    pub command_id: String,
    pub request_json: String,
    pub result_json: String,
    pub initial_status_json: &'static str,
    pub accepted: bool,
}
pub(crate) struct WorkerTransition {
    pub expected: Head,
    pub next_boundary: u64,
    pub state_sha256: Option<String>,
    pub record_json: String,
    pub command: Option<PreparedCommandCommit>,
    pub publications: [Vec<crate::views::Encoded>; 4],
    pub execution_updates: Vec<ExecutionUpdate>,
}
pub(crate) fn execution_status_json(status: &CommandExecutionStatus) -> &'static str {
    let json = match status {
        CommandExecutionStatus::Pending => r#"{"status":"pending"}"#,
        CommandExecutionStatus::ConsumedByRules => r#"{"status":"consumed_by_rules"}"#,
        CommandExecutionStatus::DiscardedByDeparture => r#"{"status":"discarded_by_departure"}"#,
        CommandExecutionStatus::Cancelled => r#"{"status":"cancelled"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::StaleRevision,
        } => r#"{"reason":"stale_revision","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::InvalidResponse,
        } => r#"{"reason":"invalid_response","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::AlreadyFinished,
        } => r#"{"reason":"already_finished","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::ResourcePaused,
        } => r#"{"reason":"resource_paused","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::Cancelled,
        } => r#"{"reason":"cancelled","status":"rejected"}"#,
    };
    #[cfg(debug_assertions)]
    debug_assert_eq!(json, canonical(status).unwrap());
    json
}
pub(crate) fn initial_execution_status_json(result: &SubmissionResult) -> &'static str {
    match result {
        SubmissionResult::Accepted { .. } => r#"{"status":"pending"}"#,
        SubmissionResult::Rejected {
            reason: RejectionReason::Cancelled,
            ..
        } => r#"{"status":"cancelled"}"#,
        SubmissionResult::Rejected { reason, .. } => {
            execution_status_json(&CommandExecutionStatus::Rejected { reason: *reason })
        }
    }
}
pub(crate) fn format_durable_record(
    head: &Head,
    before_boundary: u64,
    before_state_sha256: Option<&str>,
    record_json: &str,
) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(record_json.len() + 256);
    out.push_str(r#"{"before_boundary":"#);
    let _ = write!(out, "{before_boundary}");
    out.push_str(r#","before_state_sha256":"#);
    match before_state_sha256 {
        Some(sha) => {
            out.push('"');
            out.push_str(sha);
            out.push('"');
        }
        None => out.push_str("null"),
    }
    out.push_str(r#","head":{"boundary":"#);
    let _ = write!(
        out,
        "{},\"sequence\":{},\"state_sha256\":",
        head.boundary, head.sequence
    );
    match head.state_sha256.as_deref() {
        Some(sha) => {
            out.push('"');
            out.push_str(sha);
            out.push('"');
        }
        None => out.push_str("null"),
    }
    out.push_str(r#"},"record":"#);
    out.push_str(record_json);
    out.push('}');
    #[cfg(debug_assertions)]
    {
        let expected = canonical(&DurableRecord {
            head: head.clone(),
            before_boundary,
            before_state_sha256: before_state_sha256.map(str::to_owned),
            record: serde_json::from_str(record_json).expect("valid worker record json"),
        })
        .expect("canonical durable record");
        debug_assert_eq!(out, expected);
    }
    out
}
pub(crate) fn durable_record_bound_len(
    sequence: u64,
    boundary: u64,
    before_boundary: u64,
    before_state_sha256: Option<&str>,
    record_json_len: usize,
) -> usize {
    fn digits(mut n: u64) -> usize {
        let mut count = 1;
        while n >= 10 {
            n /= 10;
            count += 1;
        }
        count
    }
    // `{"before_boundary":` (19) + digits(before_boundary)
    // `,"before_state_sha256":` (23) + (4 or 2 + len)
    // `,"head":{"boundary":` (20) + digits(boundary)
    // `,"sequence":` (12) + digits(sequence)
    // `,"state_sha256":"` + 64 + `"` (82)
    // `},"record":` (11) + record_json_len + `}` (1)
    let before_sha_len = match before_state_sha256 {
        Some(sha) => sha.len() + 2,
        None => 4,
    };
    19 + digits(before_boundary)
        + 23
        + before_sha_len
        + 20
        + digits(boundary)
        + 12
        + digits(sequence)
        + 82
        + 11
        + record_json_len
        + 1
}
enum DeferredRecord {
    Value(DurableRecord),
    Preformatted {
        head: Head,
        before_boundary: u64,
        before_state_sha256: Option<String>,
        record_json: String,
    },
}
impl DeferredRecord {
    fn head(&self) -> &Head {
        match self {
            Self::Value(record) => &record.head,
            Self::Preformatted { head, .. } => head,
        }
    }
    fn head_mut(&mut self) -> &mut Head {
        match self {
            Self::Value(record) => &mut record.head,
            Self::Preformatted { head, .. } => head,
        }
    }
    fn into_head(self) -> Head {
        match self {
            Self::Value(record) => record.head,
            Self::Preformatted { head, .. } => head,
        }
    }
    fn format_body(&self) -> Result<String, String> {
        match self {
            Self::Value(record) => canonical(record),
            Self::Preformatted {
                head,
                before_boundary,
                before_state_sha256,
                record_json,
            } => Ok(format_durable_record(
                head,
                *before_boundary,
                before_state_sha256.as_deref(),
                record_json,
            )),
        }
    }
}

pub struct MatchStore {
    connection: Connection,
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
    batch_cursors: [i64; 4],
    batch_cursors_dirty: [bool; 4],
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
fn lookup(
    connection: &Connection,
    seat: u8,
    id: &str,
    request: &str,
) -> Result<Option<SubmissionResult>, String> {
    let saved: Option<(String, String)> = connection
        .prepare_cached("SELECT request,result FROM commands WHERE seat=?1 AND command_id=?2")
        .map_err(error)?
        .query_row(params![seat, id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(error)?;
    match saved {
        None => Ok(None),
        Some((prior, result)) if prior == request => strict_read(&result).map(Some),
        Some(_) => Err("idempotency key reused with different command".into()),
    }
}
struct TransitionRows<'a> {
    generation: u64,
    expected: &'a Head,
    next: &'a Head,
    publications: [Vec<crate::views::Encoded>; 4],
    command: Option<PreparedCommandCommit>,
    execution_updates: Vec<ExecutionUpdate>,
}
type LatestRow = (u8, &'static str, i64, crate::views::LatestPayload);
fn insert_record_body(connection: &Connection, sequence: u64, body: &str) -> Result<(), String> {
    if body.len() > MAX_RECORD_BYTES {
        return Err("durable record exceeds bound".into());
    }
    connection
        .prepare_cached("INSERT INTO records VALUES(?1,?2)")
        .map_err(error)?
        .execute(params![integer(sequence)?, body])
        .map_err(error)?;
    Ok(())
}
fn insert_deferred(connection: &Connection, record: &DeferredRecord) -> Result<(), String> {
    let body = record.format_body()?;
    insert_record_body(connection, record.head().sequence, &body)
}
/// Only the latest publication of each kind stays durable; the worker pages
/// recent entries from memory.
fn write_latest(
    connection: &Connection,
    rows: impl IntoIterator<Item = LatestRow>,
) -> Result<(), String> {
    let mut stmt = connection
        .prepare_cached(
            "INSERT INTO latest VALUES(?1,?2,?3,?4) ON CONFLICT(seat,kind) DO UPDATE SET cursor=excluded.cursor,body=excluded.body",
        )
        .map_err(error)?;
    for (seat, kind, cursor, body) in rows {
        let rendered = body.render()?;
        stmt.execute(params![seat, kind, cursor, &*rendered])
            .map_err(error)?;
    }
    Ok(())
}
/// A batch's in-memory rows and its last record, bound to the step's digest,
/// plus that record's state snapshot when the caller took one.
fn write_batch_tail(
    connection: &Connection,
    cursors: [i64; 4],
    cursors_dirty: [bool; 4],
    latest: std::collections::BTreeMap<(u8, &'static str), (i64, crate::views::LatestPayload)>,
    deferred: Option<DeferredRecord>,
    state_sha256: Option<String>,
    snapshot: Option<String>,
) -> Result<Option<Head>, String> {
    if cursors_dirty.iter().any(|&dirty| dirty) {
        let mut stmt = connection
            .prepare_cached("UPDATE viewer_heads SET cursor=?2 WHERE seat=?1")
            .map_err(error)?;
        for (seat, (&cursor, &dirty)) in cursors.iter().zip(&cursors_dirty).enumerate() {
            if dirty {
                stmt.execute(params![seat as u8, cursor]).map_err(error)?;
            }
        }
    }
    write_latest(
        connection,
        latest
            .into_iter()
            .map(|((seat, kind), (cursor, page))| (seat, kind, cursor, page)),
    )?;
    let Some(mut record) = deferred else {
        return Ok(None);
    };
    if !state_sha256.as_deref().is_some_and(hash_valid) {
        return Err("batch end requires its state digest".into());
    }
    record.head_mut().state_sha256 = state_sha256;
    insert_deferred(connection, &record)?;
    if let Some(body) = snapshot.filter(|body| body.len() <= MAX_SNAPSHOT_BYTES) {
        let mut commands = [0_u64; 4];
        let mut count_stmt = connection
            .prepare_cached("SELECT COUNT(*) FROM commands WHERE seat=?1")
            .map_err(error)?;
        for (seat, count) in (0_u8..).zip(&mut commands) {
            *count = count_stmt
                .query_row([seat], |r| r.get::<_, i64>(0))
                .map_err(error)
                .and_then(|n| u64::try_from(n).map_err(error))?;
        }
        connection
            .prepare_cached(
                "INSERT INTO snapshot VALUES(1,?1,?2,?3) ON CONFLICT(singleton) DO UPDATE SET sequence=excluded.sequence,commands=excluded.commands,body=excluded.body",
            )
            .map_err(error)?
            .execute(params![
                integer(record.head().sequence)?,
                canonical(&commands)?,
                body
            ])
            .map_err(error)?;
    }
    let head = record.into_head();
    connection
        .prepare_cached("UPDATE head SET sequence=?1,boundary=?2,state_sha=?3 WHERE singleton=1")
        .map_err(error)?
        .execute(params![
            integer(head.sequence)?,
            head.boundary.to_string(),
            &head.state_sha256
        ])
        .map_err(error)?;
    Ok(Some(head))
}
fn apply_execution_updates(
    tx: &Connection,
    execution_updates: &[ExecutionUpdate],
    pending_in_batch: Option<&[(u8, String)]>,
) -> Result<Vec<usize>, String> {
    if execution_updates.len() > 4 {
        return Err("execution update bound".into());
    }
    let mut consumed = Vec::new();
    let mut updated = std::collections::BTreeSet::new();
    for update in execution_updates {
        if update.seat >= 4
            || !updated.insert((update.seat, update.command_id.clone()))
            || !matches!(
                update.status,
                CommandExecutionStatus::ConsumedByRules
                    | CommandExecutionStatus::DiscardedByDeparture
            )
        {
            return Err("invalid execution status update".into());
        }
        let batch_pos = pending_in_batch.and_then(|list| {
            list.iter()
                .position(|(seat, id)| *seat == update.seat && id == &update.command_id)
        });
        if let Some(pos) = batch_pos {
            consumed.push(pos);
        } else {
            let (current, submission): (String, String) = tx
                .prepare_cached(
                    "SELECT execution.status,commands.result FROM execution JOIN commands USING(seat,command_id) WHERE seat=?1 AND command_id=?2",
                )
                .map_err(error)?
                .query_row(params![update.seat, update.command_id], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .map_err(error)?;
            let accepted_fast = submission.len() == update.command_id.len() + 36
                && submission.starts_with(r#"{"command_id":""#)
                && submission.ends_with(r#"","status":"accepted"}"#)
                && &submission[15..15 + update.command_id.len()] == update.command_id.as_str();
            if !accepted_fast
                && !matches!(
                    strict_read::<SubmissionResult>(&submission)?,
                    SubmissionResult::Accepted { command_id } if command_id == update.command_id
                )
            {
                return Err("execution update requires matching immutable acceptance".into());
            }
            if current != r#"{"status":"pending"}"#
                && strict_read::<CommandExecutionStatus>(&current)?
                    != CommandExecutionStatus::Pending
            {
                return Err("execution disposition is already final".into());
            }
        }
        tx.prepare_cached("UPDATE execution SET status=?3 WHERE seat=?1 AND command_id=?2")
            .map_err(error)?
            .execute(params![
                update.seat,
                update.command_id,
                execution_status_json(&update.status)
            ])
            .map_err(error)?;
    }
    Ok(consumed)
}
fn insert_command_rows(tx: &Connection, cmd: &PreparedCommandCommit) -> Result<(), String> {
    tx.prepare_cached("INSERT INTO commands VALUES(?1,?2,?3,?4)")
        .map_err(error)?
        .execute(params![
            cmd.seat,
            cmd.command_id,
            cmd.request_json,
            cmd.result_json
        ])
        .map_err(error)?;
    tx.prepare_cached("INSERT INTO execution VALUES(?1,?2,?3)")
        .map_err(error)?
        .execute(params![cmd.seat, cmd.command_id, cmd.initial_status_json])
        .map_err(error)?;
    Ok(())
}
/// Every row of one non-batched transition except its record and latest publications.
fn write_transition(
    connection: &Connection,
    rows: TransitionRows<'_>,
) -> Result<Vec<LatestRow>, String> {
    let TransitionRows {
        generation,
        expected,
        next,
        publications,
        command,
        execution_updates,
    } = rows;
    let tx = connection;
    let mut latest = vec![];
    let persisted_generation: String = tx
        .prepare_cached("SELECT value FROM metadata WHERE key='generation'")
        .map_err(error)?
        .query_row([], |r| r.get(0))
        .map_err(error)?;
    if persisted_generation != generation.to_string() || head(tx)? != *expected {
        return Err("stale durable state or worker generation".into());
    }
    for (seat, publications) in publications.into_iter().enumerate() {
        let seat = u8::try_from(seat).map_err(error)?;
        if publications.len() > MAX_PUBLICATIONS_PER_SEAT {
            return Err("publication transition bound".into());
        }
        if publications.is_empty() {
            continue;
        }
        let mut cursor: i64 = tx
            .prepare_cached("SELECT cursor FROM viewer_heads WHERE seat=?1")
            .map_err(error)?
            .query_row([seat], |r| r.get(0))
            .map_err(error)?;
        for publication in publications {
            if publication.viewer.is_some_and(|viewer| viewer != seat) {
                return Err("projection viewer does not match private stream seat".into());
            }
            if publication.latest.len() > MAX_VIEW_BYTES {
                return Err("publication entry exceeds bound".into());
            }
            cursor = cursor.checked_add(1).ok_or("viewer cursor exhausted")?;
            latest.push((seat, publication.kind, cursor, publication.latest));
        }
        tx.prepare_cached("UPDATE viewer_heads SET cursor=?2 WHERE seat=?1")
            .map_err(error)?
            .execute(params![seat, cursor])
            .map_err(error)?;
    }
    if let Some(cmd) = &command {
        insert_command_rows(tx, cmd)?;
    }
    apply_execution_updates(tx, &execution_updates, None)?;
    tx.prepare_cached("UPDATE head SET sequence=?1,boundary=?2,state_sha=?3 WHERE singleton=1")
        .map_err(error)?
        .execute(params![
            integer(next.sequence)?,
            next.boundary.to_string(),
            next.state_sha256
        ])
        .map_err(error)?;
    Ok(latest)
}
impl MatchStore {
    pub fn open(directory: &Path, bootstrap: &Value, initial_sha256: &str) -> Result<Self, String> {
        if !hash_valid(initial_sha256) {
            return Err("invalid initial digest".into());
        }
        // This service's initial reference platform is Linux. A persistent file
        // lock is released by the OS after crash; the file is never unlinked.
        // https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            if let Err(e) = builder.create(directory)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(format!(
                    "pre-existing durable parent directory required: {e}"
                ));
            }
            if fs::metadata(directory).map_err(error)?.permissions().mode() & 0o077 != 0 {
                return Err("match storage directory must be private".into());
            }
        }
        #[cfg(not(unix))]
        {
            return Err("initial durable storage requires Unix private directory semantics".into());
        }
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let owner_lock = options.open(directory.join("owner.lock")).map_err(error)?;
        let owner_lock = FileLock::try_lock(owner_lock).map_err(|_| "match store already owned")?;
        // Precreate the main database privately before SQLite can create WAL/
        // SHM sidecars. Unix VFS robust_open/findCreateFileMode inherit the main
        // database mode; changing process-wide umask would race other threads.
        // https://sqlite.org/src/doc/trunk/src/os_unix.c
        let database_path = directory.join("match.sqlite3");
        let mut database_options = options.clone();
        database_options.create_new(true);
        // The directory sync after the bootstrap transaction persists its entry.
        match database_options.open(&database_path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(error(e)),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            let owner = fs::metadata(directory).map_err(error)?.uid();
            for name in [
                "match.sqlite3",
                "match.sqlite3-wal",
                "match.sqlite3-shm",
                "match.sqlite3-journal",
            ] {
                match fs::symlink_metadata(directory.join(name)) {
                    Ok(metadata)
                        if metadata.is_file()
                            && metadata.uid() == owner
                            && metadata.nlink() == 1
                            && metadata.permissions().mode() & 0o777 == 0o600 => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    _ => {
                        return Err(
                            "durable database files must be private, regular and host-owned".into(),
                        );
                    }
                }
            }
        }
        let mut connection = Connection::open(database_path).map_err(error)?;
        connection.set_prepared_statement_cache_capacity(64);
        connection
            .busy_timeout(Duration::from_millis(100))
            .map_err(error)?;
        // WAL with NORMAL: a commit is atomic and survives a process crash with
        // no fsync; `commit` syncs fully whenever the commit is observable.
        // https://www.sqlite.org/wal.html; https://www.sqlite.org/pragma.html#pragma_synchronous
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA max_page_count=262144; PRAGMA wal_autocheckpoint=1000;
CREATE TABLE IF NOT EXISTS metadata(key TEXT PRIMARY KEY,value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS head(singleton INTEGER PRIMARY KEY CHECK(singleton=1),sequence INTEGER NOT NULL,boundary TEXT NOT NULL,state_sha TEXT);
CREATE TABLE IF NOT EXISTS records(sequence INTEGER PRIMARY KEY,body TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS snapshot(singleton INTEGER PRIMARY KEY CHECK(singleton=1),sequence INTEGER NOT NULL,commands TEXT NOT NULL,body TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS commands(seat INTEGER NOT NULL CHECK(seat BETWEEN 0 AND 3),command_id TEXT NOT NULL,request TEXT NOT NULL,result TEXT NOT NULL,PRIMARY KEY(seat,command_id));
CREATE TABLE IF NOT EXISTS execution(seat INTEGER NOT NULL CHECK(seat BETWEEN 0 AND 3),command_id TEXT NOT NULL,status TEXT NOT NULL,PRIMARY KEY(seat,command_id),FOREIGN KEY(seat,command_id) REFERENCES commands(seat,command_id));
CREATE TABLE IF NOT EXISTS viewer_heads(seat INTEGER PRIMARY KEY CHECK(seat BETWEEN 0 AND 3),cursor INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS latest(seat INTEGER NOT NULL CHECK(seat BETWEEN 0 AND 3),kind TEXT NOT NULL CHECK(kind IN ('view_replaced','lifecycle','outcome')),cursor INTEGER NOT NULL,body TEXT NOT NULL,PRIMARY KEY(seat,kind));").map_err(error)?;
        // Existing stores may precede CHECK constraints or have been modified
        // externally. Validate the finite seat domain before generation changes.
        for table in ["commands", "execution", "viewer_heads", "latest"] {
            let invalid: bool = connection.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE typeof(seat) != 'integer' OR seat NOT BETWEEN 0 AND 3)"),
                [], |row| row.get(0),
            ).map_err(error)?;
            if invalid {
                return Err("durable row has invalid seat domain".into());
            }
        }
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .map_err(error)?;
        let sync: u32 = connection
            .pragma_query_value(None, "synchronous", |r| r.get(0))
            .map_err(error)?;
        if mode != "wal" || sync != 1 {
            return Err("durability pragmas did not take effect".into());
        }
        let bootstrap = canonical(&(1_u32, bootstrap, initial_sha256))?;
        if bootstrap.len() > MAX_BOOTSTRAP_BYTES {
            return Err("bootstrap exceeds bound".into());
        }
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT value FROM metadata WHERE key='bootstrap'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?;
        if previous.as_ref().is_some_and(|p| p != &bootstrap) {
            return Err("pinned private bootstrap mismatch".into());
        }
        tx.execute(
            "INSERT OR IGNORE INTO metadata(key,value) VALUES('bootstrap',?1)",
            [bootstrap],
        )
        .map_err(error)?;
        let prior: Option<String> = tx
            .query_row(
                "SELECT value FROM metadata WHERE key='generation'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(error)?;
        let generation = prior
            .map(|s| s.parse::<u64>().map_err(error))
            .transpose()?
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("generation exhausted")?;
        tx.execute("INSERT INTO metadata(key,value) VALUES('generation',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[generation.to_string()]).map_err(error)?;
        tx.execute(
            "INSERT OR IGNORE INTO head VALUES(1,0,'0',?1)",
            [initial_sha256],
        )
        .map_err(error)?;
        for seat in 0..4 {
            tx.execute("INSERT OR IGNORE INTO viewer_heads VALUES(?1,0)", [seat])
                .map_err(error)?;
        }
        tx.commit().map_err(error)?;
        // Persist directory entries; reopening restores any unsynced bootstrap rows.
        File::open(directory)
            .and_then(|f| f.sync_all())
            .map_err(error)?;
        // fsync(directory) persists its contents, not its name in the parent.
        // Parent must already exist; this API never creates unsynced ancestors.
        // https://man7.org/linux/man-pages/man2/fsync.2.html
        let parent = directory
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(error)?;
        Ok(Self {
            connection,
            wal: directory.join("match.sqlite3-wal"),
            sync_full: false,
            batch: false,
            unsynced: false,
            batch_head: None,
            batch_cursors: [0; 4],
            batch_cursors_dirty: [false; 4],
            batch_pending_commands: Vec::new(),
            deferred: None,
            latest: Default::default(),
            _owner_lock: owner_lock,
            generation,
        })
    }
    pub fn execution(&self, seat: u8, id: &str) -> Result<Option<CommandExecution>, String> {
        if seat >= 4 {
            return Err("invalid command seat".into());
        }
        let status: Option<String> = self
            .connection
            .prepare_cached("SELECT status FROM execution WHERE seat=?1 AND command_id=?2")
            .map_err(error)?
            .query_row(params![seat, id], |row| row.get(0))
            .optional()
            .map_err(error)?;
        status
            .map(|status| {
                strict_read(&status).map(|status| CommandExecution {
                    command_id: id.into(),
                    status,
                })
            })
            .transpose()
    }
    pub fn execution_count(&self, seat: u8) -> Result<u64, String> {
        if seat >= 4 {
            return Err("invalid command seat".into());
        }
        let count: i64 = self
            .connection
            .prepare_cached("SELECT COUNT(*) FROM execution WHERE seat=?1")
            .map_err(error)?
            .query_row([seat], |row| row.get(0))
            .map_err(error)?;
        u64::try_from(count).map_err(error)
    }
    pub fn command_count(&self, seat: u8) -> Result<u64, String> {
        if seat >= 4 {
            return Err("invalid command seat".into());
        }
        let count: i64 = self
            .connection
            .prepare_cached("SELECT COUNT(*) FROM commands WHERE seat=?1")
            .map_err(error)?
            .query_row([seat], |row| row.get(0))
            .map_err(error)?;
        u64::try_from(count).map_err(error)
    }
    pub fn viewer_cursor(&self, seat: u8) -> Result<u64, String> {
        if seat >= 4 {
            return Err("invalid viewer seat".into());
        }
        if self.batch {
            return u64::try_from(self.batch_cursors[usize::from(seat)]).map_err(error);
        }
        let cursor: i64 = self
            .connection
            .prepare_cached("SELECT cursor FROM viewer_heads WHERE seat=?1")
            .map_err(error)?
            .query_row([seat], |row| row.get(0))
            .map_err(error)?;
        u64::try_from(cursor).map_err(error)
    }
    /// Group commit: until `end_batch`, commits share one SQLite transaction
    /// (each in its own savepoint) and the latest rows stay in memory. No
    /// other connection sees them before `end_batch`; a crash drops the step.
    /// https://www.sqlite.org/lang_savepoint.html
    pub fn begin_batch(&mut self) -> Result<(), String> {
        if self.sync_full {
            self.connection
                .pragma_update(None, "synchronous", "NORMAL")
                .map_err(error)?;
            self.sync_full = false;
        }
        self.connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(error)?;
        let setup = (|| -> Result<(Head, [i64; 4]), String> {
            let persisted_generation: String = self
                .connection
                .prepare_cached("SELECT value FROM metadata WHERE key='generation'")
                .map_err(error)?
                .query_row([], |r| r.get(0))
                .map_err(error)?;
            if persisted_generation != self.generation.to_string() {
                return Err("stale durable state or worker generation".into());
            }
            let current_head = head(&self.connection)?;
            let mut cursors = [0_i64; 4];
            let mut stmt = self
                .connection
                .prepare_cached("SELECT cursor FROM viewer_heads WHERE seat=?1")
                .map_err(error)?;
            for (seat, slot) in cursors.iter_mut().enumerate() {
                *slot = stmt.query_row([seat as u8], |r| r.get(0)).map_err(error)?;
            }
            Ok((current_head, cursors))
        })();
        match setup {
            Ok((current_head, cursors)) => {
                self.batch_head = Some(current_head);
                self.batch_cursors = cursors;
                self.batch_cursors_dirty = [false; 4];
                self.batch_pending_commands.clear();
                self.batch = true;
                Ok(())
            }
            Err(reason) => {
                let _ = self.connection.execute_batch("ROLLBACK");
                Err(reason)
            }
        }
    }
    pub fn batching(&self) -> bool {
        self.batch
    }
    /// Writes the batch's deferred rows, binding `state_sha256` (the state
    /// after the batch's last commit) to its last record and `snapshot` (that
    /// state's snapshot, if taken) as the newest snapshot, commits, and syncs
    /// the WAL once if any commit was observable. Returns the new head when
    /// the batch committed anything. On error nothing of the batch persists.
    /// https://www.sqlite.org/wal.html: committed frames live in the WAL file.
    pub fn end_batch(
        &mut self,
        state_sha256: Option<String>,
        snapshot: Option<String>,
    ) -> Result<Option<Head>, String> {
        if !std::mem::take(&mut self.batch) {
            return Ok(None);
        }
        self.batch_head = None;
        let cursors = self.batch_cursors;
        let cursors_dirty = std::mem::take(&mut self.batch_cursors_dirty);
        self.batch_pending_commands.clear();
        let latest = std::mem::take(&mut self.latest);
        let deferred = self.deferred.take();
        let written = write_batch_tail(
            &self.connection,
            cursors,
            cursors_dirty,
            latest,
            deferred,
            state_sha256,
            snapshot,
        );
        let committed = written.and_then(|head| {
            self.connection
                .execute_batch("COMMIT")
                .map_err(error)
                .map(|()| head)
        });
        if committed.is_err() {
            let _ = self.connection.execute_batch("ROLLBACK");
            self.unsynced = false;
            return committed;
        }
        if std::mem::take(&mut self.unsynced) {
            File::open(&self.wal)
                .and_then(|file| file.sync_data())
                .map_err(error)?;
        }
        committed
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn head(&self) -> Result<Head, String> {
        if self.batch
            && let Some(head) = &self.batch_head
        {
            return Ok(head.clone());
        }
        head(&self.connection)
    }
    pub fn existing_submission(
        &self,
        seat: u8,
        request: &CommandEnvelope,
    ) -> Result<Option<SubmissionResult>, String> {
        self.existing_submission_canonical(seat, &request.command_id, &canonical(request)?)
    }
    pub(crate) fn existing_submission_canonical(
        &self,
        seat: u8,
        command_id: &str,
        request_json: &str,
    ) -> Result<Option<SubmissionResult>, String> {
        if seat >= 4 {
            return Err("invalid seat".into());
        }
        lookup(&self.connection, seat, command_id, request_json)
    }
    pub(crate) fn commit_worker(
        &mut self,
        generation: u64,
        transition: WorkerTransition,
    ) -> Result<CommitResult, String> {
        let WorkerTransition {
            expected,
            next_boundary,
            state_sha256,
            record_json,
            command,
            publications,
            execution_updates,
        } = transition;
        if generation != self.generation {
            return Err("stale worker generation".into());
        }
        if !state_sha256.as_deref().map_or(self.batch, hash_valid)
            || next_boundary < expected.boundary
        {
            return Err("invalid durable boundary".into());
        }
        let sequence = expected
            .sequence
            .checked_add(1)
            .ok_or("durable sequence exhausted")?;
        let next = Head {
            sequence,
            boundary: next_boundary,
            state_sha256,
        };
        let record = DeferredRecord::Preformatted {
            head: next.clone(),
            before_boundary: expected.boundary,
            before_state_sha256: expected.state_sha256.clone(),
            record_json,
        };
        self.commit_prepared(
            generation,
            &expected,
            next,
            record,
            command,
            publications,
            execution_updates,
        )
    }
    pub fn commit(
        &mut self,
        generation: u64,
        transition: Transition,
    ) -> Result<CommitResult, String> {
        if generation != self.generation {
            return Err("stale worker generation".into());
        }
        // Outside a batch every record binds its after-state digest.
        if !transition
            .state_sha256
            .as_deref()
            .map_or(self.batch, hash_valid)
            || transition.next_boundary < transition.expected.boundary
        {
            return Err("invalid durable boundary".into());
        }
        let command = match transition.command {
            Some(command) => {
                if command.seat >= 4 {
                    return Err("invalid command seat".into());
                }
                let id = match &command.result {
                    SubmissionResult::Accepted { command_id }
                    | SubmissionResult::Rejected { command_id, .. } => command_id,
                };
                if id != &command.request.command_id {
                    return Err("submission ID mismatch".into());
                }
                let request_json = canonical(&command.request)?;
                if let Some(result) = self.existing_submission_canonical(
                    command.seat,
                    &command.request.command_id,
                    &request_json,
                )? {
                    return Ok(CommitResult::ExistingSubmission(result));
                }
                let result_json = canonical(&command.result)?;
                let initial_status_json = initial_execution_status_json(&command.result);
                let accepted = matches!(command.result, SubmissionResult::Accepted { .. });
                Some(PreparedCommandCommit {
                    seat: command.seat,
                    command_id: command.request.command_id,
                    request_json,
                    result_json,
                    initial_status_json,
                    accepted,
                })
            }
            None => None,
        };
        let sequence = transition
            .expected
            .sequence
            .checked_add(1)
            .ok_or("durable sequence exhausted")?;
        let next = Head {
            sequence,
            boundary: transition.next_boundary,
            state_sha256: transition.state_sha256,
        };
        let record = DeferredRecord::Value(DurableRecord {
            head: next.clone(),
            before_boundary: transition.expected.boundary,
            before_state_sha256: transition.expected.state_sha256.clone(),
            record: transition.record,
        });
        self.commit_prepared(
            generation,
            &transition.expected,
            next,
            record,
            command,
            transition.publications,
            transition.execution_updates,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn commit_prepared(
        &mut self,
        generation: u64,
        expected: &Head,
        next: Head,
        record: DeferredRecord,
        command: Option<PreparedCommandCommit>,
        publications: [Vec<crate::views::Encoded>; 4],
        execution_updates: Vec<ExecutionUpdate>,
    ) -> Result<CommitResult, String> {
        // A commit anyone can observe (a command result, an execution status or
        // a publication) syncs fully before it is visible, so power loss never
        // takes back what a client saw. A silent rules step stays NORMAL; the
        // next observable commit syncs it too.
        let observable = command.is_some()
            || !execution_updates.is_empty()
            || publications.iter().any(|row| !row.is_empty());
        if self.batch {
            if self.batch_head.as_ref() != Some(expected) {
                return Err("stale durable state or worker generation".into());
            }
            let mut new_cursors = self.batch_cursors;
            let mut new_dirty = self.batch_cursors_dirty;
            let mut latest = Vec::new();
            for (seat, rows) in publications.into_iter().enumerate() {
                let seat_u8 = u8::try_from(seat).map_err(error)?;
                if rows.len() > MAX_PUBLICATIONS_PER_SEAT {
                    return Err("publication transition bound".into());
                }
                if rows.is_empty() {
                    continue;
                }
                let mut cursor = new_cursors[seat];
                for publication in rows {
                    if publication.viewer.is_some_and(|viewer| viewer != seat_u8) {
                        return Err("projection viewer does not match private stream seat".into());
                    }
                    if publication.latest.len() > MAX_VIEW_BYTES {
                        return Err("publication entry exceeds bound".into());
                    }
                    cursor = cursor.checked_add(1).ok_or("viewer cursor exhausted")?;
                    latest.push((seat_u8, publication.kind, cursor, publication.latest));
                }
                new_cursors[seat] = cursor;
                new_dirty[seat] = true;
            }
            // The previous deferred record is written now, without a digest;
            // this one waits for the next commit or `end_batch`.
            let savepoint = self.connection.savepoint().map_err(error)?;
            if let Some(previous) = &self.deferred {
                insert_deferred(&savepoint, previous)?;
            }
            if let Some(cmd) = &command {
                insert_command_rows(&savepoint, cmd)?;
            }
            let consumed = apply_execution_updates(
                &savepoint,
                &execution_updates,
                Some(&self.batch_pending_commands),
            )?;
            savepoint.commit().map_err(error)?;
            self.batch_head = Some(next.clone());
            self.batch_cursors = new_cursors;
            self.batch_cursors_dirty = new_dirty;
            if !consumed.is_empty() {
                let mut indices = consumed;
                indices.sort_unstable();
                for idx in indices.into_iter().rev() {
                    self.batch_pending_commands.swap_remove(idx);
                }
            }
            if let Some(cmd) = command
                && cmd.accepted
            {
                self.batch_pending_commands.push((cmd.seat, cmd.command_id));
            }
            self.unsynced |= observable;
            self.deferred = Some(record);
            for (seat, kind, cursor, page) in latest {
                self.latest.insert((seat, kind), (cursor, page));
            }
        } else {
            if observable != self.sync_full {
                self.connection
                    .pragma_update(
                        None,
                        "synchronous",
                        if observable { "FULL" } else { "NORMAL" },
                    )
                    .map_err(error)?;
                self.sync_full = observable;
            }
            let parts = TransitionRows {
                generation,
                expected,
                next: &next,
                publications,
                command,
                execution_updates,
            };
            let tx = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(error)?;
            insert_deferred(&tx, &record)?;
            let latest = write_transition(&tx, parts)?;
            write_latest(&tx, latest)?;
            tx.commit().map_err(error)?;
        }
        Ok(CommitResult::Committed(next))
    }
    /// This seat's committed cursor and latest publication of each kind.
    pub fn latest_entries(&self, seat: u8) -> Result<(u64, Vec<StreamEntry>), String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let result = latest_entries(&tx, seat)?;
        tx.commit().map_err(error)?;
        Ok(result)
    }
    /// At most three rows in one SQLite read snapshot. Returns public data only.
    pub fn resume_publications(&self, seat: u8) -> Result<CommittedPublications, String> {
        let tx = self.connection.unchecked_transaction().map_err(error)?;
        let result = resume_publications(&tx, seat)?;
        tx.commit().map_err(error)?;
        Ok(result)
    }
    #[doc(hidden)]
    pub fn read_descriptor(&self) -> Result<ReadDescriptor, String> {
        Ok(ReadDescriptor {
            generation: self.generation,
            bootstrap_sha256: self.bootstrap_sha256()?,
        })
    }
    pub fn records_after(&self, after: u64, limit: u32) -> Result<Vec<DurableRecord>, String> {
        if !(1..=MAX_RECORD_PAGE).contains(&limit) {
            return Err("invalid recovery page bound".into());
        }
        let mut query = self
            .connection
            // SQLite length(TEXT) counts code points and stops at NUL, whereas
            // length(BLOB) counts bytes: https://www.sqlite.org/lang_corefunc.html#length
            // Gate inside SQL before rusqlite materializes a corrupt body String.
            .prepare_cached("SELECT CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?3 THEN body ELSE NULL END FROM records WHERE sequence>?1 ORDER BY sequence LIMIT ?2")
            .map_err(error)?;
        let rows = query
            .query_map(
                params![
                    integer(after)?,
                    limit,
                    i64::try_from(MAX_RECORD_BYTES).map_err(error)?
                ],
                |r| r.get::<_, Option<String>>(0),
            )
            .map_err(error)?;
        rows.map(|row| {
            let body = row
                .map_err(error)?
                .ok_or("recovery record type or byte bound")?;
            strict_read(&body)
        })
        .collect()
    }
    /// The newest snapshot, bounded in SQL before its body is materialized.
    pub fn snapshot(&self) -> Result<Option<Snapshot>, String> {
        let row: Option<(i64, String, Option<String>)> = self
            .connection
            .prepare_cached(
                "SELECT sequence,commands,CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?1 THEN body ELSE NULL END FROM snapshot WHERE singleton=1",
            )
            .map_err(error)?
            .query_row([i64::try_from(MAX_SNAPSHOT_BYTES).map_err(error)?], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()
            .map_err(error)?;
        row.map(|(sequence, commands, body)| {
            Ok(Snapshot {
                sequence: u64::try_from(sequence).map_err(error)?,
                commands: strict_read(&commands)?,
                body: body.ok_or("snapshot type or byte bound")?,
            })
        })
        .transpose()
    }
    pub fn bootstrap_sha256(&self) -> Result<String, String> {
        let json: String = self
            .connection
            .prepare_cached("SELECT value FROM metadata WHERE key='bootstrap'")
            .map_err(error)?
            .query_row([], |r| r.get(0))
            .map_err(error)?;
        Ok(sha256(json.as_bytes()))
    }
}
