use super::*;

fn payment_game() -> (Prepared, Game) {
    let prepared = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let mut game = Game::new(prepared.clone());
    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, u64::MAX);
    let target = game.object_id(CardId(2)).unwrap();
    game.respond(decision.player, decision.id, decision.targets(vec![target]))
        .unwrap();
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            reason: Reason::Mana { .. },
            ..
        })
    ));
    (prepared, game)
}

fn finish_query(game: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..100 {
        result = match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => game.resume_work(work, Budget::new(1)),
            QueryResult::Rejected(reason) => panic!("query rejected: {reason:?}"),
        };
    }
    panic!("query did not finish")
}

fn observation(game: &Game, viewer: PlayerId) -> Observation {
    let QueryValue::Observation(observation) =
        finish_query(game, game.observe(viewer, Budget::new(0)))
    else {
        panic!("expected observation")
    };
    observation
}

#[test]
fn mana_response_queries_reject_priority_target_and_foreign_handle_actions() {
    let (_, game) = payment_game();
    let own = observation(&game, PlayerId(0));
    let token = own.decision.unwrap().id.clone();
    let land = own
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == "b2c6aa39-2d2a-459c-a555-fb48ba993373")
        .unwrap()
        .handle
        .clone();
    for response in [
        Answer::Pick {
            picks: vec![vec![0]],
        },
        game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::Cast { card: land.clone() },
        }),
        game.next_test_viewer_decision().targets(vec![land]),
        game.next_test_viewer_decision()
            .activate_mana(ObjectHandle("v1-o0".into())),
    ] {
        assert!(matches!(
            game.check_player_response(PlayerId(0), token.clone(), response, Budget::unlimited()),
            QueryResult::Rejected(QueryRejection::InvalidResponse)
        ));
    }
    assert!(matches!(
        game.check_player_response(
            PlayerId(1),
            token.clone(),
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true
                }
            },
            Budget::unlimited()
        ),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    for undo_mana in [false, true] {
        assert!(matches!(
            game.check_player_response(
                PlayerId(0),
                token.clone(),
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: undo_mana
                    }
                },
                Budget::unlimited()
            ),
            QueryResult::Complete(QueryValue::Validated(_))
        ));
    }
}
