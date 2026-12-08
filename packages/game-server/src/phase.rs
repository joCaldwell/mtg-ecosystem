//! Test-only per-phase wall clock for `worker::profile::profile_long_game`.
//! Outside `cfg(test)`, `time` is the bare call and `since` records nothing.
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn time<T>(_: &'static str, run: impl FnOnce() -> T) -> T {
    run()
}
#[cfg(not(test))]
#[inline(always)]
pub(crate) fn since(_: &'static str, _: std::time::Instant) {}

#[cfg(test)]
pub(crate) use recorder::{since, take, time};
#[cfg(test)]
mod recorder {
    use std::{cell::RefCell, time::Instant};
    thread_local! {
        static PHASES: RefCell<Vec<(&'static str, u64)>> = const { RefCell::new(Vec::new()) };
    }
    pub(crate) fn time<T>(name: &'static str, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let value = run();
        since(name, start);
        value
    }
    pub(crate) fn since(name: &'static str, start: Instant) {
        let ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        PHASES.with(|phases| phases.borrow_mut().push((name, ns)));
    }
    /// Phase timings recorded on this thread since the last call, in order.
    pub(crate) fn take() -> Vec<(&'static str, u64)> {
        PHASES.with(|phases| std::mem::take(&mut *phases.borrow_mut()))
    }
}
