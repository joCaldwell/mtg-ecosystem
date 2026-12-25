//! A rule fault pauses the match at its last good boundary. The faulting
//! advance is refused whole: its game, events, processed inputs and views are
//! dropped, and only a deterministic diagnostic is kept, which replay proves
//! by running the same advance again.
use super::{
    Action, CandidateState, HostState, PauseReason, QUANTUM, Worker, WorkerPhase, debit,
    limit_stop, publications,
};
use crate::protocol::ExecutionStatus;
use mtg_core::{Advance, AdvanceReport, Budget, Game, RuleFault};
use serde::{Deserialize, Serialize};
use std::time::Instant;

/// The fault text kept is cut here, on a character boundary, so a record
/// stays bounded.
const REASON_BYTES: usize = 512;

/// Why an advance faulted. Every field is a pure function of the committed
/// game and the advance budget: no time, address or host text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleFaultDiagnostic {
    /// The engine's fault reason.
    pub reason: String,
    /// The typed capacity fault, when one names the exhausted resource.
    pub fault: Option<RuleFault>,
    /// The rule boundary the failing step started from.
    pub boundary: u64,
}
impl RuleFaultDiagnostic {
    fn of(candidate: &Game, mut reason: String) -> Self {
        if reason.len() > REASON_BYTES {
            let mut end = REASON_BYTES;
            while !reason.is_char_boundary(end) {
                end -= 1;
            }
            reason.truncate(end);
        }
        Self {
            reason,
            fault: candidate.typed_fault().cloned(),
            boundary: candidate.rule_boundary(),
        }
    }
}

/// Whether the test-only `forced_fault` hook names `game`'s state.
fn forced(game: &Game, hook: Option<&str>) -> Result<bool, String> {
    Ok(match hook {
        Some(digest) => game.state_digest()? == digest,
        None => false,
    })
}
/// A forced fault runs no engine step.
fn forced_report() -> AdvanceReport {
    AdvanceReport {
        advance: Advance::Fault("forced test fault".into()),
        processed: vec![],
    }
}
/// The live advance on `candidate`, a fork of `game`.
pub(super) fn advance(
    game: &Game,
    candidate: &mut Game,
    hook: Option<&str>,
) -> Result<(AdvanceReport, super::TableEvents), String> {
    if forced(game, hook)? {
        return Ok((forced_report(), super::no_table_events(game)));
    }
    Ok(candidate.advance_with_table_events(Budget::new(QUANTUM)))
}
/// The replayed advance on `candidate`, a fork of `game`.
pub(super) fn replay_advance(
    game: &Game,
    candidate: &mut Game,
    budget: u64,
    hook: Option<&str>,
) -> Result<AdvanceReport, String> {
    if forced(game, hook)? {
        return Ok(forced_report());
    }
    Ok(candidate.advance_with_report(Budget::new(budget)))
}

/// Pauses `host` on the fault `candidate` stopped at: a typed one is a limit.
fn pause(host: &mut HostState, candidate: &Game, reason: String) {
    let diagnostic = RuleFaultDiagnostic::of(candidate, reason);
    if diagnostic.fault.is_some() {
        return limit_stop::pause(host, candidate, diagnostic);
    }
    host.phase = WorkerPhase::Paused {
        reason: PauseReason::RuleFault,
    };
    host.rule_fault = Some(diagnostic);
}

/// Replays a fault-pause record: the advance from `game` must fault again
/// with the same diagnostic (the caller compares the host it leaves with the
/// record's). Anything else fails recovery.
pub(super) fn replay(
    game: &Game,
    host: &mut HostState,
    budget: u64,
    go_on: u8,
    hook: Option<&str>,
) -> Result<(), String> {
    if budget != QUANTUM || !matches!(host.phase, WorkerPhase::Running) {
        return Err("invalid rule fault record contract".into());
    }
    let mut candidate = game.fork();
    let report = replay_advance(game, &mut candidate, budget, hook)?;
    let Advance::Fault(reason) = report.advance else {
        return Err("recorded rule fault did not recur".into());
    };
    pause(host, &candidate, reason);
    host.go_on = go_on;
    Ok(())
}

impl Worker {
    /// Commits the pause for an advance that faulted on `candidate`, keeping
    /// `self.game`. Clocks are debited as the publication-limit pause does.
    pub(super) fn rule_fault_pause(
        &mut self,
        candidate: Game,
        reason: String,
        elapsed: u64,
        now: Instant,
    ) -> Result<ExecutionStatus, String> {
        let mut paused = self.host.clone();
        debit(&mut paused, elapsed);
        pause(&mut paused, &candidate, reason);
        paused.go_on = self.asked(None)?;
        let go_on = paused.go_on;
        drop(candidate);
        // Before the commit, so whoever reads the pause finds the file.
        self.keep_board();
        let pubs = publications(
            &self.game,
            &self.recent,
            &self.host,
            &mut paused,
            false,
            None,
            None,
            self.game.seating().seats(|_| false),
        )?;
        self.commit(
            CandidateState {
                game: self.game.fork(),
                host: paused,
                execution_updates: vec![],
            },
            Action::RuleFault {
                budget: QUANTUM,
                go_on,
            },
            elapsed,
            pubs,
            None,
            now,
        )?;
        Ok(ExecutionStatus::ResourcePaused)
    }
}

/// Refuses every clock control on a rule fault or limit pause: Resume would
/// rerun the faulting advance, and an operator pause would replace it.
pub(super) fn refuse_control(host: &HostState) -> Result<(), String> {
    if matches!(
        host.phase,
        WorkerPhase::Paused {
            reason: PauseReason::RuleFault | PauseReason::LimitStop,
        }
    ) {
        return Err(REFUSED.into());
    }
    Ok(())
}
/// The refusal ipc reports as an invalid request.
pub const REFUSED: &str = "a rule fault pause cannot be resumed";
