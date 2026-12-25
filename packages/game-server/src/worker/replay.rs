//! Worker creation, recovery, and durable ledger replay verification.

use std::fs;
use std::path::Path;
use std::time::Instant;

use super::ops::{accept_input, apply_control, apply_input, process_facts};
use super::record::{finish_advance, publications};
use super::{
    AUTOMATED_STREAK, Action, AdvanceStop, BRANCH_CHECKPOINT_BYTES, Bootstrap, CoreOperation,
    DECISION_CLOCK_NS, HostState, INITIAL_CHECKPOINT_BYTES, PauseReason, QUANTUM, STEP_BUDGET,
    VERSION, Visit, Worker, WorkerIdentity, WorkerPhase, WorkerRecord, bounded_read, debit,
    kept_board, limit_stop, no_table_events, observe_committed, observe_rules, private_file,
    rule_fault, strict_read, valid_match_id,
};
use crate::protocol::{CommandEnvelope, CommandExecutionStatus, RejectionReason, SubmissionResult};
use crate::recent::Recent;
use crate::recovery_hashes::{AfterHashJob, AfterHashPool, BATCH_SIZE};
use crate::start::MatchStart;
use crate::store::{DurableRecord, ExecutionUpdate, Head, MAX_BOOTSTRAP_BYTES, MatchStore};
use mtg_contracts::{Catalog, canonical, digest, sha256};
use mtg_core::{Game, PlayerId, Prepared, Seats, TraceMode};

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
        Self::create_from_game(directory, catalog, config.into(), match_id, None, now)
    }
    /// Creates an isolated branched practice worker starting from a verified
    /// mid-game `Game` at a nonzero rule boundary awaiting seat 0's decision.
    pub(crate) fn create_branched(
        directory: &Path,
        catalog: Catalog,
        config: MatchStart,
        match_id: &str,
        game: Game,
        now: Instant,
    ) -> Result<Self, String> {
        if game.rule_boundary() == 0 {
            return Err("branched practice requires a nonzero rule boundary".into());
        }
        let open = observe_rules(&game, 0)?
            .decision
            .filter(|d| d.player == PlayerId(0))
            .ok_or("branched practice requires an open human decision")?;
        let mut worker =
            Self::create_from_game(directory, catalog, config, match_id, Some(game), now)?;
        worker.autopilot[0].hold_initial = Some(open.id);
        Ok(worker)
    }

    fn create_from_game(
        directory: &Path,
        catalog: Catalog,
        config: MatchStart,
        match_id: &str,
        branch: Option<Game>,
        now: Instant,
    ) -> Result<Self, String> {
        let busy = Instant::now();
        if !valid_match_id(match_id) {
            return Err("invalid worker match ID".into());
        }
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
        let prepared = config.prepare(catalog.clone())?;
        let identity = WorkerIdentity::from_prepared(&prepared, match_id);
        let looks = config.looks(&prepared);
        let game = branch.unwrap_or_else(|| Game::with_trace(prepared, TraceMode::Off));
        let initial_boundary = game.rule_boundary();
        let (checkpoint, initial_state_sha256) = game.snapshot_with_digest()?;
        let max_checkpoint = if initial_boundary == 0 {
            INITIAL_CHECKPOINT_BYTES
        } else {
            BRANCH_CHECKPOINT_BYTES
        };
        if checkpoint.len() as u64 > max_checkpoint {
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
            initial_boundary,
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
            game.seating(),
            &serde_json::to_value(&bootstrap).map_err(|e| e.to_string())?,
            initial_boundary,
            &initial_state_sha256,
        )?;
        let head = store.head()?;
        let seating = game.seating();
        let host = HostState::new(seating);
        let host_sha256 = digest(&host)?;
        let mut held_board = None;
        kept_board::hold(&mut held_board, &profile, &game);
        Ok(Self {
            decoder: crate::protocol::CommandDecoder::new()?,
            identity,
            profile,
            pending_events: Some(no_table_events(&game)),
            game,
            held_board,
            directory: directory.into(),
            store,
            head,
            host,
            host_sha256,
            recent: Recent::new(seating, looks),
            last_sample: Some(
                now.checked_add(busy.elapsed())
                    .ok_or("clock anchor overflow")?,
            ),
            automation: None,
            automated_seats: seating.seats(|_| false),
            cached_ready: None,
            last_automated: None,
            step_budget: STEP_BUDGET,
            streak: None,
            streak_limit: AUTOMATED_STREAK,
            forced_fault: None,
            autopilot: seating.seats(|_| Default::default()),
            catalog: kept.clone(),
            halted: false,
            snapshot_sequence: 0,
        })
    }

    pub(crate) fn initial_boundary_of(directory: &Path) -> Result<u64, String> {
        let bootstrap: Bootstrap = strict_read(&bounded_read(
            &directory.join("bootstrap.json"),
            MAX_BOOTSTRAP_BYTES as u64,
        )?)?;
        Ok(bootstrap.initial_boundary)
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
    pub(super) fn replay(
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
        let seating = prepared.seating();
        let store = MatchStore::open(
            directory,
            seating,
            &serde_json::to_value(&bootstrap).map_err(|e| e.to_string())?,
            bootstrap.initial_boundary,
            &bootstrap.initial_state_sha256,
        )?;
        let durable_head = store.head()?;
        let decoder = crate::protocol::CommandDecoder::new()?;
        let (mut cursor, prior_commands) = restore_initial_cursor(
            directory,
            &store,
            &bootstrap,
            prepared,
            forced_fault,
            visit.is_none(),
        )?;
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
        verify_recovered_store(&store, &cursor, &durable_head, &commands, prior_commands)?;
        // Downtime/recovery time is not charged. Thread startup, verification
        // barriers and joins are part of the excluded recovery interval.
        let last_sample = Some(
            now.checked_add(busy.elapsed())
                .ok_or("clock anchor overflow")?,
        );
        let host_sha256 = digest(&cursor.host)?;
        let mut autopilot = seating.seats(|_| crate::autopilot::Autopilot::default());
        if bootstrap.initial_boundary > 0 && cursor.expected_head.sequence <= 1 {
            autopilot[0].hold_initial = observe_rules(&cursor.game, 0)
                .ok()
                .and_then(|obs| obs.decision)
                .filter(|d| d.player == PlayerId(0))
                .map(|d| d.id);
        }
        Ok(Self {
            decoder,
            identity,
            profile,
            pending_events: Some(no_table_events(&cursor.game)),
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
            automated_seats: seating.seats(|_| false),
            cached_ready: None,
            last_automated: None,
            step_budget: STEP_BUDGET,
            streak: None,
            streak_limit: AUTOMATED_STREAK,
            forced_fault: cursor.forced_fault,
            autopilot,
            catalog: kept.clone(),
            snapshot_sequence,
        })
    }
}

/// Restores the speculative replay cursor from the newest snapshot (when
/// allowed) or from boundary-zero `checkpoint0.json`.
fn restore_initial_cursor(
    directory: &Path,
    store: &MatchStore,
    bootstrap: &Bootstrap,
    prepared: Prepared,
    forced_fault: Option<String>,
    use_snapshot: bool,
) -> Result<(ReplayCursor, Seats<u64>), String> {
    // This cursor is speculative, private and unusable by any live Worker,
    // IPC or policy. Its expected head is NOT a verified digest cache while
    // a batch is in flight. No Worker is constructed until every actual
    // after-State hash, every ledger proof and every global check passes.
    let seating = prepared.seating();
    let looks = bootstrap.config.looks(&prepared);
    match store.snapshot()?.filter(|_| use_snapshot) {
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
            let body = canonical(&record.record)?;
            let host = seating
                .reading(|| strict_read::<WorkerRecord>(&body))?
                .after_host;
            if game.rule_boundary() != record.head.boundary {
                return Err("snapshot boundary differs from its record".into());
            }
            let mut recent = Recent::new(seating, looks);
            let forecasts = game.combat_forecasts();
            for PlayerId(seat) in seating.all() {
                let index = usize::from(seat);
                let mut entries = store.latest_entries(seat)?.1;
                entries.retain(|entry| entry.cursor.get() <= host.viewer_cursors[index]);
                let view = observe_committed(&game, seat, &forecasts, recent.looks())?;
                recent.seed(index, &entries, view)?;
            }
            let cursor = ReplayCursor {
                game,
                host,
                recent,
                expected_head: record.head,
                forced_fault,
            };
            Ok((cursor, snapshot.commands))
        }
        None => {
            let max_checkpoint = if bootstrap.initial_boundary == 0 {
                INITIAL_CHECKPOINT_BYTES
            } else {
                BRANCH_CHECKPOINT_BYTES
            };
            let checkpoint = bounded_read(&directory.join("checkpoint0.json"), max_checkpoint)?;
            if sha256(checkpoint.as_bytes()) != bootstrap.checkpoint_sha256 {
                return Err("initial checkpoint file hash mismatch".into());
            }
            let game = if bootstrap.initial_boundary == 0 {
                let game = Game::restore(prepared, &checkpoint)?;
                if game.rule_boundary() != 0
                    || game.state_digest() != Ok(bootstrap.initial_state_sha256.clone())
                {
                    return Err("initial checkpoint is not boundary zero".into());
                }
                game
            } else {
                let game = Game::restore_committed(
                    prepared,
                    &checkpoint,
                    &bootstrap.initial_state_sha256,
                )?;
                if game.rule_boundary() != bootstrap.initial_boundary {
                    return Err("initial checkpoint boundary differs from bootstrap".into());
                }
                game
            };
            let cursor = ReplayCursor {
                game,
                host: HostState::new(seating),
                recent: Recent::new(seating, looks),
                expected_head: Head {
                    sequence: 0,
                    boundary: bootstrap.initial_boundary,
                    state_sha256: Some(bootstrap.initial_state_sha256.clone()),
                },
                forced_fault,
            };
            Ok((cursor, seating.seats(|_| 0)))
        }
    }
}

/// Global store consistency checks after replaying every durable record.
fn verify_recovered_store(
    store: &MatchStore,
    cursor: &ReplayCursor,
    durable_head: &Head,
    commands: &std::collections::BTreeSet<(u8, String)>,
    prior_commands: Seats<u64>,
) -> Result<(), String> {
    if cursor.expected_head != *durable_head {
        return Err("recovered worker head differs from store".into());
    }
    if !store.records_after(durable_head.sequence, 1)?.is_empty() {
        return Err("orphan operations beyond durable head".into());
    }
    for PlayerId(seat) in cursor.game.seating().all() {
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
                if !self.game.seating().has(PlayerId(*seat)) {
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
                if !self.game.seating().has(PlayerId(*seat)) {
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
            Action::Seat { seat, to, go_on } => {
                super::seats::hand_over(&mut host, *seat, *to, *go_on)?
            }
            Action::RuleFault { budget, go_on } => rule_fault::replay(
                &self.game,
                &mut host,
                *budget,
                *go_on,
                self.forced_fault.as_deref(),
            )?,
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
            self.game.seating().seats(|_| true),
        )?;
        let command_key = verify_staged_record(
            store,
            &durable,
            &record,
            &candidate,
            &host,
            &execution_updates,
            expected_command,
        )?;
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

/// Checks that a replayed record's after-state, execution updates, and command
/// idempotency rows match the durable store.
fn verify_staged_record(
    store: &MatchStore,
    durable: &DurableRecord,
    record: &WorkerRecord,
    candidate: &Game,
    host: &HostState,
    execution_updates: &[ExecutionUpdate],
    expected_command: Option<(u8, CommandEnvelope, SubmissionResult)>,
) -> Result<Option<(u8, String)>, String> {
    if execution_updates != record.execution_updates
        || *host != record.after_host
        || candidate.rule_boundary() != durable.head.boundary
    {
        return Err("operation after-state/host/hash mismatch".into());
    }
    for update in execution_updates {
        let expected = crate::protocol::CommandExecution {
            command_id: update.command_id.clone(),
            status: update.status.clone(),
        };
        if store.execution(update.seat, &update.command_id)? != Some(expected) {
            return Err("command execution disposition differs from committed facts".into());
        }
    }
    if let Some((seat, request, SubmissionResult::Rejected { reason, .. })) = &expected_command {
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
    Ok(command_key)
}
