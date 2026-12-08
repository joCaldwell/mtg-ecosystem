use super::*;

fn inputs() -> Vec<AcceptedInput> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/payment-inputs.json"
    ))
    .unwrap();
    serde_json::from_value(fixture["accepted_inputs"].clone()).unwrap()
}

fn assert_equal_games(actual: &Game, reference: &Game) {
    assert_eq!(actual.state, reference.state);
    assert_eq!(actual.trace, reference.trace);
    assert_eq!(
        actual.state_digest().unwrap(),
        reference.state_digest().unwrap()
    );
    assert_eq!(actual.snapshot().unwrap(), reference.snapshot().unwrap());
    // Transaction ownership never escapes to a published game or branch.
    assert!(!actual.in_rule_step);
    assert!(!actual.fork().in_rule_step);
}

#[test]
fn coalesced_steps_match_nested_reference_at_every_input_and_budget_boundary() {
    let inputs = inputs();
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        for units in [1, 2, 7, u64::MAX] {
            let mut actual = Game::with_trace(
                FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
                mode,
            );
            let mut reference = Game::with_trace(
                FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
                mode,
            );
            let mut index = 0;
            let mut finished = false;
            for _ in 0..1_000 {
                let outcome = actual.advance(Budget::new(units));
                let expected =
                    reference.advance_internal::<false, false>(Budget::new(units), &mut vec![]);
                assert_eq!(outcome, expected);
                assert_equal_games(&actual, &reference);
                match outcome {
                    Advance::AwaitingDecision(_) if index == inputs.len() => {
                        finished = true;
                        break;
                    }
                    Advance::AwaitingDecision(request) => {
                        let input = &inputs[index];
                        assert_eq!(request.player, input.player);
                        assert_eq!(request.id, input.decision_id);
                        for game in [&mut actual, &mut reference] {
                            game.respond(input.player, input.decision_id, input.answer.clone())
                                .unwrap();
                        }
                        index += 1;
                        assert_equal_games(&actual, &reference);
                    }
                    Advance::Suspended { .. } => {}
                    other => panic!("unexpected fixture result: {other:?}"),
                }
            }
            assert!(finished, "fixture did not reach its final decision");
        }
    }
}

#[test]
fn decision_invariant_fault_is_sticky_and_invalidates_receipts_and_work() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    game.respond(PlayerId(0), 0, game.next_test_decision().cast(CardId(1)))
        .unwrap();
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            reason: Reason::Targets { .. },
            ..
        })
    ));
    let receipt = game
        .check_response(
            PlayerId(0),
            game.state.rules.revision,
            game.next_test_decision()
                .targets(vec![game.object_id(CardId(2)).unwrap()]),
        )
        .unwrap();
    let QueryResult::Incomplete { work, .. } = game.observe(PlayerId(0), Budget::new(0)) else {
        panic!("expected pending query work")
    };
    // Private malformed-state probe, not an admitted/recoverable fixture.
    game.state.rules.stack.clear();
    let reason = game.decision_for(PlayerId(0)).unwrap_err();
    let trace = game.trace.clone();
    let mut expected = game.state.clone();
    assert_eq!(game.advance(Budget::new(0)), Advance::Fault(reason.clone()));
    expected.rules.frame = Frame::Fault {
        reason: reason.clone(),
    };
    assert_eq!(game.state, expected);
    assert_eq!(game.trace, trace);
    assert!(game.submit(receipt).is_err());
    assert!(matches!(
        game.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    let snapshot = game.snapshot().unwrap();
    assert_eq!(game.advance(Budget::unlimited()), Advance::Fault(reason));
    assert_eq!(game.snapshot().unwrap(), snapshot);
}
