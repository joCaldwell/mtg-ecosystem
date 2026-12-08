use super::*;

fn prepared(commanders: bool) -> Prepared {
    Prepared::admit(
        FixtureCatalog::Base.get().clone(),
        if commanders {
            ScenarioConfig::commander_foundation()
        } else {
            ScenarioConfig::land_return()
        },
    )
    .unwrap()
}
fn respond(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(r) = game.advance(Budget::unlimited()) else {
        panic!("missing decision")
    };
    game.respond(r.player, r.id, response).unwrap();
    if finish {
        game.complete_test_mana();
    }
}
fn cast(game: &mut Game) {
    respond(
        game,
        game.next_test_decision()
            .activate_mana(game.object_id(CardId(0)).unwrap()),
    );
    respond(game, game.next_test_decision().cast(CardId(1)));
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            reason: Reason::Targets { .. },
            ..
        })
    ));
}
fn select(game: &mut Game) {
    respond(
        game,
        game.next_test_decision()
            .targets(vec![game.object_id(CardId(2)).unwrap()]),
    );
}
fn depart(game: &mut Game, player: u8) {
    game.concede(PlayerId(player)).unwrap();

    let outcome = game.advance(Budget::new(1));
    assert!(!matches!(outcome, Advance::Fault(_)));
}
fn observation(game: &Game, player: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(view)) =
        game.observe(PlayerId(player), Budget::unlimited())
    else {
        panic!("missing observation")
    };
    view
}

#[test]
fn departure_revalidates_pending_priority_casts_without_losing_the_journal() {
    let mode = TraceMode::Detailed;
    for departing in [1, 2, 3] {
        let mut game = Game::with_trace(prepared(false), mode);
        let original = game.object_id(CardId(1)).unwrap();
        {
            let selected_answer = game.next_test_decision().cast(CardId(1));
            respond(&mut game, selected_answer)
        };
        let journal = game.journal().clone();

        game.concede(PlayerId(departing)).unwrap();

        let mut uninterrupted = game.fork();
        let expected = uninterrupted.advance(Budget::unlimited());

        let outcome = game.advance(Budget::new(1));

        assert_eq!(game.journal(), &journal);
        assert_eq!(game.object_id(CardId(1)), Some(original));
        assert_eq!(game.zone(original), Some(Zone::Hand { owner: PlayerId(0) }));
        assert!(game.state.rules.stack.is_empty());
        if departing == 3 {
            // An unrelated departure must preserve the accepted cast.
            assert_eq!(
                outcome,
                Advance::Suspended {
                    required_minimum: 1
                }
            );
            assert!(game.state.rules.pending.is_some());
            assert!(matches!(
                game.advance(Budget::unlimited()),
                Advance::AwaitingDecision(found @ Decision {reason:Reason::Targets{..},..})
                    if found.objects_offered().len() == 1
            ));
        } else {
            // Either removal by the owner or exile by the default
            // controller's departure invalidates the only target domain.
            let outcome = if matches!(outcome, Advance::Suspended { .. }) {
                game.advance(Budget::unlimited())
            } else {
                outcome
            };
            assert!(matches!(
                outcome,
                Advance::AwaitingDecision(Decision {
                    player: PlayerId(0),
                    reason: Reason::Priority,
                    ..
                })
            ));
            assert!(game.state.rules.pending.is_none());
            assert!(matches!(
                observation(&game, 0).decision,
                Some(Decision {
                    player: PlayerId(0),
                    reason: Reason::Priority,
                    ..
                })
            ));
        }
        assert_eq!(game.advance(Budget::new(0)), expected);
        assert_eq!(game.state, uninterrupted.state);
        assert_eq!(game.trace(), uninterrupted.trace());

        let replay =
            Game::replay_with_trace(game.prepared.as_ref().clone(), &game.replay_journal(), mode)
                .unwrap();
        assert_eq!(game.state, replay.state);
        assert_eq!(game.trace(), replay.trace());
    }
}

#[test]
fn owner_departure_removes_owned_objects_but_retains_physical_and_player_history() {
    let mut game = Game::new(prepared(false));
    let original = game.object_id(CardId(2)).unwrap();
    depart(&mut game, 1);
    assert!(game.object_id(CardId(2)).is_none());
    assert!(game.state.rules.cards.contains_key(&CardId(2)));
    assert!(game.trace().occurrences().any(|occurrence| matches!(
        occurrence.proposed,
        ProposedEvent::LeaveGame { object, departing_owner: PlayerId(1) } if object == original
    )));
    assert!(
        !game
            .trace().occurrences()
            .any(|e| matches!(e,OccurrenceResult {actual:EventFacts { movement: Some(movement), .. },..} if movement.previous==original))
    );
    assert_eq!(
        game.state.rules.players[1]
            .last_known
            .as_ref()
            .unwrap()
            .life,
        Quantity::from(40)
    );
    let view = observation(&game, 0);
    assert_eq!(view.view.players[1].status, PlayerStatus::Left);
    assert_eq!(
        game.live_players(),
        vec![PlayerId(0), PlayerId(2), PlayerId(3)]
    );
}

#[test]
fn departure_does_not_publish_the_departed_owners_hidden_positions() {
    let catalog = FixtureCatalog::Match.get();
    let build = |library: [&str; 2]| {
        Game::new(
            Board::new(catalog.clone(), "hidden-departure-order")
                .library_card(library[0], 1)
                .library_card(library[1], 1)
                .permanent_or_hand("Island", 1, 1, false)
                .empty_libraries()
                .prepare(),
        )
    };
    let mut left = build(["Forest", "Grizzly Bears"]);
    let mut right = build(["Grizzly Bears", "Forest"]);
    for game in [&mut left, &mut right] {
        game.concede(PlayerId(1)).unwrap();
    }
    for _ in 0..64 {
        let a = left.advance(Budget::new(1));
        let b = right.advance(Budget::new(1));
        for seat in [PlayerId(0), PlayerId(2), PlayerId(3)] {
            assert_eq!(observation(&left, seat.0), observation(&right, seat.0));
        }
        match (a, b) {
            (Advance::Suspended { .. }, Advance::Suspended { .. }) => {}
            (Advance::AwaitingDecision(_), Advance::AwaitingDecision(_)) => {
                assert!(!left.live_players().contains(&PlayerId(1)));
                assert!(left.object_id(CardId(2)).is_none());
                assert_recoverable((&left).into());
                assert_recoverable((&right).into());
                return;
            }
            outcomes => panic!("departure diverged: {outcomes:?}"),
        }
    }
    panic!("departure did not stabilize");
}
#[test]
fn target_departure_reverses_only_before_proposal_finishes() {
    // CR601.2e/601.6: unconsumed target proposals reverse, but a legal
    // proposal survives target departure during costs and fizzles at608.2b.
    // Test announcement, accepted targets, mana window, and explicit payment.
    for boundary in 0..4 {
        let mut game = Game::new(prepared(false));
        cast(&mut game);
        if boundary > 0 {
            select(&mut game);
        }
        if boundary >= 2 {
            let _ = game.advance(Budget::new(1));
            assert!(matches!(game.state.rules.frame, Frame::Mana { .. }));
        }
        if boundary == 3 {
            let Advance::AwaitingDecision(r) = game.advance(Budget::unlimited()) else {
                panic!("mana request")
            };
            game.respond(
                r.player,
                r.id,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: false,
                    },
                },
            )
            .unwrap();
            let _ = game.advance(Budget::new(1));
            assert!(matches!(game.state.rules.frame, Frame::SpendMana { .. }));
        }
        depart(&mut game, 1);
        if boundary < 2 {
            assert_eq!(
                game.zone(game.object_id(CardId(1)).unwrap()),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
            assert_eq!(game.object_id(CardId(1)).unwrap().incarnation, 0);
            assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(1)));
            assert!(game.state.rules.stack.is_empty());
            assert!(
                !game
                    .trace()
                    .diagnostics()
                    .any(|e| matches!(e, Event::SpellCast { .. }))
            );
        } else {
            assert_eq!(
                game.zone(game.object_id(CardId(1)).unwrap()),
                Some(Zone::Stack)
            );
            assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::from(1)));
            if let Advance::AwaitingDecision(Decision {
                player,
                id: decision_id,
                reason: Reason::Mana { .. },
                ..
            }) = game.advance(Budget::unlimited())
            {
                game.respond(
                    player,
                    decision_id,
                    Answer::Pay {
                        pay: PayAnswer::Finish {
                            undo_on_failure: false,
                        },
                    },
                )
                .unwrap();
            }
            game.complete_test_mana();
            assert_eq!(game.mana(PlayerId(0), Color::U), Some(Quantity::zero()));
            assert!(
                game.trace()
                    .diagnostics()
                    .any(|e| matches!(e, Event::SpellCast { .. }))
            );
            for _ in 0..8 {
                let _ = game.advance(Budget::unlimited());
                if game.state.rules.stack.is_empty() {
                    break;
                }
                {
                    let selected_answer = Answer::Pick {
                        picks: vec![vec![0]],
                    };
                    respond(&mut game, selected_answer)
                };
            }
            let _ = game.advance(Budget::unlimited());
            assert!(game.state.rules.stack.is_empty());
            assert_eq!(
                game.zone(game.object_id(CardId(1)).unwrap()),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
        }
        let _ = game.advance(Budget::unlimited());
        assert_eq!(
            Game::replay(game.prepared.as_ref().clone(), &game.replay_journal())
                .unwrap()
                .state,
            game.state
        );
    }
}
#[test]
fn queued_concessions_invalidate_queries_and_receipts_and_end_at_one_survivor() {
    let mut game = Game::new(prepared(false));
    let QueryResult::Incomplete { work, .. } = game.observe(PlayerId(0), Budget::new(1)) else {
        panic!()
    };
    let request = game.decision_for(PlayerId(0)).unwrap().unwrap();
    let receipt = game
        .check_response(
            PlayerId(0),
            request.id,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        )
        .unwrap();
    for player in [0, 1, 2] {
        game.concede(PlayerId(player)).unwrap();
    }
    assert!(game.concede(PlayerId(3)).is_err());
    assert!(game.submit(receipt).is_err());
    assert!(matches!(
        game.resume_work(work, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::StaleOrForeignWork)
    ));
    assert!(matches!(
        game.observe(PlayerId(0), Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::UnsupportedBoundary)
    ));
    assert!(game.decision_for(PlayerId(0)).unwrap().is_none());
    for _ in 0..3 {
        let _ = game.advance(Budget::new(1));
    }
    assert_eq!(
        game.advance(Budget::new(0)),
        Advance::Finished {
            winner: PlayerId(3)
        }
    );
    assert!(game.concede(PlayerId(3)).is_err());
    assert_eq!(game.live_players(), vec![PlayerId(3)]);
    assert_eq!(
        Game::replay(game.prepared.as_ref().clone(), &game.replay_journal())
            .unwrap()
            .state,
        game.state
    );
    let mut journal = game.replay_journal();
    journal.concessions.swap(0, 1);
    // Same boundary/input-index arrivals can be ordered differently, but cannot
    // reproduce the retained snapshot/event ordering.
    assert_ne!(
        Game::replay(game.prepared.as_ref().clone(), &journal)
            .unwrap()
            .state,
        game.state
    );
    journal.concessions[0].boundary = 99;
    assert!(Game::replay(game.prepared.as_ref().clone(), &journal).is_err());
}

#[test]
fn commander_and_departure_metadata_cannot_be_forged_in_rehashed_snapshots() {
    let mut game = Game::new(prepared(true));
    depart(&mut game, 0);
    for mutation in 0..4 {
        let mut snapshot: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
        match mutation {
            0 => snapshot
                .state
                .rules
                .commanders
                .records
                .get_mut(&CardId(3))
                .unwrap()
                .command_casts
                .insert(PlayerId(0), Quantity::from(1)),
            1 => {
                snapshot.state.rules.players[0]
                    .last_known
                    .as_mut()
                    .unwrap()
                    .life = Quantity::from(1);
                None
            }
            2 => {
                snapshot.state.rules.original_seating.swap(1, 2);
                None
            }
            _ => {
                snapshot.state.rules.pending_concessions.push(PlayerId(0));
                None
            }
        };
        snapshot.state_sha256 = digest(&snapshot.state).unwrap();
        assert!(
            Game::restore(
                game.prepared.as_ref().clone(),
                &canonical(&snapshot).unwrap()
            )
            .is_err()
        );
    }
    let mut ledger = Game::new(prepared(true)).commander_ledger().clone();
    ledger
        .records
        .get_mut(&CardId(3))
        .unwrap()
        .command_casts
        .insert(PlayerId(0), "18446744073709551616".parse().unwrap());
    assert_eq!(
        ledger.tax(CardId(3), PlayerId(0)).unwrap().to_string(),
        "36893488147419103232"
    );
}
