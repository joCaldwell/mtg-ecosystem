//! Live worker state transitions: commits, command submission/cancellation, advance, and clock control.

use std::time::Instant;

use super::record::{
    finish_advance, format_worker_record, prepare_command_commit, publications,
    write_canonical_host_state,
};
use super::{
    Action, AdvanceStop, CandidateState, ClockControl, CommandStamp, CoreOperation, HostState,
    PauseReason, PendingCommand, QUANTUM, Worker, WorkerPhase, buffer_table_events, debit,
    kept_board, limit_stop, no_table_events, observe, query, rule_fault,
};
use crate::protocol::{
    CommandBody, CommandEnvelope, CommandExecutionStatus, ExecutionStatus, RejectionReason,
    SubmissionResult,
};
use crate::store::{
    CommitResult, ExecutionUpdate, MAX_OUTSTANDING, MAX_RECORD_BYTES, PreparedCommandCommit,
    WorkerTransition, durable_record_bound_len,
};
use crate::views::Staged;
use mtg_contracts::{canonical, sha256};
use mtg_core::{
    Answer, BackTo, Budget, CoreInputIdentity, Game, InputProcessingCause, InputProcessingFact,
    PlayerId, QueryValue,
};

impl Worker {
    pub(super) fn commit(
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
                    self.pending_events = Some(no_table_events(&self.game));
                }
                let ready_observations = pubs.ready_observations.take();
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
            self.game.seating().seats(|_| false),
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

    pub(super) fn submit_local(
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
        if !self.game.seating().has(PlayerId(seat)) {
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
        // Only a cost announcement taken back is the seat's to make again.
        let backed = matches!(
            &request.command,
            CommandBody::Decision {
                answer: Answer::Back,
                ..
            }
        ) && observe(&self.game, seat)?
            .decision
            .is_some_and(|decision| decision.back == Some(BackTo::Announcement));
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
            self.game.seating().seats(|_| false),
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
        if !self.game.seating().has(PlayerId(seat)) {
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
            self.game.seating().seats(|_| false),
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
        let mut pending = self.pending_events.replace(no_table_events(&self.game));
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
                    self.game.seating().seats(|_| false),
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
            self.game.seating().seats(|_| false),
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
pub(super) fn accept_input(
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
    host.ready.fill(false);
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
    if host.outstanding.len() >= MAX_OUTSTANDING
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

pub(super) fn process_facts(
    host: &mut HostState,
    facts: &[InputProcessingFact],
    before: u64,
    after: u64,
) -> Result<Vec<ExecutionUpdate>, String> {
    if facts.len() > MAX_OUTSTANDING {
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

pub(super) fn apply_input(game: &mut Game, operation: &CoreOperation) -> Result<(), String> {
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

pub(super) fn apply_control(
    host: &mut HostState,
    game: &Game,
    control: ClockControl,
) -> Result<(), String> {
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
