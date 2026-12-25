//! Single-owner durable core executor. These records are host-private, not wire
//! DTOs. A candidate is visible only after its state, idempotency and latest-publication commit.
//!
//! - `automate`: broker step batching, automated seat policies, and player autopilot.
//! - `case`: saved-match test-case export (`board.json` and `answers.txt`).
//! - `kept_board`: newest exportable board retained across rule faults and limit stops.
//! - `limit_stop`: resource-limit pause state and Go on refusal/offer helpers.
//! - `ops`: live commits, command submission/cancellation, advance, and clock control.
//! - `record`: canonical worker record formatting and staged per-seat view publication.
//! - `replay`: worker creation, recovery, and durable ledger replay verification.
//! - `rule_fault`: deterministic rule-fault capture and replay.

use crate::codec::exact as strict_read;
use crate::protocol::{
    CombatDraft, CommandBody, CommandEnvelope, Counter, ExecutionStatus, RejectionReason,
    RulesResult,
};
use crate::recent::{Page, Recent};
use crate::start::{CardLooks, MatchStart};
use crate::store::{DurableRecord, ExecutionUpdate, Head, MatchStore};
use mtg_contracts::{Catalog, canonical};
use mtg_core::{
    Advance, Answer, Budget, CombatForecast, CommittedObservation, CoreInputIdentity, Game,
    InputProcessingFact, Observation, PlayerId, Prepared, QueryResult, QueryValue, Seating, Seats,
    VisibleTableEvent,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};

mod automate;
mod branch;
mod case;
mod kept_board;
mod limit_stop;
mod ops;
mod record;
mod replay;
mod rule_fault;
mod seats;

pub use branch::{BranchOutput, BranchRequest, branch};
pub use case::case;
pub use kept_board::FILE as KEPT_BOARD_FILE;
pub use limit_stop::LimitStopState;
#[doc(hidden)]
pub use limit_stop::cause as limit_cause;
use record::publications;
pub use replay::{ReplayCursor, StagedRecord};
pub use rule_fault::{REFUSED as RULE_FAULT_REFUSED, RuleFaultDiagnostic};
pub use seats::{Handed, NOT_A_PERSONS, SeatChange, SeatOutcome};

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
/// Branched practice matches start from a verified mid-game snapshot; kept
/// well below `registry::MAX_INITIALIZER_BYTES` (16 MiB).
const BRANCH_CHECKPOINT_BYTES: u64 = 8 * 1024 * 1024;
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
    pub remaining_ns: Seats<u64>,
    pub ready: Seats<bool>,
    /// Each seat's last published decision; a different one refills its clock.
    pub decisions: Seats<Option<String>>,
    pub viewer_cursors: Seats<u64>,
    pub outstanding: Vec<PendingCommand>,
    /// Set exactly while the phase is a `RuleFault` pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_fault: Option<RuleFaultDiagnostic>,
    /// The limit play stopped at, until an advance gets past it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_stop: Option<LimitStopState>,
    /// The seats whose player ever changed, by seat.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handed: Vec<Handed>,
    /// The seat asked whether to go on at a limit: the owner's, while they play.
    #[serde(default, skip_serializing_if = "is_owner")]
    pub go_on: u8,
}
fn is_owner(seat: &u8) -> bool {
    *seat == 0
}
impl HostState {
    pub fn new(seating: Seating) -> Self {
        Self {
            phase: WorkerPhase::Running,
            remaining_ns: seating.seats(|_| DECISION_CLOCK_NS),
            ready: seating.seats(|_| false),
            decisions: seating.seats(|_| None),
            viewer_cursors: seating.seats(|_| 0),
            outstanding: vec![],
            rule_fault: None,
            limit_stop: None,
            handed: vec![],
            go_on: 0,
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
    /// `seat`'s player became `to` (seats.rs).
    Seat {
        seat: u8,
        to: crate::policy::SeatMode,
        go_on: u8,
    },
    /// The advance from this state faulted and the match paused before it.
    /// `go_on`: who is asked whether to go on, if it is a limit.
    RuleFault {
        budget: u64,
        #[serde(default, skip_serializing_if = "is_owner")]
        go_on: u8,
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
    initial_boundary: u64,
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
type TableEvents = mtg_core::Seats<Vec<VisibleTableEvent>>;
fn no_table_events(game: &Game) -> TableEvents {
    game.seating().seats(|_| vec![])
}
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
    automated_seats: Seats<bool>,
    /// Ready seats' committed observations at `self.head.sequence`, reused by
    /// `piloted()`, `automated_answer()` and `open_decision()`. Volatile.
    cached_ready: Option<(u64, Seats<Option<CommittedObservation>>)>,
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
    autopilot: Seats<crate::autopilot::Autopilot>,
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
/// What `seat` is sent. `forecasts` is the game's `combat_forecasts`, run once
/// for all seats, and `looks` the match's.
fn observe_committed(
    game: &Game,
    seat: u8,
    forecasts: &mtg_core::Seats<Vec<CombatForecast>>,
    looks: &CardLooks,
) -> Result<CommittedObservation, String> {
    let budget = Budget::new(QUANTUM * QUERY_LIMIT);
    let mut view = match game.observe_committed_view(PlayerId(seat), budget) {
        Ok(Some(view)) => view,
        Ok(None) => CommittedObservation::from_observation(observe_rules(game, seat)?),
        Err(reason) => return Err(format!("query rejected: {reason:?}")),
    };
    view.combat_forecast
        .clone_from(&forecasts[usize::from(seat)]);
    if !looks.is_empty() {
        let rows = game.printed_rows(&view).into_iter();
        view.card_looks = rows
            .filter_map(|(handle, card)| Some((handle, looks.get(&card)?.clone())))
            .collect::<BTreeMap<_, _>>()
            .into();
    }
    Ok(view)
}
/// Deterministic command ID for seat autopilot answers, shared by live
/// autopilot submission and branch eligibility verification.
pub(crate) fn autopilot_command_id(
    match_id: &str,
    seat: u8,
    token: &mtg_core::DecisionToken,
) -> Result<String, String> {
    let key = mtg_contracts::sha256(
        format!(
            "mtg-server autopilot\0{match_id}\0{seat}\0{}",
            serde_json::to_string(token).map_err(|e| e.to_string())?
        )
        .as_bytes(),
    );
    Ok(key[..32].into())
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

pub(crate) fn valid_match_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Worker {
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
    fn observe_committed_seat(&self, seat: u8) -> Result<CommittedObservation, String> {
        if let Some((seq, ready)) = &self.cached_ready
            && *seq == self.head.sequence
            && let Some(committed) = ready.get(usize::from(seat)).and_then(Option::as_ref)
        {
            return Ok(committed.clone());
        }
        observe_committed(
            &self.game,
            seat,
            &self.game.combat_forecasts(),
            self.recent.looks(),
        )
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
        self.game.seating().all().all(|PlayerId(seat)| {
            let Some(previous) = self.recent.view(usize::from(seat)) else {
                return false;
            };
            observe_committed(&self.game, seat, &forecasts, self.recent.looks())
                .is_ok_and(|committed| previous == &committed)
        })
    }
    fn snapshot_due(&self) -> bool {
        self.head.sequence >= self.snapshot_sequence + SNAPSHOT_RECORDS
    }
}
