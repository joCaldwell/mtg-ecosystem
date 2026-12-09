use super::*;

fn eq_games(a: &Game, r: &Game) {
    assert_eq!((&a.state, &a.trace), (&r.state, &r.trace));
    assert_eq!(a.state_digest().unwrap(), r.state_digest().unwrap());
    assert_eq!(a.snapshot().unwrap(), r.snapshot().unwrap());
    assert!(!a.in_rule_step && !a.fork().in_rule_step);
}

#[test]
fn coalesced_steps_match_nested_reference_at_every_input_and_budget_boundary() {
    let (inputs, prep) = (payment_inputs(), land_return());
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        for u in [1, 2, 7, u64::MAX] {
            let (mut act, mut r) = (
                Game::with_trace(prep.clone(), mode),
                Game::with_trace(prep.clone(), mode),
            );
            let (mut idx, mut done) = (0, false);
            for _ in 0..1_000 {
                let out = act.advance(Budget::new(u));
                assert_eq!(
                    out,
                    r.advance_internal::<false, false>(Budget::new(u), &mut vec![])
                );
                eq_games(&act, &r);
                match out {
                    Advance::AwaitingDecision(_) if idx == inputs.len() => {
                        done = true;
                        break;
                    }
                    Advance::AwaitingDecision(req) => {
                        let i = &inputs[idx];
                        assert_eq!((req.player, req.id), (i.player, i.decision_id));
                        for g in [&mut act, &mut r] {
                            g.respond(i.player, i.decision_id, i.answer.clone())
                                .unwrap();
                        }
                        idx += 1;
                        eq_games(&act, &r);
                    }
                    Advance::Suspended { .. } => {}
                    o => panic!("unexpected fixture result: {o:?}"),
                }
            }
            assert!(done);
        }
    }
}

#[test]
fn decision_invariant_fault_is_sticky_and_invalidates_receipts_and_work() {
    let mut g = Game::new(land_return());
    g.respond(PlayerId(0), 0, g.next_test_decision().cast(CardId(1)))
        .unwrap();
    assert!(matches!(g.req().reason, Reason::Targets { .. }));
    let ans = g.next_test_decision().targets(vec![g.obj(2)]);
    let rec = g
        .check_response(PlayerId(0), g.state.rules.revision, ans)
        .unwrap();
    let QueryResult::Incomplete { work, .. } = g.observe(PlayerId(0), Budget::new(0)) else {
        panic!("work")
    };
    g.state.rules.stack.clear();
    let reason = g.decision_for(PlayerId(0)).unwrap_err();
    let (trace, mut exp) = (g.trace.clone(), g.state.clone());
    assert_eq!(g.advance(Budget::new(0)), Advance::Fault(reason.clone()));
    exp.rules.frame = Frame::Fault {
        reason: reason.clone(),
    };
    assert_eq!((&g.state, &g.trace), (&exp, &trace));
    assert!(g.submit(rec).is_err());
    let rej = g.resume_work(work, Budget::unlimited());
    assert!(matches!(
        rej,
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    let snap = g.snapshot().unwrap();
    assert_eq!(g.advance(Budget::unlimited()), Advance::Fault(reason));
    assert_eq!(g.snapshot().unwrap(), snap);
}
