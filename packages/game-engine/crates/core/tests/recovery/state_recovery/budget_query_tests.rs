use super::*;
fn inputs() -> Vec<AcceptedInput> {
    let expected: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/payment-inputs.json"
    ))
    .unwrap();
    serde_json::from_value(expected["accepted_inputs"].clone()).unwrap()
}
fn finish_query(game: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..1000 {
        result = match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete {
                work,
                required_minimum,
            } => {
                assert_eq!(required_minimum, 1);
                game.resume_work(work, Budget::new(1))
            }
            QueryResult::Rejected(reason) => panic!("query rejected: {reason:?}"),
        };
    }
    panic!("query made no progress")
}
fn observe(game: &Game, viewer: PlayerId) -> Observation {
    match finish_query(game, game.observe(viewer, Budget::new(0))) {
        QueryValue::Observation(o) => o,
        _ => panic!("wrong query result"),
    }
}
#[test]
fn execution_budget_partitions_and_every_suspended_boundary_restore_exactly() {
    let p = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let input = inputs();
    let mut reference = Game::new(p.clone());
    for i in &input {
        let _ = reference.advance(Budget::unlimited());
        reference
            .respond(i.player, i.decision_id, i.answer.clone())
            .unwrap();
    }
    let _ = reference.advance(Budget::unlimited());
    let expected = Game::replay(p.clone(), &reference.replay_journal()).unwrap();
    for units in [1, 2, 3, 7, u64::MAX] {
        let mut game = Game::new(p.clone());
        let mut index = 0;
        let mut suspensions = 0;
        loop {
            let before = game.state_digest().unwrap();
            if game.state.rules.pending.is_some()
                || matches!(
                    game.state.rules.frame,
                    Frame::Payment { .. } | Frame::Resolve { .. }
                )
            {
                assert!(matches!(
                    game.advance(Budget::new(0)),
                    Advance::Suspended {
                        required_minimum: 1
                    }
                ));
                assert_eq!(before, game.state_digest().unwrap());
            }
            match game.advance(Budget::new(units)) {
                Advance::AwaitingDecision(_) if index == input.len() => break,
                Advance::AwaitingDecision(request) => {
                    let i = &input[index];
                    assert_eq!(request.player, i.player);
                    assert_eq!(request.id, i.decision_id);
                    game.respond(i.player, i.decision_id, i.answer.clone())
                        .unwrap();
                    index += 1;
                }
                Advance::Suspended { .. } => {
                    suspensions += 1;
                }
                Advance::Finished { .. } => panic!("unexpected finished fixture"),
                Advance::Draw => panic!("unexpected draw"),
                Advance::Fault(e) => panic!("execution fault: {e}"),
            }
            let snapshot = game.snapshot().unwrap();
            let restored = Game::restore(p.clone(), &snapshot).unwrap();
            assert_eq!(restored.state, game.state);
            game = restored;
        }
        assert_eq!(expected.state, game.state);
        assert_eq!(expected.trace().records, game.trace().records);
        if units == 1 {
            assert!(suspensions >= 2);
        }
    }
}
#[test]
fn player_types_hide_other_hands_and_library_identities_and_frames() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let own = observe(&game, PlayerId(0));
    let other = observe(&game, PlayerId(1));
    assert_eq!(own.view.objects.len(), 3);
    assert_eq!(other.view.objects.len(), 2);
    assert_eq!(other.view.players[0].hand_count, 1);
    assert!(!other.view.objects.iter().any(|o| o.oracle_id == SPELL));
    let json = canonical(&other).unwrap();
    for forbidden in [
        "incarnation",
        "source_json",
        "state_sha256",
        "physical",
        "frame",
        "journal",
    ] {
        assert!(!json.contains(forbidden));
    }
    // Test-only privacy fixture; no library gameplay or new configuration is
    // admitted. Even its owner cannot see a hidden library's card identity.
    game.state.rules.objects.get_mut(&CardId(1)).unwrap().zone =
        Zone::Library { owner: PlayerId(0) };
    game.refresh_visibility().unwrap();
    let o = observe(&game, PlayerId(0));
    assert_eq!(o.view.players[0].library_count, 1);
    assert!(!o.view.objects.iter().any(|o| o.oracle_id == SPELL));
}
#[test]
fn player_handles_tokens_receipts_and_empty_domains_are_checked() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let own = observe(&game, PlayerId(0));
    let foreign = observe(&game, PlayerId(1));
    let token = own.decision.unwrap().id.clone();
    let own_land = own
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == ISLAND)
        .unwrap()
        .handle
        .clone();
    let foreign_land = foreign
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == ISLAND)
        .unwrap()
        .handle
        .clone();
    assert!(matches!(
        game.check_player_response(
            PlayerId(0),
            token.clone(),
            game.next_test_viewer_decision().activate_mana(foreign_land),
            Budget::unlimited()
        ),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    let receipt = match finish_query(
        &game,
        game.check_player_response(
            PlayerId(0),
            token.clone(),
            game.next_test_viewer_decision().activate_mana(own_land),
            Budget::new(1),
        ),
    ) {
        QueryValue::Validated(r) => r,
        _ => panic!("missing receipt"),
    };
    let stale = game
        .check_response(
            PlayerId(0),
            0,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
    game.submit(receipt).unwrap();
    assert!(game.submit(stale).is_err());
    let _ = game.advance(Budget::unlimited());
    assert!(matches!(
        game.check_player_response(
            PlayerId(0),
            token,
            Answer::Pick {
                picks: vec![vec![0]]
            },
            Budget::unlimited()
        ),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    game.respond(PlayerId(0), 1, game.next_test_decision().cast(CardId(1)))
        .unwrap();
    let _ = game.advance(Budget::unlimited());
    assert!(matches!(
        game.search_context(PlayerId(0), "seed".into(), Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::UnsupportedBoundary)
    ));
    let stale_handle = observe(&game, PlayerId(0))
        .view
        .objects
        .iter()
        .find(|o| o.oracle_id == BEARS)
        .unwrap()
        .handle
        .clone();
    let old = game.object_id(CardId(2)).unwrap();
    game.move_object(old, Zone::Hand { owner: PlayerId(1) })
        .unwrap();
    game.refresh_visibility().unwrap();
    let QueryResult::Incomplete { work, .. } =
        game.player_decision_for(PlayerId(0), Budget::new(0))
    else {
        panic!("incomplete is not an empty domain")
    };
    let QueryValue::Decision(Some(
        found @ Decision {
            reason: Reason::Targets { .. },
            ..
        },
    )) = finish_query(&game, game.resume_work(work, Budget::new(1)))
    else {
        panic!("missing target request")
    };
    let token = found.id.clone();
    let candidates = found.objects_offered();
    assert!(candidates.is_empty());
    assert!(matches!(
        game.check_player_response(
            PlayerId(0),
            token,
            game.next_test_viewer_decision().targets(vec![stale_handle]),
            Budget::unlimited()
        ),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    assert!(
        observe(&game, PlayerId(0))
            .view
            .objects
            .iter()
            .all(|o| o.oracle_id != BEARS)
    );
}
