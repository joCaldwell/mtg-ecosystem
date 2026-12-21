//! Generate answers from the permitted shape and feed them through the real viewer receipt.
use mtg_contracts::{Color, Quantity};
use mtg_core::{Answer as A, JointRule as J, PayAnswer as PA, Shape as S, *};
use std::collections::{BTreeMap, BTreeSet};

fn next(seed: &mut u64, count: usize) -> usize {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    ((*seed >> 32) as usize) % count
}
fn shuffle<T>(items: &mut [T], seed: &mut u64) {
    for end in (1..items.len()).rev() {
        items.swap(end, next(seed, end + 1));
    }
}

fn sample(shape: &Shape, seed: &mut u64) -> Answer {
    match shape {
        S::Pick { slots, rules } => loop {
            let mut picks = Vec::with_capacity(slots.len());
            for s in slots {
                let n = s.min as usize + next(seed, (s.max - s.min + 1) as usize);
                let mut opts = s.allowed.clone();
                shuffle(&mut opts, seed);
                if s.repeat {
                    picks.push((0..n).map(|_| opts[next(seed, opts.len())]).collect());
                } else {
                    opts.truncate(n);
                    picks.push(opts);
                }
            }
            let cnt = |c: &u32| picks.iter().flatten().filter(|i| *i == c).count();
            let in_r = |a: u32, b: u32, v: usize| (a as usize..=b as usize).contains(&v);
            let ok = rules.iter().all(|r| match r {
                J::WeightAtLeast { .. } => pick_feasible(
                    slots,
                    std::slice::from_ref(r),
                    &mut picks.clone(),
                    slots.len(),
                ),
                J::Maximize { edges, .. } => {
                    let chosen =
                        |e: &mtg_view::WeightedPick| picks[e.slot as usize].contains(&e.candidate);
                    let score = edges
                        .iter()
                        .filter(|e| chosen(e))
                        .map(|e| i64::from(e.weight))
                        .sum::<i64>();
                    score
                        == mtg_view::maximum_weight(
                            edges.iter().filter(|e| e.free || chosen(e)),
                            rules,
                            &vec![vec![]; slots.len()],
                        )
                }
                J::Distinct { slots } => {
                    let mut seen = BTreeSet::new();
                    slots
                        .iter()
                        .all(|&s| picks[s as usize].iter().all(|i| seen.insert(i)))
                }
                J::Total { min, max } => in_r(*min, *max, picks.iter().map(Vec::len).sum()),
                J::PickedAtLeast { candidates, count } => candidates
                    .iter()
                    .all(|c| cnt(c) == 0 || cnt(c) >= *count as usize),
                J::PickedAtMost { candidates, count } => {
                    candidates.iter().all(|c| cnt(c) <= *count as usize)
                }
                J::Filled { slots, min, max } => in_r(
                    *min,
                    *max,
                    slots
                        .iter()
                        .filter(|&&s| !picks[s as usize].is_empty())
                        .count(),
                ),
            });
            if ok {
                break A::Pick { picks };
            }
        },
        S::Order { items, min, max } => {
            let mut order = items.clone();
            shuffle(&mut order, seed);
            order.truncate(*min as usize + next(seed, (max - min + 1) as usize));
            A::Order { order }
        }
        S::Number { min, max } => {
            let v = if next(seed, 2) == 0 {
                max.as_ref().unwrap_or(min)
            } else {
                min
            };
            A::Number { value: v.clone() }
        }
        S::Distribute {
            total,
            buckets,
            gates,
            ..
        } => {
            let mut amts: Vec<_> = buckets.iter().map(|b| b.min.clone()).collect();
            let mut rem = total.clone();
            amts.iter().for_each(|n| rem.subtract(n));
            let mut order: Vec<_> = (0..buckets.len()).collect();
            shuffle(&mut order, seed);
            for i in order {
                let blocked = gates.iter().any(|g| {
                    g.bucket as usize == i && g.requires.iter().any(|(j, m)| amts[*j as usize] < *m)
                });
                if !blocked {
                    let mut room = buckets[i].max.clone();
                    room.subtract(&amts[i]);
                    let d = room.min(rem.clone());
                    amts[i].add(&d);
                    rem.subtract(&d);
                }
            }
            assert_eq!(rem, Quantity::zero());
            A::Distribute { amounts: amts }
        }
        S::CombatDistribute {
            default_amounts, ..
        } => A::Distribute {
            amounts: default_amounts.clone(),
        },
        S::Pay {
            cost, pool, step, ..
        } => A::Pay {
            pay: match step {
                PayStep::Produce { sources, .. } => {
                    match sources.get(next(seed, sources.len() + 1)) {
                        Some(source) => PA::activate(source.candidate),
                        None => PA::Finish {
                            undo_on_failure: next(seed, 2) == 0,
                        },
                    }
                }
                PayStep::Spend { .. } => {
                    let (mut sp, mut avail) = (
                        BTreeMap::<Color, Quantity>::new(),
                        pool.unrestricted.clone(),
                    );
                    for c in &cost.colored {
                        avail.get_mut(c).unwrap().subtract(&1.into());
                        sp.entry(*c).or_default().add(&1.into());
                    }
                    let mut cols: Vec<_> = avail.into_iter().collect();
                    shuffle(&mut cols, seed);
                    let mut rem = cost.generic.clone();
                    for (c, n) in cols {
                        let d = n.min(rem.clone());
                        if d > Quantity::zero() {
                            rem.subtract(&d);
                            sp.entry(c).or_default().add(&d);
                        }
                    }
                    assert_eq!(rem, Quantity::zero());
                    PA::Spend { unrestricted: sp }
                }
            },
        },
    }
}

#[test]
fn random_shape_answers_are_accepted_and_consumed() {
    let name = "commander-foundations-v1";
    let profile = match_profile(name).unwrap();
    for seed in [3, 7] {
        let cfg = MatchConfig::for_profile(name, [seed; 32], PlayerId(0)).unwrap();
        let mut g = Game::new(Prepared::admit_pod(profile.catalog().clone(), cfg).unwrap());
        let mut rng = u64::from(seed);
        for _ in 0..48 {
            let Advance::AwaitingDecision(d) = g.advance(Budget::unlimited()) else {
                panic!()
            };
            let obs = g.observe(d.player, Budget::unlimited());
            let QueryResult::Complete(QueryValue::Observation(o)) = obs else {
                panic!()
            };
            let dec = o.decision.unwrap();
            let ans = sample(&dec.shape, &mut rng);
            let res = g.check_player_response(d.player, dec.id, ans.clone(), Budget::unlimited());
            let QueryResult::Complete(QueryValue::Validated(rcpt)) = res else {
                panic!("{ans:?}")
            };
            g.submit(rcpt).unwrap();
        }
        let adv = g.advance(Budget::unlimited());
        assert!(matches!(adv, Advance::AwaitingDecision(_)));
    }
}
