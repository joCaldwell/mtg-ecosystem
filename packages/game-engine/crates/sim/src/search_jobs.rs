//! Bounded host search lifecycle. Rules remain in the opaque sampled core;
//! candidate generation and every rollout policy consume permitted views only.
//!
//! Modules:
//! - `replay`: semantic worklist replay and structural manifest validation.
//! - `trial`: world construction, single-trial execution, and action-plan stepping.
use super::{
    search_candidates::{self, ActionPlan, Candidate, CandidateSet},
    search_policy, search_sampler,
};
use mtg_contracts::{Catalog, Quantity};
use mtg_core::{PlayerId, PlayerStatus, SearchCapture, Seating, Seats, WorldProposal};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::collections::VecDeque;
use std::{
    collections::BTreeSet,
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

mod replay;
mod trial;

pub use replay::replay_report;
use trial::{build_world, run_trial, world_job};

/// Version 2: cast candidates no longer carry a mode (Phase 3B-1).
pub const REPORT_VERSION: u32 = 2;
pub const WORKLOAD: &str = "commander-open-search-v1";
pub const SCHEDULING_POLICY: &str = "first-eight-all-candidates-then-extras-soft2500-v1";
pub const DESIRED_WORLDS: usize = 32;
pub const MINIMUM_WORLDS: usize = 8;
pub const HORIZON: u64 = 256;
const WORKERS: usize = 4;
const HARD_MS: u64 = 5_000;
const EXTRA_ADMISSION_MS: u64 = 2_500;
const MEMORY_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const QUANTUM: u64 = 64;
const CORE_CALL_LIMIT: u64 = 100_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub request_version: u32,
    pub root_index: u32,
    pub public_job_seed: [u8; 32],
    pub worker_cpu_ids: [usize; WORKERS],
}
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
struct Control {
    started: Instant,
    cancellation: Cancellation,
    stopped: AtomicBool,
    reason: Mutex<Option<String>>,
    operations: AtomicU64,
    enforce_deadline: bool,
}
impl Control {
    fn stop(&self, reason: &str) {
        self.cancellation.cancel();
        self.stopped.store(true, Ordering::SeqCst);
        if let Ok(mut stored) = self.reason.lock()
            && stored.is_none()
        {
            *stored = Some(reason.into());
        }
    }
    fn check(&self) -> Result<(), String> {
        self.operations.fetch_add(1, Ordering::Relaxed);
        if self.cancellation.0.load(Ordering::SeqCst) {
            self.stop("cancelled");
        }
        if self.enforce_deadline && self.started.elapsed() >= Duration::from_millis(HARD_MS) {
            self.stop("deadline");
        }
        if self.stopped.load(Ordering::SeqCst) {
            let reason = self
                .reason
                .lock()
                .ok()
                .and_then(|r| r.clone())
                .unwrap_or_else(|| "cancelled".into());
            return Err(format!("resource:{reason}"));
        }
        Ok(())
    }
    fn extras_open(&self) -> bool {
        self.started.elapsed() < Duration::from_millis(EXTRA_ADMISSION_MS)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialCounts {
    pub accepted_inputs: u64,
    pub advance_calls: u64,
    pub query_calls: u64,
    pub rule_steps: u64,
}
impl TrialCounts {
    fn query(&mut self) -> Result<(), String> {
        self.bound()?;
        self.query_calls = self
            .query_calls
            .checked_add(1)
            .ok_or("resource:counter_overflow")?;
        Ok(())
    }
    fn advance(&mut self) -> Result<(), String> {
        self.bound()?;
        self.advance_calls = self
            .advance_calls
            .checked_add(1)
            .ok_or("resource:counter_overflow")?;
        Ok(())
    }
    fn bound(&self) -> Result<(), String> {
        if self
            .advance_calls
            .checked_add(self.query_calls)
            .is_none_or(|n| n >= CORE_CALL_LIMIT)
        {
            Err("resource:trial_core_call_limit".into())
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialTimings {
    pub fork_micros: u128,
    pub query_micros: u128,
    pub policy_micros: u128,
    pub apply_micros: u128,
    pub advance_micros: u128,
    pub evaluation_micros: u128,
    pub full_state_digest_micros: u128,
    pub disposal_micros: u128,
    /// Inclusive duration overlaps the component fields and concurrent workers.
    pub inclusive_trial_micros: u128,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldTimings {
    pub world_index: u64,
    pub build_calls: u64,
    pub build_micros: u128,
    pub base_disposal_micros: u128,
}
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootTimings {
    pub capture_and_caller_handling_micros: u128,
    pub candidate_generation_micros: u128,
    pub sampling_micros: u128,
    /// Inclusive worker/pool lifecycle; overlaps per-world and per-trial times.
    pub pool_lifecycle_micros: u128,
    pub aggregation_micros: u128,
    pub capture_disposal_micros: u128,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerEvaluation {
    pub player: PlayerId,
    pub public_status: PlayerStatus,
    pub utility: Quantity,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum TrialOutcome {
    Terminal {
        winner: Option<PlayerId>,
        evaluations: Vec<PlayerEvaluation>,
        state_sha256: String,
    },
    Horizon {
        evaluations: Vec<PlayerEvaluation>,
        state_sha256: String,
    },
    InfeasibleCandidate {
        reason: String,
    },
    InvalidWorld {
        reason: String,
    },
    PolicyFailure {
        reason: String,
    },
    EngineFault {
        reason: String,
    },
    ResourceTruncated {
        reason: String,
    },
    NotStarted {
        reason: String,
    },
}
impl TrialOutcome {
    fn useful(&self) -> bool {
        matches!(self, Self::Terminal { .. } | Self::Horizon { .. })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialResult {
    pub world_index: u64,
    pub assignment_digest: String,
    pub candidate_index: usize,
    pub candidate_id: String,
    pub counts: TrialCounts,
    pub timings: TrialTimings,
    pub result: TrialOutcome,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldResult {
    pub world_index: u64,
    pub assignment_digest: String,
    pub build_calls: u64,
    pub build_micros: u128,
    pub base_disposal_micros: u128,
    pub trials: Vec<TrialResult>,
}
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateAggregate {
    pub candidate_index: usize,
    pub candidate_id: String,
    pub useful_distinct_worlds: usize,
    pub minimum_met: bool,
    pub terminal_games: usize,
    pub horizon_trials: usize,
    pub winner_counts: Seats<u64>,
    /// Exact utility numerator, divided by useful_distinct_worlds. This strategy
    /// vector is not a zero-sum claim or a rules-defined horizon winner.
    pub utility_sums: Seats<Quantity>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldSpec {
    pub world_index: u64,
    pub sampling_attempt: u64,
    pub assignment_digest: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchReport {
    pub report_version: u32,
    pub workload: String,
    pub context_id: String,
    pub request: SearchRequest,
    pub scheduling_policy: String,
    pub candidate_policy: CandidateSet,
    pub sampler_rng: String,
    pub rollout_policy: String,
    pub desired_worlds: usize,
    pub produced_distinct_worlds: usize,
    pub sampling_attempts: u64,
    pub world_specs: Vec<WorldSpec>,
    pub sampling_shortfall: Option<String>,
    pub requested_pairs: usize,
    pub completed_world_jobs: usize,
    pub trials: Vec<TrialResult>,
    pub aggregates: Vec<CandidateAggregate>,
    pub selection_policy: String,
    pub selection_aggregates: Vec<CandidateAggregate>,
    pub chosen_candidate_index: Option<usize>,
    pub chosen_candidate_id: Option<String>,
    pub chosen_plan: Option<ActionPlan>,
    pub components: RootTimings,
    pub world_components: Vec<WorldTimings>,
    pub actual_worker_cpu_ids: Vec<usize>,
    pub worker_faults: Vec<String>,
    pub elapsed_micros: u128,
    pub maximum_process_rss_bytes: u64,
    pub strategy_operations: u64,
    pub minimum_met: bool,
    pub desired_complete: bool,
    pub hard_latency_met: bool,
    pub p95_root_target_met: bool,
    pub memory_met: bool,
    pub stop_reason: Option<String>,
}

pub fn memory() -> Result<(u64, u64), String> {
    let status = fs::read_to_string("/proc/self/status")
        .map_err(|e| format!("RSS measurement unavailable: {e}"))?;
    let read = |name: &str| -> Result<u64, String> {
        let value = status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|s| s.split_whitespace().next())
            .ok_or("missing process RSS field")?
            .parse::<u64>()
            .map_err(|e| e.to_string())?;
        value
            .checked_mul(1024)
            .ok_or("RSS byte count overflow".into())
    };
    Ok((read("VmRSS:")?, read("VmHWM:")?))
}
fn validate_cpu_ids(ids: [usize; WORKERS]) -> Result<(), String> {
    let allowed = core_affinity::get_core_ids().ok_or("cannot enumerate allowed CPUs")?;
    let mut physical = BTreeSet::new();
    for id in ids {
        if !allowed.iter().any(|core| core.id == id) {
            return Err(format!("worker CPU{id} is outside allowed affinity mask"));
        }
        let read = |name: &str| {
            fs::read_to_string(format!("/sys/devices/system/cpu/cpu{id}/topology/{name}"))
                .map(|s| s.trim().to_owned())
                .map_err(|e| e.to_string())
        };
        let pair = (read("physical_package_id")?, read("core_id")?);
        if !physical.insert(pair) {
            return Err("worker CPU IDs alias a physical core".into());
        }
    }
    Ok(())
}
fn aggregates(
    seating: Seating,
    candidates: &[Candidate],
    trials: &[TrialResult],
) -> Vec<CandidateAggregate> {
    candidates
        .iter()
        .enumerate()
        .map(|(candidate_index, candidate)| {
            let selected = trials
                .iter()
                .filter(|trial| trial.candidate_index == candidate_index)
                .collect::<Vec<_>>();
            let useful = selected
                .iter()
                .filter(|trial| trial.result.useful())
                .map(|trial| trial.assignment_digest.as_str())
                .collect::<BTreeSet<_>>()
                .len();
            let mut aggregate = CandidateAggregate {
                candidate_index,
                candidate_id: candidate.candidate_id.clone(),
                useful_distinct_worlds: useful,
                minimum_met: useful >= MINIMUM_WORLDS,
                terminal_games: 0,
                horizon_trials: 0,
                winner_counts: seating.seats(|_| 0),
                utility_sums: seating.seats(|_| Quantity::zero()),
            };
            for trial in selected {
                let values = match &trial.result {
                    TrialOutcome::Terminal {
                        winner,
                        evaluations,
                        ..
                    } => {
                        aggregate.terminal_games += 1;
                        if let Some(player) = winner {
                            aggregate.winner_counts[usize::from(player.0)] += 1;
                        }
                        Some(evaluations)
                    }
                    TrialOutcome::Horizon { evaluations, .. } => {
                        aggregate.horizon_trials += 1;
                        Some(evaluations)
                    }
                    _ => None,
                };
                if let Some(values) = values {
                    for value in values {
                        aggregate.utility_sums[usize::from(value.player.0)].add(&value.utility);
                    }
                }
            }
            aggregate
        })
        .collect()
}

fn select_candidate(aggregates: &[CandidateAggregate], viewer: usize) -> Option<usize> {
    if aggregates.is_empty()
        || aggregates
            .iter()
            .any(|a| !a.minimum_met || a.useful_distinct_worlds != MINIMUM_WORLDS)
    {
        return None;
    }
    let mut best = 0usize;
    for index in 1..aggregates.len() {
        if aggregates[index].utility_sums[viewer] > aggregates[best].utility_sums[viewer] {
            best = index;
        }
    }
    Some(aggregates[best].candidate_index)
}

pub fn run(
    catalog: &Catalog,
    capture: SearchCapture,
    request: SearchRequest,
    started: Instant,
) -> Result<SearchReport, String> {
    run_cancellable(catalog, capture, request, started, Cancellation::default())
}
pub fn run_cancellable(
    catalog: &Catalog,
    capture: SearchCapture,
    request: SearchRequest,
    started: Instant,
    cancellation: Cancellation,
) -> Result<SearchReport, String> {
    if request.request_version != 1 || request.root_index >= 12 {
        return Err("invalid frozen search request".into());
    }
    let mut components = RootTimings {
        capture_and_caller_handling_micros: started.elapsed().as_micros(),
        ..RootTimings::default()
    };
    validate_cpu_ids(request.worker_cpu_ids)?;
    let (_, initial_peak) = memory()?;
    let control = Arc::new(Control {
        started,
        cancellation,
        stopped: AtomicBool::new(false),
        reason: Mutex::new(None),
        operations: AtomicU64::new(0),
        enforce_deadline: true,
    });
    if initial_peak > MEMORY_BYTES {
        control.stop("memory_limit")
    }
    let candidate_started = Instant::now();
    let candidates =
        search_candidates::generate(catalog, &capture.data().context.observation, &mut || {
            control.check()
        })?;
    components.candidate_generation_micros = candidate_started.elapsed().as_micros();
    let sampling_started = Instant::now();
    let (proposals, world_specs, attempts, mut shortfall) =
        sample_distinct_worlds(&capture, &request.public_job_seed, &control)?;
    components.sampling_micros = sampling_started.elapsed().as_micros();
    let produced = proposals.len();
    let pool_started = Instant::now();
    let (pinned, mut worlds, worker_faults) = run_worker_pool(
        catalog,
        &capture,
        &request,
        &candidates.candidates,
        &control,
        proposals,
        produced,
        &mut shortfall,
    );
    components.pool_lifecycle_micros = pool_started.elapsed().as_micros();
    let aggregation_started = Instant::now();
    worlds.sort_by_key(|world| world.world_index);
    let world_components = worlds
        .iter()
        .map(|world| WorldTimings {
            world_index: world.world_index,
            build_calls: world.build_calls,
            build_micros: world.build_micros,
            base_disposal_micros: world.base_disposal_micros,
        })
        .collect();
    let mut actual_worker_cpu_ids = pinned
        .into_inner()
        .map_err(|_| "worker affinity report poisoned")?;
    actual_worker_cpu_ids.sort_unstable();
    let completed_world_jobs = worlds.len();
    let mut trials = worlds
        .into_iter()
        .flat_map(|world| world.trials)
        .collect::<Vec<_>>();
    trials.sort_by_key(|trial| (trial.world_index, trial.candidate_index));
    let seating = capture.data().context.observation.view.seating();
    let aggregate = aggregates(seating, &candidates.candidates, &trials);
    // Fixed common first-eight selection avoids completion-order bias from
    // optional wall-limited extras. All extras remain reported diagnostics.
    let minimum_trials = trials
        .iter()
        .filter(|t| t.world_index < MINIMUM_WORLDS as u64)
        .cloned()
        .collect::<Vec<_>>();
    let selection_aggregates = aggregates(seating, &candidates.candidates, &minimum_trials);
    let minimum = selection_aggregates.iter().all(|a| a.minimum_met);
    let desired = produced == DESIRED_WORLDS
        && trials.len() == produced * candidates.candidates.len()
        && trials.iter().all(|trial| trial.result.useful());
    let viewer = usize::from(capture.data().context.observation.view.viewer.0);
    let chosen_candidate_index = select_candidate(&selection_aggregates, viewer);
    let chosen_candidate_id =
        chosen_candidate_index.map(|index| candidates.candidates[index].candidate_id.clone());
    let chosen_plan = chosen_candidate_index.map(|index| candidates.candidates[index].plan.clone());
    components.aggregation_micros = aggregation_started.elapsed().as_micros();
    let (_, peak) = memory()?;
    let context_id = capture.context_id().to_owned();
    let capture_disposal_started = Instant::now();
    drop(capture);
    components.capture_disposal_micros = capture_disposal_started.elapsed().as_micros();
    let stop_reason = control.reason.lock().ok().and_then(|r| r.clone());
    let strategy_operations = control.operations.load(Ordering::Relaxed);
    drop(control);
    let mut report = SearchReport {
        report_version: REPORT_VERSION,
        workload: WORKLOAD.into(),
        context_id,
        request,
        scheduling_policy: SCHEDULING_POLICY.into(),
        candidate_policy: candidates,
        sampler_rng: search_sampler::ASSIGNMENT_RNG.into(),
        rollout_policy: search_policy::ROLLOUT_POLICY.into(),
        desired_worlds: DESIRED_WORLDS,
        produced_distinct_worlds: produced,
        sampling_attempts: attempts,
        world_specs,
        sampling_shortfall: shortfall,
        requested_pairs: DESIRED_WORLDS * aggregate.len(),
        completed_world_jobs,
        trials,
        aggregates: aggregate,
        selection_policy: "fixed-first-eight-only-v1".into(),
        selection_aggregates,
        chosen_candidate_index,
        chosen_candidate_id,
        chosen_plan,
        components,
        world_components,
        actual_worker_cpu_ids,
        worker_faults,
        elapsed_micros: 0,
        maximum_process_rss_bytes: peak,
        strategy_operations,
        minimum_met: minimum,
        desired_complete: desired,
        hard_latency_met: false,
        p95_root_target_met: false,
        memory_met: peak <= MEMORY_BYTES,
        stop_reason,
    };
    report.elapsed_micros = started.elapsed().as_micros();
    report.hard_latency_met = report.elapsed_micros <= u128::from(HARD_MS) * 1000;
    report.p95_root_target_met = report.elapsed_micros <= 3_000_000;
    Ok(report)
}

/// Proposals with their specs, the sampling attempts made, and why sampling stopped short.
type SampledWorlds = (Vec<WorldProposal>, Vec<WorldSpec>, u64, Option<String>);

fn sample_distinct_worlds(
    capture: &SearchCapture,
    seed: &[u8; 32],
    control: &Control,
) -> Result<SampledWorlds, String> {
    let mut proposals = vec![];
    let mut world_specs = vec![];
    let mut assignments = BTreeSet::new();
    let mut attempts = 0u64;
    let mut shortfall = None;
    'worlds: for index in 0..DESIRED_WORLDS {
        for attempt in 0..search_sampler::MAX_DISTINCT_ATTEMPTS {
            attempts += 1;
            let proposal =
                match search_sampler::propose(capture, seed, index as u64, attempt, &mut || {
                    control.check()
                }) {
                    Ok(proposal) => proposal,
                    Err(reason) => {
                        shortfall = Some(reason);
                        break 'worlds;
                    }
                };
            let assignment_digest = proposal.assignment_digest()?;
            if assignments.insert(assignment_digest.clone()) {
                world_specs.push(WorldSpec {
                    world_index: index as u64,
                    sampling_attempt: attempt,
                    assignment_digest,
                });
                proposals.push(proposal);
                break;
            }
            if attempt + 1 == search_sampler::MAX_DISTINCT_ATTEMPTS {
                shortfall = Some(
                    "distinct assignment retry bound reached; support cardinality not established"
                        .into(),
                );
                break 'worlds;
            }
        }
    }
    Ok((proposals, world_specs, attempts, shortfall))
}

#[allow(clippy::too_many_arguments)]
fn run_worker_pool(
    catalog: &Catalog,
    capture: &SearchCapture,
    request: &SearchRequest,
    candidates: &[Candidate],
    control: &Arc<Control>,
    proposals: Vec<WorldProposal>,
    produced: usize,
    shortfall: &mut Option<String>,
) -> (Mutex<Vec<usize>>, Vec<WorldResult>, Vec<String>) {
    let pinned = Mutex::new(Vec::new());
    let seating = capture.data().context.observation.view.seating();
    let mut worlds = vec![];
    let mut worker_faults = vec![];
    let monitor_done = AtomicBool::new(false);
    thread::scope(|scope| {
        let monitor_control = control.clone();
        let done = &monitor_done;
        let monitor = scope.spawn(move || {
            while !done.load(Ordering::SeqCst) {
                match memory() {
                    Ok((rss, peak)) if rss > MEMORY_BYTES || peak > MEMORY_BYTES => {
                        monitor_control.stop("memory_limit")
                    }
                    Err(_) => monitor_control.stop("rss_unavailable"),
                    _ => {}
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        let (send, receive) = mpsc::sync_channel::<(WorldProposal, bool)>(DESIRED_WORLDS);
        let receive = Arc::new(Mutex::new(receive));
        let (results, outcomes) =
            mpsc::sync_channel::<Result<WorldResult, String>>(DESIRED_WORLDS + WORKERS);
        let mut workers = vec![];
        for cpu_id in request.worker_cpu_ids {
            let queue = receive.clone();
            let results = results.clone();
            let control = control.clone();
            let pinned = &pinned;
            workers.push(scope.spawn(move || {
                // Official safe API: https://docs.rs/core_affinity/0.8.3/core_affinity/
                // The parent/root manifest supplies four verified physical cores.
                if !core_affinity::set_for_current(core_affinity::CoreId { id: cpu_id }) {
                    control.stop("worker_affinity_failed");
                    let _ = results.send(Err(format!("failed to pin worker CPU{cpu_id}")));
                    return;
                }
                if let Ok(mut ids) = pinned.lock() {
                    ids.push(cpu_id);
                }
                loop {
                    let job = match queue.lock() {
                        Ok(queue) => queue.recv(),
                        Err(_) => {
                            control.stop("worker_queue_poisoned");
                            return;
                        }
                    };
                    let Ok((proposal, extra)) = job else { break };
                    let result = world_job(catalog, capture, proposal, candidates, &control, extra);
                    if results.send(Ok(result)).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(results);
        let first = std::cmp::min(MINIMUM_WORLDS, produced);
        let mut remaining = proposals.into_iter();
        for proposal in remaining.by_ref().take(first) {
            if send.send((proposal, false)).is_err() {
                control.stop("worker_queue_closed");
                break;
            }
        }
        let mut received = 0;
        while received < first {
            if control.check().is_err() {
                break;
            }
            match outcomes.recv_timeout(Duration::from_millis(5)) {
                Ok(Ok(world)) => {
                    worlds.push(world);
                    received += 1
                }
                Ok(Err(error)) => {
                    worker_faults.push(error);
                    control.stop("worker_fault")
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    control.stop("workers_disconnected");
                    break;
                }
            }
        }
        let initial_trials = worlds
            .iter()
            .flat_map(|world| world.trials.iter().cloned())
            .collect::<Vec<_>>();
        let minimum = received == MINIMUM_WORLDS
            && aggregates(seating, candidates, &initial_trials)
                .iter()
                .all(|a| a.minimum_met);
        if minimum && control.check().is_ok() {
            for proposal in remaining {
                if send.send((proposal, true)).is_err() {
                    control.stop("worker_queue_closed");
                    break;
                }
            }
        } else if shortfall.is_none() {
            *shortfall = Some("minimum phase incomplete; no extra worlds admitted".into())
        }
        drop(send);
        for worker in workers {
            if worker.join().is_err() {
                worker_faults.push("worker panicked".into());
                control.stop("worker_panic")
            }
        }
        for outcome in outcomes.try_iter() {
            match outcome {
                Ok(world) => worlds.push(world),
                Err(error) => worker_faults.push(error),
            }
        }
        monitor_done.store(true, Ordering::SeqCst);
        if monitor.join().is_err() {
            worker_faults.push("RSS monitor panicked".into());
            control.stop("rss_monitor_panic")
        }
    });
    (pinned, worlds, worker_faults)
}

#[cfg(test)]
mod schedule_equivalence;
