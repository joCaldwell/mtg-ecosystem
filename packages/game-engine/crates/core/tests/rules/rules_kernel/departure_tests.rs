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
fn queued_departures_finish_before_empty_stack_phase_advancement() {
    let mode = TraceMode::Detailed;
    let mut game = Game::with_trace(prepared(false), mode);
    for _ in 0..2 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            respond(&mut game, selected_answer)
        };
    }
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(2),
            reason: Reason::Priority,
            ..
        })
    ));
    for player in [2, 3, 1] {
        game.concede(PlayerId(player)).unwrap();
    }
    let mut uninterrupted = game.fork();
    let won = Advance::Finished {
        winner: PlayerId(0),
    };
    assert_eq!(uninterrupted.advance(Budget::unlimited()), won);
    for remaining in [2, 1] {
        assert_eq!(
            game.advance(Budget::new(1)),
            Advance::Suspended {
                required_minimum: 1
            }
        );
        assert_eq!(game.state.rules.pending_concessions.len(), remaining);
        assert!(matches!(
            game.state.rules.frame,
            Frame::Priority | Frame::Stabilize { .. }
        ));
        assert!(matches!(
            game.observe(PlayerId(0), Budget::unlimited()),
            QueryResult::Rejected(QueryRejection::UnsupportedBoundary)
        ));
    }
    assert_eq!(game.advance(Budget::new(1)), won);
    assert_eq!(game.live_players(), vec![PlayerId(0)]);
    assert_eq!(game.state, uninterrupted.state);
    assert_eq!(game.trace(), uninterrupted.trace());

    let replay =
        Game::replay_with_trace(game.prepared.as_ref().clone(), &game.replay_journal(), mode)
            .unwrap();
    assert_eq!(game.state, replay.state);
    assert_eq!(game.trace(), replay.trace());
}

#[test]
fn queued_departures_finish_before_resolution_target_legality_is_captured() {
    let mode = TraceMode::Detailed;
    let mut game = Game::with_trace(prepared(false), mode);
    cast(&mut game);
    select(&mut game);
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        };
        respond(&mut game, selected_answer)
    };
    for _ in 0..3 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            respond(&mut game, selected_answer)
        };
    }
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(3),
            reason: Reason::Priority,
            ..
        })
    ));
    for player in [3, 1] {
        game.concede(PlayerId(player)).unwrap();
    }
    let mut uninterrupted = game.fork();
    let expected = uninterrupted.advance(Budget::unlimited());
    assert_eq!(
        game.advance(Budget::new(1)),
        Advance::Suspended {
            required_minimum: 1
        }
    );
    assert!(matches!(
        game.state.rules.frame,
        Frame::Priority | Frame::Stabilize { .. }
    ));

    assert_eq!(
        game.advance(Budget::new(1)),
        Advance::Suspended {
            required_minimum: 1
        }
    );
    while matches!(game.state.rules.frame, Frame::Stabilize { .. }) {
        let _ = game.advance(Budget::new(1));
    }
    let Frame::Resolve { frame } = &game.state.rules.frame else {
        panic!("expected resolution after both departures");
    };
    assert_eq!(frame.legal_targets, vec![false]);

    assert_eq!(game.advance(Budget::unlimited()), expected);
    assert_eq!(game.state, uninterrupted.state);
    assert_eq!(game.trace(), uninterrupted.trace());
    assert_eq!(
        game.zone(game.object_id(CardId(1)).unwrap()),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    if mode == TraceMode::Detailed {
        assert!(game.trace().diagnostics().any(|event| event
            == &Event::SpellCompleted {
                stack_id: StackId(0),
                resolved: false
            }));
    }

    let replay =
        Game::replay_with_trace(game.prepared.as_ref().clone(), &game.replay_journal(), mode)
            .unwrap();
    assert_eq!(game.state, replay.state);
    assert_eq!(game.trace(), replay.trace());
}

#[test]
fn sdk_3_owner_departure_empties_only_the_departing_owners_pile() {
    let mut game = Game::new(
        Board::new(
            FixtureCatalog::Base.get().clone(),
            "graveyards-after-concession",
        )
        .card("Forest", 0, 0, Zone::Graveyard { owner: PlayerId(0) })
        .card("Island", 1, 1, Zone::Graveyard { owner: PlayerId(1) })
        .empty_libraries()
        .prepare(),
    );
    let retained = game.object_id(CardId(0)).unwrap();
    let departed = game.object_id(CardId(1)).unwrap();
    assert_eq!(game.state.rules.graveyards[1], [departed]);
    depart(&mut game, 1);
    assert_eq!(game.state.rules.graveyards[0], [retained]);
    assert!(game.state.rules.graveyards[1].is_empty());
    let view = observation(&game, 0);
    assert_eq!(view.view.players[0].graveyard.len(), 1);
    assert!(view.view.players[1].graveyard.is_empty());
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
fn departing_default_controller_exiles_instead_of_restoring_owner() {
    let mut game = Game::new(prepared(false));
    depart(&mut game, 2);
    let object = game.object_id(CardId(2)).unwrap();
    assert_eq!(object.incarnation, 1);
    assert_eq!(game.zone(object), Some(Zone::Exile));
    assert_eq!(
        Some(game.state.rules.cards[&object.card].owner),
        Some(PlayerId(1))
    );
    assert_eq!(
        Some(game.current(object).unwrap().controller),
        Some(PlayerId(1))
    );
}
#[test]
fn control_provenance_restores_remaining_grants() {
    let mut game = Game::new(prepared(false));
    let bear = game.object_id(CardId(2)).unwrap();
    game.state
        .rules
        .objects
        .get_mut(&CardId(2))
        .unwrap()
        .default_controller = PlayerId(1);
    game.force_control_grant(bear, PlayerId(3));
    game.force_control_grant(bear, PlayerId(2));
    game.concede(PlayerId(2)).unwrap();
    let _ = game.advance(Budget::new(1));
    assert_eq!(
        Some(game.current(bear).unwrap().controller),
        Some(PlayerId(3))
    );
    assert_eq!(game.state.rules.effects.len(), 1);
    game.concede(PlayerId(3)).unwrap();
    let _ = game.advance(Budget::new(1));
    assert_eq!(
        Some(game.current(bear).unwrap().controller),
        Some(PlayerId(1))
    );
}
#[test]
fn active_departure_keeps_turn_owner_and_surviving_priority_order() {
    let mut game = Game::new(prepared(false));
    depart(&mut game, 0);
    assert_eq!(game.active_player(), None);
    assert_eq!(game.turn_owner(), PlayerId(0));
    let Advance::AwaitingDecision(r) = game.advance(Budget::unlimited()) else {
        panic!()
    };
    assert_eq!(r.player, PlayerId(1));
    {
        let selected_answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        respond(&mut game, selected_answer)
    };
    let Advance::AwaitingDecision(r) = game.advance(Budget::unlimited()) else {
        panic!()
    };
    assert_eq!(r.player, PlayerId(2));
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
fn source_departure_discards_casting_but_started_resolution_continues() {
    for boundary in 0..4 {
        let mut game = Game::new(prepared(false));
        cast(&mut game);
        if boundary > 0 {
            select(&mut game);
        }
        if boundary == 1 {
            let _ = game.advance(Budget::new(1));
        }
        if boundary >= 2 {
            {
                let selected_answer = Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: false,
                    },
                };
                respond(&mut game, selected_answer)
            };
            let _ = game.advance(Budget::unlimited());
        }
        if boundary == 3 {
            for _ in 0..4 {
                {
                    let selected_answer = Answer::Pick {
                        picks: vec![vec![0]],
                    };
                    respond(&mut game, selected_answer)
                };
            }
            let _ = game.advance(Budget::new(1));
            assert!(matches!(game.state.rules.frame, Frame::Resolve { .. }));
        }
        depart(&mut game, 0);
        assert!(game.state.rules.stack.is_empty());
        if boundary == 3 {
            assert!(matches!(game.state.rules.frame, Frame::Resolve { .. }));
            let _ = game.advance(Budget::unlimited());

            assert_eq!(
                game.zone(game.object_id(CardId(2)).unwrap()),
                Some(Zone::Hand { owner: PlayerId(1) })
            );
            assert!(
                game.trace()
                    .diagnostics()
                    .any(|e| matches!(e, Event::SpellCompleted { resolved: true, .. }))
            );
            assert_eq!(game.state.rules.priority, PlayerId(1));
        } else {
            assert!(matches!(
                game.state.rules.frame,
                Frame::Priority | Frame::Stabilize { .. }
            ));
        }
        assert!(game.object_id(CardId(1)).is_none());
        assert_eq!(game.active_player(), None);
        assert!(
            game.trace()
                .diagnostics()
                .any(|e| matches!(e, Event::StackRemovedForDeparture { .. }))
        );
    }
}
#[test]
fn target_departure_after_casting_uses_resolution_legality_and_preserves_passes() {
    let mut game = Game::new(prepared(false));
    cast(&mut game);
    select(&mut game);
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        };
        respond(&mut game, selected_answer)
    };
    let _ = game.advance(Budget::unlimited());
    depart(&mut game, 1);
    for _ in 0..2 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            respond(&mut game, selected_answer)
        };
    }
    let _ = game.advance(Budget::unlimited());
    assert_eq!(game.state.rules.passes, vec![PlayerId(0), PlayerId(2)]);
    // P3 is the only remaining unpassed player; departure begins resolution.
    depart(&mut game, 3);
    assert!(matches!(game.state.rules.frame, Frame::Resolve { .. }));
    let _ = game.advance(Budget::unlimited());

    assert!(game.trace().diagnostics().any(|e| matches!(
        e,
        Event::SpellCompleted {
            resolved: false,
            ..
        }
    )));
    assert!(!game.trace().diagnostics().any(|e| matches!(
        e,
        Event::PriorityPassed {
            player: PlayerId(3)
        }
    )));
}
#[test]
fn mid_resolution_target_departure_keeps_captured_legality_but_skips_removed_object() {
    let mut game = Game::new(prepared(false));
    cast(&mut game);
    select(&mut game);
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        };
        respond(&mut game, selected_answer)
    };
    for _ in 0..4 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            respond(&mut game, selected_answer)
        };
    }
    let _ = game.advance(Budget::new(1));
    assert!(matches!(game.state.rules.frame, Frame::Resolve { .. }));
    depart(&mut game, 1);
    let _ = game.advance(Budget::new(1));

    let Frame::Resolve { frame } = &game.state.rules.frame else {
        panic!("expected instruction boundary")
    };
    assert!(matches!(
        frame.outcomes.as_slice(),
        [InstructionOutcome::ObjectNoLongerPresent { .. }]
    ));
    let _ = game.advance(Budget::unlimited());

    assert!(
        game.trace()
            .diagnostics()
            .any(|e| matches!(e, Event::SpellCompleted { resolved: true, .. }))
    );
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
fn physical_commander_designation_and_exact_history_survive_departure() {
    let mut game = Game::new(prepared(true));
    let id = CardId(3);
    let history = game.commander_ledger().history(id).unwrap().clone();
    assert_eq!(history.color_identity, vec![Color::W]);
    let before = observation(&game, 2).view.commanders;
    let mut ledger = game.commander_ledger().clone();
    ledger
        .record_cast(id, PlayerId(0), Zone::Hand { owner: PlayerId(0) })
        .unwrap();
    assert_eq!(ledger.tax(id, PlayerId(0)).unwrap(), Quantity::zero());
    for _ in 0..3 {
        ledger
            .record_cast(id, PlayerId(0), Zone::Command { owner: PlayerId(0) })
            .unwrap();
    }
    assert_eq!(ledger.tax(id, PlayerId(0)).unwrap(), Quantity::from(6));
    assert_eq!(ledger.tax(id, PlayerId(1)).unwrap(), Quantity::zero());
    assert!(
        ledger
            .record_cast(id, PlayerId(1), Zone::Command { owner: PlayerId(0) })
            .is_err()
    );
    ledger
        .record_damage(id, PlayerId(1), false, &Quantity::from(99))
        .unwrap();
    ledger
        .record_damage(id, PlayerId(1), true, &Quantity::from(20))
        .unwrap();
    assert!(ledger.combat_loss_candidates().is_empty());
    ledger
        .record_damage(id, PlayerId(1), true, &Quantity::from(1))
        .unwrap();
    assert_eq!(ledger.combat_loss_candidates(), vec![PlayerId(1)]);
    assert!(
        ledger
            .record_damage(id, PlayerId(1), true, &Quantity::from(-1))
            .is_err()
    );
    // Commander damage from different physical commanders is never combined.
    ledger.records.insert(
        CardId(99),
        CommanderHistory {
            owner: PlayerId(0),
            color_identity: vec![],
            command_casts: BTreeMap::new(),
            combat_damage: BTreeMap::new(),
        },
    );
    ledger
        .record_damage(id, PlayerId(2), true, &Quantity::from(11))
        .unwrap();
    ledger
        .record_damage(CardId(99), PlayerId(2), true, &Quantity::from(10))
        .unwrap();
    assert!(!ledger.combat_loss_candidates().contains(&PlayerId(2)));
    let commander = game.object_id(id).unwrap();
    game.move_object(commander, Zone::Exile).unwrap();
    assert_eq!(game.commander_ledger().history(id).unwrap(), &history);
    // Return to a reachable scenario before testing recovery of departure.
    game = Game::new(prepared(true));
    depart(&mut game, 0);
    assert!(game.object_id(id).is_none());
    assert_eq!(observation(&game, 2).view.commanders, before);
    assert!(
        Game::new(prepared(false))
            .commander_ledger()
            .history(CardId(2))
            .is_none()
    );
    let mut config = ScenarioConfig::commander_foundation();
    config.commanders.push(CardId(2));
    assert!(Prepared::admit(game.prepared.catalog.as_ref().clone(), config).is_err());
}

#[test]
fn departed_default_controller_is_safe_under_a_remaining_live_grant_until_it_ends() {
    let mut game = Game::new(prepared(false));
    let bear = game.object_id(CardId(2)).unwrap();
    game.state
        .rules
        .objects
        .get_mut(&CardId(2))
        .unwrap()
        .controller = PlayerId(3);
    game.force_control_grant(bear, PlayerId(3));
    game.concede(PlayerId(2)).unwrap();
    let _ = game.advance(Budget::new(1));
    assert_eq!(game.zone(bear), Some(Zone::Battlefield));
    assert_eq!(game.current(bear).unwrap().controller, PlayerId(3));
    game.concede(PlayerId(3)).unwrap();
    let _ = game.advance(Budget::new(1));
    assert_eq!(
        game.zone(game.object_id(CardId(2)).unwrap()),
        Some(Zone::Exile)
    );
}
#[test]
fn queued_departure_budget_partitions_and_accepted_input_cancellation_restore_identically() {
    let mut initial = Game::new(prepared(true));
    {
        let selected_answer = initial.next_test_decision().activate_mana(ObjectId {
            face: Default::default(),
            card: CardId(0),
            incarnation: 0,
        });
        respond(&mut initial, selected_answer)
    };
    // An already accepted action by the departing player is retained as input
    // history but never attempts to tap an object that has left the game.
    for player in [0, 2, 3] {
        initial.concede(PlayerId(player)).unwrap();
    }

    let mut expected = initial.fork();
    let _ = expected.advance(Budget::unlimited());
    for units in [1, 2, 3, u64::MAX] {
        let mut game = initial.fork();
        loop {
            let result = game.advance(Budget::new(units));

            match result {
                Advance::Finished {
                    winner: PlayerId(1),
                } => break,
                Advance::Suspended { .. } => {}
                other => panic!("unexpected departure outcome: {other:?}"),
            }
        }
        assert_eq!(game.state, expected.state);
        assert!(!game.trace().occurrences().any(|e| matches!(
            e,
            OccurrenceResult {
                proposed: ProposedEvent::Tap { .. },
                ..
            }
        )));
    }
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
