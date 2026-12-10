//! Private single-writer durable ledger. No transport acknowledgment is emitted
//! here: callers publish/replace their candidate Game only after commit succeeds.
use crate::codec::exact as strict_read;
use crate::file_lock::FileLock;
use crate::protocol::{
    CommandEnvelope, CommandExecution, CommandExecutionStatus, Counter, ExecutionStatus,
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
/// One seat's full view. A four-player board near turn 140 is ~64 KiB
/// (~420 bytes per object), so this leaves room for thousands of objects.
pub const MAX_VIEW_BYTES: usize = 1024 * 1024;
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
    pub outcome: Option<RulesResult>,
}

/// Ready-only private pins. A read never creates a writer generation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadDescriptor {
    pub generation: u64,
    pub bootstrap_sha256: String,
}

/// The committed head's worker record, from one caller-owned snapshot; None
/// before the first commit.
pub(crate) fn head_record(connection: &Connection) -> Result<Option<Value>, String> {
    let sequence = head(connection)?.sequence;
    if sequence == 0 {
        return Ok(None);
    }
    let body: Option<String> = connection
        .query_row(
            "SELECT CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?2 THEN body ELSE NULL END FROM records WHERE sequence=?1",
            params![integer(sequence)?, MAX_RECORD_BYTES as i64],
            |r| r.get(0),
        )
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
        .query_row(
            "SELECT cursor FROM viewer_heads WHERE seat=?1",
            [seat],
            |r| r.get(0),
        )
        .map_err(error)?;
    let head = u64::try_from(head).map_err(error)?;
    let mut query = connection
        .prepare("SELECT kind,cursor,CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?2 THEN body ELSE NULL END FROM latest WHERE seat=?1 ORDER BY cursor")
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
            || matches!(&publication, Publication::ViewReplaced { observation } if observation.view.viewer.0 != seat)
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
    let mut lifecycle = None;
    let mut outcome = None;
    for entry in entries {
        match entry.publication {
            Publication::ViewReplaced { observation } => {
                state = ResumeState::Available { observation }
            }
            Publication::Lifecycle { status } => lifecycle = Some(status),
            Publication::Outcome { result } => outcome = Some(result),
            Publication::ViewChanged { .. } => return Err("resume row holds changes".into()),
        }
    }
    Ok(CommittedPublications {
        next: Counter::new(head),
        state,
        lifecycle,
        outcome,
    })
}

pub struct MatchStore {
    connection: Connection,
    wal: std::path::PathBuf,
    /// Inside a batch, commits share one SQLite transaction and skip fsync;
    /// `end_batch` writes the deferred rows, commits and syncs once.
    batch: bool,
    unsynced: bool,
    /// The batch's newest record, written by the next commit or, carrying the
    /// step's state digest, by `end_batch`.
    deferred: Option<DurableRecord>,
    /// Each seat's newest publication of each kind in this batch, by cursor.
    latest: std::collections::BTreeMap<(u8, &'static str), (i64, std::sync::Arc<str>)>,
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
        .query_row(
            "SELECT sequence,boundary,state_sha FROM head WHERE singleton=1",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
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
        .query_row(
            "SELECT request,result FROM commands WHERE seat=?1 AND command_id=?2",
            params![seat, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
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
    command: Option<(u8, String, String, String)>,
    execution_updates: Vec<ExecutionUpdate>,
}
type LatestRow = (u8, &'static str, i64, std::sync::Arc<str>);
fn insert_record(connection: &Connection, record: &DurableRecord) -> Result<(), String> {
    let body = canonical(record)?;
    if body.len() > MAX_RECORD_BYTES {
        return Err("durable record exceeds bound".into());
    }
    connection
        .execute(
            "INSERT INTO records VALUES(?1,?2)",
            params![integer(record.head.sequence)?, body],
        )
        .map_err(error)?;
    Ok(())
}
/// Only the latest publication of each kind stays durable; the worker pages
/// recent entries from memory.
fn write_latest(
    connection: &Connection,
    rows: impl IntoIterator<Item = LatestRow>,
) -> Result<(), String> {
    for (seat, kind, cursor, body) in rows {
        connection
            .execute(
                "INSERT INTO latest VALUES(?1,?2,?3,?4) ON CONFLICT(seat,kind) DO UPDATE SET cursor=excluded.cursor,body=excluded.body",
                params![seat, kind, cursor, &*body],
            )
            .map_err(error)?;
    }
    Ok(())
}
/// A batch's in-memory rows and its last record, bound to the step's digest,
/// plus that record's state snapshot when the caller took one.
fn write_batch_tail(
    connection: &Connection,
    latest: std::collections::BTreeMap<(u8, &'static str), (i64, std::sync::Arc<str>)>,
    deferred: Option<DurableRecord>,
    state_sha256: Option<String>,
    snapshot: Option<String>,
) -> Result<Option<Head>, String> {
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
    record.head.state_sha256 = state_sha256;
    insert_record(connection, &record)?;
    if let Some(body) = snapshot.filter(|body| body.len() <= MAX_SNAPSHOT_BYTES) {
        let mut commands = [0_u64; 4];
        for (seat, count) in (0_u8..).zip(&mut commands) {
            *count = connection
                .query_row("SELECT COUNT(*) FROM commands WHERE seat=?1", [seat], |r| {
                    r.get::<_, i64>(0)
                })
                .map_err(error)
                .and_then(|n| u64::try_from(n).map_err(error))?;
        }
        connection
            .execute(
                "INSERT INTO snapshot VALUES(1,?1,?2,?3) ON CONFLICT(singleton) DO UPDATE SET sequence=excluded.sequence,commands=excluded.commands,body=excluded.body",
                params![integer(record.head.sequence)?, canonical(&commands)?, body],
            )
            .map_err(error)?;
    }
    connection
        .execute(
            "UPDATE head SET state_sha=?1 WHERE singleton=1",
            [&record.head.state_sha256],
        )
        .map_err(error)?;
    Ok(Some(record.head))
}
/// Every row of one transition except its record and latest publications,
/// which the caller writes now or at batch end.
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
        .query_row(
            "SELECT value FROM metadata WHERE key='generation'",
            [],
            |r| r.get(0),
        )
        .map_err(error)?;
    if persisted_generation != generation.to_string() || head(tx)? != *expected {
        return Err("stale durable state or worker generation".into());
    }
    for (seat, publications) in publications.into_iter().enumerate() {
        let seat = u8::try_from(seat).map_err(error)?;
        if publications.len() > MAX_PUBLICATIONS_PER_SEAT {
            return Err("publication transition bound".into());
        }
        let mut cursor: i64 = tx
            .query_row(
                "SELECT cursor FROM viewer_heads WHERE seat=?1",
                [seat],
                |r| r.get(0),
            )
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
        tx.execute(
            "UPDATE viewer_heads SET cursor=?2 WHERE seat=?1",
            params![seat, cursor],
        )
        .map_err(error)?;
    }
    if let Some((seat, id, request, result)) = command {
        let submission: SubmissionResult = strict_read(&result)?;
        let initial = match submission {
            SubmissionResult::Accepted { .. } => CommandExecutionStatus::Pending,
            SubmissionResult::Rejected {
                reason: RejectionReason::Cancelled,
                ..
            } => CommandExecutionStatus::Cancelled,
            SubmissionResult::Rejected { reason, .. } => {
                CommandExecutionStatus::Rejected { reason }
            }
        };
        tx.execute(
            "INSERT INTO commands VALUES(?1,?2,?3,?4)",
            params![seat, id, request, result],
        )
        .map_err(error)?;
        tx.execute(
            "INSERT INTO execution VALUES(?1,?2,?3)",
            params![seat, id, canonical(&initial)?],
        )
        .map_err(error)?;
    }
    if execution_updates.len() > 4 {
        return Err("execution update bound".into());
    }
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
        let (current, submission): (String, String) = tx
            .query_row(
                "SELECT execution.status,commands.result FROM execution JOIN commands USING(seat,command_id) WHERE seat=?1 AND command_id=?2",
                params![update.seat, update.command_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(error)?;
        if !matches!(strict_read::<SubmissionResult>(&submission)?, SubmissionResult::Accepted { command_id } if command_id == update.command_id)
        {
            return Err("execution update requires matching immutable acceptance".into());
        }
        if strict_read::<CommandExecutionStatus>(&current)? != CommandExecutionStatus::Pending {
            return Err("execution disposition is already final".into());
        }
        tx.execute(
            "UPDATE execution SET status=?3 WHERE seat=?1 AND command_id=?2",
            params![update.seat, update.command_id, canonical(&update.status)?],
        )
        .map_err(error)?;
    }
    tx.execute(
        "UPDATE head SET sequence=?1,boundary=?2,state_sha=?3 WHERE singleton=1",
        params![
            integer(next.sequence)?,
            next.boundary.to_string(),
            next.state_sha256
        ],
    )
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
        match database_options.open(&database_path) {
            Ok(file) => {
                file.sync_all().map_err(error)?;
                File::open(directory)
                    .and_then(|file| file.sync_all())
                    .map_err(error)?;
            }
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
        if bootstrap.len() > MAX_RECORD_BYTES {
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
            batch: false,
            unsynced: false,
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
            .query_row(
                "SELECT status FROM execution WHERE seat=?1 AND command_id=?2",
                params![seat, id],
                |row| row.get(0),
            )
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
            .query_row(
                "SELECT COUNT(*) FROM execution WHERE seat=?1",
                [seat],
                |row| row.get(0),
            )
            .map_err(error)?;
        u64::try_from(count).map_err(error)
    }
    pub fn command_count(&self, seat: u8) -> Result<u64, String> {
        if seat >= 4 {
            return Err("invalid command seat".into());
        }
        let count: i64 = self
            .connection
            .query_row(
                "SELECT COUNT(*) FROM commands WHERE seat=?1",
                [seat],
                |row| row.get(0),
            )
            .map_err(error)?;
        u64::try_from(count).map_err(error)
    }
    pub fn viewer_cursor(&self, seat: u8) -> Result<u64, String> {
        if seat >= 4 {
            return Err("invalid viewer seat".into());
        }
        let cursor: i64 = self
            .connection
            .query_row(
                "SELECT cursor FROM viewer_heads WHERE seat=?1",
                [seat],
                |row| row.get(0),
            )
            .map_err(error)?;
        u64::try_from(cursor).map_err(error)
    }
    /// Group commit: until `end_batch`, commits share one SQLite transaction
    /// (each in its own savepoint) and the latest rows stay in memory. No
    /// other connection sees them before `end_batch`; a crash drops the step.
    /// https://www.sqlite.org/lang_savepoint.html
    pub fn begin_batch(&mut self) -> Result<(), String> {
        self.connection
            .pragma_update(None, "synchronous", "NORMAL")
            .map_err(error)?;
        self.connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(error)?;
        self.batch = true;
        Ok(())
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
        let latest = std::mem::take(&mut self.latest);
        let deferred = self.deferred.take();
        let written = write_batch_tail(&self.connection, latest, deferred, state_sha256, snapshot);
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
        head(&self.connection)
    }
    pub fn existing_submission(
        &self,
        seat: u8,
        request: &CommandEnvelope,
    ) -> Result<Option<SubmissionResult>, String> {
        if seat >= 4 {
            return Err("invalid seat".into());
        }
        lookup(
            &self.connection,
            seat,
            &request.command_id,
            &canonical(request)?,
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
        if let Some(command) = &transition.command
            && let Some(result) = self.existing_submission(command.seat, &command.request)?
        {
            return Ok(CommitResult::ExistingSubmission(result));
        }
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
        let record = DurableRecord {
            head: next.clone(),
            before_boundary: transition.expected.boundary,
            before_state_sha256: transition.expected.state_sha256.clone(),
            record: transition.record,
        };
        let command = transition
            .command
            .map(|command| -> Result<_, String> {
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
                Ok((
                    command.seat,
                    command.request.command_id.clone(),
                    canonical(&command.request)?,
                    canonical(&command.result)?,
                ))
            })
            .transpose()?;
        // A commit anyone can observe (a command result, an execution status or
        // a publication) syncs fully before it is visible, so power loss never
        // takes back what a client saw. A silent rules step stays NORMAL; the
        // next observable commit syncs it too.
        let observable = command.is_some()
            || !transition.execution_updates.is_empty()
            || transition.publications.iter().any(|row| !row.is_empty());
        let parts = TransitionRows {
            generation,
            expected: &transition.expected,
            next: &next,
            publications: transition.publications,
            command,
            execution_updates: transition.execution_updates,
        };
        if self.batch {
            // The previous deferred record is written now, without a digest;
            // this one waits for the next commit or `end_batch`.
            let savepoint = self.connection.savepoint().map_err(error)?;
            if let Some(previous) = &self.deferred {
                insert_record(&savepoint, previous)?;
            }
            let latest = write_transition(&savepoint, parts)?;
            savepoint.commit().map_err(error)?;
            self.unsynced |= observable;
            self.deferred = Some(record);
            for (seat, kind, cursor, page) in latest {
                self.latest.insert((seat, kind), (cursor, page));
            }
        } else {
            self.connection
                .pragma_update(
                    None,
                    "synchronous",
                    if observable { "FULL" } else { "NORMAL" },
                )
                .map_err(error)?;
            let tx = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(error)?;
            insert_record(&tx, &record)?;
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
    pub(crate) fn read_descriptor(&self) -> Result<ReadDescriptor, String> {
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
            .prepare("SELECT CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?3 THEN body ELSE NULL END FROM records WHERE sequence>?1 ORDER BY sequence LIMIT ?2")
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
            .query_row(
                "SELECT sequence,commands,CASE WHEN typeof(body)='text' AND length(CAST(body AS BLOB))<=?1 THEN body ELSE NULL END FROM snapshot WHERE singleton=1",
                [i64::try_from(MAX_SNAPSHOT_BYTES).map_err(error)?],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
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
            .query_row(
                "SELECT value FROM metadata WHERE key='bootstrap'",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        Ok(sha256(json.as_bytes()))
    }
}
