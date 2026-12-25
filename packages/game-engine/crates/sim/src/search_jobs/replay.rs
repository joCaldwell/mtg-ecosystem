//! Semantic replay verification and structural manifest validation for search reports.
use super::{
    CORE_CALL_LIMIT, Cancellation, Control, DESIRED_WORLDS, HARD_MS, HORIZON, MEMORY_BYTES,
    MINIMUM_WORLDS, REPORT_VERSION, SCHEDULING_POLICY, SearchReport, TrialCounts, TrialOutcome,
    WORKLOAD, WorldSpec, aggregates, build_world, run_trial, select_candidate,
};
#[cfg(test)]
use super::{RootTimings, TrialResult, TrialTimings};
use crate::{
    search_candidates::{self, CandidateSet},
    search_policy, search_sampler,
};
use mtg_contracts::Catalog;
use mtg_core::SearchCapture;
use std::{
    collections::BTreeSet,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64},
    },
    time::Instant,
};

/// Reconstruct the recorded completed worklist without wall deadlines. This is
/// semantic verification, not a second performance measurement. Diagnostic
/// stops remain explicitly unverified and never count as useful rollouts.
pub fn replay_report(
    catalog: &Catalog,
    capture: &SearchCapture,
    report: &SearchReport,
) -> Result<serde_json::Value, String> {
    if report.report_version != REPORT_VERSION
        || report.workload != WORKLOAD
        || report.context_id != capture.context_id()
        || report.scheduling_policy != SCHEDULING_POLICY
        || report.selection_policy != "fixed-first-eight-only-v1"
        || report.sampler_rng != search_sampler::ASSIGNMENT_RNG
        || report.rollout_policy != search_policy::ROLLOUT_POLICY
        || report.desired_worlds != DESIRED_WORLDS
        || report.request.request_version != 1
        || report.request.root_index >= 12
    {
        return Err("search report identity mismatch".into());
    }
    let candidates =
        search_candidates::generate(catalog, &capture.data().context.observation, &mut || Ok(()))?;
    if candidates != report.candidate_policy {
        return Err("search candidate manifest differs from permitted root".into());
    }
    if report.world_specs.len() != report.produced_distinct_worlds
        || report.produced_distinct_worlds > DESIRED_WORLDS
    {
        return Err("search world manifest cardinality".into());
    }
    validate_report_manifest(report, &candidates)?;
    let control = Control {
        started: Instant::now(),
        cancellation: Cancellation::default(),
        stopped: AtomicBool::new(false),
        reason: Mutex::new(None),
        operations: AtomicU64::new(0),
        enforce_deadline: false,
    };
    let mut seen = BTreeSet::new();
    let mut verified = 0usize;
    let mut diagnostic = 0usize;
    for (index, spec) in report.world_specs.iter().enumerate() {
        let (world_verified, world_diagnostic) = replay_world_spec(
            catalog,
            capture,
            report,
            &candidates,
            &control,
            index,
            spec,
            &mut seen,
        )?;
        verified += world_verified;
        diagnostic += world_diagnostic;
    }
    if report
        .trials
        .iter()
        .any(|t| t.world_index >= report.produced_distinct_worlds as u64)
    {
        return Err("trial references absent world".into());
    }
    let seating = capture.data().context.observation.view.seating();
    let all = aggregates(seating, &candidates.candidates, &report.trials);
    let first = aggregates(
        seating,
        &candidates.candidates,
        &report
            .trials
            .iter()
            .filter(|t| t.world_index < MINIMUM_WORLDS as u64)
            .cloned()
            .collect::<Vec<_>>(),
    );
    if all != report.aggregates
        || first != report.selection_aggregates
        || report.minimum_met != first.iter().all(|a| a.minimum_met)
    {
        return Err("search aggregate proof mismatch".into());
    }
    let chosen = select_candidate(
        &first,
        usize::from(capture.data().context.observation.view.viewer.0),
    );
    if report.chosen_candidate_index != chosen
        || report.chosen_candidate_id
            != chosen.map(|i| candidates.candidates[i].candidate_id.clone())
        || report.chosen_plan != chosen.map(|i| candidates.candidates[i].plan.clone())
    {
        return Err("search chosen action differs from fixed fair-phase evaluation".into());
    }

    Ok(
        serde_json::json!({"status":"semantic_worklist_verified","verified_trials":verified,"unverified_diagnostic_stops":diagnostic,"measurements":"not_remeasured","context_id":capture.context_id()}),
    )
}

/// Structural claims are checked before expensive semantic replay. Diagnostic
/// timings and resource stops remain measurements, never reconstructed facts.
fn validate_report_manifest(
    report: &SearchReport,
    candidates: &CandidateSet,
) -> Result<(), String> {
    let count = candidates.candidates.len();
    let mut worlds = BTreeSet::new();
    let mut previous = None;
    let mut by_world = std::collections::BTreeMap::<u64, usize>::new();
    for trial in &report.trials {
        let key = (trial.world_index, trial.candidate_index);
        if previous.is_some_and(|p| p >= key)
            || trial.world_index >= report.produced_distinct_worlds as u64
            || trial.candidate_index >= count
            || trial.candidate_id != candidates.candidates[trial.candidate_index].candidate_id
            || trial.counts.accepted_inputs > HORIZON
            || trial
                .counts
                .advance_calls
                .checked_add(trial.counts.query_calls)
                .is_none_or(|calls| calls > CORE_CALL_LIMIT)
        {
            return Err("search trial worklist or hard cap mismatch".into());
        }
        previous = Some(key);
        worlds.insert(trial.world_index);
        *by_world.entry(trial.world_index).or_default() += 1;
    }
    let mut component_worlds = BTreeSet::new();
    for component in &report.world_components {
        if !component_worlds.insert(component.world_index)
            || component.build_calls > CORE_CALL_LIMIT
        {
            return Err("search world component identity/cap mismatch".into());
        }
    }
    let attempts = report
        .world_specs
        .iter()
        .try_fold(0u64, |total, spec| {
            total.checked_add(spec.sampling_attempt.checked_add(1)?)
        })
        .ok_or("search sampling counter overflow")?;
    let desired = report.produced_distinct_worlds == DESIRED_WORLDS
        && report.trials.len() == DESIRED_WORLDS * count
        && report.trials.iter().all(|trial| trial.result.useful());
    if by_world.values().any(|n| *n != count)
        || report.completed_world_jobs != worlds.len()
        || component_worlds != worlds
        || report.requested_pairs != DESIRED_WORLDS * count
        || report.desired_complete != desired
        || report.sampling_attempts < attempts
        || report.sampling_attempts > attempts + search_sampler::MAX_DISTINCT_ATTEMPTS
        || (report.produced_distinct_worlds == DESIRED_WORLDS
            && report.sampling_attempts != attempts)
        || report.hard_latency_met != (report.elapsed_micros <= u128::from(HARD_MS) * 1000)
        || report.p95_root_target_met != (report.elapsed_micros <= 3_000_000)
        || report.memory_met != (report.maximum_process_rss_bytes <= MEMORY_BYTES)
    {
        return Err("search report coverage, counters or claimed thresholds differ".into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn replay_world_spec(
    catalog: &Catalog,
    capture: &SearchCapture,
    report: &SearchReport,
    candidates: &CandidateSet,
    control: &Control,
    index: usize,
    spec: &WorldSpec,
    seen: &mut BTreeSet<String>,
) -> Result<(usize, usize), String> {
    if spec.world_index != index as u64
        || spec.sampling_attempt >= search_sampler::MAX_DISTINCT_ATTEMPTS
    {
        return Err("search world index/attempt mismatch".into());
    }
    // A declared attempt cannot skip a distinct earlier hypothesis. This
    // binds the retained worklist to the frozen sampler, rather than merely
    // proving that each selected world was possible to generate.
    for earlier in 0..spec.sampling_attempt {
        let skipped = search_sampler::propose(
            capture,
            &report.request.public_job_seed,
            spec.world_index,
            earlier,
            &mut || Ok(()),
        )?;
        if !seen.contains(&skipped.assignment_digest()?) {
            return Err("search sampling skipped an earlier distinct assignment".into());
        }
    }
    let proposal = search_sampler::propose(
        capture,
        &report.request.public_job_seed,
        spec.world_index,
        spec.sampling_attempt,
        &mut || Ok(()),
    )?;
    if proposal.assignment_digest() != Ok(spec.assignment_digest.clone())
        || !seen.insert(spec.assignment_digest.clone())
    {
        return Err("search assignment identity/uniqueness mismatch".into());
    }
    let trials = report
        .trials
        .iter()
        .filter(|t| t.world_index == spec.world_index)
        .collect::<Vec<_>>();
    if trials.is_empty() {
        return Ok((0, 0));
    }
    let mut candidate_indices = BTreeSet::new();
    let mut build_calls = 0;
    let (base, map) = build_world(catalog, capture, proposal, control, &mut build_calls)?;
    let mut verified = 0usize;
    let mut diagnostic = 0usize;
    for trial in trials {
        if trial.assignment_digest != spec.assignment_digest
            || trial.candidate_index >= candidates.candidates.len()
            || !candidate_indices.insert(trial.candidate_index)
            || trial.candidate_id != candidates.candidates[trial.candidate_index].candidate_id
        {
            return Err("search recorded trial identity mismatch".into());
        }
        if matches!(
            trial.result,
            TrialOutcome::NotStarted { .. } | TrialOutcome::ResourceTruncated { .. }
        ) {
            if matches!(trial.result, TrialOutcome::NotStarted { .. })
                && trial.counts != TrialCounts::default()
            {
                return Err("unstarted trial claims executed work".into());
            }
            diagnostic += 1;
            continue;
        }
        let (counts, outcome, _) = run_trial(
            &base,
            &map,
            &candidates.candidates[trial.candidate_index],
            capture.data().context.observation.view.viewer,
            catalog,
            control,
        );
        if counts != trial.counts || outcome != trial.result {
            return Err(format!(
                "search semantic replay differs world{} candidate{}",
                trial.world_index, trial.candidate_index
            ));
        }
        verified += 1;
    }
    Ok((verified, diagnostic))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopped_report() -> SearchReport {
        let mut s = r#"{"report_version":$V,"workload":"$W","context_id":"context","request":{"request_version":1,"root_index":0,"public_job_seed":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"worker_cpu_ids":[0,1,2,3]},"scheduling_policy":"$S","candidate_policy":{"policy":"$C","candidates":[{"candidate_id":"pass","plan":{"action":"pass"}}],"truncated_at_limit":false,"coalesced_basic_hand_copies":0,"standalone_mana_actions_omitted":true},"sampler_rng":"$R","rollout_policy":"$P","desired_worlds":$D,"produced_distinct_worlds":1,"sampling_attempts":1,"world_specs":[{"world_index":0,"sampling_attempt":0,"assignment_digest":"world"}],"sampling_shortfall":"resource:deadline","requested_pairs":$D,"completed_world_jobs":1,"trials":[{"world_index":0,"assignment_digest":"world","candidate_index":0,"candidate_id":"pass","counts":$K,"timings":$T,"result":{"outcome":"not_started","reason":"resource:deadline"}}],"aggregates":[],"selection_policy":"fixed-first-eight-only-v1","selection_aggregates":[],"chosen_candidate_index":null,"chosen_candidate_id":null,"chosen_plan":null,"components":$M,"world_components":[{"world_index":0,"build_calls":0,"build_micros":0,"base_disposal_micros":0}],"actual_worker_cpu_ids":[0,1,2,3],"worker_faults":[],"elapsed_micros":5000001,"maximum_process_rss_bytes":1000,"strategy_operations":1,"minimum_met":false,"desired_complete":false,"hard_latency_met":false,"p95_root_target_met":false,"memory_met":true,"stop_reason":"deadline"}"#.to_owned();
        for (a, b) in [
            ("$V", REPORT_VERSION.to_string()),
            ("$W", WORKLOAD.into()),
            ("$S", SCHEDULING_POLICY.into()),
            ("$C", search_candidates::CANDIDATE_POLICY.into()),
            ("$R", search_sampler::ASSIGNMENT_RNG.into()),
            ("$P", search_policy::ROLLOUT_POLICY.into()),
            ("$D", DESIRED_WORLDS.to_string()),
            (
                "$K",
                serde_json::to_string(&TrialCounts::default()).unwrap(),
            ),
            (
                "$T",
                serde_json::to_string(&TrialTimings::default()).unwrap(),
            ),
            (
                "$M",
                serde_json::to_string(&RootTimings::default()).unwrap(),
            ),
        ] {
            s = s.replace(a, &b);
        }
        serde_json::from_str(&s).unwrap()
    }

    #[test]
    fn search_job_manifest_and_reference_verifier_validate_strictly() {
        let valid = stopped_report();
        validate_report_manifest(&valid, &valid.candidate_policy).unwrap();
        let edits: [fn(&mut SearchReport); 12] = [
            |r| r.trials.clear(),
            |r| r.trials.push(r.trials[0].clone()),
            |r| r.trials[0].candidate_id = "other".into(),
            |r| r.trials[0].counts.accepted_inputs = HORIZON + 1,
            |r| {
                (
                    r.trials[0].counts.query_calls,
                    r.trials[0].counts.advance_calls,
                ) = (u64::MAX, 1)
            },
            |r| r.world_components.clear(),
            |r| r.completed_world_jobs = 0,
            |r| r.requested_pairs += 1,
            |r| r.desired_complete = true,
            |r| r.hard_latency_met = true,
            |r| r.memory_met = false,
            |r| r.sampling_attempts = 0,
        ];
        for f in edits {
            let mut m: SearchReport =
                serde_json::from_value(serde_json::to_value(&valid).unwrap()).unwrap();
            f(&mut m);
            assert!(validate_report_manifest(&m, &m.candidate_policy).is_err());
        }
        let cat = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let root = crate::search_roots::prepare(&cat, 0).unwrap();
        let cap = crate::search_roots::capture(&root.game, root.case.viewer).unwrap();
        let mut rep = stopped_report();
        rep.context_id = cap.context_id().into();
        rep.candidate_policy =
            search_candidates::generate(&cat, &cap.data().context.observation, &mut || Ok(()))
                .unwrap();
        let prop = |att| {
            search_sampler::propose(&cap, &rep.request.public_job_seed, 0, att, &mut || Ok(()))
                .unwrap()
                .assignment_digest()
                .unwrap()
        };
        let a0 = prop(0);
        rep.world_specs[0].assignment_digest = a0.clone();
        rep.trials = rep
            .candidate_policy
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| TrialResult {
                world_index: 0,
                assignment_digest: a0.clone(),
                candidate_index: i,
                candidate_id: c.candidate_id.clone(),
                counts: TrialCounts::default(),
                timings: TrialTimings::default(),
                result: TrialOutcome::NotStarted {
                    reason: "resource:deadline".into(),
                },
            })
            .collect();
        rep.requested_pairs = DESIRED_WORLDS * rep.candidate_policy.candidates.len();
        let seating = cap.data().context.observation.view.seating();
        rep.aggregates = aggregates(seating, &rep.candidate_policy.candidates, &rep.trials);
        rep.selection_aggregates =
            aggregates(seating, &rep.candidate_policy.candidates, &rep.trials);
        let proof = replay_report(&cat, &cap, &rep).unwrap();
        assert!(
            proof["verified_trials"] == 0
                && proof["unverified_diagnostic_stops"] == rep.trials.len()
        );
        rep.chosen_candidate_index = Some(0);
        assert!(replay_report(&cat, &cap, &rep).is_err());
        rep.chosen_candidate_index = None;
        let a1 = prop(1);
        assert_ne!(a0, a1);
        (
            rep.world_specs[0].sampling_attempt,
            rep.world_specs[0].assignment_digest,
            rep.sampling_attempts,
        ) = (1, a1.clone(), 2);
        rep.trials
            .iter_mut()
            .for_each(|t| t.assignment_digest = a1.clone());
        assert!(
            replay_report(&cat, &cap, &rep)
                .unwrap_err()
                .contains("skipped an earlier distinct")
        );
    }
}
