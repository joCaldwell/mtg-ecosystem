//! Single-owner durable core executor. These records are host-private, not wire
//! DTOs. A candidate is visible only after its state, idempotency and latest-publication commit.
use crate::codec::exact as strict_read;
use crate::protocol::{
    CommandBody, CommandEnvelope, CommandExecutionStatus, Counter, ExecutionStatus, Publication,
    RejectionReason, RulesResult, SubmissionResult,
};
use crate::recent::{Page, Recent};
use crate::recovery_hashes::{AfterHashJob, AfterHashPool, BATCH_SIZE};
use crate::store::{
    CommitResult, DurableRecord, ExecutionUpdate, Head, MAX_RECORD_BYTES, MAX_VIEW_BYTES,
    MatchStore, PreparedCommandCommit, WorkerTransition, durable_record_bound_len,
    execution_status_json, initial_execution_status_json,
};
use crate::views::{Encoded, Staged};
use mtg_contracts::{Catalog, canonical, digest, sha256};
use mtg_core::{
    Advance, Answer, Budget, CommittedObservation, CoreInputIdentity, Game, InputProcessingCause,
    InputProcessingFact, MatchConfig, Observation, PlayerId, Prepared, QueryResult, QueryValue,
    TraceMode,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    time::Instant,
};

const VERSION: u32 = 3;
const QUANTUM: u64 = 64;
/// Automated decisions per broker step; the broker interleaves queued
/// commands and clock ticks between steps.
const AUTOMATED_STEPS: usize = 64;
/// A broker step ends after this long, so readers see a long bot turn's
/// progress instead of one late burst.
const STEP_BUDGET: std::time::Duration = std::time::Duration::from_millis(100);
const QUERY_LIMIT: u64 = 100_000;
const INITIAL_CHECKPOINT_BYTES: u64 = 4 * 1024 * 1024;
/// A step that ends this many records after the last snapshot stores a new
/// one, so recovery replays at most about this many records.
const SNAPSHOT_RECORDS: u64 = 64;
/// Each new decision gets this budget; it matches the site's think time.
const DECISION_CLOCK_NS: u64 = 30 * 60 * 1_000_000_000;
/// Automated answers one seat may give in a row within one turn step before
/// the match pauses as stalled. A scripted step takes far fewer; a policy
/// loop that rewinds forever would otherwise grow the journal by two
/// records an answer.
const AUTOMATED_STREAK: u32 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerPhase {
    Running,
    Waiting,
    Paused { reason: PauseReason },
    Faulted,
    Finished { result: RulesResult },
}
impl WorkerPhase {
    pub(crate) fn execution_status(&self) -> ExecutionStatus {
        match self {
            Self::Running => ExecutionStatus::Running,
            Self::Waiting => ExecutionStatus::Waiting,
            Self::Paused { .. } => ExecutionStatus::ResourcePaused,
            Self::Faulted => ExecutionStatus::Faulted,
            Self::Finished { .. } => ExecutionStatus::Finished,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    Operator,
    ClockExpired,
    QueryLimit,
    PublicationLimit,
    /// An automated seat's policy and its scripted fallback both failed.
    AutomationFailed,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingCommand {
    pub seat: u8,
    pub command_id: String,
    pub identity: CoreInputIdentity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostState {
    pub phase: WorkerPhase,
    pub remaining_ns: [u64; 4],
    pub ready: [bool; 4],
    /// Each seat's last published decision; a different one refills its clock.
    pub decisions: [Option<String>; 4],
    pub viewer_cursors: [u64; 4],
    pub observation_hashes: [Option<String>; 4],
    pub outstanding: Vec<PendingCommand>,
}
impl Default for HostState {
    fn default() -> Self {
        Self {
            phase: WorkerPhase::Running,
            remaining_ns: [DECISION_CLOCK_NS; 4],
            ready: [false; 4],
            decisions: std::array::from_fn(|_| None),
            viewer_cursors: [0; 4],
            observation_hashes: std::array::from_fn(|_| None),
            outstanding: vec![],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stop", rename_all = "snake_case", deny_unknown_fields)]
pub enum AdvanceStop {
    Suspended,
    Awaiting { player: PlayerId, decision_id: u64 },
    Win { player: PlayerId },
    Draw,
    Fault { reason: String },
}
impl AdvanceStop {
    fn from_advance(value: Advance) -> Self {
        match value {
            Advance::Suspended { .. } => Self::Suspended,
            Advance::AwaitingDecision(r) => Self::Awaiting {
                player: r.player,
                decision_id: r.id,
            },
            Advance::Finished { winner } => Self::Win { player: winner },
            Advance::Draw => Self::Draw,
            Advance::Fault(reason) => Self::Fault { reason },
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoreOperation {
    Advance {
        budget: u64,
        expected_return: AdvanceStop,
        processed: Vec<InputProcessingFact>,
    },
    Decision {
        seat: PlayerId,
        token: mtg_core::DecisionToken,
        answer: Answer,
    },
    Concede {
        seat: PlayerId,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CommandStamp {
    protocol_version: u32,
    command_id: String,
    expected_revision: Counter,
}
impl CommandStamp {
    fn from_request(r: &CommandEnvelope) -> Self {
        Self {
            protocol_version: r.protocol_version,
            command_id: r.command_id.clone(),
            expected_revision: r.expected_revision.clone(),
        }
    }
    fn request(&self, operation: &CoreOperation) -> Result<(u8, CommandEnvelope), String> {
        let (seat, command) = match operation {
            CoreOperation::Decision {
                seat,
                token,
                answer,
            } => (
                seat.0,
                CommandBody::Decision {
                    token: token.clone(),
                    answer: answer.clone(),
                },
            ),
            CoreOperation::Concede { seat } => (seat.0, CommandBody::Concede),
            CoreOperation::Advance { .. } => {
                return Err("advance cannot have a command stamp".into());
            }
        };
        Ok((
            seat,
            CommandEnvelope {
                protocol_version: self.protocol_version,
                command_id: self.command_id.clone(),
                expected_revision: self.expected_revision.clone(),
                command,
            },
        ))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Core {
        operation: CoreOperation,
        command: Option<CommandStamp>,
    },
    Rejected {
        seat: u8,
        request: CommandEnvelope,
        reason: RejectionReason,
    },
    Cancelled {
        seat: u8,
        request: CommandEnvelope,
    },
    Clock {
        control: ClockControl,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ClockControl {
    Tick,
    Pause,
    Resume,
    ResourcePause { reason: PauseReason },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkerRecord {
    worker_record_version: u32,
    elapsed_ns: u64,
    before_host_sha256: String,
    action: Action,
    after_host: HostState,
    publication_hashes: [Vec<String>; 4],
    execution_updates: Vec<ExecutionUpdate>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bootstrap {
    worker_version: u32,
    match_id: String,
    engine_build_id: String,
    server_build_id: String,
    catalog_sha256: String,
    rules_sha256: String,
    commander_policy_sha256: String,
    config: MatchConfig,
    checkpoint_sha256: String,
    initial_state_sha256: String,
    decision_clock_ns: u64,
}

struct CandidateState {
    game: Game,
    host: HostState,
    execution_updates: Vec<ExecutionUpdate>,
}

/// Actual prepared executor identity. Host-private: profile hash binds the seed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerIdentity {
    pub match_id: String,
    pub engine_build_id: String,
    pub server_build_id: String,
    pub catalog_sha256: String,
    pub profile_sha256: String,
}
impl WorkerIdentity {
    fn from_prepared(prepared: &Prepared, match_id: &str) -> Self {
        Self {
            match_id: match_id.into(),
            engine_build_id: crate::ENGINE_BUILD.id.into(),
            server_build_id: crate::SERVER_BUILD_ID.to_string(),
            catalog_sha256: prepared.catalog_digest().into(),
            profile_sha256: prepared.profile_digest().into(),
        }
    }
}
/// A seat, its decision, the autopilot's answer and the pass to log.
type PilotedAnswer = (
    u8,
    mtg_core::DecisionToken,
    Answer,
    Option<crate::protocol::PilotPass>,
);
type TableEvents = [Vec<mtg_core::VisibleTableEvent>; 4];
pub struct Worker {
    /// Live animation facts across a budget suspension. None skips an
    /// oversized sequence until the next publication. Never recovered.
    pending_events: Option<TableEvents>,
    identity: WorkerIdentity,
    profile: String,
    decoder: crate::protocol::CommandDecoder,
    game: Game,
    store: MatchStore,
    head: Head,
    host: HostState,
    /// Cached `digest(&self.host)` so `commit` does not re-serialize `before_host`.
    host_sha256: String,
    recent: Recent,
    last_sample: Option<Instant>,
    halted: bool,
    automation: Option<crate::policy::Seats>,
    /// Mirror of `automation.seats` kept while `automate()` temporarily takes
    /// `self.automation`, so automated seats defer stream delta encoding.
    automated_seats: [bool; 4],
    /// Ready seats' committed observations at `self.head.sequence`, reused by
    /// `piloted()`, `automated_answer()` and `open_decision()`. Volatile.
    cached_ready: Option<(u64, [Option<CommittedObservation>; 4])>,
    last_automated: Option<Instant>,
    /// STEP_BUDGET; a test shortens it to bound every step.
    step_budget: std::time::Duration,
    /// The last automated answer's (seat, turn, step) and how many answers
    /// in a row it has had; past `streak_limit` the match pauses. Volatile.
    streak: Option<((u8, u64, mtg_core::TurnStep), u32)>,
    /// AUTOMATED_STREAK; a test shortens it.
    streak_limit: u32,
    /// Answers each seat asked the host to give (autopilot.rs); volatile.
    autopilot: [crate::autopilot::Autopilot; 4],
    catalog: std::sync::Arc<Catalog>,
    /// The newest stored snapshot's record sequence.
    snapshot_sequence: u64,
}

fn bounded_read(path: &Path, limit: u64) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > limit {
        return Err("private checkpoint/bootstrap exceeds bound".into());
    }
    let mut bytes = vec![];
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("private file grew beyond bound".into());
    }
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
/// Writes and syncs one file; the caller syncs the directory once after all
/// of them (`MatchStore::open` does). A pending file a crash left is replaced.
fn private_file(directory: &Path, name: &str, body: &[u8]) -> Result<(), String> {
    let temporary = directory.join(format!(".{name}.pending"));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary).map_err(|e| e.to_string())?;
    file.write_all(body)
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    fs::rename(temporary, directory.join(name)).map_err(|e| e.to_string())
}
fn query(game: &Game, mut result: QueryResult) -> Result<QueryValue, String> {
    let mut calls = 1;
    loop {
        match result {
            QueryResult::Complete(value) => return Ok(value),
            QueryResult::Rejected(reason) => return Err(format!("query rejected: {reason:?}")),
            QueryResult::Incomplete {
                work,
                required_minimum,
            } => {
                if required_minimum > QUANTUM || calls >= QUERY_LIMIT {
                    return Err("query resource bound".into());
                }
                calls += 1;
                result = game.resume_work(work, Budget::new(QUANTUM));
            }
        }
    }
}
fn observe(game: &Game, seat: u8) -> Result<Observation, String> {
    match game.observe(PlayerId(seat), Budget::new(QUANTUM * QUERY_LIMIT)) {
        QueryResult::Complete(QueryValue::Observation(value)) => Ok(value),
        QueryResult::Complete(_) => Err("observation query returned wrong value".into()),
        QueryResult::Rejected(reason) => Err(format!("query rejected: {reason:?}")),
        QueryResult::Incomplete { .. } => Err("query resource bound".into()),
    }
}
fn observe_committed(game: &Game, seat: u8) -> Result<CommittedObservation, String> {
    match game.observe_committed_view(PlayerId(seat), Budget::new(QUANTUM * QUERY_LIMIT)) {
        Ok(Some(view)) => Ok(view),
        Ok(None) => Ok(CommittedObservation::from_observation(observe(game, seat)?)),
        Err(reason) => Err(format!("query rejected: {reason:?}")),
    }
}
fn debit(host: &mut HostState, elapsed: u64) {
    if !matches!(host.phase, WorkerPhase::Waiting) {
        return;
    }
    for (ready, remaining) in host.ready.iter().zip(&mut host.remaining_ns) {
        if *ready {
            *remaining = remaining.saturating_sub(elapsed);
        }
    }
    if host
        .ready
        .iter()
        .zip(host.remaining_ns)
        .any(|(ready, left)| *ready && left == 0)
    {
        host.phase = WorkerPhase::Paused {
            reason: PauseReason::ClockExpired,
        };
    }
}
/// Whether a committed worker record paused the game because `seat`'s own
/// clock ran out while it held a decision. Resume cannot refill that clock.
pub(crate) fn clock_expired(record: &serde_json::Value, seat: usize) -> Result<bool, String> {
    let record: WorkerRecord = strict_read(&canonical(record)?)?;
    let host = record.after_host;
    Ok(host.phase
        == (WorkerPhase::Paused {
            reason: PauseReason::ClockExpired,
        })
        && host.ready.get(seat) == Some(&true)
        && host.remaining_ns.get(seat) == Some(&0))
}
fn write_canonical_host_state(host: &HostState, out: &mut Vec<u8>) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let start = out.len();
    out.extend_from_slice(br#"{"decisions":"#);
    serde_json::to_writer(&mut *out, &host.decisions).map_err(|e| e.to_string())?;
    out.extend_from_slice(br#","observation_hashes":"#);
    serde_json::to_writer(&mut *out, &host.observation_hashes).map_err(|e| e.to_string())?;
    out.extend_from_slice(br#","outstanding":"#);
    if host.outstanding.is_empty() {
        out.extend_from_slice(b"[]");
    } else {
        out.extend_from_slice(canonical(&host.outstanding)?.as_bytes());
    }
    out.extend_from_slice(br#","phase":"#);
    match &host.phase {
        WorkerPhase::Running => out.extend_from_slice(br#"{"phase":"running"}"#),
        WorkerPhase::Waiting => out.extend_from_slice(br#"{"phase":"waiting"}"#),
        WorkerPhase::Faulted => out.extend_from_slice(br#"{"phase":"faulted"}"#),
        WorkerPhase::Paused { .. } | WorkerPhase::Finished { .. } => {
            out.extend_from_slice(canonical(&host.phase)?.as_bytes());
        }
    }
    out.extend_from_slice(br#","ready":"#);
    serde_json::to_writer(&mut *out, &host.ready).map_err(|e| e.to_string())?;
    out.extend_from_slice(br#","remaining_ns":"#);
    serde_json::to_writer(&mut *out, &host.remaining_ns).map_err(|e| e.to_string())?;
    out.extend_from_slice(br#","viewer_cursors":"#);
    serde_json::to_writer(&mut *out, &host.viewer_cursors).map_err(|e| e.to_string())?;
    out.push(b'}');
    #[cfg(debug_assertions)]
    debug_assert_eq!(&out[start..], canonical(host)?.as_bytes());
    Ok(())
}
fn write_canonical_action(action: &Action, out: &mut Vec<u8>) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let start = out.len();
    if let Action::Core {
        operation:
            CoreOperation::Advance {
                budget,
                expected_return,
                processed,
            },
        command: None,
    } = action
    {
        write!(
            out,
            r#"{{"action":"core","command":null,"operation":{{"budget":{budget},"expected_return":"#
        )
        .map_err(|e| e.to_string())?;
        match expected_return {
            AdvanceStop::Suspended => out.extend_from_slice(br#"{"stop":"suspended"}"#),
            AdvanceStop::Awaiting {
                player,
                decision_id,
            } => {
                write!(
                    out,
                    r#"{{"decision_id":{decision_id},"player":{},"stop":"awaiting"}}"#,
                    player.0
                )
                .map_err(|e| e.to_string())?;
            }
            _ => out.extend_from_slice(canonical(expected_return)?.as_bytes()),
        }
        out.extend_from_slice(br#","operation":"advance","processed":"#);
        if processed.is_empty() {
            out.extend_from_slice(b"[]");
        } else {
            mtg_contracts::canonical_into(processed, out)?;
        }
        out.extend_from_slice(b"}}");
    } else {
        mtg_contracts::canonical_into(action, out)?;
    }
    #[cfg(debug_assertions)]
    debug_assert_eq!(&out[start..], canonical(action)?.as_bytes());
    Ok(())
}
fn format_worker_record(
    elapsed_ns: u64,
    before_host_sha256: &str,
    action: &Action,
    after_host_json: &[u8],
    publication_hashes: &[Vec<String>; 4],
    execution_updates: &[ExecutionUpdate],
    #[cfg(debug_assertions)] after_host: &HostState,
) -> Result<String, String> {
    let mut out = Vec::with_capacity(after_host_json.len() + 768);
    out.extend_from_slice(br#"{"action":"#);
    #[cfg(debug_assertions)]
    let action_start = out.len();
    write_canonical_action(action, &mut out)?;
    #[cfg(debug_assertions)]
    debug_assert_eq!(&out[action_start..], canonical(action)?.as_bytes());
    out.extend_from_slice(br#","after_host":"#);
    out.extend_from_slice(after_host_json);
    write!(
        out,
        r#","before_host_sha256":"{before_host_sha256}","elapsed_ns":{elapsed_ns},"execution_updates":["#
    )
    .map_err(|e| e.to_string())?;
    for (idx, update) in execution_updates.iter().enumerate() {
        if idx != 0 {
            out.push(b',');
        }
        out.extend_from_slice(br#"{"command_id":"#);
        serde_json::to_writer(&mut out, &update.command_id).map_err(|e| e.to_string())?;
        write!(
            out,
            r#","seat":{},"status":{}}}"#,
            update.seat,
            execution_status_json(&update.status)
        )
        .map_err(|e| e.to_string())?;
    }
    out.extend_from_slice(br#"],"publication_hashes":"#);
    serde_json::to_writer(&mut out, publication_hashes).map_err(|e| e.to_string())?;
    write!(out, r#","worker_record_version":{VERSION}}}"#).map_err(|e| e.to_string())?;
    let text = String::from_utf8(out).map_err(|e| e.to_string())?;
    #[cfg(debug_assertions)]
    {
        let expected = canonical(&WorkerRecord {
            worker_record_version: VERSION,
            elapsed_ns,
            before_host_sha256: before_host_sha256.to_owned(),
            action: action.clone(),
            after_host: after_host.clone(),
            publication_hashes: publication_hashes.clone(),
            execution_updates: execution_updates.to_vec(),
        })?;
        debug_assert_eq!(text, expected);
    }
    Ok(text)
}
fn prepare_command_commit(
    seat: u8,
    request_id: String,
    request_json: String,
    result: &SubmissionResult,
) -> Result<PreparedCommandCommit, String> {
    let result_json = match result {
        SubmissionResult::Accepted { command_id } => {
            format!(r#"{{"command_id":"{command_id}","status":"accepted"}}"#)
        }
        SubmissionResult::Rejected { .. } => canonical(result)?,
    };
    #[cfg(debug_assertions)]
    debug_assert_eq!(result_json, canonical(result)?);
    let initial_status_json = initial_execution_status_json(result);
    let accepted = matches!(result, SubmissionResult::Accepted { .. });
    Ok(PreparedCommandCommit {
        seat,
        command_id: request_id,
        request_json,
        result_json,
        initial_status_json,
        accepted,
    })
}

fn publications(
    game: &Game,
    previous: &Recent,
    before: &HostState,
    after: &mut HostState,
    coherent: bool,
    terminal: Option<RulesResult>,
    mut events: Option<TableEvents>,
    lazy_seats: [bool; 4],
) -> Result<Staged, String> {
    let mut output = Staged::default();
    if coherent {
        after.ready = [false; 4];
        let mut buf = Vec::with_capacity(16 * 1024);
        for seat in 0..4u8 {
            let committed = observe_committed(game, seat)?;
            let index = usize::from(seat);
            after.ready[index] = committed.decision.is_some();
            let decision = committed.decision.as_ref().map(|d| d.id.0.clone());
            if decision.is_some() && decision != after.decisions[index] {
                after.remaining_ns[index] = DECISION_CLOCK_NS;
            }
            after.decisions[index] = decision;
            // Exact equality with this seat's previously published observation
            // proves identical canonical bytes, digest and safe-integer check.
            if before.observation_hashes[index].is_some()
                && previous.view(index) == Some(&committed)
            {
                #[cfg(debug_assertions)]
                {
                    buf.clear();
                    committed.write_canonical(&mut buf)?;
                    debug_assert_eq!(
                        before.observation_hashes[index].as_deref(),
                        Some(sha256(&buf).as_str()),
                        "unchanged committed observation hash mismatch"
                    );
                }
                if committed.decision.is_some() {
                    output.ready_observations[index] = Some(committed);
                }
                continue;
            }
            // Serialised once: the `view_replaced` wrapper and its inner
            // canonical observation bytes share one buffer, giving both
            // digests, the delta size comparison and lazy `latest` storage.
            buf.clear();
            buf.extend_from_slice(crate::views::VIEW_REPLACED_PREFIX);
            let canon_start = buf.len();
            let safe = committed.write_canonical_checked(&mut buf)?;
            let canon_end = buf.len();
            buf.push(b'}');
            let canonical_bytes = &buf[canon_start..canon_end];
            if canonical_bytes.len() > MAX_VIEW_BYTES {
                return Err("publication resource bound".into());
            }
            #[cfg(debug_assertions)]
            debug_assert_eq!(
                safe,
                mtg_core::json_integers_js_safe(canonical_bytes),
                "cached safe-integer flag differs from full JSON scan"
            );
            if !safe {
                return Err(
                    "core integer exceeds JavaScript safe range; resource pause required".into(),
                );
            }
            let hash = sha256(canonical_bytes);
            if before.observation_hashes[index].as_ref() != Some(&hash) {
                let full_hash = sha256(&buf);
                output.rows[index].push(Encoded::from_committed(
                    previous.view(index),
                    &committed,
                    &buf,
                    &hash,
                    full_hash,
                    events.as_mut().map(|e| std::mem::take(&mut e[index])),
                    lazy_seats[index],
                )?);
                after.observation_hashes[index] = Some(hash);
                output.views[index] = Some(committed.clone());
            }
            if committed.decision.is_some() {
                output.ready_observations[index] = Some(committed);
            }
        }
    }
    let shared = if let Some(result) = terminal {
        (!matches!(before.phase, WorkerPhase::Finished { .. }))
            .then(|| Encoded::of(&Publication::Outcome { result }))
    } else if (matches!(
        after.phase,
        WorkerPhase::Paused { .. } | WorkerPhase::Faulted
    ) || matches!(before.phase, WorkerPhase::Paused { .. }))
        && before.phase.execution_status() != after.phase.execution_status()
    {
        Some(Encoded::of(&Publication::Lifecycle {
            status: after.phase.execution_status(),
        }))
    } else {
        None
    };
    if let Some(shared) = shared.transpose()? {
        for row in &mut output.rows {
            row.push(shared.clone());
        }
    }
    for (index, row) in output.rows.iter().enumerate() {
        after.viewer_cursors[index] = after.viewer_cursors[index]
            .checked_add(row.len() as u64)
            .ok_or("private cursor exhausted")?;
    }
    Ok(output)
}
fn finish_advance(host: &mut HostState, stop: &AdvanceStop) -> (bool, Option<RulesResult>) {
    match stop {
        AdvanceStop::Suspended => {
            host.phase = WorkerPhase::Running;
            host.ready = [false; 4];
            (false, None)
        }
        AdvanceStop::Awaiting { .. } => {
            host.phase = WorkerPhase::Waiting;
            (true, None)
        }
        AdvanceStop::Win { player } => {
            host.phase = WorkerPhase::Finished {
                result: RulesResult::Win { player: *player },
            };
            host.ready = [false; 4];
            (true, Some(RulesResult::Win { player: *player }))
        }
        AdvanceStop::Draw => {
            host.phase = WorkerPhase::Finished {
                result: RulesResult::Draw,
            };
            host.ready = [false; 4];
            (true, Some(RulesResult::Draw))
        }
        AdvanceStop::Fault { .. } => {
            host.phase = WorkerPhase::Faulted;
            host.ready = [false; 4];
            (false, None)
        }
    }
}

pub(crate) fn valid_match_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl Worker {
    /// The worker in `directory`: recovered once its bootstrap exists,
    /// otherwise created there, so a new match's own worker process creates
    /// it and starts without replaying anything.
    pub fn open(
        directory: &Path,
        catalog: Catalog,
        config: MatchConfig,
        match_id: &str,
        now: Instant,
    ) -> Result<Self, String> {
        if directory
            .join("bootstrap.json")
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            Self::recover(directory, catalog, match_id, now)
        } else {
            Self::create(directory, catalog, config, match_id, now)
        }
    }
    /// Creates the worker in a new or empty private directory.
    pub fn create(
        directory: &Path,
        catalog: Catalog,
        config: MatchConfig,
        match_id: &str,
        now: Instant,
    ) -> Result<Self, String> {
        if !valid_match_id(match_id) {
            return Err("invalid worker match ID".into());
        }
        let busy = Instant::now();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            match fs::DirBuilder::new().mode(0o700).create(directory) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                    return Err(e.to_string());
                }
                _ => {}
            }
        }
        #[cfg(not(unix))]
        {
            return Err("worker storage requires Unix private directories".into());
        }
        if directory.join("bootstrap.json").exists() {
            return Err("worker already created".into());
        }
        let kept = std::sync::Arc::new(catalog.clone());
        let prepared = Prepared::admit_pod(catalog.clone(), config.clone())
            .map_err(|e| format!("match admission: {e:?}"))?;
        let identity = WorkerIdentity::from_prepared(&prepared, match_id);
        let game = Game::with_trace(prepared, TraceMode::Off);
        let (checkpoint, initial_state_sha256) = game.snapshot_with_digest()?;
        if checkpoint.len() as u64 > INITIAL_CHECKPOINT_BYTES {
            return Err("initial checkpoint exceeds bound".into());
        }
        let profile = config.profile.clone();
        let bootstrap = Bootstrap {
            worker_version: VERSION,
            match_id: match_id.into(),
            engine_build_id: crate::ENGINE_BUILD.id.into(),
            server_build_id: crate::SERVER_BUILD_ID.to_string(),
            catalog_sha256: identity.catalog_sha256.clone(),
            rules_sha256: catalog.rules_sha256.clone(),
            commander_policy_sha256: mtg_core::policy_digest(&config.profile)?,
            config,
            checkpoint_sha256: sha256(checkpoint.as_bytes()),
            initial_state_sha256: initial_state_sha256.clone(),
            decision_clock_ns: DECISION_CLOCK_NS,
        };
        let bootstrap_text = canonical(&bootstrap)?;
        if bootstrap_text.len() > MAX_RECORD_BYTES {
            return Err("worker bootstrap exceeds bound".into());
        }
        private_file(directory, "checkpoint0.json", checkpoint.as_bytes())?;
        private_file(directory, "bootstrap.json", bootstrap_text.as_bytes())?;
        let store = MatchStore::open(
            directory,
            &serde_json::to_value(&bootstrap).map_err(|e| e.to_string())?,
            &initial_state_sha256,
        )?;
        let head = store.head()?;
        let host = HostState::default();
        let host_sha256 = digest(&host)?;
        Ok(Self {
            decoder: crate::protocol::CommandDecoder::new()?,
            identity,
            profile,
            game,
            store,
            head,
            host,
            host_sha256,
            recent: Recent::default(),
            last_sample: Some(
                now.checked_add(busy.elapsed())
                    .ok_or("clock anchor overflow")?,
            ),
            automation: None,
            automated_seats: [false; 4],
            cached_ready: None,
            last_automated: None,
            step_budget: STEP_BUDGET,
            streak: None,
            streak_limit: AUTOMATED_STREAK,
            pending_events: Some(Default::default()),
            autopilot: Default::default(),
            catalog: kept.clone(),
            halted: false,
            snapshot_sequence: 0,
        })
    }
    pub fn recover(
        directory: &Path,
        catalog: Catalog,
        match_id: &str,
        now: Instant,
    ) -> Result<Self, String> {
        if !valid_match_id(match_id) {
            return Err("invalid worker match ID".into());
        }
        let busy = Instant::now();
        let bootstrap: Bootstrap = strict_read(&bounded_read(
            &directory.join("bootstrap.json"),
            MAX_RECORD_BYTES as u64,
        )?)?;
        if bootstrap.worker_version != VERSION
            || bootstrap.match_id != match_id
            || bootstrap.engine_build_id != crate::ENGINE_BUILD.id
            || bootstrap.server_build_id != *crate::SERVER_BUILD_ID
            || bootstrap.rules_sha256 != catalog.rules_sha256
            || bootstrap.commander_policy_sha256
                != mtg_core::policy_digest(&bootstrap.config.profile)?
            || bootstrap.decision_clock_ns != DECISION_CLOCK_NS
        {
            return Err("worker bootstrap identity mismatch".into());
        }
        let profile = bootstrap.config.profile.clone();
        let kept = std::sync::Arc::new(catalog.clone());
        let prepared = Prepared::admit_pod(catalog, bootstrap.config.clone())
            .map_err(|e| format!("match admission: {e:?}"))?;
        if bootstrap.catalog_sha256 != prepared.catalog_digest() {
            return Err("worker bootstrap identity mismatch".into());
        }
        let identity = WorkerIdentity::from_prepared(&prepared, &bootstrap.match_id);
        let store = MatchStore::open(
            directory,
            &serde_json::to_value(&bootstrap).map_err(|e| e.to_string())?,
            &bootstrap.initial_state_sha256,
        )?;
        let durable_head = store.head()?;
        let decoder = crate::protocol::CommandDecoder::new()?;
        // This cursor is speculative, private and unusable by any live Worker,
        // IPC or policy. Its expected head is NOT a verified digest cache while
        // a batch is in flight. No Worker is constructed until every actual
        // after-State hash, every ledger proof and every global check passes.
        let (mut cursor, prior_commands) = match store.snapshot()? {
            // Start at the newest snapshot: its recomputed digest must be the
            // one its step-end record bound, and that record's host state is
            // the cursor's. Only the records after it replay.
            Some(snapshot) => {
                let record = store
                    .records_after(snapshot.sequence.checked_sub(1).ok_or("snapshot at 0")?, 1)?
                    .pop()
                    .filter(|record| record.head.sequence == snapshot.sequence)
                    .ok_or("snapshot record is missing")?;
                let game = Game::restore_committed(
                    prepared,
                    &snapshot.body,
                    record
                        .head
                        .state_sha256
                        .as_deref()
                        .ok_or("snapshot record binds no digest")?,
                )?;
                let host = strict_read::<WorkerRecord>(&canonical(&record.record)?)?.after_host;
                if game.rule_boundary() != record.head.boundary {
                    return Err("snapshot boundary differs from its record".into());
                }
                let mut recent = Recent::default();
                for seat in 0..4u8 {
                    let index = usize::from(seat);
                    let mut entries = store.latest_entries(seat)?.1;
                    entries.retain(|entry| entry.cursor.get() <= host.viewer_cursors[index]);
                    recent.seed(index, &entries)?;
                }
                let cursor = ReplayCursor {
                    game,
                    host,
                    recent,
                    expected_head: record.head,
                };
                (cursor, snapshot.commands)
            }
            None => {
                let checkpoint = bounded_read(
                    &directory.join("checkpoint0.json"),
                    INITIAL_CHECKPOINT_BYTES,
                )?;
                if sha256(checkpoint.as_bytes()) != bootstrap.checkpoint_sha256 {
                    return Err("initial checkpoint file hash mismatch".into());
                }
                let game = Game::restore(prepared, &checkpoint)?;
                if game.rule_boundary() != 0
                    || game.state_digest() != Ok(bootstrap.initial_state_sha256.clone())
                {
                    return Err("initial checkpoint is not boundary zero".into());
                }
                let cursor = ReplayCursor {
                    game,
                    host: HostState::default(),
                    recent: Recent::default(),
                    expected_head: Head {
                        sequence: 0,
                        boundary: 0,
                        state_sha256: Some(bootstrap.initial_state_sha256),
                    },
                };
                (cursor, [0; 4])
            }
        };
        let snapshot_sequence = cursor.expected_head.sequence;
        let mut hashes = AfterHashPool::new()?;
        let mut commands = std::collections::BTreeSet::new();
        let page_size = u32::try_from(BATCH_SIZE).map_err(|_| "recovery page bound")?;
        while cursor.expected_head.sequence < durable_head.sequence {
            let page = store.records_after(cursor.expected_head.sequence, page_size)?;
            if page.is_empty() {
                return Err("durable operation sequence is incomplete".into());
            }
            for record in page {
                if record.head.sequence > durable_head.sequence {
                    return Err("operation exceeds durable head".into());
                }
                // Six total outstanding snapshots includes active, queued and
                // completed-but-undrained jobs. The core's deepest simultaneous
                // advance/event path adds four temporary Games: worst-case is
                // eleven Game values, plus three history-free digest skeleton
                // State clones. Actual total RSS remains capped externally.
                let (job, key) = cursor.stage_record(&store, &decoder, record)?;
                if let Some(job) = job {
                    hashes.enqueue(job)?;
                }
                if let Some(key) = key
                    && !commands.insert(key)
                {
                    return Err("duplicate command operation in durable ledger".into());
                }
            }
            // Never stage record seven before EVERY preceding actual digest
            // matches. EOF partial pages receive the same complete barrier.
            hashes.barrier()?;
        }
        hashes.finish()?;
        if cursor.expected_head != durable_head {
            return Err("recovered worker head differs from store".into());
        }
        if !store.records_after(durable_head.sequence, 1)?.is_empty() {
            return Err("orphan operations beyond durable head".into());
        }
        for seat in 0..4u8 {
            let expected_commands = commands.iter().filter(|(owner, _)| *owner == seat).count();
            if store.command_count(seat)?
                != u64::try_from(expected_commands)
                    .ok()
                    .and_then(|tail| tail.checked_add(prior_commands[usize::from(seat)]))
                    .ok_or("command count overflow")?
                || store.execution_count(seat)? != store.command_count(seat)?
            {
                return Err("orphan command idempotency rows".into());
            }
            // The durable resume rows are exactly the replayed latest
            // publications; replay already proved each recorded hash after
            // the snapshot, and rows from before it seeded the cursor.
            if store.latest_entries(seat)?
                != (
                    cursor.host.viewer_cursors[usize::from(seat)],
                    cursor.recent.latest_entries(usize::from(seat))?,
                )
            {
                return Err("latest private publications differ from replay".into());
            }
        }
        for pending in &cursor.host.outstanding {
            if store.execution(pending.seat, &pending.command_id)?
                != Some(crate::protocol::CommandExecution {
                    command_id: pending.command_id.clone(),
                    status: CommandExecutionStatus::Pending,
                })
            {
                return Err("pending command execution status differs".into());
            }
        }
        // Downtime/recovery time is not charged. Thread startup, verification
        // barriers and joins are part of the excluded recovery interval.
        let last_sample = Some(
            now.checked_add(busy.elapsed())
                .ok_or("clock anchor overflow")?,
        );
        let host_sha256 = digest(&cursor.host)?;
        Ok(Self {
            decoder,
            identity,
            profile,
            game: cursor.game,
            store,
            head: cursor.expected_head,
            host: cursor.host,
            host_sha256,
            recent: cursor.recent,
            last_sample,
            halted: false,
            automation: None,
            automated_seats: [false; 4],
            cached_ready: None,
            last_automated: None,
            step_budget: STEP_BUDGET,
            streak: None,
            streak_limit: AUTOMATED_STREAK,
            pending_events: Some(Default::default()),
            autopilot: Default::default(),
            catalog: kept.clone(),
            snapshot_sequence,
        })
    }
    /// Pure worker-owned query. No durable writes, publication or action-clock charge.
    pub fn identity(&self) -> &WorkerIdentity {
        &self.identity
    }
    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn head(&self) -> &Head {
        &self.head
    }
    pub fn host_state(&self) -> &HostState {
        &self.host
    }
    pub fn state_sha256(&self) -> Result<String, String> {
        self.game.state_digest()
    }
    #[cfg(test)]
    pub(crate) fn test_clock(&self) -> Instant {
        self.last_sample.unwrap()
    }
    pub fn stream_page(&self, seat: u8, after: u64, limit: u32) -> Result<Page, String> {
        let head = *self
            .host
            .viewer_cursors
            .get(usize::from(seat))
            .ok_or("invalid private page bound")?;
        self.recent.page(seat, after, head, limit)
    }
    /// Committed writer-side snapshot for offline fixtures and parity tests.
    pub fn resume(&self, seat: u8) -> Result<crate::protocol::SeatResume, String> {
        crate::resume_reader::assemble_resume(
            &self.identity,
            &self.profile,
            seat,
            self.store.resume_publications(seat)?,
        )
    }
    pub(crate) fn read_descriptor(&self) -> Result<crate::store::ReadDescriptor, String> {
        self.store.read_descriptor()
    }
    pub fn command_execution(
        &self,
        seat: u8,
        command_id: &str,
    ) -> Result<Option<crate::protocol::CommandExecution>, String> {
        self.store.execution(seat, command_id)
    }
    fn elapsed(&self, now: Instant) -> Result<u64, String> {
        let Some(previous) = self.last_sample else {
            return Ok(0);
        };
        u64::try_from(
            now.checked_duration_since(previous)
                .ok_or("nonmonotonic worker clock")?
                .as_nanos(),
        )
        .map_err(|_| "worker clock elapsed overflow".into())
    }
    fn commit(
        &mut self,
        candidate: CandidateState,
        action: Action,
        elapsed: u64,
        mut pubs: Staged,
        command: Option<PreparedCommandCommit>,
        now: Instant,
    ) -> Result<(), String> {
        let CandidateState {
            game: candidate,
            host,
            execution_updates,
        } = candidate;
        let publication_hashes = pubs.hashes();
        // Inside a step only the step's last record binds a digest
        // (`end_batch`); the bound below reserves its 64 hex digits.
        let state_sha256 = if self.store.batching() {
            None
        } else {
            Some(candidate.state_digest()?)
        };
        let mut after_host_json = Vec::with_capacity(512);
        write_canonical_host_state(&host, &mut after_host_json)?;
        let after_host_sha256 = sha256(&after_host_json);
        let record_json = format_worker_record(
            elapsed,
            &self.host_sha256,
            &action,
            &after_host_json,
            &publication_hashes,
            &execution_updates,
            #[cfg(debug_assertions)]
            &host,
        )?;
        let next_sequence = self
            .head
            .sequence
            .checked_add(1)
            .ok_or("record sequence exhausted")?;
        let next_boundary = candidate.rule_boundary();
        if durable_record_bound_len(
            next_sequence,
            next_boundary,
            self.head.boundary,
            self.head.state_sha256.as_deref(),
            record_json.len(),
        ) > MAX_RECORD_BYTES
        {
            return Err("worker record resource bound".into());
        }
        let transition = WorkerTransition {
            expected: self.head.clone(),
            next_boundary,
            state_sha256,
            record_json,
            command,
            publications: pubs.rows.clone(),
            execution_updates,
        };
        match self
            .store
            .commit_worker(self.store.generation(), transition)
        {
            Ok(CommitResult::Committed(head)) => {
                if pubs.rows.iter().any(|rows| !rows.is_empty()) {
                    // A lifecycle publication during suspension also ends the sequence.
                    self.pending_events = Some(Default::default());
                }
                let ready_observations = std::mem::take(&mut pubs.ready_observations);
                self.recent.apply(&self.host.viewer_cursors, pubs);
                self.game = candidate;
                self.host = host;
                self.host_sha256 = after_host_sha256;
                self.head = head;
                self.cached_ready = if ready_observations.iter().any(Option::is_some) {
                    Some((self.head.sequence, ready_observations))
                } else {
                    None
                };
                self.last_sample = Some(now);
                Ok(())
            }
            Ok(CommitResult::ExistingSubmission(_)) => {
                Err("unexpected concurrent duplicate inside sole worker".into())
            }
            Err(reason) => {
                self.halted = true;
                Err(format!("durable commit failed; worker halted: {reason}"))
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn reject(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        request_json: String,
        reason: RejectionReason,
        mut host: HostState,
        elapsed: u64,
        now: Instant,
    ) -> Result<SubmissionResult, String> {
        let result = SubmissionResult::Rejected {
            command_id: request.command_id.clone(),
            reason,
        };
        let pubs = publications(
            &self.game,
            &self.recent,
            &self.host,
            &mut host,
            false,
            None,
            None,
            [false; 4],
        )?;
        let prepared =
            prepare_command_commit(seat, request.command_id.clone(), request_json, &result)?;
        self.commit(
            CandidateState {
                game: self.game.fork(),
                host,
                execution_updates: vec![],
            },
            Action::Rejected {
                seat,
                request,
                reason,
            },
            elapsed,
            pubs,
            Some(prepared),
            now,
        )?;
        Ok(result)
    }
    pub fn submit(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        now: Instant,
    ) -> Result<SubmissionResult, String> {
        self.submit_with(seat, request, now, false)
    }
    fn submit_local(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        now: Instant,
    ) -> Result<SubmissionResult, String> {
        self.submit_with(seat, request, now, true)
    }
    fn submit_with(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        now: Instant,
        trusted_local: bool,
    ) -> Result<SubmissionResult, String> {
        let busy = Instant::now();
        let result = self.submit_inner(seat, request, now, trusted_local);
        // Another seat's accepted answer ends an automated seat's run.
        if let Ok(SubmissionResult::Accepted { .. }) = result
            && self.streak.is_some_and(|((s, ..), _)| s != seat)
        {
            self.streak = None;
        }
        let duration = busy.elapsed();
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(duration)
                    .ok_or("clock anchor overflow")?,
            );
        }
        result
    }
    fn submit_inner(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        now: Instant,
        trusted_local: bool,
    ) -> Result<SubmissionResult, String> {
        if self.halted {
            return Err("worker is halted".into());
        }
        if seat >= 4 {
            return Err("invalid authenticated seat".into());
        }
        let request_json = canonical(&request)?;
        if !trusted_local {
            self.decoder.decode(&request_json)?;
        } else {
            #[cfg(debug_assertions)]
            self.decoder.decode(&request_json)?;
        }
        // Duplicate immutable outcomes win over stale viewer revisions and
        // clock expiry. A conflicting body fails before touching the Game.
        if let Some(result) =
            self.store
                .existing_submission_canonical(seat, &request.command_id, &request_json)?
        {
            return Ok(result);
        }
        let elapsed = self.elapsed(now)?;
        let mut host = self.host.clone();
        debit(&mut host, elapsed);
        let reason = if matches!(host.phase, WorkerPhase::Finished { .. }) {
            Some(RejectionReason::AlreadyFinished)
        } else if matches!(
            host.phase,
            WorkerPhase::Paused { .. } | WorkerPhase::Faulted
        ) {
            Some(RejectionReason::ResourcePaused)
        } else if request.expected_revision.get() != self.store.viewer_cursor(seat)? {
            Some(RejectionReason::StaleRevision)
        } else {
            None
        };
        if let Some(reason) = reason {
            return self.reject(seat, request, request_json, reason, host, elapsed, now);
        }
        let operation = match &request.command {
            CommandBody::Decision { token, answer } => CoreOperation::Decision {
                seat: PlayerId(seat),
                token: token.clone(),
                answer: answer.clone(),
            },
            CommandBody::Concede => CoreOperation::Concede {
                seat: PlayerId(seat),
            },
        };
        let mut candidate = self.game.fork();
        if let Err(reason) = apply_input(&mut candidate, &operation) {
            let rejection = if reason == "query resource bound" {
                host.phase = WorkerPhase::Paused {
                    reason: PauseReason::QueryLimit,
                };
                RejectionReason::ResourcePaused
            } else {
                RejectionReason::InvalidResponse
            };
            return self.reject(seat, request, request_json, rejection, host, elapsed, now);
        }
        bind_pending(&candidate, &mut host, &operation, &request.command_id)?;
        let backed = matches!(
            &request.command,
            CommandBody::Decision {
                answer: Answer::Back,
                ..
            }
        );
        host.phase = WorkerPhase::Running;
        host.ready = [false; 4];
        let result = SubmissionResult::Accepted {
            command_id: request.command_id.clone(),
        };
        let stamp = CommandStamp::from_request(&request);
        let prepared = prepare_command_commit(seat, request.command_id, request_json, &result)?;
        self.commit(
            CandidateState {
                game: candidate,
                host,
                execution_updates: vec![],
            },
            Action::Core {
                operation,
                command: Some(stamp),
            },
            elapsed,
            Staged::default(),
            Some(prepared),
            now,
        )?;
        self.autopilot[usize::from(seat)].backed |= backed;
        Ok(result)
    }
    /// Broker-only: caller removed a known, not-yet-sent queued request. This
    /// cannot cancel/undo an accepted core input and never reserves unknown IDs.
    pub fn cancel_queued(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        now: Instant,
    ) -> Result<SubmissionResult, String> {
        let busy = Instant::now();
        let result = self.cancel_queued_inner(seat, request, now);
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(busy.elapsed())
                    .ok_or("clock anchor overflow")?,
            );
        }
        result
    }
    fn cancel_queued_inner(
        &mut self,
        seat: u8,
        request: CommandEnvelope,
        now: Instant,
    ) -> Result<SubmissionResult, String> {
        if self.halted {
            return Err("worker is halted".into());
        }
        if seat >= 4 {
            return Err("invalid authenticated seat".into());
        }
        let request_json = canonical(&request)?;
        self.decoder.decode(&request_json)?;
        if let Some(result) =
            self.store
                .existing_submission_canonical(seat, &request.command_id, &request_json)?
        {
            return Ok(result);
        }
        let elapsed = self.elapsed(now)?;
        let mut host = self.host.clone();
        debit(&mut host, elapsed);
        let result = SubmissionResult::Rejected {
            command_id: request.command_id.clone(),
            reason: RejectionReason::Cancelled,
        };
        let pubs = publications(
            &self.game,
            &self.recent,
            &self.host,
            &mut host,
            false,
            None,
            None,
            [false; 4],
        )?;
        let prepared =
            prepare_command_commit(seat, request.command_id.clone(), request_json, &result)?;
        self.commit(
            CandidateState {
                game: self.game.fork(),
                host,
                execution_updates: vec![],
            },
            Action::Cancelled { seat, request },
            elapsed,
            pubs,
            Some(prepared),
            now,
        )?;
        Ok(result)
    }
    pub fn advance(&mut self, now: Instant) -> Result<ExecutionStatus, String> {
        let busy = Instant::now();
        let result = self.advance_inner(now);
        let duration = busy.elapsed();
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(duration)
                    .ok_or("clock anchor overflow")?,
            );
        }
        result
    }
    fn advance_inner(&mut self, now: Instant) -> Result<ExecutionStatus, String> {
        if self.halted {
            return Err("worker is halted".into());
        }
        if !matches!(self.host.phase, WorkerPhase::Running) {
            return Ok(self.host.phase.execution_status());
        }
        let elapsed = self.elapsed(now)?;
        let mut host = self.host.clone();
        debit(&mut host, elapsed);
        let mut candidate = self.game.fork();
        let (report, events) = candidate.advance_with_table_events(Budget::new(QUANTUM));
        let expected_return = AdvanceStop::from_advance(report.advance);
        let execution_updates = process_facts(
            &mut host,
            &report.processed,
            self.head.boundary,
            candidate.rule_boundary(),
        )?;
        let (coherent, terminal) = finish_advance(&mut host, &expected_return);
        let mut pending = self.pending_events.replace(Default::default());
        if let Some(buffers) = &mut pending {
            for (buffer, suffix) in buffers.iter_mut().zip(events) {
                // Keep a pathological resolution from growing a private queue
                // across advances. Drop the whole animation, never a prefix.
                if buffer.len() + suffix.len() > 1024 {
                    pending = None;
                    break;
                }
                buffer.extend(suffix);
            }
        }
        let suspended = matches!(expected_return, AdvanceStop::Suspended);
        // None (an animation dropped as oversized) publishes events as unknown.
        let events = if coherent { pending.take() } else { None };
        let pubs = match publications(
            &candidate,
            &self.recent,
            &self.host,
            &mut host,
            coherent,
            terminal,
            events,
            self.automated_seats,
        ) {
            Ok(pubs) => pubs,
            Err(reason)
                if reason.contains("resource bound") || reason.contains("JavaScript safe") =>
            {
                let mut paused = self.host.clone();
                debit(&mut paused, elapsed);
                paused.phase = WorkerPhase::Paused {
                    reason: if reason.starts_with("publication")
                        || reason.contains("JavaScript safe")
                    {
                        PauseReason::PublicationLimit
                    } else {
                        PauseReason::QueryLimit
                    },
                };
                let pubs = publications(
                    &self.game,
                    &self.recent,
                    &self.host,
                    &mut paused,
                    false,
                    None,
                    None,
                    [false; 4],
                )?;
                self.commit(
                    CandidateState {
                        game: self.game.fork(),
                        host: paused,
                        execution_updates: vec![],
                    },
                    Action::Clock {
                        control: ClockControl::ResourcePause {
                            reason: if reason.starts_with("publication")
                                || reason.contains("JavaScript safe")
                            {
                                PauseReason::PublicationLimit
                            } else {
                                PauseReason::QueryLimit
                            },
                        },
                    },
                    elapsed,
                    pubs,
                    None,
                    now,
                )?;
                return Ok(ExecutionStatus::ResourcePaused);
            }
            Err(reason) => return Err(reason),
        };
        self.commit(
            CandidateState {
                game: candidate,
                host,
                execution_updates,
            },
            Action::Core {
                operation: CoreOperation::Advance {
                    budget: QUANTUM,
                    expected_return,
                    processed: report.processed,
                },
                command: None,
            },
            elapsed,
            pubs,
            None,
            now,
        )?;
        if suspended {
            self.pending_events = pending;
        }
        Ok(self.host.phase.execution_status())
    }
    /// The seats this worker plays itself. Host configuration, set at start.
    pub fn set_automation(&mut self, seats: crate::policy::Seats) {
        self.automated_seats = seats.automation.seats;
        self.automation = Some(seats);
    }
    fn observe_committed_seat(&self, seat: u8) -> Result<CommittedObservation, String> {
        if let Some((seq, ready)) = &self.cached_ready
            && *seq == self.head.sequence
            && let Some(committed) = ready.get(usize::from(seat)).and_then(Option::as_ref)
        {
            return Ok(committed.clone());
        }
        observe_committed(&self.game, seat)
    }
    fn observe_seat(&self, seat: u8) -> Result<Observation, String> {
        if let Some((seq, ready)) = &self.cached_ready
            && *seq == self.head.sequence
            && let Some(committed) = ready.get(usize::from(seat)).and_then(Option::as_ref)
        {
            return Ok(committed.to_observation());
        }
        observe(&self.game, seat)
    }
    /// One broker step (an advance or a clock control), then every automated
    /// decision it exposes. Commits inside the step sync once, before the reply.
    pub fn step(
        &mut self,
        now: Instant,
        operation: impl FnOnce(&mut Self, Instant) -> Result<ExecutionStatus, String>,
    ) -> Result<ExecutionStatus, String> {
        if self.halted {
            return Err("worker is halted".into());
        }
        self.store.begin_batch()?;
        let result = operation(self, now).and_then(|_| self.automate());
        // The step's last record binds the digest of the state it left, and
        // every `SNAPSHOT_RECORDS` that state's snapshot too.
        let due = self.head.sequence >= self.snapshot_sequence + SNAPSHOT_RECORDS;
        let digest = match self.head.state_sha256 {
            None if due => self
                .game
                .snapshot_with_digest()
                .map(|(snapshot, digest)| (Some(digest), Some(snapshot))),
            None => self.game.state_digest().map(|digest| (Some(digest), None)),
            Some(_) => Ok((None, None)),
        };
        let synced = digest.and_then(|(digest, snapshot)| self.store.end_batch(digest, snapshot));
        match synced {
            Ok(Some(head)) => {
                if due {
                    self.snapshot_sequence = head.sequence;
                }
                self.head = head;
            }
            Ok(None) => {}
            Err(reason) => {
                self.halted = true;
                result?;
                return Err(format!(
                    "durable step commit failed; worker halted: {reason}"
                ));
            }
        }
        let bounded = result?;
        // An automated seat still ready (step bound or pacing) reports Running
        // so the broker steps again instead of waiting for a clock tick.
        let pending = matches!(self.host.phase, WorkerPhase::Waiting)
            && (bounded
                || self.automation.as_ref().is_some_and(|seats| {
                    (0..4u8).any(|s| seats.automated(s) && self.host.ready[usize::from(s)])
                }));
        Ok(if pending {
            ExecutionStatus::Running
        } else {
            self.host.phase.execution_status()
        })
    }
    /// Answers pending automated-seat decisions, advancing between them, until
    /// another seat must act, the game stops or the step bound is reached.
    /// Each answer is the seat's own submission: same decoder, revision check
    /// and core validation as a human command.
    /// True when the step bound ended it with work possibly left.
    fn automate(&mut self) -> Result<bool, String> {
        let mut seats = self
            .automation
            .take()
            .unwrap_or_else(|| crate::policy::Seats::scripted(Default::default()));
        let result = self.automate_with(&mut seats);
        self.automation = Some(seats);
        result
    }
    fn automate_with(&mut self, seats: &mut crate::policy::Seats) -> Result<bool, String> {
        let pace = seats.automation.pace;
        let (mut answered, mut advances) = (0, 0);
        let started = Instant::now();
        // The last thing done was an autopilot answer, not yet advanced past.
        let mut piloted = false;
        loop {
            if self.halted {
                return Ok(false);
            }
            // A step does one thing at least before its bounds end it.
            let spent = answered + advances > 0
                && (answered >= AUTOMATED_STEPS
                    || advances >= 4 * AUTOMATED_STEPS
                    || started.elapsed() >= self.step_budget);
            match self.host.phase {
                WorkerPhase::Running => {
                    if spent && !piloted {
                        return Ok(true);
                    }
                    self.advance(Instant::now())?;
                    advances += 1;
                    piloted = false;
                    continue;
                }
                WorkerPhase::Waiting => {}
                _ => break,
            }
            // A seat's own autopilot answers first, past the soft bound, and
            // is never paced: the decisions it answers never reach a step
            // boundary, so the client never sees one open and answers it too.
            if let Some((seat, token, answer, pass)) = self.piloted(seats)? {
                answered += 1;
                piloted = self.piloted_answer(seat, token.clone(), answer)?;
                let pilot = &mut self.autopilot[usize::from(seat)];
                if piloted {
                    if let Some(pass) = pass {
                        pilot.record(pass);
                    }
                } else {
                    pilot.pay = None;
                    pilot.skip = Some(token);
                }
                continue;
            }
            if spent {
                return Ok(true);
            }
            let Some(seat) =
                (0..4u8).find(|&s| seats.automated(s) && self.host.ready[usize::from(s)])
            else {
                break;
            };
            if !pace.is_zero() && answered > 0 {
                // Paced: one decision per step, so each one is published.
                break;
            }
            let accepted = self.automated_answer(seats, seat, pace);
            self.last_automated = Some(Instant::now());
            answered += 1;
            match accepted {
                Ok(true) => {}
                // A storage failure halts the worker; recovery owns it.
                Err(error) if self.halted => return Err(error),
                // Anything else would repeat after recovery: pause instead.
                Ok(false) | Err(_) => {
                    self.streak = None;
                    self.clock(
                        ClockControl::ResourcePause {
                            reason: PauseReason::AutomationFailed,
                        },
                        Instant::now(),
                    )?;
                    break;
                }
            }
        }
        Ok(false)
    }
    /// The first non-automated ready seat whose autopilot answers its decision.
    fn piloted(&mut self, seats: &crate::policy::Seats) -> Result<Option<PilotedAnswer>, String> {
        for seat in 0..4u8 {
            let index = usize::from(seat);
            let pilot = &self.autopilot[index];
            if seats.automated(seat)
                || !self.host.ready[index]
                || (pilot.stops.is_none() && pilot.pay.is_none())
            {
                continue;
            }
            let Ok(observation) = self.observe_seat(seat) else {
                continue;
            };
            self.autopilot[index].expire(&observation.view);
            let Some(token) = observation.decision.as_ref().map(|d| d.id.clone()) else {
                continue;
            };
            if let Some((answer, pass)) = self.autopilot[index].answer(&observation) {
                return Ok(Some((seat, token, answer, pass)));
            }
        }
        Ok(None)
    }
    /// An autopilot answer, submitted as the seat's own command.
    fn piloted_answer(
        &mut self,
        seat: u8,
        token: mtg_core::DecisionToken,
        answer: Answer,
    ) -> Result<bool, String> {
        let key = sha256(
            format!(
                "mtg-server autopilot\0{}\0{seat}\0{}",
                self.identity.match_id,
                serde_json::to_string(&token).map_err(|e| e.to_string())?
            )
            .as_bytes(),
        );
        let request = CommandEnvelope {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            command_id: key[..32].into(),
            expected_revision: Counter::new(self.host.viewer_cursors[usize::from(seat)]),
            command: CommandBody::Decision { token, answer },
        };
        Ok(matches!(
            self.submit_local(seat, request, Instant::now())?,
            SubmissionResult::Accepted { .. }
        ))
    }
    /// The id of the seat's open decision, if any.
    pub fn open_decision(&self, seat: u8) -> Option<mtg_core::DecisionToken> {
        if let Some((seq, ready)) = &self.cached_ready
            && *seq == self.head.sequence
            && let Some(committed) = ready.get(usize::from(seat)).and_then(Option::as_ref)
        {
            return committed
                .decision
                .as_ref()
                .filter(|d| d.player.0 == seat)
                .map(|d| d.id.clone());
        }
        observe(&self.game, seat)
            .ok()?
            .decision
            .filter(|d| d.player.0 == seat)
            .map(|d| d.id)
    }
    /// Replaces the seat's stops when sent, notes the decision it asked the
    /// host to answer, and starts auto-pay when asked for the open payment
    /// decision at the seat's current revision and core advises one. The
    /// decision open now is never answered by new stops unless asked: the
    /// player may be answering it. True when auto-pay started.
    pub fn set_autopilot(
        &mut self,
        seat: u8,
        request: crate::protocol::AutopilotRequest,
    ) -> Result<bool, String> {
        if seat >= 4 || self.halted {
            return Err("invalid autopilot seat".into());
        }
        // Setup has no observation yet: the stops wait for the first decision.
        let observation = self.observe_seat(seat).ok();
        let open = observation
            .as_ref()
            .and_then(|obs| obs.decision.as_ref())
            .filter(|d| d.player.0 == seat)
            .map(|d| d.id.clone());
        // A yield and the answer that takes it are one request. A late
        // answer must not install its yield over the next decision.
        if request.answer.is_some() && request.answer != open {
            return Ok(false);
        }
        let revision = self.store.viewer_cursor(seat)?;
        let pilot = &mut self.autopilot[usize::from(seat)];
        pilot.asked = request.answer;
        if request.stops.is_some() || request.pay.is_some() {
            if let Some(stops) = request.stops {
                pilot.stops = Some(stops);
            }
            pilot.skip = open.clone();
            pilot.pay = None;
        }
        let Some(pay) = request.pay else {
            return Ok(false);
        };
        let Some(observation) = observation else {
            return Ok(false);
        };
        if !matches!(self.host.phase, WorkerPhase::Waiting)
            || pay.expected_revision.get() != revision
            || open.as_ref() != Some(&pay.token)
        {
            return Ok(false);
        }
        if pay.plan.is_none() && !pay.taps.is_empty() {
            return Ok(false);
        }
        let client = pay.plan.map(|plan| (plan, pay.taps));
        let Some(paying) = crate::autopilot::plan(&self.catalog, &observation, client) else {
            return Ok(false);
        };
        if !paying.taps.is_empty() {
            let Some(
                shape @ mtg_core::Shape::Pay {
                    step: mtg_core::PayStep::Produce { tapped, .. },
                    ..
                },
            ) = observation.decision.as_ref().map(|d| &d.shape)
            else {
                return Ok(false);
            };
            let pay = mtg_core::PayAnswer::Tap {
                picks: paying.taps.clone(),
            };
            if !paying.taps.starts_with(tapped)
                || paying.taps.iter().any(|pick| pick.pay.is_none())
                || shape.check(&mtg_core::Answer::Pay { pay }).is_err()
            {
                return Ok(false);
            }
        }
        pilot.skip = None;
        pilot.pay = Some(paying);
        Ok(true)
    }
    /// The seat's autopilot status after a request; its ask is spent.
    pub fn autopilot_status(&mut self, seat: u8) -> Option<crate::protocol::PilotStatus> {
        let observation = self.observe_seat(seat).ok();
        let pilot = self.autopilot.get_mut(usize::from(seat))?;
        pilot.asked = None;
        pilot.status(observation.as_ref())
    }
    /// One automated answer, submitted as the seat's own command. Pacing and
    /// policy time are host time, charged to no seat's clock.
    fn automated_answer(
        &mut self,
        seats: &mut crate::policy::Seats,
        seat: u8,
        pace: std::time::Duration,
    ) -> Result<bool, String> {
        let busy = Instant::now();
        if !pace.is_zero()
            && let Some(last) = self.last_automated
        {
            std::thread::sleep((last + pace).saturating_duration_since(Instant::now()));
        }
        let committed = self.observe_committed_seat(seat)?;
        let token = committed
            .decision
            .as_ref()
            .ok_or("automated seat lost its decision")?
            .id
            .clone();
        // A seat that keeps answering within one step makes no progress.
        let at = (seat, committed.turn_number(), committed.turn_step());
        let run = match self.streak {
            Some((last, run)) if last == at => run + 1,
            _ => 1,
        };
        self.streak = Some((at, run));
        if run > self.streak_limit {
            return Ok(false);
        }
        // Command ID and policy seed derive from the public decision
        // token, never from the match's private seed.
        let key = sha256(
            format!(
                "mtg-server automated seat\0{}\0{seat}\0{}",
                self.identity.match_id,
                serde_json::to_string(&token).map_err(|e| e.to_string())?
            )
            .as_bytes(),
        );
        let seed = u64::from_str_radix(&key[32..48], 16).map_err(|e| e.to_string())?;
        let answer = seats.decide_committed(seat, &committed, seed);
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(busy.elapsed())
                    .ok_or("clock anchor overflow")?,
            );
        }
        let refused = match answer {
            Ok(answer) => match self.automated_submit(seat, &token, &key, 0, answer.clone())? {
                SubmissionResult::Accepted { .. } => return Ok(true),
                SubmissionResult::Rejected {
                    reason: RejectionReason::InvalidResponse,
                    ..
                } => Some(answer),
                _ => return Ok(false),
            },
            Err(_) => None,
        };
        // Core refused the policy's answer (or it gave none): the first
        // structurally valid alternative core accepts on a fork, before the
        // match pauses. A dry run journals nothing and, like the policy's
        // time, is charged to no seat's clock.
        let searching = Instant::now();
        let shape = &committed
            .decision
            .as_ref()
            .ok_or("automated seat lost its decision")?
            .shape;
        let retry = crate::policy::alternatives(shape)
            .into_iter()
            .filter(|answer| refused.as_ref() != Some(answer))
            .find(|answer| {
                apply_input(
                    &mut self.game.fork(),
                    &CoreOperation::Decision {
                        seat: PlayerId(seat),
                        token: token.clone(),
                        answer: answer.clone(),
                    },
                )
                .is_ok()
            });
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(searching.elapsed())
                    .ok_or("clock anchor overflow")?,
            );
        }
        let Some(answer) = retry else {
            return Ok(false);
        };
        Ok(matches!(
            self.automated_submit(seat, &token, &key, 1, answer)?,
            SubmissionResult::Accepted { .. }
        ))
    }
    /// One automated submission. Attempt 0 keeps the token-derived command
    /// ID; a retry derives its own, as an ID never carries two bodies.
    fn automated_submit(
        &mut self,
        seat: u8,
        token: &mtg_core::DecisionToken,
        key: &str,
        attempt: u8,
        answer: Answer,
    ) -> Result<SubmissionResult, String> {
        let command_id = if attempt == 0 {
            key[..32].into()
        } else {
            sha256(format!("{key}\0retry {attempt}").as_bytes())[..32].into()
        };
        let request = CommandEnvelope {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            command_id,
            expected_revision: Counter::new(self.host.viewer_cursors[usize::from(seat)]),
            command: CommandBody::Decision {
                token: token.clone(),
                answer,
            },
        };
        self.submit_local(seat, request, Instant::now())
    }
    pub fn clock(
        &mut self,
        control: ClockControl,
        now: Instant,
    ) -> Result<ExecutionStatus, String> {
        let busy = Instant::now();
        let result = self.clock_inner(control, now, false);
        let duration = busy.elapsed();
        if let Some(anchor) = self.last_sample {
            self.last_sample = Some(
                anchor
                    .checked_add(duration)
                    .ok_or("clock anchor overflow")?,
            );
        }
        result
    }
    /// A planned stop records the waiting time skipped ticks left uncharged;
    /// only a crash refunds it.
    pub fn flush_clock(&mut self, now: Instant) -> Result<(), String> {
        if self.halted || self.host.phase != WorkerPhase::Waiting {
            return Ok(());
        }
        self.clock_inner(ClockControl::Tick, now, true).map(|_| ())
    }
    fn clock_inner(
        &mut self,
        control: ClockControl,
        now: Instant,
        flush: bool,
    ) -> Result<ExecutionStatus, String> {
        if self.halted {
            return Err("worker is halted".into());
        }
        let elapsed = self.elapsed(now)?;
        let mut host = self.host.clone();
        debit(&mut host, elapsed);
        apply_control(&mut host, control)?;
        // A tick that changes no phase writes nothing: its elapsed time stays
        // uncharged here and the next committed operation records it. A crash
        // before then never charges that time.
        if control == ClockControl::Tick
            && host.phase == self.host.phase
            && (!flush || host.remaining_ns == self.host.remaining_ns)
        {
            return Ok(self.host.phase.execution_status());
        }
        let pubs = publications(
            &self.game,
            &self.recent,
            &self.host,
            &mut host,
            false,
            None,
            None,
            [false; 4],
        )?;
        self.commit(
            CandidateState {
                game: self.game.fork(),
                host,
                execution_updates: vec![],
            },
            Action::Clock { control },
            elapsed,
            pubs,
            None,
            now,
        )?;
        Ok(self.host.phase.execution_status())
    }
}
fn bind_pending(
    game: &Game,
    host: &mut HostState,
    operation: &CoreOperation,
    command_id: &str,
) -> Result<(), String> {
    let counts = game.accepted_input_counts()?;
    let (seat, identity) = match operation {
        CoreOperation::Decision { seat, .. } => {
            let input = game
                .journal()
                .last()
                .ok_or("accepted decision missing journal input")?;
            if input.player != *seat {
                return Err("accepted decision player mismatch".into());
            }
            (
                *seat,
                CoreInputIdentity::Decision {
                    journal_ordinal: counts
                        .decisions
                        .checked_sub(1)
                        .ok_or("missing accepted decision")?,
                    decision_id: input.decision_id,
                    player: *seat,
                },
            )
        }
        CoreOperation::Concede { seat } => (
            *seat,
            CoreInputIdentity::Concession {
                concession_ordinal: counts
                    .concessions
                    .checked_sub(1)
                    .ok_or("missing accepted concession")?,
                player: *seat,
            },
        ),
        CoreOperation::Advance { .. } => return Err("advance cannot bind a new command".into()),
    };
    if host.outstanding.len() >= 4
        || host
            .outstanding
            .iter()
            .any(|p| p.identity == identity || (p.seat == seat.0 && p.command_id == command_id))
    {
        return Err("outstanding command identity bound".into());
    }
    host.outstanding.push(PendingCommand {
        seat: seat.0,
        command_id: command_id.into(),
        identity,
    });
    Ok(())
}
fn process_facts(
    host: &mut HostState,
    facts: &[InputProcessingFact],
    before: u64,
    after: u64,
) -> Result<Vec<ExecutionUpdate>, String> {
    if facts.len() > 4 {
        return Err("input processing fact bound".into());
    }
    let mut previous = before;
    let mut updates = Vec::with_capacity(facts.len());
    for fact in facts {
        if fact.boundary <= before || fact.boundary < previous || fact.boundary > after {
            return Err("input processing boundary mismatch".into());
        }
        previous = fact.boundary;
        let index = host
            .outstanding
            .iter()
            .position(|p| p.identity == fact.identity)
            .ok_or("consumption fact lacks outstanding accepted command")?;
        let pending = host.outstanding.remove(index);
        let status = match (&fact.identity, &fact.cause) {
            (CoreInputIdentity::Decision { .. }, InputProcessingCause::RulesStep)
            | (CoreInputIdentity::Concession { .. }, InputProcessingCause::DepartureStep) => {
                CommandExecutionStatus::ConsumedByRules
            }
            (CoreInputIdentity::Decision { .. }, InputProcessingCause::DepartureStep) => {
                CommandExecutionStatus::DiscardedByDeparture
            }
            _ => return Err("invalid concession processing cause".into()),
        };
        updates.push(ExecutionUpdate {
            seat: pending.seat,
            command_id: pending.command_id,
            status,
        });
    }
    Ok(updates)
}
fn apply_input(game: &mut Game, operation: &CoreOperation) -> Result<(), String> {
    match operation {
        CoreOperation::Decision {
            seat,
            token,
            answer,
        } => {
            let result = query(
                game,
                game.check_player_response(
                    *seat,
                    token.clone(),
                    answer.clone(),
                    Budget::new(QUANTUM),
                ),
            )?;
            let QueryValue::Validated(receipt) = result else {
                return Err("validation returned wrong query value".into());
            };
            game.submit(receipt)
        }
        CoreOperation::Concede { seat } => game.concede(*seat),
        CoreOperation::Advance { .. } => Err("not a core input".into()),
    }
}
fn apply_control(host: &mut HostState, control: ClockControl) -> Result<(), String> {
    if matches!(
        host.phase,
        WorkerPhase::Faulted | WorkerPhase::Finished { .. }
    ) {
        return Err("terminal/faulted worker cannot change clock state".into());
    }
    match control {
        ClockControl::Tick => {}
        ClockControl::Pause => {
            host.phase = WorkerPhase::Paused {
                reason: PauseReason::Operator,
            }
        }
        ClockControl::Resume => {
            if !matches!(host.phase, WorkerPhase::Paused { .. }) {
                return Err("worker is not paused".into());
            }
            if host
                .ready
                .iter()
                .zip(host.remaining_ns)
                .any(|(ready, left)| *ready && left == 0)
            {
                return Err("exhausted clock cannot be refilled by resume".into());
            }
            host.phase = if host.ready.iter().any(|ready| *ready) {
                WorkerPhase::Waiting
            } else {
                WorkerPhase::Running
            };
        }
        ClockControl::ResourcePause { reason } => {
            if !matches!(
                reason,
                PauseReason::QueryLimit
                    | PauseReason::PublicationLimit
                    | PauseReason::AutomationFailed
            ) {
                return Err("invalid resource pause cause".into());
            }
            host.phase = WorkerPhase::Paused { reason };
        }
    }
    Ok(())
}
/// A staged record's digest proof job, if it binds one, and its command key.
type StagedRecord = (Option<AfterHashJob>, Option<(u8, String)>);
struct ReplayCursor {
    game: Game,
    host: HostState,
    recent: Recent,
    expected_head: Head,
}
impl ReplayCursor {
    fn stage_record(
        &mut self,
        store: &MatchStore,
        decoder: &crate::protocol::CommandDecoder,
        durable: DurableRecord,
    ) -> Result<StagedRecord, String> {
        // Checkpoint0's actual digest is proven before this private cursor is
        // built. Expected heads may be unproved WITHIN a six-record batch;
        // every exact candidate snapshot is hashed and matched at its barrier.
        // Such cursor progress never installs a Worker or publishes anything.
        if durable.head.sequence
            != self
                .expected_head
                .sequence
                .checked_add(1)
                .ok_or("record sequence overflow")?
            || durable.before_boundary != self.expected_head.boundary
            || durable.before_state_sha256 != self.expected_head.state_sha256
            || self.game.rule_boundary() != durable.before_boundary
        {
            return Err("operation before-boundary/hash/sequence mismatch".into());
        }
        let record: WorkerRecord = strict_read(&canonical(&durable.record)?)?;
        if record.worker_record_version != VERSION
            || record.before_host_sha256 != digest(&self.host)?
        {
            return Err("worker record version/host mismatch".into());
        }
        let before = self.host.clone();
        let mut host = before.clone();
        debit(&mut host, record.elapsed_ns);
        let mut candidate = self.game.fork();
        let mut coherent = false;
        let mut terminal = None;
        let mut expected_command = None;
        let mut execution_updates = vec![];
        match &record.action {
            Action::Core { operation, command } => {
                if matches!(
                    host.phase,
                    WorkerPhase::Paused { .. }
                        | WorkerPhase::Faulted
                        | WorkerPhase::Finished { .. }
                ) {
                    return Err("record applies core work while stopped".into());
                }
                match operation {
                    CoreOperation::Advance {
                        budget,
                        expected_return,
                        processed,
                    } => {
                        if *budget != QUANTUM
                            || command.is_some()
                            || !matches!(host.phase, WorkerPhase::Running)
                        {
                            return Err("invalid automatic operation contract".into());
                        }
                        let report = candidate.advance_with_report(Budget::new(*budget));
                        let actual = AdvanceStop::from_advance(report.advance);
                        if actual != *expected_return || report.processed != *processed {
                            return Err("recorded advance return/consumption facts differ".into());
                        }
                        execution_updates = process_facts(
                            &mut host,
                            &report.processed,
                            self.expected_head.boundary,
                            candidate.rule_boundary(),
                        )?;
                        (coherent, terminal) = finish_advance(&mut host, &actual);
                    }
                    CoreOperation::Decision { .. } | CoreOperation::Concede { .. } => {
                        let (seat, request) = command
                            .as_ref()
                            .ok_or("accepted operation lacks command metadata")?
                            .request(operation)?;
                        decoder.decode(&canonical(&request)?)?;
                        if seat >= 4
                            || request.expected_revision.get()
                                != before.viewer_cursors[usize::from(seat)]
                        {
                            return Err("accepted record uses wrong viewer revision".into());
                        }
                        apply_input(&mut candidate, operation)?;
                        bind_pending(&candidate, &mut host, operation, &request.command_id)?;
                        host.phase = WorkerPhase::Running;
                        host.ready = [false; 4];
                        expected_command = Some((
                            seat,
                            request.clone(),
                            SubmissionResult::Accepted {
                                command_id: request.command_id.clone(),
                            },
                        ));
                    }
                }
            }
            Action::Rejected {
                seat,
                request,
                reason,
            } => {
                if *seat >= 4 {
                    return Err("rejected record has invalid seat".into());
                }
                decoder.decode(&canonical(request)?)?;
                let expected = if matches!(host.phase, WorkerPhase::Finished { .. }) {
                    RejectionReason::AlreadyFinished
                } else if matches!(
                    host.phase,
                    WorkerPhase::Paused { .. } | WorkerPhase::Faulted
                ) {
                    RejectionReason::ResourcePaused
                } else if request.expected_revision.get()
                    != before.viewer_cursors[usize::from(*seat)]
                {
                    RejectionReason::StaleRevision
                } else {
                    let operation = match &request.command {
                        CommandBody::Decision { token, answer } => CoreOperation::Decision {
                            seat: PlayerId(*seat),
                            token: token.clone(),
                            answer: answer.clone(),
                        },
                        CommandBody::Concede => CoreOperation::Concede {
                            seat: PlayerId(*seat),
                        },
                    };
                    match apply_input(&mut candidate, &operation) {
                        Ok(()) => return Err("rejected record contains a valid core input".into()),
                        Err(reason) if reason == "query resource bound" => {
                            host.phase = WorkerPhase::Paused {
                                reason: PauseReason::QueryLimit,
                            };
                            RejectionReason::ResourcePaused
                        }
                        Err(_) => RejectionReason::InvalidResponse,
                    }
                };
                if expected != *reason {
                    return Err("durable rejection reason differs".into());
                }
                candidate = self.game.fork();
                expected_command = Some((
                    *seat,
                    request.clone(),
                    SubmissionResult::Rejected {
                        command_id: request.command_id.clone(),
                        reason: *reason,
                    },
                ));
            }
            Action::Cancelled { seat, request } => {
                if *seat >= 4 {
                    return Err("cancel record has invalid seat".into());
                }
                decoder.decode(&canonical(request)?)?;
                // No core validation, input conversion, submission or advance.
                expected_command = Some((
                    *seat,
                    request.clone(),
                    SubmissionResult::Rejected {
                        command_id: request.command_id.clone(),
                        reason: RejectionReason::Cancelled,
                    },
                ));
            }
            Action::Clock { control } => apply_control(&mut host, *control)?,
        }
        let pubs = publications(
            &candidate,
            &self.recent,
            &before,
            &mut host,
            coherent,
            terminal,
            // A replay knows no animation facts: its views carry no events.
            None,
            [true; 4],
        )?;
        if execution_updates != record.execution_updates
            || host != record.after_host
            || candidate.rule_boundary() != durable.head.boundary
        {
            return Err("operation after-state/host/hash mismatch".into());
        }
        if pubs.hashes() != record.publication_hashes {
            return Err("private publication hash mismatch".into());
        }
        for update in &execution_updates {
            let expected = crate::protocol::CommandExecution {
                command_id: update.command_id.clone(),
                status: update.status.clone(),
            };
            if store.execution(update.seat, &update.command_id)? != Some(expected) {
                return Err("command execution disposition differs from committed facts".into());
            }
        }
        if let Some((seat, request, SubmissionResult::Rejected { reason, .. })) = &expected_command
        {
            let status = if *reason == RejectionReason::Cancelled {
                CommandExecutionStatus::Cancelled
            } else {
                CommandExecutionStatus::Rejected { reason: *reason }
            };
            if store.execution(*seat, &request.command_id)?
                != Some(crate::protocol::CommandExecution {
                    command_id: request.command_id.clone(),
                    status,
                })
            {
                return Err("rejected command execution status differs".into());
            }
        }
        let command_key = expected_command
            .as_ref()
            .map(|(seat, request, _)| (*seat, request.command_id.clone()));
        if let Some((seat, request, result)) = expected_command
            && store.existing_submission(seat, &request)? != Some(result)
        {
            return Err("durable command outcome is missing or inconsistent".into());
        }
        // Retain an exact AFTER snapshot for every record that binds a digest
        // (each step's last, every record outside a step), including Clock,
        // Rejected and Cancelled operations whose State is unchanged. Its
        // actual digest is mandatory before this cursor can become a Worker.
        let job = durable.head.state_sha256.is_some().then(|| AfterHashJob {
            expected: durable.head.clone(),
            game: candidate.fork(),
        });
        self.recent.apply(&before.viewer_cursors, pubs);
        self.game = candidate;
        self.host = host;
        self.expected_head = durable.head;
        Ok((job, command_key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "mtg-worker-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn pod(&self) -> PathBuf {
            self.0.join("pod")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn catalog() -> Catalog {
        Catalog::read(include_str!(
            "../../game-engine/tests/fixtures/expected-match-ir.json"
        ))
        .unwrap()
    }
    fn create() -> (Temp, Worker) {
        let temp = Temp::new();
        let worker = Worker::create(
            &temp.pod(),
            catalog(),
            MatchConfig::for_profile("commander-foundations-v1", [3; 32], PlayerId(0)).unwrap(),
            "a1",
            Instant::now(),
        )
        .unwrap();
        (temp, worker)
    }
    fn now(worker: &Worker) -> Instant {
        worker.last_sample.unwrap()
    }
    fn settle(worker: &mut Worker) {
        for _ in 0..1000 {
            if !matches!(worker.host.phase, WorkerPhase::Running) {
                return;
            }
            worker.advance(now(worker)).unwrap();
        }
        panic!("worker progress limit");
    }
    fn decision(worker: &Worker) -> (u8, mtg_core::Decision<mtg_core::Viewer>) {
        for seat in 0..4u8 {
            if let Some(request) = observe(&worker.game, seat).unwrap().decision {
                return (seat, request);
            }
        }
        panic!("no ready request")
    }
    fn request(worker: &Worker, seat: u8, id: u64, body: CommandBody) -> CommandEnvelope {
        CommandEnvelope {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            command_id: format!("{id:032x}"),
            expected_revision: Counter::new(worker.host.viewer_cursors[usize::from(seat)]),
            command: body,
        }
    }
    fn keep(worker: &Worker, id: u64) -> (u8, CommandEnvelope) {
        let (seat, r) = decision(worker);
        assert!(matches!(r.reason, mtg_core::Reason::OpeningHand { .. }));
        (
            seat,
            request(
                worker,
                seat,
                id,
                CommandBody::Decision {
                    token: r.id.clone(),
                    answer: r
                        .pick_one(&mtg_core::Candidate::Flag {
                            flag: mtg_core::Flag::Keep,
                        })
                        .unwrap(),
                },
            ),
        )
    }

    fn mutate_record(directory: &Path, mutate: impl FnOnce(&mut serde_json::Value)) {
        let db = rusqlite::Connection::open(directory.join("match.sqlite3")).unwrap();
        let body: String = db
            .query_row("SELECT body FROM records WHERE sequence=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&body).unwrap();
        mutate(&mut value);
        db.execute(
            "UPDATE records SET body=?1 WHERE sequence=1",
            [canonical(&value).unwrap()],
        )
        .unwrap();
    }
    #[test]
    fn automated_seats_answer_through_the_command_path_and_fall_back_to_scripted() {
        use crate::policy::{Automation, PolicyInput, Scripted, SeatPolicy, Seats, Threaded};
        struct Slow(Scripted);
        impl SeatPolicy for Slow {
            fn decide(&mut self, input: &PolicyInput<'_>) -> Result<Answer, String> {
                std::thread::sleep(Duration::from_millis(30));
                self.0.decide(input)
            }
        }
        struct Broken;
        impl SeatPolicy for Broken {
            fn decide(&mut self, _: &PolicyInput<'_>) -> Result<Answer, String> {
                Err("broken".into())
            }
        }
        let (temp, mut worker) = create();
        let automation = Automation {
            seats: [false, true, true, true],
            pace: Duration::ZERO,
        };
        worker.set_automation(
            Seats::scripted(automation)
                .with_policy(
                    1,
                    Box::new(Threaded::spawn(Slow(Scripted::default()))),
                    Duration::from_millis(2),
                )
                .with_policy(2, Box::new(Broken), Duration::from_millis(50)),
        );
        // Seat 0 follows its stream as a client does: each change rebuilds
        // the digest it names, within one turn; each turn starts full.
        let (mut cursor, mut view, mut changed, mut turns) = (0, None, 0, vec![]);
        let mut follow = |worker: &Worker| loop {
            let page = worker.stream_page(0, cursor, 32).unwrap().decode().unwrap();
            for entry in page.entries {
                match entry.publication {
                    Publication::ViewReplaced { observation, .. } => {
                        turns.push(observation.view.turn.number);
                        view = Some(serde_json::to_value(observation).unwrap());
                    }
                    Publication::ViewChanged {
                        changes, digest, ..
                    } => {
                        let view = view.as_mut().unwrap();
                        crate::views::apply(view, &changes);
                        assert_eq!(mtg_contracts::digest(view).unwrap(), digest);
                        assert_eq!(view["view"]["turn"]["number"], turns[turns.len() - 1]);
                        changed += 1;
                    }
                    _ => {}
                }
            }
            cursor = page.next.get();
            if !page.has_more {
                return view.clone().unwrap();
            }
        };
        let mut human = Scripted::default();
        let mut status = worker.step(Instant::now(), Worker::advance).unwrap();
        for id in 0..60 {
            while matches!(status, ExecutionStatus::Running) {
                status = worker.step(Instant::now(), Worker::advance).unwrap();
            }
            follow(&worker);
            // Only the human seat is ever left to act.
            assert!(matches!(status, ExecutionStatus::Waiting));
            assert_eq!(worker.host.ready, [true, false, false, false]);
            let observation = observe(&worker.game, 0).unwrap();
            let token = observation.decision.as_ref().unwrap().id.clone();
            let input = PolicyInput {
                seat: 0,
                observation: &observation,
                seed: 0,
                deadline: Instant::now(),
            };
            let answer = human.decide(&input).unwrap();
            let request = request(&worker, 0, id, CommandBody::Decision { token, answer });
            assert!(matches!(
                worker.submit(0, request, Instant::now()).unwrap(),
                SubmissionResult::Accepted { .. }
            ));
            status = ExecutionStatus::Running;
        }
        let crate::protocol::ResumeState::Available { observation } =
            worker.resume(0).unwrap().state
        else {
            panic!("committed view")
        };
        assert_eq!(follow(&worker), serde_json::to_value(observation).unwrap());
        assert!(changed > 0 && turns.windows(2).any(|pair| pair[0] < pair[1]));
        // The scripted seat plays: lands reach its battlefield.
        assert!(
            observe(&worker.game, 3)
                .unwrap()
                .view
                .objects
                .iter()
                .any(|o| {
                    o.controller == PlayerId(3)
                        && o.zone == mtg_core::Zone::Battlefield
                        && o.characteristics
                            .as_ref()
                            .is_some_and(|c| c.kind == mtg_contracts::CardKind::Land)
                })
        );
        // Automated answers are ordinary durable records.
        let head = worker.head.clone();
        drop(worker);
        let recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, head);
        // A crash inside a step drops the whole step: recovery is back at
        // the previous step's digested head.
        let mut worker = recovered;
        let all = Automation::parse("0123@0").unwrap();
        worker.set_automation(Seats::scripted(all));
        worker.store.begin_batch().unwrap();
        worker.automate().unwrap();
        assert!(worker.head.sequence > head.sequence + 1);
        drop(worker);
        let mut worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(worker.head, head);
        // A seat answering past the streak limit in one step pauses the match.
        worker.streak_limit = 1;
        worker.set_automation(Seats::scripted(all));
        while worker.step(Instant::now(), Worker::advance).unwrap() == ExecutionStatus::Running {}
        let stalled = PauseReason::AutomationFailed;
        assert_eq!(worker.host.phase, WorkerPhase::Paused { reason: stalled });
    }
    #[test]
    fn hosted_dynamic_profile_plays_its_deck_projection_and_recovers() {
        use crate::policy::{Automation, Seats};
        let temp = Temp::new();
        let mut config =
            MatchConfig::for_profile("commander-foundations-v1", [3; 32], PlayerId(0)).unwrap();
        config.profile = mtg_core::HOSTED_DYNAMIC_PROFILE.into();
        // The match catalog is exactly the decks' cards.
        let mut projection = catalog();
        projection.definitions.retain(|d| {
            config
                .decks
                .iter()
                .flat_map(|deck| &deck.cards)
                .any(|row| row.oracle_id == d.oracle_id)
        });
        let mut worker = Worker::create(
            &temp.pod(),
            projection.clone(),
            config,
            "a1",
            Instant::now(),
        )
        .unwrap();
        worker.set_automation(Seats::scripted(Automation {
            seats: [true; 4],
            pace: Duration::ZERO,
        }));
        let turn = |worker: &Worker| observe(&worker.game, 0).map_or(0, |o| o.view.turn.number);
        for _ in 0..10_000 {
            if turn(&worker) > 4 {
                break;
            }
            worker.step(Instant::now(), Worker::advance).unwrap();
        }
        assert!(turn(&worker) > 4);
        let head = worker.head.clone();
        drop(worker);
        let recovered = Worker::recover(&temp.pod(), projection, "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, head);
    }
    /// Hold Main 1 and every stack object for the human.
    fn main_pilot() -> crate::protocol::AutopilotRequest {
        use crate::protocol::{AutopilotRequest, PassStops, StackRule};
        use mtg_core::TurnStep;
        AutopilotRequest {
            protocol_version: crate::protocol::PROTOCOL_VERSION,
            stops: Some(PassStops {
                own: vec![TurnStep::PrecombatMain],
                others: vec![],
                stack: StackRule::Always,
                attacked: false,
                idle: false,
                full: false,
                yields: vec![],
                rules: vec![],
                mutes: vec![],
            }),
            pay: None,
            answer: None,
        }
    }
    #[test]
    fn stale_autopilot_answer_does_not_install_its_yield() {
        use crate::protocol::{PassYield, YieldUntil};
        let (_temp, mut worker) = create();
        settle(&mut worker);
        let (seat, keep) = keep(&worker, 1);
        worker.set_autopilot(seat, main_pilot()).unwrap();
        let mut late = main_pilot();
        late.answer = worker.open_decision(seat);
        late.stops.as_mut().unwrap().yields.push(PassYield {
            at: late.answer.clone(),
            until: YieldUntil::Next { turn: 1 },
        });
        worker.submit(seat, keep, now(&worker)).unwrap();
        settle(&mut worker);
        worker.set_autopilot(seat, late).unwrap();
        assert!(worker.autopilot_status(seat).unwrap().yields.is_empty());
    }
    #[test]
    fn autopilot_passes_and_pays_for_the_human_inside_one_step() {
        use crate::policy::{Automation, PolicyInput, Scripted, SeatPolicy, Seats};
        use crate::protocol::AutoPay;
        use mtg_core::mana_advice::{PaymentAdvice, payment_advice};
        use mtg_core::{Reason, TurnStep};
        let (_temp, mut worker) = create();
        worker.set_automation(Seats::scripted(Automation {
            seats: [false, true, true, true],
            pace: Duration::ZERO,
        }));
        // Every step ends at its bound, so each can publish.
        worker.step_budget = Duration::ZERO;
        let pilot = |worker: &mut Worker, pay: Option<AutoPay>| {
            let mut paying = false;
            let mut request = main_pilot();
            request.pay = pay;
            let status = worker
                .step(Instant::now(), |worker, _| {
                    paying = worker.set_autopilot(0, request)?;
                    Ok(worker.host_state().phase.execution_status())
                })
                .unwrap();
            (status, paying)
        };
        let run = |worker: &mut Worker, mut status: ExecutionStatus| {
            for _ in 0..10_000 {
                if !matches!(status, ExecutionStatus::Running) {
                    return status;
                }
                status = worker.step(Instant::now(), Worker::advance).unwrap();
                // One stop: no committed step, bounded ones included, shows
                // the human an empty-stack priority but its Main 1.
                if let crate::protocol::ResumeState::Available { observation: o } =
                    worker.resume(0).unwrap().state
                    && o.view.stack.is_empty()
                    && o.decision
                        .is_some_and(|d| matches!(d.reason, Reason::Priority))
                {
                    let turn = (o.view.turn.step, o.view.turn_owner);
                    assert_eq!(turn, (TurnStep::PrecombatMain, o.view.viewer));
                }
            }
            panic!("worker progress limit");
        };
        let mut human = Scripted::default();
        let mut status = pilot(&mut worker, None).0;
        for id in 0..60 {
            status = run(&mut worker, status);
            assert!(matches!(status, ExecutionStatus::Waiting));
            let observation = observe(&worker.game, 0).unwrap();
            let decision = observation.decision.clone().unwrap();
            if let Some(PaymentAdvice::Plan {
                stack, activations, ..
            }) = payment_advice(&worker.catalog, &observation)
            {
                assert!(!activations.is_empty());
                // A planned option that no longer adds what it showed hands back.
                let pay = crate::autopilot::plan(&worker.catalog, &observation, None).unwrap();
                let mut changed = observation.clone();
                let mut host = crate::autopilot::Autopilot {
                    pay: Some(pay),
                    ..Default::default()
                };
                let Some(mtg_core::Shape::Pay {
                    step: mtg_core::PayStep::Produce { sources, .. },
                    ..
                }) = changed.decision.as_mut().map(|d| &mut d.shape)
                else {
                    panic!("auto-pay starts at a Produce step");
                };
                for option in sources.iter_mut().flat_map(|s| &mut s.options) {
                    option.reversible = !option.reversible;
                }
                assert_eq!(host.answer(&changed), None);
                assert!(host.pay.is_none());
                let expected_revision = Counter::new(worker.host.viewer_cursors[0]);
                let (next, paying) = pilot(
                    &mut worker,
                    Some(AutoPay {
                        expected_revision,
                        token: decision.id,
                        taps: vec![],
                        plan: None,
                    }),
                );
                assert!(paying);
                // One request finished the payment, by any number of host steps.
                run(&mut worker, next);
                let after = observe(&worker.game, 0).unwrap();
                assert!(
                    after
                        .view
                        .stack
                        .iter()
                        .any(|row| row.handle.as_ref() == Some(&stack) && row.cast_complete)
                );
                return;
            }
            let input = PolicyInput {
                seat: 0,
                observation: &observation,
                seed: 0,
                deadline: Instant::now(),
            };
            // The human passes turn 1, so bot turns run before it pays.
            let pass = crate::autopilot::offered_pass(&decision);
            let pass = pass.filter(|_| observation.view.turn.number == 1);
            let answer = pass.unwrap_or_else(|| human.decide(&input).unwrap());
            let request = request(
                &worker,
                0,
                id,
                CommandBody::Decision {
                    token: decision.id.clone(),
                    answer,
                },
            );
            assert!(matches!(
                worker.submit(0, request, Instant::now()).unwrap(),
                SubmissionResult::Accepted { .. }
            ));
            status = ExecutionStatus::Running;
        }
        panic!("the human never paid for a spell");
    }
    #[test]
    fn seat_resume_is_committed_pure_private_and_survives_recovery() {
        use crate::protocol::{ResumeState, resume_schema};
        let (temp, mut worker) = create();
        assert!(matches!(
            worker.resume(0).unwrap().state,
            ResumeState::Pending
        ));
        assert!(worker.resume(4).is_err());
        settle(&mut worker);
        let head = worker.head.clone();
        let host = worker.host.clone();
        let snapshot = worker.game.snapshot().unwrap();
        let validator = jsonschema::draft7::options()
            .build(&serde_json::to_value(resume_schema()).unwrap())
            .unwrap();
        for seat in 0..4 {
            let resume = worker.resume(seat).unwrap();
            assert_eq!(resume.next.get(), host.viewer_cursors[usize::from(seat)]);
            assert_eq!(resume.viewer, PlayerId(seat));
            assert_eq!(resume.match_id, "a1");
            assert!(resume.lifecycle.is_none());
            assert!(resume.outcome.is_none());
            let ResumeState::Available { observation } = &resume.state else {
                panic!("expected committed view")
            };
            assert_eq!(**observation, observe(&worker.game, seat).unwrap());
            for object in &observation.view.objects {
                if matches!(object.zone, mtg_core::Zone::Hand { .. }) {
                    assert_eq!(object.owner, PlayerId(seat));
                }
            }
            validator
                .validate(&serde_json::to_value(&resume).unwrap())
                .unwrap();
            assert_eq!(
                worker
                    .stream_page(seat, resume.next.get(), 32)
                    .unwrap()
                    .entries,
                0
            );
        }
        assert_eq!(head, worker.head);
        assert_eq!(host, worker.host);
        assert_eq!(snapshot, worker.game.snapshot().unwrap());
        let (seat, _) = decision(&worker);
        let before = worker.resume(seat).unwrap();
        let ResumeState::Available { observation } = &before.state else {
            panic!("expected the pending decision");
        };
        assert!(observation.decision.is_some());
        assert!(
            !observation
                .decision_context
                .as_ref()
                .unwrap()
                .candidates
                .is_empty()
        );
        worker.clock(ClockControl::Pause, now(&worker)).unwrap();
        let paused = worker.resume(seat).unwrap();
        assert_eq!(before.state, paused.state);
        assert_eq!(paused.next.get(), before.next.get() + 1);
        assert_eq!(paused.lifecycle, Some(ExecutionStatus::ResourcePaused));
        assert!(paused.outcome.is_none());
        drop(worker);
        let worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(paused, worker.resume(seat).unwrap());
    }
    #[test]
    fn pending_acceptance_is_durable_before_progress_and_retry_precedes_staleness() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        let (seat, input) = keep(&worker, 1);
        let before_boundary = worker.head.boundary;
        let cursor = worker.host.viewer_cursors;
        let accepted = worker.submit(seat, input.clone(), now(&worker)).unwrap();
        assert!(matches!(accepted, SubmissionResult::Accepted { .. }));
        assert_eq!(worker.head.boundary, before_boundary);
        assert_eq!(worker.host.viewer_cursors, cursor);
        assert_eq!(worker.game.journal().len(), 1);
        let digest = worker.state_sha256().unwrap();
        let head = worker.head.clone();
        drop(worker);
        let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, head);
        assert_eq!(recovered.state_sha256().unwrap(), digest);
        assert_eq!(recovered.game.journal().len(), 1);
        let mut reference = recovered.game.fork();
        let expected = AdvanceStop::from_advance(reference.advance(Budget::new(QUANTUM)));
        recovered.advance(now(&recovered)).unwrap();
        assert_eq!(
            recovered.state_sha256().unwrap(),
            reference.state_digest().unwrap()
        );
        assert!(matches!(
            expected,
            AdvanceStop::Awaiting { .. } | AdvanceStop::Suspended
        ));
        let after = recovered.head.clone();
        assert_eq!(
            recovered
                .submit(seat, input.clone(), now(&recovered))
                .unwrap(),
            accepted
        );
        assert_eq!(recovered.head, after);
        assert_eq!(recovered.game.journal().len(), 1);
        let mut conflict = input;
        conflict.command = CommandBody::Concede;
        assert!(recovered.submit(seat, conflict, now(&recovered)).is_err());
    }
    #[test]
    fn clock_debits_only_offered_ready_seat_per_decision_and_expiry_is_not_a_magic_outcome() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        // Every opening hand spends 10 s; the next decision starts a full budget.
        for id in 1..=4 {
            let (seat, input) = keep(&worker, id);
            worker
                .flush_clock(now(&worker) + Duration::from_secs(10))
                .unwrap();
            assert_eq!(
                worker.host.remaining_ns[usize::from(seat)],
                DECISION_CLOCK_NS - 10_000_000_000
            );
            worker.submit(seat, input, now(&worker)).unwrap();
            settle(&mut worker);
        }
        let (seat, _) = decision(&worker);
        let index = usize::from(seat);
        assert_eq!(worker.host.remaining_ns[index], DECISION_CLOCK_NS);
        let before_sha = worker.state_sha256().unwrap();
        let before_cursor = worker.host.viewer_cursors;
        let before_left = worker.host.remaining_ns;
        let head = worker.head.clone();
        // A tick that changes no phase writes nothing; the next committed
        // operation, or a planned stop, records its elapsed time.
        worker
            .clock(ClockControl::Tick, now(&worker) + Duration::from_secs(10))
            .unwrap();
        assert_eq!(worker.head, head);
        assert_eq!(worker.host.remaining_ns, before_left);
        worker
            .flush_clock(now(&worker) + Duration::from_secs(10))
            .unwrap();
        assert_eq!(worker.head.sequence, head.sequence + 1);
        for (other, (left, before)) in worker.host.remaining_ns.iter().zip(before_left).enumerate()
        {
            assert_eq!(
                *left,
                before - if other == index { 10_000_000_000 } else { 0 }
            );
        }
        assert_eq!(worker.host.viewer_cursors, before_cursor);
        assert_eq!(worker.state_sha256().unwrap(), before_sha);
        worker.clock(ClockControl::Pause, now(&worker)).unwrap();
        let left = worker.host.remaining_ns;
        worker
            .clock(ClockControl::Tick, now(&worker) + Duration::from_secs(3600))
            .unwrap();
        assert_eq!(worker.host.remaining_ns, left);
        worker.clock(ClockControl::Resume, now(&worker)).unwrap();
        worker
            .clock(ClockControl::Tick, now(&worker) + Duration::from_secs(1800))
            .unwrap();
        assert_eq!(worker.host.remaining_ns[index], 0);
        assert!(matches!(
            worker.host.phase,
            WorkerPhase::Paused {
                reason: PauseReason::ClockExpired
            }
        ));
        assert_eq!(worker.state_sha256().unwrap(), before_sha);
        // The lifecycle reads the expired seat from the committed head.
        let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
        let record = crate::store::head_record(&db).unwrap().unwrap();
        assert!(clock_expired(&record, index).unwrap());
        assert!(!clock_expired(&record, (index + 1) % 4).unwrap());
        drop(db);
        for seat in 0..4u8 {
            assert!(
                worker
                    .stream_page(seat, 0, 32)
                    .unwrap()
                    .decode()
                    .unwrap()
                    .entries
                    .iter()
                    .all(|entry| !matches!(entry.publication, Publication::Outcome { .. }))
            );
        }
        let state = worker.host.clone();
        drop(worker);
        let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.host, state);
        assert!(
            recovered
                .clock(ClockControl::Resume, now(&recovered))
                .is_err()
        );
    }
    #[test]
    fn events_page_from_memory_and_an_old_cursor_gets_the_latest_publications() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        // Each pause and resume publishes a lifecycle entry to every seat.
        for _ in 0..crate::recent::RECENT / 2 + 8 {
            worker.clock(ClockControl::Pause, now(&worker)).unwrap();
            worker.clock(ClockControl::Resume, now(&worker)).unwrap();
        }
        worker.clock(ClockControl::Pause, now(&worker)).unwrap();
        let head = worker.host.viewer_cursors[0];
        let (_, stored) = worker.store.latest_entries(0).unwrap();
        assert!(matches!(
            stored.as_slice(),
            [
                crate::protocol::StreamEntry {
                    publication: Publication::ViewReplaced { .. },
                    ..
                },
                crate::protocol::StreamEntry {
                    cursor,
                    publication: Publication::Lifecycle { .. },
                },
            ] if cursor.get() == head
        ));
        let pages = |worker: &Worker| {
            let ring = crate::recent::RECENT as u64;
            [0, head - ring - 1, head - ring, head - 3]
                .map(|after| worker.stream_page(0, after, 32).unwrap().decode().unwrap())
        };
        let before = pages(&worker);
        // Cursors older than the ring skip to the latest publication of each kind.
        assert_eq!(before[0].entries, stored);
        assert_eq!(before[1].entries, stored[1..]);
        assert_eq!(before[2].entries.len(), 32);
        assert!(before[2].has_more);
        assert_eq!(before[3].entries.len(), 3);
        for page in [&before[0], &before[1], &before[3]] {
            assert_eq!(page.next.get(), head);
            assert!(!page.has_more);
        }
        drop(worker);
        let worker = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(pages(&worker), before);
    }
    fn replay_history_fixture() -> (Temp, Worker, Game, HostState, Head) {
        let (temp, mut worker) = create();
        let initial_game = worker.game.fork();
        let initial_host = worker.host.clone();
        let initial_head = worker.head.clone();
        settle(&mut worker);
        for id in 1..=4 {
            let (seat, input) = keep(&worker, id);
            worker.submit(seat, input, now(&worker)).unwrap();
            settle(&mut worker);
        }
        worker.clock(ClockControl::Pause, now(&worker)).unwrap();
        worker.clock(ClockControl::Resume, now(&worker)).unwrap();
        let input = request(&worker, 3, 90, CommandBody::Concede);
        worker.submit(3, input, now(&worker)).unwrap();
        settle(&mut worker);
        (temp, worker, initial_game, initial_host, initial_head)
    }
    #[test]
    fn recovery_parallel_hash_chain_matches_old_before_oracle_for_every_record() {
        let (temp, worker, initial_game, initial_host, initial_head) = replay_history_fixture();
        let expected_head = worker.head.clone();
        let expected_host = worker.host.clone();
        let expected_sha = worker.game.state_digest().unwrap();
        let records = worker.store.records_after(0, 128).unwrap();
        assert!(records.len() > 12);
        let mut reference = vec![];
        for serial_oracle in [true, false] {
            let mut cursor = ReplayCursor {
                game: initial_game.fork(),
                host: initial_host.clone(),
                recent: Recent::default(),
                expected_head: initial_head.clone(),
            };
            let mut pool = AfterHashPool::new().unwrap();
            for (index, record) in records.iter().enumerate() {
                if serial_oracle {
                    // The old implementation hashed both sides of EVERY record.
                    assert_eq!(cursor.game.state_digest().ok(), record.before_state_sha256);
                }
                let (job, _) = cursor
                    .stage_record(&worker.store, &worker.decoder, record.clone())
                    .unwrap();
                let job = job.unwrap();
                if serial_oracle {
                    assert_eq!(job.game.state_digest().ok(), job.expected.state_sha256);
                    assert_eq!(job.game.rule_boundary(), job.expected.boundary);
                } else {
                    pool.enqueue(job).unwrap();
                    if (index + 1) % BATCH_SIZE == 0 {
                        pool.barrier().unwrap();
                    }
                }
                let actual = (
                    cursor.expected_head.clone(),
                    cursor.game.state_digest().unwrap(),
                    digest(&cursor.host).unwrap(),
                    cursor.game.replay_journal(),
                );
                if serial_oracle {
                    reference.push(actual);
                } else {
                    assert_eq!(actual, reference[index]);
                }
            }
            pool.finish().unwrap();
            assert_eq!(cursor.expected_head, expected_head);
            assert_eq!(cursor.host, expected_host);
            assert_eq!(cursor.game.state_digest().unwrap(), expected_sha);
        }
        drop(worker);
        let recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.head, expected_head);
        assert_eq!(recovered.host, expected_host);
        assert_eq!(recovered.game.state_digest().unwrap(), expected_sha);
    }
    #[test]
    fn snapshot_and_tail_recovery_matches_a_full_replay() {
        use crate::policy::{Automation, Seats};
        let (temp, mut worker) = create();
        worker.set_automation(Seats::scripted(Automation {
            seats: [true; 4],
            pace: Duration::ZERO,
        }));
        while worker.snapshot_sequence == 0 {
            worker
                .step(now(&worker), |w, at| match w.host.phase {
                    WorkerPhase::Running => w.advance(at),
                    _ => Ok(ExecutionStatus::Waiting),
                })
                .unwrap();
        }
        // Records outside a step form the replayed tail.
        worker.clock(ClockControl::Pause, now(&worker)).unwrap();
        worker.clock(ClockControl::Resume, now(&worker)).unwrap();
        drop(worker);
        let state = |w: Worker| {
            let latest: Vec<_> = (0..4)
                .map(|s| w.recent.latest_entries(s).unwrap())
                .collect();
            (w.head, w.host, w.game.state_digest().unwrap(), latest)
        };
        let recover = || Worker::recover(&temp.pod(), catalog(), "a1", Instant::now());
        let snapshot = recover().unwrap();
        assert!(snapshot.snapshot_sequence + 2 == snapshot.head.sequence);
        let snapshot = state(snapshot);
        let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
        db.execute("UPDATE snapshot SET sequence=sequence-1", [])
            .unwrap();
        assert!(recover().is_err());
        db.execute("DELETE FROM snapshot", []).unwrap();
        assert_eq!(state(recover().unwrap()), snapshot);
    }
    #[test]
    fn exact_recovery_rejects_version_operation_hash_host_and_checkpoint_corruption() {
        for mutate in [
            (|v: &mut serde_json::Value| {
                v["record"]["worker_record_version"] = (VERSION + 1).into()
            }) as fn(&mut serde_json::Value),
            |v| v["record"]["action"]["operation"]["budget"] = 65.into(),
            |v| v["before_state_sha256"] = "0".repeat(64).into(),
            |v| v["record"]["after_host"]["remaining_ns"][0] = 1.into(),
            |v| v["record"]["extra_private_override"] = true.into(),
        ] {
            let (temp, mut worker) = create();
            worker.advance(now(&worker)).unwrap();
            drop(worker);
            mutate_record(&temp.pod(), mutate);
            assert!(Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).is_err());
        }
        let (temp, worker) = create();
        drop(worker);
        let mut file = OpenOptions::new()
            .append(true)
            .open(temp.pod().join("checkpoint0.json"))
            .unwrap();
        file.write_all(b" ").unwrap();
        drop(file);
        assert!(Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).is_err());
    }
    #[test]
    fn failed_transaction_never_publishes_candidate_or_acknowledges_input() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        let (seat, input) = keep(&worker, 4);
        let head = worker.head.clone();
        let cursors = worker.host.viewer_cursors;
        let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
        db.execute_batch("CREATE TRIGGER fail_record BEFORE INSERT ON records BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
        assert!(worker.submit(seat, input.clone(), now(&worker)).is_err());
        assert!(worker.halted);
        assert_eq!(worker.head, head);
        assert_eq!(worker.state_sha256().ok(), head.state_sha256);
        assert!(worker.game.journal().is_empty());
        assert_eq!(worker.host.viewer_cursors, cursors);
        db.execute_batch("DROP TRIGGER fail_record;").unwrap();
        drop(db);
        drop(worker);
        let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert!(matches!(
            recovered.submit(seat, input, now(&recovered)).unwrap(),
            SubmissionResult::Accepted { .. }
        ));
    }
    #[test]
    fn actual_concession_terminal_result_publishes_once_to_every_seat() {
        let (_temp, mut worker) = create();
        settle(&mut worker);
        for seat in 1..4u8 {
            let input = request(&worker, seat, 10 + u64::from(seat), CommandBody::Concede);
            assert!(matches!(
                worker.submit(seat, input, now(&worker)).unwrap(),
                SubmissionResult::Accepted { .. }
            ));
        }
        settle(&mut worker);
        assert_eq!(
            worker.host.phase,
            WorkerPhase::Finished {
                result: RulesResult::Win {
                    player: PlayerId(0)
                }
            }
        );
        for seat in 0..4u8 {
            let page = worker.stream_page(seat, 0, 32).unwrap().decode().unwrap();
            assert_eq!(
                page.entries
                    .iter()
                    .filter(|entry| matches!(
                        entry.publication,
                        Publication::Outcome {
                            result: RulesResult::Win {
                                player: PlayerId(0)
                            }
                        }
                    ))
                    .count(),
                1
            );
        }
        let head = worker.head.clone();
        assert_eq!(
            worker.advance(now(&worker)).unwrap(),
            ExecutionStatus::Finished
        );
        assert_eq!(worker.head, head);
    }
    #[test]
    fn queued_cancel_is_durable_immutable_and_never_applies_core_input() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        let (seat, mut input) = keep(&worker, 50);
        // Cancellation is host-only and precedes viewer freshness/core validation.
        input.expected_revision = Counter::new(0);
        let before = worker.head.clone();
        let journal = worker.game.journal().clone();
        let cursor = worker.host.viewer_cursors;
        let result = worker
            .cancel_queued(seat, input.clone(), now(&worker) + Duration::from_secs(7))
            .unwrap();
        assert_eq!(
            result,
            SubmissionResult::Rejected {
                command_id: input.command_id.clone(),
                reason: RejectionReason::Cancelled,
            }
        );
        assert_eq!(worker.head.boundary, before.boundary);
        assert_eq!(worker.head.state_sha256, before.state_sha256);
        assert_eq!(worker.game.journal(), &journal);
        assert_eq!(worker.host.viewer_cursors, cursor);
        for (other, remaining) in worker.host.remaining_ns.iter().enumerate() {
            assert_eq!(
                *remaining,
                DECISION_CLOCK_NS
                    - if other == usize::from(seat) {
                        7_000_000_000
                    } else {
                        0
                    }
            );
        }
        let host = worker.host.clone();
        let head = worker.head.clone();
        drop(worker);
        let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(recovered.host, host);
        assert_eq!(recovered.head, head);
        assert_eq!(
            recovered
                .submit(seat, input.clone(), now(&recovered))
                .unwrap(),
            result
        );
        assert_eq!(
            recovered
                .cancel_queued(seat, input.clone(), now(&recovered))
                .unwrap(),
            result
        );
        assert_eq!(recovered.head, head);
        assert_eq!(recovered.game.journal(), &journal);
        let mut conflicting = input;
        conflicting.command = CommandBody::Concede;
        assert!(
            recovered
                .cancel_queued(seat, conflicting.clone(), now(&recovered))
                .is_err()
        );
        assert!(
            recovered
                .submit(seat, conflicting, now(&recovered))
                .is_err()
        );
        assert_eq!(recovered.head, head);
    }
    fn command_status(
        worker: &Worker,
        seat: u8,
        input: &CommandEnvelope,
    ) -> CommandExecutionStatus {
        worker
            .command_execution(seat, &input.command_id)
            .unwrap()
            .unwrap()
            .status
    }
    #[test]
    fn execution_stays_pending_until_exact_consumption_and_survives_recovery() {
        let (temp, mut worker) = create();
        settle(&mut worker);
        assert_eq!(
            worker.host.phase.execution_status(),
            ExecutionStatus::Waiting
        );
        let (seat, input) = keep(&worker, 60);
        worker.submit(seat, input.clone(), now(&worker)).unwrap();
        assert_eq!(
            command_status(&worker, seat, &input),
            CommandExecutionStatus::Pending
        );
        assert_eq!(worker.host.outstanding.len(), 1);
        let pending = worker.host.outstanding[0].clone();
        assert!(
            matches!(pending.identity, CoreInputIdentity::Decision {journal_ordinal:0,player,..} if player == PlayerId(seat))
        );
        drop(worker);
        let mut recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(
            command_status(&recovered, seat, &input),
            CommandExecutionStatus::Pending
        );
        assert_eq!(recovered.host.outstanding, [pending]);
        let mut reference = recovered.game.fork();
        reference.advance(Budget::new(QUANTUM));
        recovered.advance(now(&recovered)).unwrap();
        assert_eq!(
            recovered.state_sha256().unwrap(),
            reference.state_digest().unwrap()
        );
        assert_eq!(
            command_status(&recovered, seat, &input),
            CommandExecutionStatus::ConsumedByRules
        );
        assert!(recovered.host.outstanding.is_empty());
        let head = recovered.head.clone();
        assert!(matches!(
            recovered
                .submit(seat, input.clone(), now(&recovered))
                .unwrap(),
            SubmissionResult::Accepted { .. }
        ));
        assert_eq!(recovered.head, head);
        drop(recovered);
        let recovered = Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).unwrap();
        assert_eq!(
            command_status(&recovered, seat, &input),
            CommandExecutionStatus::ConsumedByRules
        );
        assert!(recovered.host.outstanding.is_empty());
        assert!(
            recovered
                .command_execution((seat + 1) % 4, &input.command_id)
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn recovery_rejects_forged_consumption_facts_and_execution_dispositions() {
        for mutation in 0..4 {
            let (temp, mut worker) = create();
            settle(&mut worker);
            let (seat, input) = keep(&worker, 66);
            worker.submit(seat, input.clone(), now(&worker)).unwrap();
            worker.advance(now(&worker)).unwrap();
            drop(worker);
            let db = rusqlite::Connection::open(temp.pod().join("match.sqlite3")).unwrap();
            if mutation == 3 {
                db.execute(
                    "UPDATE execution SET status=?1 WHERE seat=?2 AND command_id=?3",
                    rusqlite::params![
                        canonical(&CommandExecutionStatus::Pending).unwrap(),
                        seat,
                        input.command_id
                    ],
                )
                .unwrap();
            } else {
                let (seq, body): (i64, String) = db
                    .query_row(
                        "SELECT sequence,body FROM records ORDER BY sequence DESC LIMIT 1",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap();
                let mut v: serde_json::Value = serde_json::from_str(&body).unwrap();
                match mutation {
                    0 => v["record"]["action"]["operation"]["processed"] = serde_json::json!([]),
                    1 => {
                        v["record"]["action"]["operation"]["processed"][0]["cause"] =
                            "departure_step".into()
                    }
                    2 => {
                        v["record"]["execution_updates"][0]["status"] =
                            serde_json::json!({"status":"discarded_by_departure"})
                    }
                    _ => unreachable!(),
                }
                db.execute(
                    "UPDATE records SET body=?1 WHERE sequence=?2",
                    rusqlite::params![canonical(&v).unwrap(), seq],
                )
                .unwrap();
            }
            drop(db);
            assert!(
                Worker::recover(&temp.pod(), catalog(), "a1", Instant::now()).is_err(),
                "mutation {mutation}"
            );
        }
    }

    /// CR 705, 706: a published coin flip and die roll cross the hosted
    /// stream and resume boundaries exactly. The public schemas admit them,
    /// the private codec reads them back unchanged, and a malformed entry is
    /// refused. A worker admits only a reviewed profile pool
    /// (`validate_pod`), and the Foundations pool prints no flip or roll, so
    /// the entries are Mana Crypt's and Ancient Copper Dragon's as the engine
    /// projects them. The engine witnesses `cards/coin_flips.rs` and
    /// `cards/dice_and_random_picks.rs` prove that projection: every seat
    /// sees the same entries at one boundary, and each is kept for its turn
    /// and the next.
    #[test]
    fn a_published_coin_flip_and_die_roll_cross_the_stream_and_resume_schemas() {
        use crate::protocol::{ResumeState, StreamEntry, checked_resume, resume_schema};
        use mtg_core::{
            CoinFace, DecisionSourceKind, FlippedCoin, RandomOutcome, RandomOutcomeSource,
            RolledDie,
        };
        let validator = |schema: schemars::Schema| {
            jsonschema::draft7::options()
                .build(&serde_json::to_value(schema).unwrap())
                .unwrap()
        };
        let (stream, resume_validator) = (
            validator(crate::protocol::stream_schema()),
            validator(resume_schema()),
        );
        let (_temp, mut worker) = create();
        settle(&mut worker);
        for id in 1..=4 {
            let (seat, input) = keep(&worker, id);
            worker.submit(seat, input, now(&worker)).unwrap();
            settle(&mut worker);
        }
        for seat in 0..4u8 {
            let mut resume = worker.resume(seat).unwrap();
            let ResumeState::Available { observation } = &mut resume.state else {
                panic!("a kept hand publishes a view");
            };
            let source = RandomOutcomeSource {
                kind: DecisionSourceKind::Triggered,
                oracle_id: Some("2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a".into()),
                object: observation.view.objects.first().map(|o| o.handle.clone()),
                ability: Some(0),
                gone: false,
            };
            observation.view.random_outcomes = vec![
                RandomOutcome::Coin {
                    id: 0,
                    turn: observation.view.turn.number,
                    player: PlayerId(seat),
                    source: source.clone(),
                    coins: vec![FlippedCoin {
                        heads: true,
                        call: Some(CoinFace::Tails),
                        won: Some(false),
                    }],
                },
                // Ancient Copper Dragon's d20 (`cards/dice_and_random_picks.rs`).
                RandomOutcome::Dice {
                    id: 1,
                    turn: observation.view.turn.number,
                    player: PlayerId(seat),
                    source: RandomOutcomeSource {
                        oracle_id: Some("48daee9d-ddaf-410f-8c3a-12fa1064ab56".into()),
                        ..source
                    },
                    dice: vec![RolledDie {
                        sides: 20,
                        natural: 15,
                    }],
                },
            ];
            let page = crate::protocol::StreamPage {
                protocol_version: crate::protocol::PROTOCOL_VERSION,
                entries: vec![StreamEntry {
                    cursor: Counter::new(1),
                    publication: Publication::ViewReplaced {
                        observation: observation.clone(),
                        events: None,
                    },
                }],
                next: Counter::new(1),
                has_more: false,
            };
            let text = serde_json::to_string(&page).unwrap();
            assert_eq!(
                strict_read::<crate::protocol::StreamPage>(&text).unwrap(),
                page
            );
            let text = checked_resume(&resume).unwrap();
            assert_eq!(
                strict_read::<crate::protocol::SeatResume>(&text).unwrap(),
                resume
            );
            let coin = [
                ("/kind", serde_json::json!("dice")),
                ("/coins/0/call", serde_json::json!("edge")),
                ("/coins/0/extra", serde_json::json!(1)),
                ("/source/gone", serde_json::json!(false)),
                ("/seed", serde_json::json!(0)),
            ];
            let dice = [
                ("/kind", serde_json::json!("coin")),
                ("/dice/0/sides", serde_json::json!("d20")),
                ("/dice/0/natural", serde_json::json!(-1)),
                ("/dice/0/extra", serde_json::json!(1)),
                ("/source/gone", serde_json::json!(false)),
            ];
            for (value, validator, outcomes) in [
                (
                    serde_json::to_value(&page).unwrap(),
                    &stream,
                    "/entries/0/publication/observation/view/random_outcomes",
                ),
                (
                    serde_json::to_value(&resume).unwrap(),
                    &resume_validator,
                    "/state/observation/view/random_outcomes",
                ),
            ] {
                validator.validate(&value).unwrap();
                for (index, kind, wrongs) in [(0, "coin", &coin), (1, "dice", &dice)] {
                    let entry = format!("{outcomes}/{index}");
                    assert_eq!(value.pointer(&entry).unwrap()["kind"], kind);
                    for (path, wrong) in wrongs.iter().cloned() {
                        let mut invalid = value.clone();
                        let entry = invalid.pointer_mut(&entry).unwrap();
                        let (parent, field) = path.rsplit_once('/').unwrap();
                        entry.pointer_mut(parent).unwrap()[field] = wrong;
                        assert!(!validator.is_valid(&invalid), "{kind}{path}");
                    }
                }
            }
        }
    }
}
