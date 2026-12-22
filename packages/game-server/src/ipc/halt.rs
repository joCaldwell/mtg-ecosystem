//! Why a worker halted, kept only in its match's private worker folder. A
//! reason can name hidden cards, so it never enters a reply, HTTP or stdout. An
//! `Err` from `run_child` and a panic still print to the worker's own stderr,
//! which `process.rs` must therefore keep closed.
use super::{WorkerErrorCode, WorkerReply};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    panic,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const FILE: &str = "halt-reason.txt";
const REASON_BYTES: usize = 4 * 1024;
/// Nothing is added past this, so the first cause outlives failing recoveries.
const FILE_BYTES: u64 = 64 * 1024;

/// Appends the Unix time and `reason` to `FILE`. Never panics, and ignores
/// every I/O error: a halt goes on exactly as it would without the note.
pub(super) fn note_halt(directory: &Path, reason: &str) {
    let _ = append(directory, reason);
}
fn append(directory: &Path, reason: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(directory.join(FILE))?;
    if file.metadata()?.len() >= FILE_BYTES {
        return Ok(());
    }
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let reason = &reason[..reason.floor_char_boundary(REASON_BYTES)];
    file.write_all(format!("{seconds} {reason}\n").as_bytes())
}
/// Notes every panic's message and file:line, then runs the hook set before.
pub(super) fn note_panics(directory: &Path) {
    let directory = directory.to_owned();
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        note_halt(&directory, &info.to_string());
        previous(info);
    }));
}
/// The reply to a failed command. One that halts the worker is noted first:
/// the parent may kill the worker as soon as it reads the reply.
pub(super) fn failure(directory: &Path, reason: &str) -> WorkerReply {
    let code = if reason.contains("idempotency key reused with different command") {
        WorkerErrorCode::Conflict
    } else {
        note_halt(directory, reason);
        WorkerErrorCode::Unavailable
    };
    WorkerReply::Error { code }
}
