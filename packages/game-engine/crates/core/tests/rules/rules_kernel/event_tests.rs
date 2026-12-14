use super::*;

fn mana(amt: i64) -> ProposedEvent {
    let b = ManaBucket {
        color: Color::U,
        amount: q(amt),
        restriction: None,
        kept: false,
    };
    ProposedEvent::AddMana {
        player: p(0),
        source: oid(0, 0),
        buckets: vec![b],
        activation: None,
    }
}
fn ord(children: Vec<EventGroup>) -> EventGroup {
    EventGroup::Ordered { children }
}
fn sim(occurrences: Vec<ProposedEvent>) -> EventGroup {
    EventGroup::Simultaneous { occurrences }
}
fn batches(g: &Game) -> Vec<&CommittedBatch> {
    g.trace().batches().collect()
}

#[test]
fn ordered_and_simultaneous_batches_capture_prior_state_lineage_and_successors() {
    let prep = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let mut g = Game::new(prep.clone());
    let tap = ProposedEvent::Tap { object: oid(0, 0) };
    let r = g
        .commit_batch(
            BatchCause::Fixture,
            ord(vec![leaf(tap), ord(vec![leaf(mana(1))])]),
        )
        .unwrap();
    assert!(!r.before.objects[0].tapped && !r.occurrences[0].before.objects[0].tapped);
    assert!(r.occurrences[1].before.objects[0].tapped);
    let id = OccurrenceId {
        batch: 0,
        path: vec![1, 0],
    };
    assert_eq!(r.occurrences[1].id, id);
    let m = r.result(&[1, 0]).unwrap().mana.as_ref().unwrap();
    let prod = m.production.as_ref().unwrap();
    assert!(prod.buckets[0].amount == q(1) && r.result(&[9]).is_none() && batches(&g) == vec![&r]);

    let mut g = Game::new(prep);
    let bear = g.obj(2);
    let grp = ord(vec![sim(vec![
        mv(oid(0, 0), Zone::Exile),
        mv(bear, hand(1)),
    ])]);
    let r = g.commit_batch(BatchCause::Fixture, grp).unwrap();
    assert_eq!(r.before.objects.len(), 2);
    for (i, res) in r.occurrences.iter().enumerate() {
        let m = res.actual.movement.as_ref().unwrap();
        assert!(res.id.path == [0, i as u32] && res.before.objects[0].zone == Zone::Battlefield);
        assert!(m.successor.incarnation == 1 && g.object_id(m.successor.card) == Some(m.successor));
        assert!(g.current(m.previous).is_err());
    }
    let rules = &g.state.rules;
    assert!(rules.next_batch_id == 1 && rules.next_event_sequence == 1);
    assert!(g.trace().records.len() == 1 && batches(&g) == vec![&r]);
}

#[test]
fn failed_children_conflicts_limits_and_overflows_roll_back_state_and_evidence() {
    let prep = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let init = Game::new(prep.clone());
    let mut nested = leaf(mana(1));
    for _ in 0..5 {
        nested = ord(vec![nested]);
    }
    let bad_pay = ProposedEvent::PayManaSelected {
        player: p(0),
        cost: mcost(-1, &[]),
        spending: Default::default(),
        restricted: vec![],
    };
    let over = vec![leaf(mana(1)); capacities::EVENT_GROUP_LIMIT + 1];
    let tap = ProposedEvent::Tap { object: oid(0, 0) };
    let leave = ProposedEvent::LeaveGame {
        object: oid(0, 0),
        departing_owner: p(0),
    };
    for grp in [
        ord(vec![leaf(tap.clone()), leaf(mana(-1))]),
        sim(vec![tap, mana(1)]),
        sim(vec![mana(1), mana(1)]),
        ord(vec![]),
        sim(vec![]),
        ord(over),
        nested,
        leaf(mv(oid(0, 99), Zone::Exile)),
        leaf(leave),
        leaf(bad_pay),
        leaf(mv(oid(0, 0), lib(1))),
    ] {
        let mut g = init.fork();
        let tok = g.state_token.clone();
        assert!(g.commit_batch(BatchCause::Fixture, grp).is_err());
        let mut exp = init.state.clone();
        exp.rules.typed_fault = g.state.rules.typed_fault.clone();
        assert!(g.state == exp && g.trace == init.trace && Arc::ptr_eq(&tok, &g.state_token));
    }
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        for ev_cnt in [false, true] {
            let mut g = Game::with_trace(prep.clone(), mode);
            if ev_cnt {
                g.state.rules.next_event_sequence = u64::MAX;
            } else {
                g.state.rules.next_batch_id = u64::MAX;
            }
            assert_commit_err(&mut g, |g| {
                g.commit_batch(BatchCause::Fixture, leaf(mana(1)))
            });
        }
    }
}

fn run_payment_inputs(mode: TraceMode, units: u64) -> Game {
    let inputs = crate::support::payment_inputs();
    let mut g = Game::with_trace(
        FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
        mode,
    );
    let (mut idx, mut susp) = (0, 0);
    loop {
        let before = g.state_digest().unwrap();
        let mid = g.state.rules.pending.is_some()
            || matches!(
                g.state.rules.frame,
                Frame::Payment { .. } | Frame::Resolve { .. }
            );
        if mid {
            let s = Advance::Suspended {
                required_minimum: 1,
            };
            let zero = (g.advance(Budget::new(0)), g.state_digest().unwrap());
            assert_eq!(zero, (s, before));
        }
        match g.advance(Budget::new(units)) {
            Advance::AwaitingDecision(_) if idx == inputs.len() => break,
            Advance::AwaitingDecision(r) => {
                let i = &inputs[idx];
                assert_eq!((r.player, r.id), (i.player, i.decision_id));
                g.respond(i.player, i.decision_id, i.answer.clone())
                    .unwrap();
                idx += 1;
            }
            Advance::Suspended { .. } => susp += 1,
            other => panic!("unexpected outcome: {other:?}"),
        }
        let rest = restore(&g, &g.snapshot().unwrap()).unwrap();
        assert!(rest.state == g.state && rest.trace == g.trace);
        g = rest;
    }
    assert!(units != 1 || susp >= 2);
    g
}

#[test]
fn every_trace_mode_and_budget_partition_preserves_semantics_queries_and_recovery() {
    let det = run_payment_inputs(TraceMode::Detailed, u64::MAX);
    let view = det.observe_seat(1);
    let bs = batches(&det);
    assert!(det.trace().diagnostics().count() == 7 && bs.len() == 5);
    assert!(matches!(
        bs[0].cause,
        BatchCause::ManaActivation { decision_id: 0, .. }
    ));
    assert!(matches!(bs[0].group, EventGroup::Ordered { .. }));
    let is_ins = matches!(
        bs[3].cause,
        BatchCause::Instruction {
            source_block: 0,
            cursor: 0,
            ..
        }
    );
    assert!(is_ins);
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        for units in [1, 2, 3, 7, u64::MAX] {
            let g = run_payment_inputs(mode, units);
            assert!(g.state == det.state && g.observe_seat(1) == view);
            assert_eq!(g.state_digest().unwrap(), det.state_digest().unwrap());
            let want_ver = (mode != TraceMode::Off)
                .then(|| det.trace.verification.clone())
                .flatten();
            assert_eq!(g.trace.verification, want_ver);
            assert!(mode == TraceMode::Detailed || g.trace().records.is_empty());
            assert_replay_eq(&g);
        }
    }
    let json: serde_json::Value = serde_json::from_str(&det.snapshot().unwrap()).unwrap();
    assert!(json["state"].get("trace").is_none() && json["state"].get("events").is_none());
    assert_eq!(json["snapshot_version"], formats::SNAPSHOT_VERSION);
}
