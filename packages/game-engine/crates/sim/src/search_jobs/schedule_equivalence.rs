//! Fixed semantic work across 1 vs 4 worker schedules.
use super::*;
use mtg_contracts::{canonical, sha256};
use std::sync::Barrier;

fn execute(
    catalog: &Catalog,
    capture: &SearchCapture,
    candidates: &[Candidate],
    proposals: Vec<WorldProposal>,
    workers: usize,
) -> (Vec<TrialResult>, Vec<(u64, u64)>) {
    let (queue, barrier) = (Mutex::new(VecDeque::from(proposals)), Barrier::new(workers));
    let control = Control {
        started: Instant::now(),
        cancellation: Cancellation::default(),
        stopped: AtomicBool::new(false),
        reason: Mutex::new(None),
        operations: AtomicU64::new(0),
        enforce_deadline: false,
    };
    let viewer = capture.data().context.observation.view.viewer;
    let (mut trials, mut builds) = (vec![], vec![]);
    thread::scope(|s| {
        let hs: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut next = queue.lock().unwrap().pop_front();
                    barrier.wait();
                    let (mut lt, mut lb) = (vec![], vec![]);
                    while let Some(prop) = next {
                        let (wi, dig, mut calls) =
                            (prop.world_index, prop.assignment_digest().unwrap(), 0);
                        let (base, map) =
                            build_world(catalog, capture, prop, &control, &mut calls).unwrap();
                        lb.push((wi, calls));
                        for (ci, cand) in candidates.iter().enumerate() {
                            let (counts, result, timings) =
                                run_trial(&base, &map, cand, viewer, catalog, &control);
                            assert!(result.useful(), "w{wi}/c{ci}: {result:?}");
                            lt.push(TrialResult {
                                world_index: wi,
                                assignment_digest: dig.clone(),
                                candidate_index: ci,
                                candidate_id: cand.candidate_id.clone(),
                                counts,
                                timings,
                                result,
                            });
                        }
                        next = queue.lock().unwrap().pop_front();
                    }
                    assert!(!lb.is_empty());
                    (lt, lb)
                })
            })
            .collect();
        for h in hs {
            let (lt, lb) = h.join().unwrap();
            trials.extend(lt);
            builds.extend(lb);
        }
    });
    assert!(queue.into_inner().unwrap().is_empty() && !control.stopped.load(Ordering::SeqCst));
    trials.sort_by_key(|t| (t.world_index, t.candidate_index));
    builds.sort_unstable();
    (trials, builds)
}

#[test]
#[ignore = "slow tier"]
fn first_eight_worlds_all_candidates_are_exact_across_worker_schedules() {
    let cat = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let fix = super::super::search_roots::prepare(&cat, 0).unwrap();
    let cap = super::super::search_roots::capture(&fix.game, fix.case.viewer).unwrap();
    let cands =
        search_candidates::generate(&cat, &cap.data().context.observation, &mut || Ok(())).unwrap();
    assert!(cands.candidates.len() == 3 && !cands.truncated_at_limit);
    let hash = sha256(b"commander-open-search-v1/job/0");
    let seed = std::array::from_fn(|i| u8::from_str_radix(&hash[2 * i..2 * i + 2], 16).unwrap());
    let (mut seen, mut produced) = (BTreeSet::new(), vec![]);
    for idx in 0..DESIRED_WORLDS {
        let acc = (0..search_sampler::MAX_DISTINCT_ATTEMPTS)
            .find_map(|att| {
                let p =
                    search_sampler::propose(&cap, &seed, idx as u64, att, &mut || Ok(())).unwrap();
                let d = p.assignment_digest().unwrap();
                seen.insert(d.clone()).then_some((idx as u64, att, d, p))
            })
            .unwrap();
        produced.push(acc);
    }
    let first = &produced[..MINIMUM_WORLDS];
    let mut distinct = BTreeSet::new();
    for (i, (wi, att, dig, p)) in first.iter().enumerate() {
        assert!((*wi, *att) == (i as u64, 0) && distinct.insert(dig.clone()));
        let direct = search_sampler::propose(&cap, &seed, i as u64, 0, &mut || Ok(())).unwrap();
        assert_eq!(canonical(p).unwrap(), canonical(&direct).unwrap());
    }
    assert_eq!(distinct.len(), MINIMUM_WORLDS);
    let (st, sb) = execute(
        &cat,
        &cap,
        &cands.candidates,
        first.iter().map(|r| r.3.clone()).collect(),
        1,
    );
    let perm = [7, 0, 6, 1, 5, 2, 4, 3].map(|i| first[i].3.clone()).into();
    let (pt, pb) = execute(&cat, &cap, &cands.candidates, perm, 4);
    assert!(sb == pb && sb.len() == MINIMUM_WORLDS && st.len() == 24 && pt.len() == 24);
    for (a, b) in st.iter().zip(&pt) {
        assert!(
            a.world_index == b.world_index
                && a.candidate_index == b.candidate_index
                && a.assignment_digest == b.assignment_digest
                && a.candidate_id == b.candidate_id
                && a.counts == b.counts
                && a.result == b.result
                && a.counts.accepted_inputs > 0
                && a.counts.rule_steps > 0
        );
    }
    let (aa, ab) = (
        aggregates(fix.game.seating(), &cands.candidates, &st),
        aggregates(fix.game.seating(), &cands.candidates, &pt),
    );
    assert!(
        aa == ab
            && aa
                .iter()
                .all(|r| r.minimum_met && r.useful_distinct_worlds == 8)
    );
    let v = usize::from(cap.data().context.observation.view.viewer.0);
    assert!(
        select_candidate(&aa, v).is_some() && select_candidate(&aa, v) == select_candidate(&ab, v)
    );
}
