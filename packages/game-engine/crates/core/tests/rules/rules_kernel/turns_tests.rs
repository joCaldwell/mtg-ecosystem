use super::*;

fn input(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(request) = Driver::settle(game, u64::MAX) else {
        panic!("missing decision at {:?}", game.state.rules.frame)
    };
    let response = if response
        == (Answer::Pick {
            picks: vec![vec![0]],
        }) {
        match &request {
            Decision {
                reason: Reason::Attackers,
                ..
            } => request.attack(vec![]),
            Decision {
                reason: Reason::Blockers,
                ..
            } => request.block(vec![]),
            _ => response,
        }
    } else {
        response
    };
    game.respond(request.player, request.id, response).unwrap();
    if finish {
        game.complete_test_mana();
    }
}

fn pass(game: &mut Game) {
    input(
        game,
        Answer::Pick {
            picks: vec![vec![0]],
        },
    );
    let _ = Driver::settle(game, u64::MAX);
}

fn until(game: &mut Game, number: u64, step: TurnStep) {
    for _ in 0..180 {
        let result = Driver::settle(game, u64::MAX);
        assert!(matches!(result, Advance::AwaitingDecision(_)), "{result:?}");
        if game.state.rules.turn.number == number && game.state.rules.turn.step == step {
            return;
        }
        input(
            game,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    panic!("did not reach turn {number}, {step:?}")
}

fn play(game: &mut Game, card: u32) {
    input(game, game.next_test_decision().land(CardId(card)));
    assert!(matches!(
        Driver::settle(game, u64::MAX),
        Advance::AwaitingDecision(_)
    ));
}

fn cast_bears(game: &mut Game) {
    input(game, game.next_test_decision().cast(CardId(2)));
    assert!(matches!(
        Driver::settle(game, u64::MAX),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Mana { .. },
            ..
        })
    ));
    for card in [0, 1] {
        input(
            game,
            game.next_test_decision()
                .activate_mana(game.object_id(CardId(card)).unwrap()),
        );
    }
    input(
        game,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    assert!(matches!(
        Driver::settle(game, u64::MAX),
        Advance::AwaitingDecision(_)
    ));
    assert_eq!(game.state.rules.stack.len(), 1);
    assert!(game.state.rules.stack[0].targets.is_empty());
    assert!(game.state.rules.stack[0].paid.is_some());
}

fn resolve_bears(game: &mut Game) {
    for player in 0..4 {
        assert_eq!(game.state.rules.priority, PlayerId(player));
        pass(game);
        if player < 3 {
            assert_eq!(game.state.rules.stack.len(), 1);
        }
    }
    assert!(game.state.rules.stack.is_empty());
    assert_eq!(game.state.rules.turn.step, TurnStep::PostcombatMain);
    assert_eq!(game.state.rules.priority, PlayerId(0));
    assert_eq!(
        game.zone(game.object_id(CardId(2)).unwrap()),
        Some(Zone::Battlefield)
    );
}

fn reject(game: &mut Game, player: PlayerId, response: Answer) {
    let Advance::AwaitingDecision(request) = Driver::settle(game, u64::MAX) else {
        panic!()
    };
    let before = game.snapshot().unwrap();
    assert!(game.respond(player, request.id, response).is_err());
    assert_eq!(game.snapshot().unwrap(), before);
}

fn finish_query(game: &Game, mut result: QueryResult) -> QueryValue {
    for _ in 0..400 {
        result = match result {
            QueryResult::Complete(value) => return value,
            QueryResult::Incomplete { work, .. } => game.resume_work(work, Budget::new(1)),
            QueryResult::Rejected(reason) => panic!("query rejected: {reason:?}"),
        };
    }
    panic!("query did not complete")
}

fn observe(game: &Game, player: PlayerId) -> Observation {
    let QueryValue::Observation(observation) =
        finish_query(game, game.observe(player, Budget::new(0)))
    else {
        panic!()
    };
    observation
}

#[test]
fn complete_turn_loop_preserves_exact_permanents_draws_timing_and_replay() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    assert_eq!(game.state.rules.turn.number, 1);
    assert_eq!(game.state.rules.turn.step, TurnStep::PostcombatMain);
    play(&mut game, 1);
    assert_eq!(game.state.rules.turn.lands_played, 1);
    assert!(game.state.rules.stack.is_empty());
    {
        let selected = game.next_test_decision().land(CardId(3));
        reject(&mut game, PlayerId(0), selected)
    };
    cast_bears(&mut game);
    resolve_bears(&mut game);
    assert_eq!(game.object_id(CardId(2)).unwrap().incarnation, 2);
    assert!(
        game.trace()
            .diagnostics()
            .any(|event| matches!(event, Event::SpellCompleted { resolved: true, .. }))
    );
    assert!(!game.trace().occurrences().any(|event| matches!(
        event,
        OccurrenceResult {
            actual: EventFacts { movement: Some(movement), .. }, ..
        } if movement.previous.card == CardId(2)
            && matches!(movement.destination, Zone::Graveyard { .. })
    )));
    until(&mut game, 5, TurnStep::PrecombatMain);
    assert_eq!(game.state.rules.turn.lands_played, 0);
    play(&mut game, 3);
    {
        let selected = game.next_test_decision().land(CardId(4));
        reject(&mut game, PlayerId(0), selected)
    };
    assert_eq!(game.state.rules.turn.lands_played, 1);
    assert_eq!(game.state.rules.active, Some(PlayerId(0)));
    assert_eq!(game.state.rules.priority, PlayerId(0));
    for card in [0, 1, 2, 3] {
        let object = &game.state.rules.objects[&CardId(card)];
        assert_eq!(object.zone, Zone::Battlefield);
        assert!(!object.tapped);
        assert_eq!(object.controller, PlayerId(0));
    }
    for (card, owner) in [(4, 0), (5, 1), (6, 2), (7, 3)] {
        let object = &game.state.rules.objects[&CardId(card)];
        assert_eq!(
            object.zone,
            Zone::Hand {
                owner: PlayerId(owner)
            }
        );
        assert_eq!(object.id.incarnation, 1);
    }
    assert!(
        game.state
            .rules
            .players
            .iter()
            .all(|p| p.mana.is_empty() && p.life == Quantity::from(40))
    );
    assert!(game.state.rules.stack.is_empty());
    let replay = Game::replay(
        FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()),
        &game.replay_journal(),
    )
    .unwrap();
    assert_eq!(replay.state, game.state);
    assert_eq!(replay.trace, game.trace);
}

#[test]
fn lands_and_creatures_reject_nonactive_timing_stack_and_wrong_source() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    for response in [
        game.next_test_decision().land(CardId(2)),
        game.next_test_decision().land(CardId(0)),
        game.next_test_decision().land(CardId(4)),
        game.next_test_decision().cast(CardId(1)),
    ] {
        reject(&mut game, PlayerId(0), response);
    }
    pass(&mut game);
    {
        let selected = game.next_test_decision().land(CardId(1));
        reject(&mut game, PlayerId(1), selected)
    };
    {
        let selected = game.next_test_decision().cast(CardId(2));
        reject(&mut game, PlayerId(1), selected)
    };
    for _ in 0..3 {
        pass(&mut game);
    }
    assert_eq!(game.state.rules.turn.step, TurnStep::End);
    {
        let selected = game.next_test_decision().land(CardId(1));
        reject(&mut game, PlayerId(0), selected)
    };
    {
        let selected = game.next_test_decision().cast(CardId(2));
        reject(&mut game, PlayerId(0), selected)
    };
    until(&mut game, 2, TurnStep::Draw);
    assert_eq!(
        game.zone(game.object_id(CardId(5)).unwrap()),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
    {
        let selected = game.next_test_decision().land(CardId(5));
        reject(&mut game, PlayerId(1), selected)
    };
    until(&mut game, 2, TurnStep::PrecombatMain);
    pass(&mut game);
    pass(&mut game);
    pass(&mut game);
    assert_eq!(game.state.rules.priority, PlayerId(0));
    {
        let selected = game.next_test_decision().cast(CardId(2));
        reject(&mut game, PlayerId(0), selected)
    };
    {
        let selected = game.next_test_decision().land(CardId(1));
        reject(&mut game, PlayerId(0), selected)
    };

    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    // Pay with private pre-floated mana to leave the land allowance unused.
    // No synthetic setup is admitted by production admission.
    game.state.rules.players[0]
        .mana
        .insert(Color::G, Quantity::from(2));
    let request = game.decision_for(PlayerId(0)).unwrap().unwrap();
    game.respond(
        PlayerId(0),
        request.id,
        game.next_test_decision().cast(CardId(2)),
    )
    .unwrap();
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!()
    };
    game.respond(
        PlayerId(0),
        request.id,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    )
    .unwrap();
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!()
    };
    let before = game.state.clone();
    assert!(
        game.respond(
            PlayerId(0),
            request.id,
            game.next_test_decision().land(CardId(1))
        )
        .is_err()
    );
    assert_eq!(game.state, before);
}

#[test]
fn mana_empties_at_step_end_and_untap_and_draw_offer_no_early_priority() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    {
        let selected_answer = game.next_test_decision().activate_mana(ObjectId {
            face: Default::default(),
            card: CardId(0),
            incarnation: 0,
        });
        input(&mut game, selected_answer)
    };
    until(&mut game, 1, TurnStep::End);
    assert!(game.state.rules.players[0].mana.is_empty());
    assert!(game.state.rules.objects[&CardId(0)].tapped);
    until(&mut game, 2, TurnStep::Upkeep);
    assert_eq!(
        game.zone(game.object_id(CardId(5)).unwrap()),
        Some(Zone::Library { owner: PlayerId(1) })
    );
    until(&mut game, 2, TurnStep::Draw);
    assert_eq!(
        game.zone(game.object_id(CardId(5)).unwrap()),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
    until(&mut game, 5, TurnStep::Upkeep);
    assert!(!game.state.rules.objects[&CardId(0)].tapped);
    assert_eq!(
        game.zone(game.object_id(CardId(4)).unwrap()),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    until(&mut game, 5, TurnStep::PrecombatMain);
    play(&mut game, 1);
    cast_bears(&mut game);
    for _ in 0..4 {
        pass(&mut game);
    }
    assert_eq!(game.state.rules.turn.step, TurnStep::PrecombatMain);
    assert_eq!(
        game.zone(game.object_id(CardId(2)).unwrap()),
        Some(Zone::Battlefield)
    );
}

#[test]
fn public_land_queries_recover_and_handles_tokens_and_receipts_expire() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    let own = observe(&game, PlayerId(0));
    assert_eq!(
        own.observation_version,
        mtg_core::testkit::formats::OBSERVATION_VERSION
    );
    let token = own.decision.unwrap().id.clone();
    let hand = game
        .handle_for(PlayerId(0), game.object_id(CardId(1)).unwrap())
        .unwrap();
    let QueryResult::Incomplete { work, .. } = game.check_player_response(
        PlayerId(0),
        token.clone(),
        game.next_test_viewer_decision().select(Candidate::Action {
            action: Action::PlayLand {
                object: hand.clone(),
            },
        }),
        Budget::new(0),
    ) else {
        panic!()
    };
    let saved = game.save_work(&work).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&saved).unwrap()["work_version"],
        mtg_core::testkit::formats::WORK_VERSION
    );
    let restored = Game::restore(
        FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()),
        &game.snapshot().unwrap(),
    )
    .unwrap();
    let recovered_work = restored.restore_work(&saved).unwrap();
    assert!(matches!(
        finish_query(
            &restored,
            restored.resume_work(recovered_work, Budget::new(1))
        ),
        QueryValue::Validated(_)
    ));
    let QueryValue::Validated(receipt) =
        finish_query(&game, game.resume_work(work, Budget::new(1)))
    else {
        panic!()
    };
    let QueryResult::Incomplete { work: stale, .. } = game.observe(PlayerId(0), Budget::new(0))
    else {
        panic!()
    };
    let foreign = game
        .check_response(
            PlayerId(0),
            game.decision_for(PlayerId(0)).unwrap().unwrap().id,
            game.next_test_decision().land(CardId(1)),
        )
        .unwrap();
    let mut fork = game.fork();
    assert!(fork.submit(foreign).is_err());
    game.submit(receipt).unwrap();
    assert!(matches!(
        game.resume_work(stale, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    let _ = Driver::settle(&mut game, u64::MAX);
    assert!(matches!(
        game.check_player_response(
            PlayerId(0),
            token,
            fork.next_test_viewer_decision().select(Candidate::Action {
                action: Action::PlayLand {
                    object: hand.clone()
                }
            }),
            Budget::unlimited()
        ),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    let own = observe(&game, PlayerId(0));
    let token = own.decision.unwrap().id.clone();
    assert!(matches!(
        game.check_player_response(
            PlayerId(0),
            token,
            fork.next_test_viewer_decision().activate_mana(hand),
            Budget::unlimited()
        ),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    assert_ne!(game.state, fork.state);
    assert_eq!(fork.object_id(CardId(1)).unwrap().incarnation, 0);
}

#[test]
fn draw_visibility_queries_and_search_are_pure_and_do_not_reveal_libraries_or_other_hands() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    until(&mut game, 2, TurnStep::Draw);
    let before = game.snapshot().unwrap();
    for player in [
        PlayerId(3),
        PlayerId(1),
        PlayerId(0),
        PlayerId(2),
        PlayerId(1),
    ] {
        let own = observe(&game, player);
        assert!(
            own.view
                .objects
                .iter()
                .all(|o| !matches!(o.zone, Zone::Library { .. }))
        );
        assert!(
            own.view
                .objects
                .iter()
                .all(|o| !matches!(o.zone, Zone::Hand { owner } if owner != player))
        );
        assert_eq!(own.view.players[1].hand_count, 1);
        assert_eq!(own.view.players[1].library_count, 0);
        assert_eq!(
            own.view
                .objects
                .iter()
                .filter(|o| matches!(o.zone, Zone::Hand { owner: PlayerId(1) }))
                .count(),
            usize::from(player == PlayerId(1))
        );
        assert!(matches!(
            finish_query(
                &game,
                game.search_context(player, "turns-search".into(), Budget::new(1))
            ),
            QueryValue::SearchContext(_)
        ));
    }
    assert_eq!(game.snapshot().unwrap(), before);
}

#[test]
fn scheduler_snapshot_rejects_rehashed_forged_turn_land_and_frame_facts() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    play(&mut game, 1);
    let snapshot = game.snapshot().unwrap();
    for mutation in 0..5 {
        let mut saved: Snapshot = strict_read(&snapshot).unwrap();
        match mutation {
            0 => saved.state.rules.turn.number += 1,
            1 => saved.state.rules.turn.step = TurnStep::PrecombatMain,
            2 => saved.state.rules.turn.lands_played = 0,
            3 => saved.state.rules.frame = Frame::EnterStep,
            _ => {
                saved.state.rules.objects.get_mut(&CardId(4)).unwrap().zone =
                    Zone::Hand { owner: PlayerId(0) }
            }
        }
        saved.state_sha256 = digest(&saved.state).unwrap();
        assert!(
            Game::restore(
                FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()),
                &canonical(&saved).unwrap()
            )
            .is_err()
        );
    }
}

fn scripted_response(game: &Game, request: &Decision<Rules>) -> Answer {
    match request {
        Decision {
            reason: Reason::Attackers,
            ..
        } => return request.attack(vec![]),
        Decision {
            reason: Reason::Blockers,
            ..
        } => return request.block(vec![]),
        Decision {
            player,
            shape:
                Shape::Pay {
                    cost,
                    pool:
                        ManaPool {
                            unrestricted: available,
                            ..
                        },
                    ..
                },
            reason: Reason::SpendMana { .. },
            ..
        } => {
            let remaining = game.payment_pool(*player, cost).unwrap();
            return Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: available
                        .iter()
                        .filter_map(|(color, amount)| {
                            let mut n = amount.clone();
                            n.subtract(&remaining.get(color).cloned().unwrap_or_default());
                            (n > Quantity::zero()).then_some((*color, n))
                        })
                        .collect(),
                },
            };
        }
        _ => (),
    }

    if let Decision {
        reason: Reason::Mana { .. },
        ..
    } = request
    {
        for card in [CardId(0), CardId(1)] {
            let object = &game.state.rules.objects[&card];
            if !object.tapped {
                return request.activate_mana(object.id);
            }
        }
        return Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        };
    }
    if game.state.rules.turn.number == 1 && request.player == PlayerId(0) {
        if matches!(game.state.rules.objects[&CardId(1)].zone, Zone::Hand { .. }) {
            return request.land(CardId(1));
        }
        if matches!(game.state.rules.objects[&CardId(2)].zone, Zone::Hand { .. }) {
            return request.cast(CardId(2));
        }
    }
    if game.state.rules.turn.number == 5
        && game.state.rules.turn.step == TurnStep::PrecombatMain
        && request.player == PlayerId(0)
    {
        return request.land(CardId(3));
    }
    Answer::Pick {
        picks: vec![vec![0]],
    }
}

#[test]
fn concessions_at_each_casting_and_scheduler_stage_remain_recoverable_seat_1() {
    concessions_at_each_casting_and_scheduler_stage_remain_recoverable(PlayerId(1));
}
/// One departing seat per test, so the four seats' replays run in parallel.
fn concessions_at_each_casting_and_scheduler_stage_remain_recoverable(player: PlayerId) {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()));
    let mut samples = BTreeMap::new();
    for _ in 0..6000 {
        // Distinct pending/automatic stages for each step; one representative
        // seat rotation suffices here, with all four possible departing seats.
        let frame = serde_json::to_value(&game.state.rules.frame).unwrap();
        let key = format!(
            "{:?}/{}/{:?}",
            game.state.rules.turn.step,
            frame["stage"],
            game.state.rules.pending.as_ref().map(|p| &p.answer)
        );
        samples
            .entry(key)
            .or_insert_with(|| game.snapshot().unwrap());
        match game.advance(Budget::new(1)) {
            Advance::Suspended { .. } => {
                if matches!(game.state.rules.frame, Frame::EnterStep | Frame::Transition) {
                    for player in 0..4 {
                        assert!(game.decision_for(PlayerId(player)).unwrap().is_none());
                    }
                }
            }
            Advance::AwaitingDecision(request) => {
                if game.state.rules.turn.number == 3 {
                    break;
                }
                let response = scripted_response(&game, &request);
                game.respond(request.player, request.id, response).unwrap();
            }
            other => panic!("unexpected sample outcome: {other:?}"),
        }
    }
    assert!(samples.len() >= 20, "missing scheduler/casting boundaries");
    for (boundary, snapshot) in samples {
        let mut branch = Game::restore(
            FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()),
            &snapshot,
        )
        .unwrap();
        branch.concede(player).unwrap();
        let result = Driver::settle(&mut branch, u64::MAX);
        assert!(
            matches!(
                result,
                Advance::AwaitingDecision(_) | Advance::Finished { .. }
            ),
            "{boundary}: {result:?}"
        );
        let replay = Game::replay(
            FixtureCatalog::Base.admit(ScenarioConfig::turns_permanents()),
            &branch.replay_journal(),
        )
        .unwrap();
        assert_eq!(
            replay.state, branch.state,
            "departure {player:?} at {boundary}"
        );
        assert_eq!(
            replay.trace, branch.trace,
            "departure {player:?} at {boundary}"
        );
    }
}
