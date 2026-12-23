//! Batched and single-transaction durable writes, execution updates, and WAL commit paths.
use super::format::{
    DeferredRecord, PreparedCommandCommit, WorkerTransition, execution_status_json,
    initial_execution_status_json,
};
use super::{
    CommitResult, DurableRecord, ExecutionUpdate, Head, MAX_PUBLICATIONS_PER_SEAT,
    MAX_RECORD_BYTES, MAX_SNAPSHOT_BYTES, MAX_VIEW_BYTES, MatchStore, Transition, error,
    hash_valid, head, integer,
};
use crate::codec::exact as strict_read;
use crate::protocol::{CommandExecutionStatus, SubmissionResult};
use mtg_contracts::canonical;
use rusqlite::{Connection, TransactionBehavior, params};
use std::fs::File;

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
}
