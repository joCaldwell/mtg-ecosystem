use super::*;

fn fixture() -> Game {
    Game::with_trace(
        FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
        TraceMode::Off,
    )
}
fn answer(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!("decision")
    };
    game.respond(request.player, request.id, response).unwrap();
    if finish {
        game.complete_test_mana();
    }
}
fn pending_identity(game: &Game) -> CoreInputIdentity {
    let counts = game.accepted_input_counts().unwrap();
    let input = game.state.rules.pending.as_ref().unwrap();
    CoreInputIdentity::Decision {
        journal_ordinal: counts.decisions - 1,
        decision_id: input.decision_id,
        player: input.player,
    }
}
fn projection(game: &Game, viewer: PlayerId) -> serde_json::Value {
    match game.observe(viewer, Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(value)) => {
            serde_json::to_value(value).unwrap()
        }
        QueryResult::Rejected(reason) => serde_json::json!({"rejection":format!("{reason:?}")}),
        _ => panic!("query"),
    }
}
fn compare(game: &Game, budget: u64) -> (Game, AdvanceReport) {
    let mut reported = game.fork();
    let mut ordinary = game.fork();
    let result = reported.advance_with_report(Budget::new(budget));
    assert_eq!(result.advance, ordinary.advance(Budget::new(budget)));
    assert_eq!(reported.snapshot().unwrap(), ordinary.snapshot().unwrap());
    assert_eq!(reported.trace, ordinary.trace);
    for viewer in (0..4).map(PlayerId) {
        assert_eq!(projection(&reported, viewer), projection(&ordinary, viewer));
    }
    (reported, result)
}
#[test]
fn ordinary_consumption_matches_reported_advance_at_all_budgets_and_trace_modes() {
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        let mut game = Game::with_trace(
            FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
            mode,
        );
        assert_eq!(
            game.accepted_input_counts().unwrap(),
            AcceptedInputCounts {
                decisions: 0,
                concessions: 0
            }
        );
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            answer(&mut game, selected_answer)
        };
        let identity = pending_identity(&game);
        let boundary = game.rule_boundary();
        for budget in [0, 1, 64, u64::MAX] {
            let (_, report) = compare(&game, budget);
            if budget == 0 {
                assert!(report.processed.is_empty());
            } else {
                assert_eq!(
                    report.processed,
                    vec![InputProcessingFact {
                        identity,
                        cause: InputProcessingCause::RulesStep,
                        boundary: boundary + 1
                    }]
                );
            }
        }
    }
}
#[test]
fn actor_and_target_departures_report_actual_pending_removal_not_boundary_progress() {
    for departing in [0, 1, 2, 3] {
        let mut game = fixture();
        {
            let selected_answer = game.next_test_decision().cast(CardId(1));
            answer(&mut game, selected_answer)
        };
        // Announce target before its owner/default controller disappears.
        let Advance::AwaitingDecision(Decision {
            reason: Reason::Targets { .. },
            ..
        }) = game.advance(Budget::unlimited())
        else {
            panic!("targets")
        };
        let object = game.object_id(CardId(2)).unwrap();
        {
            let selected_answer = game.next_test_decision().targets(vec![object]);
            answer(&mut game, selected_answer)
        };
        let identity = pending_identity(&game);
        game.concede(PlayerId(departing)).unwrap();
        let boundary = game.rule_boundary();
        for budget in [0, 1, 64, u64::MAX] {
            compare(&game, budget);
        }
        let (mut after, report) = compare(&game, 1);
        let concession = InputProcessingFact {
            identity: CoreInputIdentity::Concession {
                concession_ordinal: 0,
                player: PlayerId(departing),
            },
            cause: InputProcessingCause::DepartureStep,
            boundary: boundary + 1,
        };
        if departing == 3 {
            assert_eq!(report.processed, vec![concession]);
            assert!(after.state.rules.pending.is_some());
            let next = after.advance_with_report(Budget::new(1));
            assert_eq!(next.processed[0].identity, identity);
            assert_eq!(next.processed[0].cause, InputProcessingCause::RulesStep);
        } else {
            assert_eq!(
                report.processed,
                vec![
                    InputProcessingFact {
                        identity,
                        cause: InputProcessingCause::DepartureStep,
                        boundary: boundary + 1
                    },
                    concession
                ]
            );
            assert!(after.state.rules.pending.is_none());
        }
    }
}
