//! Read-only SQLite queries for committed heads, publications, commands, records, and snapshots.
use super::{
    CommittedPublications, DurableRecord, Head, MAX_RECORD_BYTES, MAX_SNAPSHOT_BYTES,
    MAX_VIEW_BYTES, MatchStore, ReadDescriptor, Snapshot, error, head, integer,
};
use crate::codec::exact as strict_read;
use crate::protocol::{
    CommandEnvelope, CommandExecution, Counter, Publication, ResumeState, StreamEntry,
    SubmissionResult,
};
use mtg_contracts::{canonical, sha256};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

const MAX_RECORD_PAGE: u32 = 128;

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

impl MatchStore {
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
