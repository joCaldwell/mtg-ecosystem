use super::*;
use mtg_core::*;
use mtg_observe::action::{Composer, FINISH_KEEP, FINISH_UNDO, MAXIMUM, STOP, Step};
use mtg_sim::policy::{Policy, PolicyMemory};
const PROFILE: &str = "commander-foundations-v1";

// 256 viewer positions in four parallel shards of 64. Shard k takes seeds
// k, k + 4, k + 8, ..., so together they cover the same leading seeds (about
// 0..40) as one sequential pass.
#[test]
fn equal_permitted_history_in_distinct_sampled_worlds_shard_0() {
    equal_permitted_history_in_distinct_sampled_worlds(0);
}
#[test]
fn equal_permitted_history_in_distinct_sampled_worlds_shard_1() {
    equal_permitted_history_in_distinct_sampled_worlds(1);
}
#[test]
fn equal_permitted_history_in_distinct_sampled_worlds_shard_2() {
    equal_permitted_history_in_distinct_sampled_worlds(2);
}
#[test]
fn equal_permitted_history_in_distinct_sampled_worlds_shard_3() {
    equal_permitted_history_in_distinct_sampled_worlds(3);
}
fn equal_permitted_history_in_distinct_sampled_worlds(shard: u64) {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let catalog = source.catalog();
    let mut positions = 0;
    for seed in (shard..256).step_by(4) {
        let mut root = Lane::new(&source, seed, 0, 0).unwrap();
        let viewer = loop {
            let Advance::AwaitingDecision(d) = root.game.advance(Budget::unlimited()) else {
                panic!("opening failed")
            };
            if root.game.turn().step == TurnStep::PrecombatMain {
                break d.player;
            }
            let mut work = 0;
            let mut calls = 0;
            let o =
                mtg_sim::play::observe(&root.game, d.player, 1024, &mut work, &mut calls).unwrap();
            let answer = PolicyMemory::default()
                .choose(catalog, Policy::Develop, &o)
                .unwrap();
            let QueryResult::Complete(QueryValue::Validated(receipt)) =
                root.game.check_player_response(
                    d.player,
                    o.decision.unwrap().id,
                    answer,
                    Budget::unlimited(),
                )
            else {
                panic!("opening answer")
            };
            root.game.submit(receipt).unwrap();
        };
        let CaptureOutcome::Complete(capture) =
            root.game.capture_search(viewer, Budget::unlimited())
        else {
            panic!("root capture")
        };
        let proposals = [0, 1]
            .map(|i| mtg_sim::search::propose(&capture, &[57; 32], i, 0, &mut || Ok(())).unwrap());
        assert_ne!(
            proposals[0].assignment_digest().unwrap(),
            proposals[1].assignment_digest().unwrap()
        );
        let mut worlds = proposals.map(|p| {
            let SampleBuildOutcome::Complete { game, .. } =
                SampledGame::build(catalog.clone(), &capture, p, Budget::unlimited())
            else {
                panic!("sample rejected")
            };
            game
        });
        // Follow identical public pass/empty-combat decisions through the turn.
        // Stop before the next player's draw can change the permitted history.
        loop {
            let [left, right] = worlds
                .each_mut()
                .map(|world| world.advance(Budget::unlimited()));
            let (Advance::AwaitingDecision(ld), Advance::AwaitingDecision(rd)) = (left, right)
            else {
                panic!("world stopped")
            };
            assert_eq!(ld.player, rd.player);
            let observations = worlds.each_ref().map(|w| {
                let QueryResult::Complete(QueryValue::Observation(o)) =
                    w.observe(ld.player, Budget::unlimited())
                else {
                    panic!("sample observation")
                };
                o
            });
            if observations[0].view.turn_owner != viewer {
                break;
            }
            let mut answers = vec![];
            for obs in &observations {
                let d = obs.decision.as_ref().unwrap();
                let answer = match &d.shape {
                    Shape::Pick { .. } if matches!(d.reason, Reason::Priority) => d
                        .pick_one(&Candidate::Action {
                            action: Action::Pass,
                        })
                        .unwrap(),
                    Shape::Pick { slots, .. } => Answer::Pick {
                        picks: slots
                            .iter()
                            .map(|s| s.allowed.iter().take(s.min as usize).copied().collect())
                            .collect(),
                    },
                    _ => PolicyMemory::default()
                        .choose(catalog, Policy::Develop, obs)
                        .unwrap(),
                };
                answers.push(answer);
            }
            if ld.player == viewer {
                assert_eq!(answers[0], answers[1]);
                let rows = observations.each_ref().map(|o| {
                    let Step::Choose(mask) = Composer::compose(
                        o.decision.as_ref().unwrap(),
                        &[],
                        mtg_observe::number_bound(&source.observer, o).as_ref(),
                    )
                    .unwrap() else {
                        return None;
                    };
                    Some(mtg_observe::encode(&source.observer, o, 0, &mask, true).unwrap())
                });
                assert!(
                    rows[0] == rows[1],
                    "tensor mismatch at seed {seed}, position {positions}"
                );
                if rows[0].is_some() {
                    positions += 1;
                }
            }
            for ((world, obs), answer) in worlds.iter_mut().zip(observations).zip(answers) {
                let QueryResult::Complete(QueryValue::Validated(receipt)) = world
                    .check_player_response(
                        ld.player,
                        obs.decision.unwrap().id,
                        answer,
                        Budget::unlimited(),
                    )
                else {
                    panic!("sample rejected shared answer")
                };
                world.submit_validated(receipt).unwrap();
            }
            if positions == 64 {
                return;
            }
        }
    }
    panic!("insufficient viewer positions: {positions}")
}

#[test]
fn published_profile_vocabulary_pin() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let table = mtg_observe::catalog::CardTable::new(source.catalog()).unwrap();
    assert_eq!(
        table.vocabulary_sha256,
        "cfef7bf02918662ef8a55f2423302c3378bfba3a0804f06774e8d149ceeebafd"
    );
    assert_eq!(
        table.card_tokens.len(),
        source.catalog().definitions.len() + 1
    );
}

fn baseline_game(seed: u64) -> Result<i32, String> {
    let source = Source::load(PROFILE, &[], None)?;
    let mut lane = Lane::new(&source, seed, 0, 0)?;
    let catalog = source.catalog();
    let mut policy = PolicyMemory::default();
    let mut work = 0;
    let mut queries = 0;
    let mut decisions = 0;
    loop {
        let next = lane.game.advance(Budget::new(mtg_sim::pods::QUANTUM));
        let request = match next {
            Advance::Suspended { .. } => continue,
            Advance::AwaitingDecision(d) => d,
            Advance::Finished { .. } | Advance::Draw => return Ok(decisions),
            Advance::Fault(e) => return Err(e),
        };
        let quantum = mtg_sim::pods::QUANTUM;
        let o =
            mtg_sim::play::observe(&lane.game, request.player, quantum, &mut work, &mut queries)?;
        let d = o.decision.as_ref().unwrap();
        let target = policy.choose(catalog, Policy::Develop, &o)?;
        let bound = mtg_observe::number_bound(&source.observer, &o);
        let mut prefix = vec![];
        let mut last_slot = None;
        let mut count = 0;
        loop {
            match Composer::compose(d, &prefix, bound.as_ref())? {
                Step::Answer(a) => {
                    if a != target {
                        return Err(format!(
                            "seed {seed} decision {decisions}: unreachable {target:?}, got {a:?}"
                        ));
                    }
                    break;
                }
                Step::Choose(mask) => {
                    if last_slot != Some(mask.slot) {
                        last_slot = Some(mask.slot);
                        count = 0;
                    }
                    let number = |q: &mtg_contracts::Quantity| {
                        q.to_u32()
                            .filter(|n| *n < 63)
                            .map_or(MAXIMUM, |n| n as usize)
                    };
                    let a = match &target {
                        Answer::Pick { picks } => {
                            picks[mask.slot].get(count).map_or(STOP, |x| *x as usize)
                        }
                        Answer::Order { order } => order.get(count).map_or(STOP, |x| *x as usize),
                        Answer::Distribute { amounts } => number(&amounts[mask.slot]),
                        Answer::Number { value } => number(value),
                        Answer::Pay {
                            pay: PayAnswer::Activate { source },
                        } => *source as usize,
                        Answer::Pay {
                            pay: PayAnswer::Finish { undo_on_failure },
                        } => {
                            if *undo_on_failure {
                                FINISH_UNDO
                            } else {
                                FINISH_KEEP
                            }
                        }
                        _ => return Err("unexpected manual spend prefix".into()),
                    };
                    let row = mtg_observe::encode(&source.observer, &o, prefix.len(), &mask, true)?;
                    let allowed = if mask.numeric {
                        row.num_mask.get(a)
                    } else {
                        row.ptr_mask.get(a)
                    };
                    if allowed != Some(&1) {
                        return Err(format!(
                            "seed {seed} decision {decisions}: masked {a} in {target:?}, prefix {prefix:?}"
                        ));
                    }
                    prefix.push(a);
                    count += 1;
                }
            }
        }
        let QueryValue::Validated(receipt) = mtg_sim::play::complete(
            &lane.game,
            || {
                lane.game.check_player_response(
                    d.player,
                    d.id.clone(),
                    target,
                    Budget::new(quantum),
                )
            },
            quantum,
            &mut work,
            &mut queries,
        )?
        else {
            return Err("receipt type".into());
        };
        lane.game.submit(receipt)?;
        decisions += 1;
    }
}

#[test]
#[ignore = "full-game qualification; one libtest process per seed shard"]
fn baseline_mask_completeness() {
    let start = std::env::var("MTG_BASELINE_START")
        .unwrap_or_else(|_| "0".into())
        .parse::<u64>()
        .unwrap();
    let count = std::env::var("MTG_BASELINE_COUNT")
        .unwrap_or_else(|_| "1000".into())
        .parse::<u64>()
        .unwrap();
    for seed in start..start + count {
        let decisions = baseline_game(seed).unwrap();
        println!("baseline seed={seed} decisions={decisions}");
    }
}

#[test]
fn bounded_rollout_matches_across_worker_counts() {
    let make = |threads| {
        Gym::new(
            Source::load(PROFILE, &[], None).unwrap(),
            Config::default(),
            23,
            5,
            threads,
        )
        .unwrap()
    };
    let mut left = make(1);
    let mut right = make(3);
    let worker_ids = |g: &Gym| g.pool.broadcast(|_| std::thread::current().id());
    let ids = worker_ids(&right);
    left.advance(None).unwrap();
    right.advance(None).unwrap();
    // Any worker-count dependence shows on the first steps' identical
    // storage; 24 steps cover the expensive opening ticks of every lane, and
    // the slow tier (`MTG_RECOVERY=full`) walks all 64. mtg-env cannot use
    // mtg-core's testkit `full_recovery()`, so it reads the variable here.
    let ticks = if std::env::var("MTG_RECOVERY").as_deref() == Ok("full") {
        64
    } else {
        24
    };
    for tick in 0..ticks {
        assert!(left.storage == right.storage);
        let moves: Vec<_> = (0..5)
            .map(|i| {
                let mask = if left.storage.head[i] == 0 {
                    &left.storage.ptr_mask[i * 131..(i + 1) * 131]
                } else {
                    &left.storage.num_mask[i * 64..(i + 1) * 64]
                };
                let active: Vec<_> = mask
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| **v != 0)
                    .map(|(a, _)| a as i32)
                    .collect();
                active[(tick + 7 * i) % active.len()]
            })
            .collect();
        left.advance(Some(&moves)).unwrap();
        right.advance(Some(&moves)).unwrap();
    }
    assert!(left.storage == right.storage);
    for i in 0..5 {
        assert_eq!(
            left.lanes[0][i].game.state_digest().unwrap(),
            right.lanes[i % 3][i / 3].game.state_digest().unwrap()
        );
    }
    right.advance(None).unwrap();
    assert_eq!(worker_ids(&right), ids);
}

// SplitMix64 supplies an independent deterministic policy stream. Rejection
// before reduction keeps every live category equiprobable.
fn uniform_action(mask: &[u8], state: &mut u64) -> Result<usize, String> {
    let count = mask.iter().filter(|&&enabled| enabled == 1).count() as u64;
    if count == 0 {
        return Err("decision has an empty mask".into());
    }
    let index = loop {
        *state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = *state;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        x ^= x >> 31;
        if x >= count.wrapping_neg() % count {
            break (x % count) as usize;
        }
    };
    Ok(mask
        .iter()
        .enumerate()
        .filter(|(_, v)| **v == 1)
        .nth(index)
        .unwrap()
        .0)
}
#[test]
#[ignore = "release full-game qualification, separately sharded by seed"]
fn random_mask_soundness() {
    let start = std::env::var("MTG_RANDOM_START")
        .unwrap_or_else(|_| "0".into())
        .parse::<u64>()
        .unwrap();
    let count = std::env::var("MTG_RANDOM_COUNT")
        .unwrap_or_else(|_| "10000".into())
        .parse::<u64>()
        .unwrap();
    let source = Source::load(PROFILE, &[], None).unwrap();
    for seed in start..start + count {
        let mut lane = Lane::new(&source, seed, 0, 0).unwrap();
        let mut rng = seed ^ 0x9c46bb824fecab71;
        let mut action = None;
        let mut steps = 0;
        let mut episode = 0;
        loop {
            let row = lane
                .run(&source, Config::default(), action)
                .unwrap_or_else(|e| panic!("seed {seed} step {steps}: {e}"));
            assert_eq!(row.info[0], 0);
            if row.done != 0 {
                if row.info[2] != game::CensorClass::None as i32 {
                    assert_eq!(
                        row.info[2],
                        game::CensorClass::TensorCapacity as i32,
                        "seed {seed} episode {episode}: unexpected censor"
                    );
                    assert_eq!(row.reward, [0; 4]);
                    println!(
                        "censored seed={seed} episode={episode} decisions={} microsteps={steps} class={} illegal=0",
                        row.info[3], row.info[2]
                    );
                    episode += 1;
                    steps = 0;
                } else {
                    println!(
                        "random seed={seed} episode={episode} decisions={} microsteps={steps} illegal=0",
                        row.info[3]
                    );
                    break;
                }
            }
            let mask = if row.head == 0 {
                row.ptr_mask.as_slice()
            } else {
                row.num_mask.as_slice()
            };
            action = Some(uniform_action(mask, &mut rng).unwrap());
            steps += 1;
        }
    }
}

#[test]
fn tensor_capacity_resets_with_zero_reward_and_no_rejected_answer() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let mut lane = Lane::new(&source, 57, 0, 0).unwrap();
    let initial = lane.run(&source, Config::default(), None).unwrap();
    assert_eq!(initial.done, 0);
    let view = &mut lane.observation.as_mut().unwrap().view;
    view.objects
        .resize(mtg_observe::MAX_ENTITIES + 1, view.objects[0].clone());
    let reset = lane.run(&source, Config::default(), None).unwrap();
    assert_eq!(
        (reset.info[2], reset.done, reset.reward, reset.info[0]),
        (3, 1, [0; 4], 0)
    );
    let mut fresh = Lane::new(&source, 57, 0, 1).unwrap();
    let next = fresh.run(&source, Config::default(), None).unwrap();
    assert_eq!(reset.globals, next.globals);
    assert_eq!(reset.ptr_mask, next.ptr_mask);
    assert_eq!(
        lane.game.state_digest().unwrap(),
        fresh.game.state_digest().unwrap()
    );
    let a = reset.ptr_mask.iter().position(|x| *x == 1).unwrap();
    assert_eq!(
        lane.run(&source, Config::default(), Some(a)).unwrap().info[0],
        0
    );
}

#[test]
fn rejected_action_counts_in_the_active_episode_after_reset() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let mut gym = Gym::new(source, Config::default(), 57, 1, 1).unwrap();
    gym.advance(None).unwrap();
    for _ in 0..2 {
        assert_eq!(
            gym.advance(Some(&[-1])).unwrap_err(),
            "masked action at batch index 0"
        );
    }
    assert_eq!(gym.storage.info[0], 2);

    let view = &mut gym.lanes[0][0].observation.as_mut().unwrap().view;
    view.objects
        .resize(mtg_observe::MAX_ENTITIES + 1, view.objects[0].clone());
    let first_action = |buf: &Storage| buf.ptr_mask.iter().position(|&x| x == 1).unwrap() as i32;
    gym.advance(Some(&[first_action(&gym.storage)])).unwrap();
    assert_eq!((gym.storage.done[0], gym.storage.info[0]), (1, 2));

    let opened = gym.lanes[0][0].game.state_digest().unwrap();
    assert_eq!(
        gym.advance(Some(&[-1])).unwrap_err(),
        "masked action at batch index 0"
    );
    assert_eq!(gym.lanes[0][0].game.state_digest().unwrap(), opened);
    assert_eq!((gym.storage.done[0], gym.storage.info[0]), (1, 2));
    gym.advance(Some(&[first_action(&gym.storage)])).unwrap();
    assert_eq!((gym.storage.done[0], gym.storage.info[0]), (0, 1));
}

fn cast_frame(source: &Source) -> (Observation, VisibleObject) {
    let mut lane = Lane::new(source, 57, 0, 0).unwrap();
    lane.run(source, Config::default(), None).unwrap();
    let mut o = lane.observation.take().unwrap();
    let commander = o
        .view
        .objects
        .iter()
        .find(|obj| matches!(obj.zone, Zone::Command { .. }) && obj.owner == o.view.viewer)
        .unwrap()
        .clone();
    let decision = o.decision.as_mut().unwrap();
    decision.candidates = vec![
        Candidate::Action {
            action: Action::Cast {
                card: commander.handle.clone(),
            },
        },
        Candidate::Action {
            action: Action::Pass,
        },
    ];
    decision.shape = Shape::Pick {
        slots: vec![Slot {
            role: SlotRole::Choice,
            subject: None,
            allowed: vec![0, 1],
            min: 1,
            max: 1,
            repeat: false,
        }],
        rules: vec![],
    };
    (o, commander)
}

fn cast_mask(c: &mtg_observe::catalog::ObservationCatalog, o: &Observation) -> (i32, u8) {
    let Step::Choose(mask) = Composer::compose(o.decision.as_ref().unwrap(), &[], None).unwrap()
    else {
        panic!("expected cast pointer")
    };
    let row = mtg_observe::encode(c, o, 0, &mask, true).unwrap();
    (row.cand[0][5], row.ptr_mask[0])
}

fn treasure(mut object: VisibleObject) -> VisibleObject {
    object.handle = ObjectHandle("token".into());
    object.zone = Zone::Battlefield;
    object.tapped = false;
    object.oracle_id.clear();
    object.token = Some(VisibleToken {
        mana_template: None,
        name: "Treasure".into(),
        keywords: vec![],
        copied_oracle_id: None,
    });
    object
}

#[test]
fn unmodeled_mana_sources_leave_casts_unmasked() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let (mut o, commander) = cast_frame(&source);
    assert_eq!(cast_mask(&source.observer, &o), (0, 0));
    o.view.objects.push(treasure(commander));
    assert_eq!(cast_mask(&source.observer, &o), (2, 1));
    o.view.objects.pop();
    let Shape::Pick { slots, .. } = &mut o.decision.as_mut().unwrap().shape else {
        unreachable!()
    };
    slots[0].allowed = vec![0];
    assert_eq!(cast_mask(&source.observer, &o), (0, 1));
}

fn with_reducer(source: &Source, id: &str) -> mtg_observe::catalog::ObservationCatalog {
    use mtg_contracts::kir::{PlayerExpr, Pred, Scope, SpellCostChange, StaticRule};
    use mtg_contracts::{FunctioningZone, ManaCost, StaticAbility, StaticEffect};
    let mut catalog = source.catalog().clone();
    let d = catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == id)
        .unwrap();
    d.static_abilities.push(StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::rule(StaticRule::SpellCost {
            affects: Scope::matching(Pred::creatures()),
            caster: PlayerExpr::EachPlayer,
            change: SpellCostChange::Reduce {
                mana: ManaCost {
                    generic: 3.into(),
                    colored: vec![],
                },
            },
            multiplier: None,
        }),
    });
    mtg_observe::catalog::ObservationCatalog::new(catalog.into())
}

#[test]
fn visible_and_self_cost_reductions_preserve_cast_pointers() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let (mut o, commander) = cast_frame(&source);
    let self_reduces = with_reducer(&source, &commander.oracle_id);
    assert_eq!(cast_mask(&self_reduces, &o), (2, 1));
    let permanent = o
        .view
        .objects
        .iter_mut()
        .find(|x| x.oracle_id != commander.oracle_id)
        .unwrap();
    permanent.zone = Zone::Battlefield;
    permanent.controller = PlayerId((o.view.viewer.0 + 1) % 4);
    let reducer = with_reducer(&source, &permanent.oracle_id);
    assert_eq!(cast_mask(&reducer, &o), (2, 1));
}

#[test]
fn announce_x_retains_maximum_with_tokens_or_reductions() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let (mut o, mut card) = cast_frame(&source);
    let decision = o.decision.as_mut().unwrap();
    decision.reason = Reason::AnnounceX;
    let maximum = mtg_contracts::Quantity::from(i64::from(i32::MAX) + 5);
    decision.shape = Shape::Number {
        min: 0.into(),
        max: Some(maximum.clone()),
    };
    let check = |catalog, o: &Observation, expected: &mtg_contracts::Quantity| {
        let bound = mtg_observe::number_bound(catalog, o);
        let d = o.decision.as_ref().unwrap();
        let Step::Choose(mask) = Composer::compose(d, &[], bound.as_ref()).unwrap() else {
            panic!("missing number head")
        };
        assert_eq!(mask.number[1], u8::from(expected != &0.into()));
        assert_eq!(mask.number[MAXIMUM], 1);
        assert!(
            matches!(Composer::compose(d, &[MAXIMUM], bound.as_ref()).unwrap(), Step::Answer(Answer::Number { value }) if &value == expected)
        );
    };
    check(&source.observer, &o, &0.into());
    o.view.objects.push(treasure(card.clone()));
    check(&source.observer, &o, &maximum);
    o.view.objects.pop();
    let reducer = with_reducer(&source, &card.oracle_id);
    card.zone = Zone::Battlefield;
    o.view.objects.push(card.clone());
    check(&reducer, &o, &maximum);
    o.view.objects.last_mut().unwrap().zone = Zone::Stack;
    check(&reducer, &o, &maximum);
}

#[test]
fn counter_removal_number_uses_the_offered_balance() {
    let source = Source::load(PROFILE, &[], None).unwrap();
    let (mut observation, card) = cast_frame(&source);
    let decision = observation.decision.as_mut().unwrap();
    decision.reason = Reason::CounterRemovalCost {
        source: card.handle,
        counter: mtg_contracts::kir::CounterKind::PlusOnePlusOne,
    };
    decision.shape = Shape::Number {
        min: 0.into(),
        max: Some(3.into()),
    };
    assert!(mtg_observe::number_bound(&source.observer, &observation).is_none());
    let offer = observation.decision.as_ref().unwrap();
    assert!(!crate::game::auto_payment(offer, false, || Ok(None)).unwrap());
    assert!(crate::game::auto_payment(offer, true, || Ok(Some(2.into()))).unwrap());
    assert!(crate::game::auto_payment(offer, true, || Ok(Some(0.into()))).unwrap());
    assert!(
        matches!(Composer::compose(offer, &[MAXIMUM], None).unwrap(), Step::Answer(Answer::Number { value }) if value == 3.into())
    );
}
