//! Single-owner durable core executor. These records are host-private, not wire
//! DTOs. A candidate is visible only after its state, idempotency and latest-publication commit.
use crate::codec::exact as strict_read;
use crate::protocol::{
    CombatDraft, CommandBody, CommandEnvelope, CommandExecutionStatus, Counter, ExecutionStatus,
    Publication, RejectionReason, RulesResult, SubmissionResult,
};
use crate::recent::{Page, Recent};
use crate::recovery_hashes::{AfterHashJob, AfterHashPool, BATCH_SIZE};
use crate::start::MatchStart;
use crate::store::{
    CommitResult, DurableRecord, ExecutionUpdate, Head, MAX_BOOTSTRAP_BYTES, MAX_RECORD_BYTES,
    MAX_VIEW_BYTES, MatchStore, PreparedCommandCommit, WorkerTransition, durable_record_bound_len,
    execution_status_json, initial_execution_status_json,
};
use crate::views::{Encoded, Staged};
use mtg_contracts::{Catalog, canonical, digest, sha256};
use mtg_core::{
    Advance, Answer, Budget, CombatForecast, CommittedObservation, CoreInputIdentity, Game,
    InputProcessingCause, InputProcessingFact, Observation, PlayerId, Prepared, QueryResult,
    QueryValue, TraceMode, VisibleTableEvent,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};
mod case;
mod kept_board;
mod limit_stop;
mod rule_fault;
pub use case::case;
pub use kept_board::FILE as KEPT_BOARD_FILE;
pub use limit_stop::LimitStopState;
#[doc(hidden)]
pub use limit_stop::cause as limit_cause;
pub use rule_fault::{REFUSED as RULE_FAULT_REFUSED, RuleFaultDiagnostic};

#[doc(hidden)]
pub const VERSION: u32 = 3;
#[doc(hidden)]
pub const QUANTUM: u64 = 64;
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
#[doc(hidden)]
pub const DECISION_CLOCK_NS: u64 = 30 * 60 * 1_000_000_000;
/// Automated answers one seat may give in a row within one turn step before
/// the match pauses as stalled. A scripted step takes far fewer; a policy
/// loop that rewinds forever would otherwise grow the journal by two
/// records an answer.
const AUTOMATED_STREAK: u32 = 2_000;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerPhase {
    Running,
    Waiting,
    Paused { reason: PauseReason },
    Finished { result: RulesResult },
}
impl WorkerPhase {
    #[doc(hidden)]
    pub fn execution_status(&self) -> ExecutionStatus {
        match self {
            Self::Running => ExecutionStatus::Running,
            Self::Waiting => ExecutionStatus::Waiting,
            Self::Paused { .. } => ExecutionStatus::ResourcePaused,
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
    /// An advance faulted; the match stays at its last good boundary and
    /// cannot continue.
    RuleFault,
    /// A resource limit; `HostState::limit_stop` says which.
    LimitStop,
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
    pub outstanding: Vec<PendingCommand>,
    /// Set exactly while the phase is a `RuleFault` pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_fault: Option<RuleFaultDiagnostic>,
    /// The limit play stopped at, until an advance gets past it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_stop: Option<LimitStopState>,
}
impl Default for HostState {
    fn default() -> Self {
        Self {
            phase: WorkerPhase::Running,
            remaining_ns: [DECISION_CLOCK_NS; 4],
            ready: [false; 4],
            decisions: std::array::from_fn(|_| None),
            viewer_cursors: [0; 4],
            outstanding: vec![],
            rule_fault: None,
            limit_stop: None,
        }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stop", rename_all = "snake_case", deny_unknown_fields)]
pub enum AdvanceStop {
    Suspended,
    Awaiting { player: PlayerId, decision_id: u64 },
    Win { player: PlayerId },
    Draw,
}
impl AdvanceStop {
    /// The stop an advance committed at; a fault, never committed, is its reason.
    #[doc(hidden)]
    pub fn from_advance(value: Advance) -> Result<Self, String> {
        Ok(match value {
            Advance::Suspended { .. } => Self::Suspended,
            Advance::AwaitingDecision(r) => Self::Awaiting {
                player: r.player,
                decision_id: r.id,
            },
            Advance::Finished { winner } => Self::Win { player: winner },
            Advance::Draw => Self::Draw,
            Advance::Fault(reason) => return Err(reason),
        })
    }
}
#[mtg_de::via_value]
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
    GoOn {
        seat: PlayerId,
        to: u32,
    },
}
impl CoreOperation {
    fn of(seat: u8, command: &CommandBody) -> Self {
        let seat = PlayerId(seat);
        match command {
            CommandBody::Decision { token, answer } => Self::Decision {
                seat,
                token: token.clone(),
                answer: answer.clone(),
            },
            CommandBody::Concede => Self::Concede { seat },
            CommandBody::GoOn { to } => Self::GoOn { seat, to: *to },
        }
    }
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
            CoreOperation::GoOn { seat, to } => (seat.0, CommandBody::GoOn { to: *to }),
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
#[mtg_de::via_value]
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
    /// The advance from this state faulted and the match paused before it.
    RuleFault {
        budget: u64,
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
    execution_updates: Vec<ExecutionUpdate>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bootstrap {
    worker_version: u32,
    match_id: String,
    engine_build_id: String,
    server_build_id: String,
    catalog_sha256: String,
    rules_sha256: String,
    commander_policy_sha256: String,
    config: MatchStart,
    checkpoint_sha256: String,
    initial_state_sha256: String,
    decision_clock_ns: u64,
}

type Visit<'a> = &'a mut dyn FnMut(&ReplayCursor, &DurableRecord) -> Result<(), String>;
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
type TableEvents = [Vec<VisibleTableEvent>; 4];
/// Keep a pathological resolution from growing a private queue across
/// advances. Drop the whole animation, never a prefix. Discount only a marker paired
/// with the following result, even across advances (at most 2,048 entries).
#[doc(hidden)]
pub fn buffer_table_events(mut buffers: TableEvents, suffix: TableEvents) -> Option<TableEvents> {
    for (buffer, suffix) in buffers.iter_mut().zip(suffix) {
        let mut events = buffer.iter().chain(&suffix).peekable();
        let mut count = 0;
        while let Some(event) = events.next() {
            if matches!(event, VisibleTableEvent::Batch { .. })
                && events
                    .peek()
                    .is_some_and(|next| !matches!(next, VisibleTableEvent::Batch { .. }))
            {
                continue;
            }
            count += 1;
            if count > 1024 {
                return None;
            }
        }
        buffer.extend(suffix);
    }
    Some(buffers)
}
pub struct Worker {
    /// Live animation facts across a budget suspension. None skips an
    /// oversized sequence until the next publication. Never recovered.
    pending_events: Option<TableEvents>,
    identity: WorkerIdentity,
    profile: String,
    #[doc(hidden)]
    pub decoder: crate::protocol::CommandDecoder,
    #[doc(hidden)]
    pub game: Game,
    /// The newest committed game a board can be made of (kept_board.rs).
    held_board: Option<Game>,
    directory: PathBuf,
    #[doc(hidden)]
    pub store: MatchStore,
    #[doc(hidden)]
    pub head: Head,
    #[doc(hidden)]
    pub host: HostState,
    /// Cached `digest(&self.host)` so `commit` does not re-serialize `before_host`.
    host_sha256: String,
    #[doc(hidden)]
    pub recent: Recent,
    #[doc(hidden)]
    pub last_sample: Option<Instant>,
    #[doc(hidden)]
    pub halted: bool,
    automation: Option<crate::policy::Seats>,
    /// The automated seats, kept while `automate()` temporarily takes
    /// `self.automation`, so automated seats defer stream delta encoding.
    automated_seats: [bool; 4],
    /// Ready seats' committed observations at `self.head.sequence`, reused by
    /// `piloted()`, `automated_answer()` and `open_decision()`. Volatile.
    cached_ready: Option<(u64, [Option<CommittedObservation>; 4])>,
    last_automated: Option<Instant>,
    /// STEP_BUDGET; a test shortens it to bound every step.
    #[doc(hidden)]
    pub step_budget: std::time::Duration,
    /// The last automated answer's (seat, turn, step) and how many answers
    /// in a row it has had; past `streak_limit` the match pauses. Volatile.
    streak: Option<((u8, u64, mtg_core::TurnStep), u32)>,
    /// AUTOMATED_STREAK; a test shortens it.
    #[doc(hidden)]
    pub streak_limit: u32,
    /// Test-only: the advance from the game state with this digest faults
    /// without running the engine. Never stored or read from any input.
    #[doc(hidden)]
    pub forced_fault: Option<String>,
    /// Answers each seat asked the host to give (autopilot.rs); volatile.
    autopilot: [crate::autopilot::Autopilot; 4],
    #[doc(hidden)]
    pub catalog: std::sync::Arc<Catalog>,
    /// The newest stored snapshot's record sequence.
    #[doc(hidden)]
    pub snapshot_sequence: u64,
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
#[doc(hidden)]
pub fn observe(game: &Game, seat: u8) -> Result<Observation, String> {
    let mut observation = observe_rules(game, seat)?;
    observation.combat_forecast = std::mem::take(&mut game.combat_forecasts()[usize::from(seat)]);
    Ok(observation)
}
/// `observe` without its combat forecast.
fn observe_rules(game: &Game, seat: u8) -> Result<Observation, String> {
    match game.observe(PlayerId(seat), Budget::new(QUANTUM * QUERY_LIMIT)) {
        QueryResult::Complete(QueryValue::Observation(value)) => Ok(value),
        QueryResult::Complete(_) => Err("observation query returned wrong value".into()),
        QueryResult::Rejected(reason) => Err(format!("query rejected: {reason:?}")),
        QueryResult::Incomplete { .. } => Err("query resource bound".into()),
    }
}
/// `forecasts` is the game's `combat_forecasts`, run once for all seats.
fn observe_committed(
    game: &Game,
    seat: u8,
    forecasts: &[Vec<CombatForecast>; 4],
) -> Result<CommittedObservation, String> {
    let budget = Budget::new(QUANTUM * QUERY_LIMIT);
    let mut view = match game.observe_committed_view(PlayerId(seat), budget) {
        Ok(Some(view)) => view,
        Ok(None) => CommittedObservation::from_observation(observe_rules(game, seat)?),
        Err(reason) => return Err(format!("query rejected: {reason:?}")),
    };
    view.combat_forecast
        .clone_from(&forecasts[usize::from(seat)]);
    Ok(view)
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
/// Why a committed worker record paused the game, as native status reports it.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeadPause {
    /// `seat`'s own clock ran out while it held a decision. Resume cannot
    /// refill that clock.
    pub clock_expired: bool,
    /// An advance faulted; the game cannot continue.
    pub rule_fault: bool,
}
#[doc(hidden)]
pub fn head_pause(record: &serde_json::Value, seat: usize) -> Result<HeadPause, String> {
    let record: WorkerRecord = strict_read(&canonical(record)?)?;
    let host = record.after_host;
    let WorkerPhase::Paused { reason } = host.phase else {
        return Ok(HeadPause::default());
    };
    Ok(HeadPause {
        clock_expired: reason == PauseReason::ClockExpired
            && host.ready.get(seat) == Some(&true)
            && host.remaining_ns.get(seat) == Some(&0),
        rule_fault: reason == PauseReason::RuleFault,
    })
}
fn write_canonical_host_state(host: &HostState, out: &mut Vec<u8>) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let start = out.len();
    out.extend_from_slice(br#"{"decisions":"#);
    serde_json::to_writer(&mut *out, &host.decisions).map_err(|e| e.to_string())?;
    if let Some(stop) = &host.limit_stop {
        out.extend_from_slice(br#","limit_stop":"#);
        mtg_contracts::canonical_into(stop, out)?;
    }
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
        WorkerPhase::Paused { .. } | WorkerPhase::Finished { .. } => {
            out.extend_from_slice(canonical(&host.phase)?.as_bytes());
        }
    }
    out.extend_from_slice(br#","ready":"#);
    serde_json::to_writer(&mut *out, &host.ready).map_err(|e| e.to_string())?;
    out.extend_from_slice(br#","remaining_ns":"#);
    serde_json::to_writer(&mut *out, &host.remaining_ns).map_err(|e| e.to_string())?;
    if let Some(fault) = &host.rule_fault {
        out.extend_from_slice(br#","rule_fault":"#);
        mtg_contracts::canonical_into(fault, out)?;
    }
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
    write!(out, r#"],"worker_record_version":{VERSION}}}"#).map_err(|e| e.to_string())?;
    let text = String::from_utf8(out).map_err(|e| e.to_string())?;
    #[cfg(debug_assertions)]
    {
        let expected = canonical(&WorkerRecord {
            worker_record_version: VERSION,
            elapsed_ns,
            before_host_sha256: before_host_sha256.to_owned(),
            action: action.clone(),
            after_host: after_host.clone(),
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
        let forecasts = game.combat_forecasts();
        for seat in 0..4u8 {
            let committed = observe_committed(game, seat, &forecasts)?;
            let index = usize::from(seat);
            after.ready[index] = committed.decision.is_some();
            let decision = committed.decision.as_ref().map(|d| d.id.0.clone());
            if decision.is_some() && decision != after.decisions[index] {
                after.remaining_ns[index] = DECISION_CLOCK_NS;
            }
            after.decisions[index] = decision;
            // Exact equality with this seat's previously published observation
            // proves identical canonical bytes and safe-integer check.
            if previous.view(index) == Some(&committed) {
                if committed.decision.is_some() {
                    output.ready_observations[index] = Some(committed);
                }
                continue;
            }
            // Serialised once: the `view_replaced` wrapper and its inner
            // canonical observation bytes share one buffer, checking bounds and
            // JS-safe integers, and feeding eager delta encoding and lazy
            // `latest` storage.
            buf.clear();
            buf.extend_from_slice(crate::views::VIEW_REPLACED_PREFIX);
            let canon_start = buf.len();
            let safe = committed.write_canonical_checked(&mut buf)?;
            let canon_end = buf.len();
            buf.push(b'}');
            let canonical_bytes = &buf[canon_start..canon_end];
            if buf.len() > MAX_VIEW_BYTES {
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
            output.rows[index].push(Encoded::from_committed(
                previous.view(index),
                &committed,
                &buf,
                canonical_bytes,
                events.as_mut().map(|e| std::mem::take(&mut e[index])),
                lazy_seats[index],
            )?);
            output.views[index] = Some(committed.clone());
            if committed.decision.is_some() {
                output.ready_observations[index] = Some(committed);
            }
        }
    }
    if let Some(result) = terminal {
        if !matches!(before.phase, WorkerPhase::Finished { .. }) {
            let outcome = Encoded::of(&Publication::Outcome { result })?;
            for row in &mut output.rows {
                row.push(outcome.clone());
            }
        }
    } else {
        let status = after.phase.execution_status();
        let moved = (matches!(after.phase, WorkerPhase::Paused { .. })
            || matches!(before.phase, WorkerPhase::Paused { .. }))
            && before.phase.execution_status() != status;
        for (seat, row) in output.rows.iter_mut().enumerate() {
            let stop = after.stop(seat);
            if moved || before.stop(seat) != stop {
                let status = status.clone();
                row.push(Encoded::of(&Publication::Lifecycle { status, stop })?);
            }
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
    host.limit_stop = None;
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
        config: impl Into<MatchStart>,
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
        config: impl Into<MatchStart>,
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
        let config = config.into();
        let kept = std::sync::Arc::new(catalog.clone());
        let prepared = config.prepare(catalog.clone())?;
        let identity = WorkerIdentity::from_prepared(&prepared, match_id);
        let game = Game::with_trace(prepared, TraceMode::Off);
        let (checkpoint, initial_state_sha256) = game.snapshot_with_digest()?;
        if checkpoint.len() as u64 > INITIAL_CHECKPOINT_BYTES {
            return Err("initial checkpoint exceeds bound".into());
        }
        let profile = config.profile().to_owned();
        let bootstrap = Bootstrap {
            worker_version: VERSION,
            match_id: match_id.into(),
            engine_build_id: crate::ENGINE_BUILD.id.into(),
            server_build_id: crate::SERVER_BUILD_ID.to_string(),
            catalog_sha256: identity.catalog_sha256.clone(),
            rules_sha256: catalog.rules_sha256.clone(),
            commander_policy_sha256: config.policy_digest()?,
            config,
            checkpoint_sha256: sha256(checkpoint.as_bytes()),
            initial_state_sha256: initial_state_sha256.clone(),
            decision_clock_ns: DECISION_CLOCK_NS,
        };
        let bootstrap_text = canonical(&bootstrap)?;
        if bootstrap_text.len() > MAX_BOOTSTRAP_BYTES {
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
        let mut held_board = None;
        kept_board::hold(&mut held_board, &profile, &game);
        Ok(Self {
            decoder: crate::protocol::CommandDecoder::new()?,
            identity,
            profile,
            game,
            held_board,
            directory: directory.into(),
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
            forced_fault: None,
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
        Self::recover_forcing_fault(directory, catalog, match_id, now, None)
    }
    /// Test-only: `recover` with `forced_fault` set for the replay.
    #[doc(hidden)]
    pub fn recover_forcing_fault(
        directory: &Path,
        catalog: Catalog,
        match_id: &str,
        now: Instant,
        forced_fault: Option<String>,
    ) -> Result<Self, String> {
        Self::replay(directory, catalog, match_id, now, forced_fault, None)
    }
    /// `recover`. With `visit`, which sees the state before each record, it
    /// passes over the newest snapshot and replays every record.
    fn replay(
        directory: &Path,
        catalog: Catalog,
        match_id: &str,
        now: Instant,
        forced_fault: Option<String>,
        mut visit: Option<Visit>,
    ) -> Result<Self, String> {
        if !valid_match_id(match_id) {
            return Err("invalid worker match ID".into());
        }
        let busy = Instant::now();
        let bootstrap: Bootstrap = strict_read(&bounded_read(
            &directory.join("bootstrap.json"),
            MAX_BOOTSTRAP_BYTES as u64,
        )?)?;
        if bootstrap.worker_version != VERSION
            || bootstrap.match_id != match_id
            || bootstrap.engine_build_id != crate::ENGINE_BUILD.id
            || bootstrap.server_build_id != *crate::SERVER_BUILD_ID
            || bootstrap.rules_sha256 != catalog.rules_sha256
            || bootstrap.commander_policy_sha256 != bootstrap.config.policy_digest()?
            || bootstrap.decision_clock_ns != DECISION_CLOCK_NS
        {
            return Err("worker bootstrap identity mismatch".into());
        }
        let profile = bootstrap.config.profile().to_owned();
        let kept = std::sync::Arc::new(catalog.clone());
        let prepared = bootstrap.config.prepare(catalog)?;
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
        let (mut cursor, prior_commands) = match store.snapshot()?.filter(|_| visit.is_none()) {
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
                let forecasts = game.combat_forecasts();
                for seat in 0..4u8 {
                    let index = usize::from(seat);
                    let mut entries = store.latest_entries(seat)?.1;
                    entries.retain(|entry| entry.cursor.get() <= host.viewer_cursors[index]);
                    let view = observe_committed(&game, seat, &forecasts)?;
                    recent.seed(index, &entries, view)?;
                }
                let cursor = ReplayCursor {
                    game,
                    host,
                    recent,
                    expected_head: record.head,
                    forced_fault,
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
                    forced_fault,
                };
                (cursor, [0; 4])
            }
        };
        let mut held_board = None;
        kept_board::hold(&mut held_board, &profile, &cursor.game);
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
                if let Some(visit) = &mut visit {
                    visit(&cursor, &record)?;
                }
                let (job, key) = cursor.stage_record(&store, &decoder, record)?;
                kept_board::hold(&mut held_board, &profile, &cursor.game);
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
            // publications; this comparison is the only recovery check on the
            // published decision and decision context.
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
            held_board,
            directory: directory.into(),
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
            forced_fault: cursor.forced_fault,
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
    #[doc(hidden)]
    pub fn test_clock(&self) -> Instant {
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
    #[doc(hidden)]
    pub fn read_descriptor(&self) -> Result<crate::store::ReadDescriptor, String> {
        self.store.read_descriptor()
    }
    /// The game as a board. It shows every hidden card, so only a match that
    /// began from a board and has one human seat gives it.
    pub fn board(&self) -> Result<crate::protocol::BoardAnswer, String> {
        if !self.one_persons_board() {
            return Err("not one person's board match".into());
        }
        Ok(match mtg_core::export_board(&self.game)? {
            Ok(export) => crate::protocol::BoardAnswer::Ready { export },
            Err(reason) => crate::protocol::BoardAnswer::NotNow { reason },
        })
    }
    /// What `draft` would do, read from a copy of the game; None once its seat
    /// has moved on, or without an answer.
    pub fn combat_draft(&self, draft: &CombatDraft) -> Option<Vec<CombatForecast>> {
        let cursor = self.host.viewer_cursors.get(usize::from(draft.seat))?;
        let current = !self.halted
            && draft.expected_revision == Counter::new(*cursor)
            && self.open_decision(draft.seat).as_ref() == Some(&draft.token);
        current
            .then(|| (self.game).draft_combat_forecast(PlayerId(draft.seat), &draft.picks))?
            .ok()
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
                kept_board::hold(&mut self.held_board, &self.profile, &self.game);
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
        let revision = self.store.viewer_cursor(seat)?;
        if let Some(reason) = limit_stop::refusal(&host, seat, &request, revision) {
            return self.reject(seat, request, request_json, reason, host, elapsed, now);
        }
        let operation = CoreOperation::of(seat, &request.command);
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
        let execution_updates =
            accept_input(&candidate, &mut host, &operation, &request.command_id)?;
        let backed = matches!(
            &request.command,
            CommandBody::Decision {
                answer: Answer::Back,
                ..
            }
        );
        let result = SubmissionResult::Accepted {
            command_id: request.command_id.clone(),
        };
        // Only Go on publishes: it leaves a pause.
        let pubs = publications(
            &candidate,
            &self.recent,
            &self.host,
            &mut host,
            false,
            None,
            None,
            [false; 4],
        )?;
        let stamp = CommandStamp::from_request(&request);
        let prepared = prepare_command_commit(seat, request.command_id, request_json, &result)?;
        self.commit(
            CandidateState {
                game: candidate,
                host,
                execution_updates,
            },
            Action::Core {
                operation,
                command: Some(stamp),
            },
            elapsed,
            pubs,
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
        let (report, events) =
            rule_fault::advance(&self.game, &mut candidate, self.forced_fault.as_deref())?;
        let expected_return = match AdvanceStop::from_advance(report.advance) {
            Ok(stop) => stop,
            Err(reason) => return self.rule_fault_pause(candidate, reason, elapsed, now),
        };
        let execution_updates = process_facts(
            &mut host,
            &report.processed,
            self.head.boundary,
            candidate.rule_boundary(),
        )?;
        let (coherent, terminal) = finish_advance(&mut host, &expected_return);
        let mut pending = self.pending_events.replace(Default::default());
        if let Some(buffers) = pending.take() {
            pending = buffer_table_events(buffers, events);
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
                let control = ClockControl::ResourcePause {
                    reason: if reason.starts_with("publication") {
                        PauseReason::LimitStop
                    } else if reason.contains("JavaScript safe") {
                        PauseReason::PublicationLimit
                    } else {
                        PauseReason::QueryLimit
                    },
                };
                let mut paused = self.host.clone();
                debit(&mut paused, elapsed);
                apply_control(&mut paused, &self.game, control)?;
                if paused.phase == limit_stop::PHASE {
                    // Before the commit, so whoever reads the pause finds the file.
                    self.keep_board();
                }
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
                    Action::Clock { control },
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
        self.automated_seats = seats.automation.automated();
        self.automation = Some(seats);
    }
    fn observe_committed_seat(&self, seat: u8) -> Result<CommittedObservation, String> {
        if let Some((seq, ready)) = &self.cached_ready
            && *seq == self.head.sequence
            && let Some(committed) = ready.get(usize::from(seat)).and_then(Option::as_ref)
        {
            return Ok(committed.clone());
        }
        observe_committed(&self.game, seat, &self.game.combat_forecasts())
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
    /// Whether every seat's recorded change base equals the state's committed
    /// view, so recovery from a snapshot at this state restores the same base.
    fn views_match_committed(&self) -> bool {
        let forecasts = self.game.combat_forecasts();
        (0..4u8).all(|seat| {
            let Some(previous) = self.recent.view(usize::from(seat)) else {
                return false;
            };
            observe_committed(&self.game, seat, &forecasts)
                .is_ok_and(|committed| previous == &committed)
        })
    }
    fn snapshot_due(&self) -> bool {
        self.head.sequence >= self.snapshot_sequence + SNAPSHOT_RECORDS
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
        // every `SNAPSHOT_RECORDS` that state's snapshot too once every seat's
        // published view matches the committed view.
        let take_snapshot =
            self.head.state_sha256.is_none() && self.snapshot_due() && self.views_match_committed();
        let digest = match self.head.state_sha256 {
            None if take_snapshot => self
                .game
                .snapshot_with_digest()
                .map(|(snapshot, digest)| (Some(digest), Some(snapshot))),
            None => self.game.state_digest().map(|digest| (Some(digest), None)),
            Some(_) => Ok((None, None)),
        };
        let synced = digest.and_then(|(digest, snapshot)| self.store.end_batch(digest, snapshot));
        match synced {
            Ok(Some(head)) => {
                if take_snapshot {
                    self.snapshot_sequence = head.sequence;
                    self.keep_board();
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
    #[doc(hidden)]
    pub fn automate(&mut self) -> Result<bool, String> {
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
        // The last thing done was an automated answer, not yet advanced past.
        let mut automated_answered = false;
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
                    let due = self.snapshot_due();
                    if spent && !piloted && !(automated_answered && due) {
                        return Ok(true);
                    }
                    self.advance(Instant::now())?;
                    advances += 1;
                    piloted = false;
                    automated_answered = false;
                    continue;
                }
                WorkerPhase::Waiting => {}
                WorkerPhase::Paused { .. } | WorkerPhase::Finished { .. } => break,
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
                Ok(true) => {
                    automated_answered = true;
                }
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
        let reserved = pay.reserve.as_ref().map_or(0, Vec::len);
        if pay.plan.is_none() && (!pay.taps.is_empty() || pay.reserve.is_some())
            || reserved > crate::protocol::MAX_STAGED
        {
            return Ok(false);
        }
        let client = pay.plan.map(|plan| crate::autopilot::SeatPlan {
            plan,
            taps: pay.taps,
            reserve: pay.reserve,
        });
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
        let decision = (committed.decision.as_ref()).ok_or("automated seat lost its decision")?;
        let retry = crate::policy::alternatives(decision)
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
        apply_control(&mut host, &self.game, control)?;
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
/// Runs `host` on after `operation` was applied to `game`. The rules consume a
/// player's input at a later step; Go on is done at once.
fn accept_input(
    game: &Game,
    host: &mut HostState,
    operation: &CoreOperation,
    command_id: &str,
) -> Result<Vec<ExecutionUpdate>, String> {
    let updates = if let CoreOperation::GoOn { seat, .. } = operation {
        vec![ExecutionUpdate {
            seat: seat.0,
            command_id: command_id.into(),
            status: CommandExecutionStatus::ConsumedByRules,
        }]
    } else {
        bind_pending(game, host, operation, command_id)?;
        vec![]
    };
    host.phase = WorkerPhase::Running;
    host.ready = [false; 4];
    Ok(updates)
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
        CoreOperation::Advance { .. } | CoreOperation::GoOn { .. } => {
            return Err("operation binds no core input".into());
        }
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
        CoreOperation::GoOn { to, .. } => game.raise_room(*to),
        CoreOperation::Advance { .. } => Err("not a core input".into()),
    }
}
fn apply_control(host: &mut HostState, game: &Game, control: ClockControl) -> Result<(), String> {
    if matches!(host.phase, WorkerPhase::Finished { .. }) {
        return Err("finished worker cannot change clock state".into());
    }
    rule_fault::refuse_control(host)?;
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
        ClockControl::ResourcePause {
            reason: PauseReason::LimitStop,
        } => limit_stop::pause_at_view(host, game),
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
#[doc(hidden)]
pub type StagedRecord = (Option<AfterHashJob>, Option<(u8, String)>);
#[doc(hidden)]
pub struct ReplayCursor {
    #[doc(hidden)]
    pub game: Game,
    #[doc(hidden)]
    pub host: HostState,
    #[doc(hidden)]
    pub recent: Recent,
    #[doc(hidden)]
    pub expected_head: Head,
    /// `Worker::forced_fault` for the replay.
    #[doc(hidden)]
    pub forced_fault: Option<String>,
}
impl ReplayCursor {
    #[doc(hidden)]
    pub fn stage_record(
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
            Action::Core { operation, command } => match operation {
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
                    let report = rule_fault::replay_advance(
                        &self.game,
                        &mut candidate,
                        *budget,
                        self.forced_fault.as_deref(),
                    )?;
                    let actual = AdvanceStop::from_advance(report.advance)
                        .map_err(|_| "recorded advance now faults")?;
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
                CoreOperation::Decision { .. }
                | CoreOperation::Concede { .. }
                | CoreOperation::GoOn { .. } => {
                    let (seat, request) = command
                        .as_ref()
                        .ok_or("accepted operation lacks command metadata")?
                        .request(operation)?;
                    decoder.decode(&canonical(&request)?)?;
                    let revision = (before.viewer_cursors.get(usize::from(seat)))
                        .ok_or("accepted record has invalid seat")?;
                    if limit_stop::refusal(&host, seat, &request, *revision).is_some() {
                        return Err("accepted record holds a refused command".into());
                    }
                    apply_input(&mut candidate, operation)?;
                    execution_updates =
                        accept_input(&candidate, &mut host, operation, &request.command_id)?;
                    expected_command = Some((
                        seat,
                        request.clone(),
                        SubmissionResult::Accepted {
                            command_id: request.command_id.clone(),
                        },
                    ));
                }
            },
            Action::Rejected {
                seat,
                request,
                reason,
            } => {
                if *seat >= 4 {
                    return Err("rejected record has invalid seat".into());
                }
                decoder.decode(&canonical(request)?)?;
                let revision = before.viewer_cursors[usize::from(*seat)];
                let refused = limit_stop::refusal(&host, *seat, request, revision);
                let expected = if let Some(reason) = refused {
                    reason
                } else {
                    match apply_input(&mut candidate, &CoreOperation::of(*seat, &request.command)) {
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
            Action::Clock { control } => apply_control(&mut host, &self.game, *control)?,
            Action::RuleFault { budget } => {
                rule_fault::replay(&self.game, &mut host, *budget, self.forced_fault.as_deref())?
            }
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
