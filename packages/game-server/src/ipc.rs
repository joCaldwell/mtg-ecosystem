//! Host-private, length-prefixed stdio protocol. Never route these DTOs to HTTP.
use crate::start::{MAX_START_BYTES, MatchStart};
pub use crate::worker::WorkerIdentity;
use crate::{
    protocol::{
        AutopilotRequest, AutopilotResult, BoardAnswer, CombatDraft, CommandEnvelope,
        CommandExecution, ExecutionStatus, SubmissionResult,
    },
    worker::{ClockControl, Handed, SeatChange, SeatOutcome, Worker},
};
use mtg_contracts::{Catalog, strict_read};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::Instant,
};

mod halt;
use halt::{failure, note_halt, note_panics};

pub const IPC_VERSION: u32 = 1;
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
pub const MEMORY_MAX: u64 = 4 * 1024 * 1024 * 1024;
pub const TASKS_MAX: u64 = 32;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerCommand {
    /// `grant`: which of the seat's bearers sent it (`Handed`).
    Submit {
        seat: u8,
        grant: u32,
        request: CommandEnvelope,
    },
    CancelQueued {
        seat: u8,
        grant: u32,
        request: CommandEnvelope,
    },
    Advance,
    Page {
        seat: u8,
        after: u64,
        limit: u32,
    },
    Execution {
        seat: u8,
        command_id: String,
    },
    Clock {
        control: ClockControl,
    },
    Autopilot {
        seat: u8,
        grant: u32,
        request: AutopilotRequest,
    },
    /// Hands a person's seat to another player; the operator's only.
    Seat {
        change: SeatChange,
    },
    /// The running game as a board, hidden cards and all; the operator's only.
    Board,
    /// Reads what an attack or block draft would do. Changes nothing.
    CombatDraft {
        draft: CombatDraft,
    },
    Shutdown,
}
impl WorkerCommand {
    pub fn validate(&self) -> Result<(), FrameError> {
        let seat = match self {
            Self::Submit { seat, .. }
            | Self::CancelQueued { seat, .. }
            | Self::Page { seat, .. }
            | Self::Execution { seat, .. }
            | Self::Autopilot { seat, .. } => Some(*seat),
            Self::CombatDraft { draft } => Some(draft.seat),
            Self::Seat { change } => Some(change.seat),
            _ => None,
        };
        if seat.is_some_and(|seat| usize::from(seat) >= mtg_core::PlayerCount::MAX)
            || matches!(self, Self::Page {limit,..} if !(1..=crate::recent::PAGE_ENTRIES).contains(limit))
            || matches!(self, Self::Execution {command_id,..}
                if command_id.len()!=32 || !command_id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        {
            return Err(FrameError::Invalid);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerErrorCode {
    Conflict,
    InvalidRequest,
    Unavailable,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KernelLimits {
    pub cgroup: String,
    pub memory_max: u64,
    pub memory_swap_max: u64,
    pub tasks_max: u64,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerReady {
    pub identity: WorkerIdentity,
    pub pid: u32,
    pub limits: KernelLimits,
    pub status: ExecutionStatus,
    /// Each seat's committed stream head, as in every committing reply.
    pub heads: Heads,
    pub handed: Vec<Handed>,
    #[doc(hidden)]
    pub read: crate::store::ReadDescriptor,
}
/// Each seat's last committed own-stream cursor. Every reply to a command that
/// can commit carries it; the broker wakes long-polls from it (no re-query).
pub type Heads = mtg_core::Seats<u64>;
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerReply {
    Ready {
        ready: WorkerReady,
    },
    Submission {
        result: SubmissionResult,
        status: ExecutionStatus,
        heads: Heads,
    },
    Advanced {
        status: ExecutionStatus,
        heads: Heads,
    },
    Clocked {
        status: ExecutionStatus,
        heads: Heads,
    },
    Autopilot {
        result: AutopilotResult,
        status: ExecutionStatus,
        heads: Heads,
    },
    /// `handed`: who plays each person's seat now, whatever became of the change.
    Seat {
        outcome: SeatOutcome,
        handed: Vec<Handed>,
        status: ExecutionStatus,
        heads: Heads,
    },
    /// `page` is the worker's stream page JSON, forwarded to HTTP unparsed.
    Page {
        entries: u32,
        page: RawJson,
    },
    Execution {
        execution: Option<CommandExecution>,
    },
    Board {
        answer: Box<BoardAnswer>,
    },
    CombatDraft {
        forecast: Vec<mtg_core::CombatForecast>,
    },
    Stopped,
    Error {
        code: WorkerErrorCode,
    },
}
impl WorkerReply {
    pub fn status(&self) -> Option<&ExecutionStatus> {
        match self {
            Self::Ready { ready } => Some(&ready.status),
            Self::Submission { status, .. }
            | Self::Advanced { status, .. }
            | Self::Clocked { status, .. }
            | Self::Seat { status, .. }
            | Self::Autopilot { status, .. } => Some(status),
            _ => None,
        }
    }
    pub fn heads(&self) -> Option<Heads> {
        match self {
            Self::Ready { ready } => Some(ready.heads),
            Self::Submission { heads, .. }
            | Self::Advanced { heads, .. }
            | Self::Clocked { heads, .. }
            | Self::Seat { heads, .. }
            | Self::Autopilot { heads, .. } => Some(*heads),
            _ => None,
        }
    }
}
/// JSON bytes carried inside a frame without being parsed.
#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct RawJson(Box<serde_json::value::RawValue>);
impl RawJson {
    pub fn new(json: String) -> Result<Self, String> {
        serde_json::value::RawValue::from_string(json)
            .map(Self)
            .map_err(|e| e.to_string())
    }
    pub fn get(&self) -> &str {
        self.0.get()
    }
}
impl PartialEq for RawJson {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}
impl Eq for RawJson {}
impl<'de> Deserialize<'de> for RawJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Self::new(value.to_string()).map_err(serde::de::Error::custom)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestFrame {
    pub ipc_version: u32,
    pub request_id: u64,
    pub command: WorkerCommand,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyFrame {
    pub ipc_version: u32,
    pub request_id: u64,
    pub reply: WorkerReply,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    Io,
    Truncated,
    Oversized,
    Invalid,
}
impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "private IPC {self:?}")
    }
}
impl std::error::Error for FrameError {}

pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, FrameError> {
    struct Buffer {
        bytes: Vec<u8>,
        overflow: bool,
    }
    impl Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self
                .bytes
                .len()
                .checked_add(bytes.len())
                .is_none_or(|n| n > MAX_FRAME_BYTES)
            {
                self.overflow = true;
                return Err(io::Error::other("IPC size bound"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut buffer = Buffer {
        bytes: Vec::new(),
        overflow: false,
    };
    if serde_json::to_writer(&mut buffer as &mut dyn Write, value).is_err() {
        return Err(if buffer.overflow {
            FrameError::Oversized
        } else {
            FrameError::Invalid
        });
    }
    let body = buffer.bytes;
    if body.is_empty() || body.len() > MAX_FRAME_BYTES {
        return Err(FrameError::Oversized);
    }
    let mut bytes = Vec::with_capacity(body.len() + 4);
    bytes.extend_from_slice(
        &u32::try_from(body.len())
            .map_err(|_| FrameError::Oversized)?
            .to_be_bytes(),
    );
    bytes.extend(body);
    Ok(bytes)
}
pub fn decode<T: DeserializeOwned + Serialize>(body: &[u8]) -> Result<T, FrameError> {
    if body.is_empty() || body.len() > MAX_FRAME_BYTES {
        return Err(FrameError::Oversized);
    }
    let text = std::str::from_utf8(body).map_err(|_| FrameError::Invalid)?;
    crate::codec::exact(text).map_err(|_| FrameError::Invalid)
}
/// A reply frame; a Page reply keeps its page bytes unparsed (the parent only
/// forwards them), every other reply decodes exactly.
pub fn decode_reply(body: &[u8]) -> Result<ReplyFrame, FrameError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Frame<'a> {
        ipc_version: u32,
        request_id: u64,
        #[serde(borrow)]
        reply: &'a serde_json::value::RawValue,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PageReply {
        reply: String,
        entries: u32,
        page: Box<serde_json::value::RawValue>,
    }
    if body.is_empty() || body.len() > MAX_FRAME_BYTES {
        return Err(FrameError::Oversized);
    }
    let text = std::str::from_utf8(body).map_err(|_| FrameError::Invalid)?;
    let frame: Frame = serde_json::from_str(text).map_err(|_| FrameError::Invalid)?;
    match serde_json::from_str::<PageReply>(frame.reply.get()) {
        Ok(page) if page.reply == "page" => Ok(ReplyFrame {
            ipc_version: frame.ipc_version,
            request_id: frame.request_id,
            reply: WorkerReply::Page {
                entries: page.entries,
                page: RawJson(page.page),
            },
        }),
        _ => decode(body),
    }
}
pub fn read_frame<R: Read, T: DeserializeOwned + Serialize>(
    reader: &mut R,
) -> Result<Option<T>, FrameError> {
    let mut length = [0; 4];
    loop {
        match reader.read(&mut length[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(FrameError::Io),
        }
    }
    reader
        .read_exact(&mut length[1..])
        .map_err(|_| FrameError::Truncated)?;
    let length = u32::from_be_bytes(length) as usize;
    if length == 0 || length > MAX_FRAME_BYTES {
        return Err(FrameError::Oversized);
    }
    let mut body = vec![0; length];
    reader
        .read_exact(&mut body)
        .map_err(|_| FrameError::Truncated)?;
    decode(&body).map(Some)
}
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<(), FrameError> {
    writer
        .write_all(&encode(value)?)
        .map_err(|_| FrameError::Io)?;
    writer.flush().map_err(|_| FrameError::Io)
}
fn bounded_file(path: &Path, limit: usize) -> Result<String, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| "private worker file unavailable")?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "private worker file unavailable")?;
    if bytes.len() > limit {
        return Err("private worker file exceeds bound".into());
    }
    String::from_utf8(bytes).map_err(|_| "private worker file invalid".into())
}
pub fn cgroup_directory(group: &str) -> Result<PathBuf, String> {
    let path = Path::new(group);
    if !path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::RootDir | Component::Normal(_)))
        || group == "/"
    {
        return Err("invalid worker cgroup".into());
    }
    Ok(Path::new("/sys/fs/cgroup").join(
        path.strip_prefix("/")
            .map_err(|_| "invalid worker cgroup")?,
    ))
}
pub fn limits_at(group: &str) -> Result<KernelLimits, String> {
    let directory = cgroup_directory(group)?;
    let number = |name: &str| -> Result<u64, String> {
        bounded_file(&directory.join(name), 128)?
            .trim()
            .parse()
            .map_err(|_| "worker resource limit unavailable".into())
    };
    let limits = KernelLimits {
        cgroup: group.into(),
        memory_max: number("memory.max")?,
        memory_swap_max: number("memory.swap.max")?,
        tasks_max: number("pids.max")?,
    };
    if limits.memory_max != MEMORY_MAX
        || limits.memory_swap_max != 0
        || limits.tasks_max != TASKS_MAX
    {
        return Err("worker kernel isolation differs from policy".into());
    }
    Ok(limits)
}
fn own_limits() -> Result<KernelLimits, String> {
    let cgroup = bounded_file(Path::new("/proc/self/cgroup"), 8192)?;
    let mut groups = cgroup.lines().filter_map(|line| line.strip_prefix("0::"));
    let group = groups.next().ok_or("unified worker cgroup unavailable")?;
    if groups.next().is_some() {
        return Err("ambiguous worker cgroup".into());
    }
    limits_at(group)
}
#[doc(hidden)]
pub fn handle(worker: &mut Worker, directory: &Path, command: WorkerCommand) -> WorkerReply {
    let sender = match &command {
        WorkerCommand::Submit { seat, grant, .. }
        | WorkerCommand::CancelQueued { seat, grant, .. }
        | WorkerCommand::Autopilot { seat, grant, .. } => Some((*seat, *grant)),
        _ => None,
    };
    if sender.is_some_and(|(seat, grant)| !worker.commands(seat, grant)) {
        return WorkerReply::Error {
            code: WorkerErrorCode::Conflict,
        };
    }
    match command {
        WorkerCommand::Submit { seat, request, .. } => {
            match worker.submit(seat, request, Instant::now()) {
                Ok(result) => WorkerReply::Submission {
                    result,
                    status: worker.host_state().phase.execution_status(),
                    heads: worker.host_state().viewer_cursors,
                },
                Err(reason) => failure(directory, &reason),
            }
        }
        WorkerCommand::CancelQueued { seat, request, .. } => {
            match worker.cancel_queued(seat, request, Instant::now()) {
                Ok(result) => WorkerReply::Submission {
                    result,
                    status: worker.host_state().phase.execution_status(),
                    heads: worker.host_state().viewer_cursors,
                },
                Err(reason) => failure(directory, &reason),
            }
        }
        WorkerCommand::Advance => match worker.step(Instant::now(), Worker::advance) {
            Ok(status) => WorkerReply::Advanced {
                status,
                heads: worker.host_state().viewer_cursors,
            },
            Err(reason) => failure(directory, &reason),
        },
        WorkerCommand::Page { seat, after, limit } => {
            match worker.stream_page(seat, after, limit) {
                Ok(page) => match RawJson::new(page.json) {
                    Ok(json) => WorkerReply::Page {
                        entries: page.entries,
                        page: json,
                    },
                    Err(reason) => failure(directory, &reason),
                },
                Err(reason)
                    if reason == "invalid private page bound"
                        || reason == "cursor exceeds viewer history" =>
                {
                    WorkerReply::Error {
                        code: WorkerErrorCode::InvalidRequest,
                    }
                }
                Err(reason) => failure(directory, &reason),
            }
        }
        WorkerCommand::Execution { seat, command_id } => {
            match worker.command_execution(seat, &command_id) {
                Ok(execution) => WorkerReply::Execution { execution },
                Err(reason) => failure(directory, &reason),
            }
        }
        WorkerCommand::Clock { control } => {
            match worker.step(Instant::now(), |worker, now| worker.clock(control, now)) {
                Ok(status) => WorkerReply::Clocked {
                    status,
                    heads: worker.host_state().viewer_cursors,
                },
                Err(reason)
                    if [
                        "worker is not paused",
                        "exhausted clock cannot be refilled by resume",
                        "finished worker cannot change clock state",
                        crate::worker::RULE_FAULT_REFUSED,
                        "invalid resource pause cause",
                    ]
                    .contains(&reason.as_str()) =>
                {
                    WorkerReply::Error {
                        code: WorkerErrorCode::InvalidRequest,
                    }
                }
                Err(reason) => failure(directory, &reason),
            }
        }
        WorkerCommand::Autopilot { seat, request, .. } => {
            let token = request.pay.as_ref().map(|pay| pay.token.clone());
            let mut paying = false;
            match worker.step(Instant::now(), |worker, _| {
                paying = worker.set_autopilot(seat, request)?;
                Ok(worker.host_state().phase.execution_status())
            }) {
                // The step ran the payment: it is paying only once it moved
                // past the decision the client asked from.
                Ok(status) => WorkerReply::Autopilot {
                    result: AutopilotResult {
                        protocol_version: crate::protocol::PROTOCOL_VERSION,
                        paying: paying && worker.open_decision(seat) != token,
                        status: worker.autopilot_status(seat),
                        cards: Vec::new(),
                    },
                    status,
                    heads: worker.host_state().viewer_cursors,
                },
                Err(reason) => failure(directory, &reason),
            }
        }
        WorkerCommand::Seat { change } => {
            let mut outcome = SeatOutcome::Stale;
            let stepped = worker.step(Instant::now(), |worker, now| {
                outcome = worker.change_seat(&change, now)?;
                Ok(worker.host_state().phase.execution_status())
            });
            match stepped {
                Ok(status) => WorkerReply::Seat {
                    outcome,
                    handed: worker.host_state().handed.clone(),
                    status,
                    heads: worker.host_state().viewer_cursors,
                },
                Err(reason) if reason == crate::worker::NOT_A_PERSONS => WorkerReply::Error {
                    code: WorkerErrorCode::InvalidRequest,
                },
                Err(reason) => failure(directory, &reason),
            }
        }
        // A refusal stops nothing: the game goes on whatever the export says.
        WorkerCommand::Board => match worker.board() {
            Ok(answer) => WorkerReply::Board {
                answer: Box::new(answer),
            },
            Err(_) => WorkerReply::Error {
                code: WorkerErrorCode::InvalidRequest,
            },
        },
        // `Unavailable` would restart the worker for a mere question.
        WorkerCommand::CombatDraft { draft } => match worker.combat_draft(&draft) {
            Some(forecast) => WorkerReply::CombatDraft { forecast },
            None => WorkerReply::Error {
                code: WorkerErrorCode::Conflict,
            },
        },
        WorkerCommand::Shutdown => match worker.flush_clock(Instant::now()) {
            Ok(()) => WorkerReply::Stopped,
            Err(reason) => failure(directory, &reason),
        },
    }
}
/// stdout is EXCLUSIVELY framed IPC. Files and cgroup facts are host-private.
pub fn run_child(
    directory: &Path,
    catalog_path: &Path,
    match_id: &str,
    automation: crate::policy::Automation,
    config_path: Option<&Path>,
) -> Result<(), String> {
    note_panics(directory);
    serve(directory, catalog_path, match_id, automation, config_path)
        .inspect_err(|reason| note_halt(directory, reason))
}
fn serve(
    directory: &Path,
    catalog_path: &Path,
    match_id: &str,
    automation: crate::policy::Automation,
    config_path: Option<&Path>,
) -> Result<(), String> {
    // Check actual kernel files before allocating a catalog, checkpoint or Game.
    let limits = own_limits()?;
    let catalog = Catalog::read(&bounded_file(catalog_path, MAX_FRAME_BYTES)?)
        .map_err(|_| "worker catalog invalid")?;
    let mut worker = if let Some(config) = config_path {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(config)
                .map_err(|_| "private config unavailable")?
                .permissions()
                .mode()
                & 0o077
                != 0
            {
                return Err("worker config must be private".into());
            }
        }
        let config: MatchStart = strict_read(&bounded_file(config, MAX_START_BYTES)?)
            .map_err(|_| "worker config invalid")?;
        Worker::open(directory, catalog, config, match_id, Instant::now())?
    } else {
        Worker::recover(directory, catalog, match_id, Instant::now())?
    };
    if automation.seats.seating() != worker.game.seating() {
        return Err("automation names another number of seats".into());
    }
    let seats = crate::practice::Practice::seats(automation, &worker.catalog);
    worker.set_automation(seats);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    write_frame(
        &mut output,
        &ReplyFrame {
            ipc_version: IPC_VERSION,
            request_id: 0,
            reply: WorkerReply::Ready {
                ready: WorkerReady {
                    identity: worker.identity().clone(),
                    pid: std::process::id(),
                    limits,
                    status: worker.host_state().phase.execution_status(),
                    heads: worker.host_state().viewer_cursors,
                    handed: worker.host_state().handed.clone(),
                    read: worker.read_descriptor()?,
                },
            },
        },
    )
    .map_err(|e| e.to_string())?;
    let mut next = 1u64;
    while let Some(frame) = read_frame::<_, RequestFrame>(&mut input).map_err(|e| e.to_string())? {
        if frame.ipc_version != IPC_VERSION || frame.request_id != next {
            return Err("invalid worker IPC correlation".into());
        }
        next = next.checked_add(1).ok_or("worker IPC sequence exhausted")?;
        let reply = if frame.command.validate().is_err() {
            WorkerReply::Error {
                code: WorkerErrorCode::InvalidRequest,
            }
        } else {
            handle(&mut worker, directory, frame.command)
        };
        let stop = matches!(
            reply,
            WorkerReply::Stopped
                | WorkerReply::Error {
                    code: WorkerErrorCode::Unavailable
                }
        );
        write_frame(
            &mut output,
            &ReplyFrame {
                ipc_version: IPC_VERSION,
                request_id: frame.request_id,
                reply,
            },
        )
        .map_err(|e| e.to_string())?;
        if stop {
            break;
        }
    }
    Ok(())
}
