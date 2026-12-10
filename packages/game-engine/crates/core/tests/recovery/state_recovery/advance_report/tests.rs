use super::*;

fn pending_id(g: &Game) -> CoreInputIdentity {
    let (c, i) = (
        g.accepted_input_counts().unwrap(),
        g.state.rules.pending.as_ref().unwrap(),
    );
    CoreInputIdentity::Decision {
        journal_ordinal: c.decisions - 1,
        decision_id: i.decision_id,
        player: i.player,
    }
}
fn proj(g: &Game, v: PlayerId) -> serde_json::Value {
    match g.observe(v, Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(o)) => serde_json::to_value(o).unwrap(),
        QueryResult::Rejected(r) => serde_json::json!({"rejection": format!("{r:?}")}),
        _ => panic!("query"),
    }
}
fn compare(g: &Game, b: u64) -> (Game, AdvanceReport) {
    let (mut rep, mut ord) = (g.fork(), g.fork());
    let res = rep.advance_with_report(Budget::new(b));
    assert_eq!(res.advance, ord.advance(Budget::new(b)));
    assert_eq!(
        (rep.snapshot().unwrap(), &rep.trace),
        (ord.snapshot().unwrap(), &ord.trace)
    );
    for v in (0..4).map(PlayerId) {
        assert_eq!(proj(&rep, v), proj(&ord, v));
    }
    (rep, res)
}

#[test]
fn ordinary_consumption_matches_reported_advance_at_all_budgets_and_trace_modes() {
    let prep = land_return();
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        let mut g = Game::with_trace(prep.clone(), mode);
        assert_eq!(
            g.accepted_input_counts().unwrap(),
            AcceptedInputCounts {
                decisions: 0,
                concessions: 0
            }
        );
        ans(&mut g, pass_pick());
        let (identity, b) = (pending_id(&g), g.rule_boundary());
        for budget in [0, 1, 64, u64::MAX] {
            let (_, rep) = compare(&g, budget);
            let f = InputProcessingFact {
                identity,
                cause: InputProcessingCause::RulesStep,
                boundary: b + 1,
            };
            assert_eq!(rep.processed, if budget == 0 { vec![] } else { vec![f] });
        }
    }
}

#[test]
fn actor_and_target_departures_report_actual_pending_removal_not_boundary_progress() {
    let prep = land_return();
    for dep in [0, 1, 2, 3] {
        let mut g = Game::with_trace(prep.clone(), TraceMode::Off);
        let cast = g.next_test_decision().cast(CardId(1));
        ans(&mut g, cast);
        assert!(matches!(g.req().reason, Reason::Targets { .. }));
        let pick = g.next_test_decision().targets(vec![g.obj(2)]);
        ans(&mut g, pick);
        let identity = pending_id(&g);
        g.concede(PlayerId(dep)).unwrap();
        let b = g.rule_boundary();
        for budget in [0, 1, 64, u64::MAX] {
            compare(&g, budget);
        }
        let (mut after, rep) = compare(&g, 1);
        let c_id = CoreInputIdentity::Concession {
            concession_ordinal: 0,
            player: PlayerId(dep),
        };
        let conc = InputProcessingFact {
            identity: c_id,
            cause: InputProcessingCause::DepartureStep,
            boundary: b + 1,
        };
        if dep == 3 {
            assert_eq!(rep.processed, vec![conc]);
            assert!(after.state.rules.pending.is_some());
            let next = after.advance_with_report(Budget::new(1));
            assert_eq!(
                (next.processed[0].identity, next.processed[0].cause),
                (identity, InputProcessingCause::RulesStep)
            );
        } else {
            let rm = InputProcessingFact {
                identity,
                cause: InputProcessingCause::DepartureStep,
                boundary: b + 1,
            };
            assert_eq!(rep.processed, vec![rm, conc]);
            assert!(after.state.rules.pending.is_none());
        }
    }
}
