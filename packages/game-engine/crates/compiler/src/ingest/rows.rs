//! Whole-archive reads that check and lower rows on several threads. Rows are
//! admitted and folded in archive order, so nothing a caller builds depends on
//! the thread count.
use super::schema5::{CheckedRow, CurrentEvidence, VerifiedRow, verify};
use std::{
    borrow::Cow,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Lines held at once; a batch is dropped before the next one is read.
const BATCH: usize = 1024;
/// The stack of a main thread, on which card lowering otherwise runs.
const STACK_BYTES: usize = 8 * 1024 * 1024;
const THREADS: &str = "MTG_ARCHIVE_THREADS";

/// Worker threads of a whole-archive read: `MTG_ARCHIVE_THREADS` (1 to 16),
/// or a quarter of the CPUs, at most 8.
pub(crate) fn archive_threads() -> Result<usize, String> {
    match std::env::var_os(THREADS) {
        None => {
            Ok(std::thread::available_parallelism().map_or(1, |cpus| (cpus.get() / 4).clamp(1, 8)))
        }
        Some(value) => value
            .to_str()
            .and_then(|value| value.parse().ok())
            .filter(|threads| (1..=16).contains(threads))
            .ok_or_else(|| format!("{THREADS} must be a whole number from 1 to 16, not {value:?}")),
    }
}

/// One archive line after the header.
pub(crate) struct Line<'a> {
    /// The line's exact text, including its terminator.
    pub(crate) text: Cow<'a, str>,
    /// Bytes of `text` before the terminator.
    pub(crate) row_bytes: usize,
}

impl Line<'_> {
    pub(crate) fn row(&self) -> &str {
        &self.text[..self.row_bytes]
    }
}

/// Read every line, verify it and run `work` on `threads` threads, then admit
/// and `fold` each row on this thread in archive order. `read` and `fold` get
/// the archive line number. The error is the first bad line in archive order,
/// with its number; a worker's panic resumes here.
pub(crate) fn fold_rows<'a, T: Send>(
    evidence: &mut CurrentEvidence<'_>,
    threads: usize,
    mut read: impl FnMut(usize) -> Result<Option<Line<'a>>, String>,
    work: impl Fn(&Line<'a>, &VerifiedRow) -> T + Sync,
    mut fold: impl FnMut(usize, VerifiedRow, T) -> Result<(), String>,
) -> Result<(), (usize, String)> {
    let mut first = 2;
    loop {
        let mut lines = Vec::with_capacity(BATCH);
        let mut end = None;
        while end.is_none() && lines.len() < BATCH {
            let number = first + lines.len();
            match read(number) {
                Ok(Some(line)) => lines.push(line),
                Ok(None) => end = Some(Ok(())),
                Err(reason) => end = Some(Err((number, reason))),
            }
        }
        let check = |index: usize| {
            let line = &lines[index];
            let checked = verify(line.row(), line.text.len(), first + index)?;
            let worked = work(line, &checked.row);
            Ok((checked, worked))
        };
        let results =
            check_batch(threads, lines.len(), &check).map_err(|reason| (first, reason))?;
        for (number, result) in (first..).zip(results) {
            result
                .and_then(|(checked, worked)| fold(number, evidence.admit(checked)?, worked))
                .map_err(|reason| (number, reason))?;
        }
        if let Some(end) = end {
            return end;
        }
        first += lines.len();
    }
}

type Checked<T> = Result<(CheckedRow, T), String>;

/// Run `check` for `0..count` on up to `threads` threads; results in order.
fn check_batch<T: Send>(
    threads: usize,
    count: usize,
    check: &(impl Fn(usize) -> Checked<T> + Sync),
) -> Result<Vec<Checked<T>>, String> {
    let next = AtomicUsize::new(0);
    let mut results = std::thread::scope(|scope| {
        let mut workers = Vec::with_capacity(threads);
        for id in 0..threads.min(count) {
            let next = &next;
            let worker = std::thread::Builder::new()
                .name(format!("archive-{id}"))
                .stack_size(STACK_BYTES)
                .spawn_scoped(scope, move || {
                    let mut results = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= count {
                            break results;
                        }
                        results.push((index, check(index)));
                    }
                });
            match worker {
                Ok(worker) => workers.push(worker),
                Err(error) => {
                    next.store(count, Ordering::Relaxed);
                    return Err(format!("cannot start archive worker: {error}"));
                }
            }
        }
        let mut results = Vec::with_capacity(count);
        for worker in workers {
            match worker.join() {
                Ok(rows) => results.extend(rows),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(results)
    })?;
    results.sort_unstable_by_key(|(index, _)| *index);
    Ok(results.into_iter().map(|(_, result)| result).collect())
}
