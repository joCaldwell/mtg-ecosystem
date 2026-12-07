use super::*;

fn game() -> Game {
    Game::new(FixtureCatalog::Base.admit(ScenarioConfig::combat_interactions()))
}
fn object(game: &Game, card: u32) -> ObjectId {
    game.object_id(CardId(card)).unwrap()
}
fn reach_attackers(game: &mut Game) {
    for _ in 0..32 {
        match game.advance(Budget::unlimited()) {
            Advance::AwaitingDecision(Decision {
                reason: Reason::Attackers,
                ..
            }) => return,
            Advance::AwaitingDecision(r) => game
                .respond(
                    r.player,
                    r.id,
                    Answer::Pick {
                        picks: vec![vec![0]],
                    },
                )
                .unwrap(),
            other => panic!("unexpected {other:?}"),
        }
    }
    panic!("no attackers")
}
fn answer(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(r) = game.advance(Budget::unlimited()) else {
        panic!("decision")
    };
    game.respond(r.player, r.id, response).unwrap();
    if finish {
        game.complete_test_mana();
    }
}
#[test]
fn simultaneous_all_player_loss_is_draw_without_intermediate_winner() {
    let mut g = game();
    for p in &mut g.state.rules.players {
        p.life = Quantity::zero();
    }
    g.stabilize().unwrap();
    assert_eq!(
        g.advance(Budget::new(0)),
        Advance::Suspended {
            required_minimum: 1
        }
    );
    assert_eq!(g.advance(Budget::new(1)), Advance::Draw);
    assert!(g.live_players().is_empty());
    assert!(
        !g.trace()
            .diagnostics()
            .any(|e| matches!(e, Event::GameWon { .. }))
    );
    assert_eq!(
        g.trace()
            .diagnostics()
            .filter(|e| matches!(e, Event::GameDrawn))
            .count(),
        1
    );
}
#[test]
fn empty_library_requires_attempt_and_loss_preserves_surviving_turn_order() {
    let mut g = game();
    g.stabilize().unwrap();
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
    g.commit(
        ProposedEvent::DrawAttempt {
            player: PlayerId(1),
        },
        BatchCause::DrawStep {
            player: PlayerId(1),
        },
    )
    .unwrap();
    g.stabilize().unwrap();
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(_)
    ));
    assert_eq!(
        g.live_players(),
        vec![PlayerId(0), PlayerId(2), PlayerId(3)]
    );
    assert!(g.trace().batches().any(|batch| {
        batch
            .player_losses()
            .eq([(PlayerId(1), PlayerLossReason::FailedDraw)])
    }));
}
#[test]
fn zero_toughness_and_lethal_damage_are_distinct_typed_state_based_moves() {
    let mut g = game();
    Arc::make_mut(&mut Arc::make_mut(&mut g.prepared).catalog)
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == BEARS)
        .unwrap()
        .characteristics
        .toughness = Some(Quantity::zero());
    g.stabilize().unwrap();
    g.advance(Budget::unlimited());
    assert_eq!(
        g.trace()
            .occurrences()
            .filter(|e| matches!(
                e,
                OccurrenceResult {
                    actual: EventFacts {
                        creature_loss: Some(CreatureLossReason::ZeroToughness),
                        ..
                    },
                    ..
                }
            ))
            .count(),
        6
    );
    assert!(!g.trace().occurrences().any(|e| matches!(
        e,
        OccurrenceResult {
            actual: EventFacts {
                creature_loss: Some(CreatureLossReason::LethalDamage),
                ..
            },
            ..
        }
    )));
}
#[test]
fn damage_aggregate_sums_shared_recipients_and_preserves_pre_state_facts() {
    let mut g = game();
    let a = object(&g, 0);
    let b = object(&g, 3);
    let c = object(&g, 4);
    for blocker in [b, c] {
        g.state
            .rules
            .objects
            .get_mut(&blocker.card)
            .unwrap()
            .counters = vec![CounterStack {
            kind: mtg_contracts::kir::CounterKind::MinusOneMinusOne,
            count: 1.into(),
            timestamp: 1,
        }];
    }
    let batch = g
        .commit_combat_damage(vec![
            DamageOccurrence {
                source: b,
                controller: PlayerId(1),
                recipient: DamageRecipient::Permanent { object: a },
                amount: 1.into(),
            },
            DamageOccurrence {
                source: c,
                controller: PlayerId(1),
                recipient: DamageRecipient::Permanent { object: a },
                amount: 1.into(),
            },
            DamageOccurrence {
                source: a,
                controller: PlayerId(0),
                recipient: DamageRecipient::Permanent { object: b },
                amount: 2.into(),
            },
        ])
        .unwrap();
    assert_eq!(g.current(a).unwrap().marked_damage, Quantity::from(2));
    assert_eq!(
        g.characteristics(a).unwrap().toughness,
        Some(Quantity::from(2))
    );
    assert!(
        batch
            .before
            .objects
            .iter()
            .all(|o| o.marked_damage == Quantity::zero())
    );
    assert!(
        matches!(batch.result(&[]),Some(EventFacts { damage: Some(DamageSettlement { results, .. }), .. }) if results.len()==2)
    );
    g.stabilize().unwrap();
    g.advance(Budget::new(1));
    assert_eq!(
        g.zone(object(&g, 0)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(
        g.zone(object(&g, 3)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
}
#[test]
fn overlapping_clear_damage_composition_and_invalid_aggregate_roll_back_atomically() {
    let mut g = game();
    let a = object(&g, 0);
    let b = object(&g, 3);
    g.prepare_combat_damage(vec![DamageOccurrence {
        source: a,
        controller: PlayerId(0),
        recipient: DamageRecipient::Permanent { object: b },
        amount: 2.into(),
    }])
    .unwrap();
    let damage = ProposedEvent::Damage {
        group: Box::new(g.pending_damage().unwrap().clone()),
    };
    let before = g.snapshot().unwrap();
    assert!(
        g.commit_batch(
            BatchCause::Combat,
            EventGroup::Simultaneous {
                occurrences: vec![
                    ProposedEvent::ClearDamage {
                        objects: vec![b],
                        marked: true
                    },
                    damage.clone()
                ]
            }
        )
        .is_err()
    );
    assert_eq!(g.snapshot().unwrap(), before);
    assert!(
        g.commit_batch(
            BatchCause::Combat,
            EventGroup::Ordered {
                children: vec![
                    EventGroup::Occurrence {
                        proposed: damage.clone()
                    },
                    EventGroup::Occurrence { proposed: damage },
                ]
            }
        )
        .is_err()
    );
    assert_eq!(g.snapshot().unwrap(), before);
    let Frame::SettleBatch { batch } = &mut g.state.rules.frame else {
        panic!("missing transaction")
    };
    batch.damage_mut().unwrap().entries[0].controller = PlayerId(3);
    let before = g.snapshot().unwrap();
    assert!(g.commit_prepared_damage().is_err());
    assert_eq!(g.snapshot().unwrap(), before);
}
#[test]
fn cleanup_sba_exception_grants_priority_then_repeats_cleanup_and_clears_damage() {
    let mut g = game();
    g.state.rules.turn.step = TurnStep::Cleanup;
    g.state.rules.frame = Frame::CleanupClear;
    g.state.rules.players[1].life = Quantity::zero();
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .marked_damage = Quantity::from(1);
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::Priority,
            ..
        })
    ));
    assert!(g.state.rules.cleanup_repeat);
    assert_eq!(
        g.state.rules.objects[&CardId(0)].marked_damage,
        Quantity::zero()
    );
    for _ in 0..3 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            answer(&mut g, selected_answer)
        };
    }
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(2),
            reason: Reason::Priority,
            ..
        })
    ));
    assert_eq!(g.state.rules.turn.number, 2);
    assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
    assert_eq!(
        g.trace()
            .occurrences()
            .filter(|e| matches!(
                e,
                OccurrenceResult {
                    proposed: ProposedEvent::CleanupEffects,
                    ..
                }
            ))
            .count(),
        2
    );
}
#[test]
fn control_change_and_reentry_reset_readiness_even_before_untap_processing() {
    let mut g = game();
    let a = object(&g, 0);
    g.force_control_grant(a, PlayerId(1));
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .controller = PlayerId(1);
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .attack_ready = true;
    g.apply_departure(PlayerId(1)).unwrap();
    assert_eq!(g.current(a).unwrap().controller, PlayerId(0));
    assert!(!g.current(a).unwrap().attack_ready);
    let moved = g.move_object(a, Zone::Hand { owner: PlayerId(0) }).unwrap();
    let entered = g.move_object(moved.successor, Zone::Battlefield).unwrap();
    assert!(!g.current(entered.successor).unwrap().attack_ready);
    g.state.rules.turn.step = TurnStep::Cleanup;
    g.state.rules.turn_owner = PlayerId(3);
    g.state.rules.frame = Frame::Transition;
    g.transition_turn_step().unwrap();
    assert!(g.current(entered.successor).unwrap().attack_ready);
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .attack_ready = false;
    g.enter_turn_step().unwrap();
    assert!(!g.current(entered.successor).unwrap().attack_ready);
}
#[test]
fn zero_power_has_no_positive_damage_occurrence_and_empty_attack_skips_damage() {
    let mut g = game();
    reach_attackers(&mut g);
    {
        let selected_answer = g.next_test_decision().attack(vec![]);
        answer(&mut g, selected_answer)
    };
    for _ in 0..4 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            answer(&mut g, selected_answer)
        };
    }
    g.advance(Budget::unlimited());
    assert_eq!(g.turn().step, TurnStep::EndCombat);
    assert!(!g.trace().occurrences().any(|e| matches!(
        e,
        OccurrenceResult {
            actual: EventFacts {
                damage: Some(DamageSettlement { .. }),
                ..
            },
            ..
        }
    )));
    let mut g = game();
    Arc::make_mut(&mut Arc::make_mut(&mut g.prepared).catalog)
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == BEARS)
        .unwrap()
        .characteristics
        .power = Some(Quantity::zero());
    let a = object(&g, 0);
    g.state.rules.combat = vec![Attacker {
        planeswalker: None,
        defender_removed: false,
        attacker: a,
        defender: PlayerId(1),
        blocked: false,
        blockers: vec![],
    }];
    g.state.rules.frame = Frame::Damage;
    g.advance(Budget::unlimited());
    assert_eq!(g.state.rules.players[1].life, Quantity::from(2));
    assert!(!g.trace().occurrences().any(|e| matches!(
        e,
        OccurrenceResult {
            actual: EventFacts {
                damage: Some(DamageSettlement { .. }),
                ..
            },
            ..
        }
    )));
}
#[test]
fn nonactive_priority_mana_and_cast_completion_retain_priority_through_stabilization() {
    let mut g = game();
    g.state.rules.priority = PlayerId(3);
    g.refresh_visibility().unwrap();
    let mana = object(&g, 6);
    {
        let selected_answer = g.next_test_decision().activate_mana(mana);
        answer(&mut g, selected_answer)
    };
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(3),
            reason: Reason::Priority,
            ..
        })
    ));
    {
        let selected_answer = g.next_test_decision().cast(CardId(7));
        answer(&mut g, selected_answer)
    };
    let target = object(&g, 0);
    {
        let selected_answer = g.next_test_decision().targets(vec![target]);
        answer(&mut g, selected_answer)
    };
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        };
        answer(&mut g, selected_answer)
    };
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(3),
            reason: Reason::Priority,
            ..
        })
    ));
}
#[test]
fn simultaneous_losers_remove_all_owned_objects_before_control_restoration() {
    let mut g = game();
    let survivor = object(&g, 0);
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .controller = PlayerId(1);
    g.force_control_grant(survivor, PlayerId(1));
    g.force_control_grant(survivor, PlayerId(2));
    g.state.rules.players[1].life = Quantity::zero();
    g.state.rules.players[2].life = Quantity::zero();
    g.stabilize().unwrap();
    g.advance(Budget::new(1));
    assert_eq!(g.current(survivor).unwrap().controller, PlayerId(0));
    assert!(!g.trace().diagnostics().any(|e| matches!(
        e,
        Event::ControlChanged {
            controller: PlayerId(2),
            ..
        }
    )));
    let last_removed = g
        .trace()
        .records
        .iter()
        .rposition(|record| {
            matches!(
                &record.record,
                EvidenceRecord::Batch { batch } if batch.occurrences.iter().any(|occurrence|
                    matches!(occurrence.proposed, ProposedEvent::LeaveGame { .. })
                )
            )
        })
        .unwrap();
    let first_control = g
        .trace().records.iter()
        .position(|record| matches!(
            &record.record,
            EvidenceRecord::Event { event } if matches!(event.as_ref(), Event::ControlChanged { .. })
        ))
        .unwrap();
    assert!(last_removed < first_control);
}

#[test]
fn last_unpassed_departure_during_stabilization_advances_without_redundant_pass() {
    let mut g = game();
    {
        let selected_answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        answer(&mut g, selected_answer)
    };
    {
        let selected_answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        answer(&mut g, selected_answer)
    };
    {
        let selected_answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        answer(&mut g, selected_answer)
    };
    assert_eq!(
        g.advance(Budget::new(1)),
        Advance::Suspended {
            required_minimum: 1
        }
    );
    assert!(matches!(g.state.rules.frame, Frame::Stabilize { .. }));
    g.concede(PlayerId(3)).unwrap();
    assert_eq!(
        g.advance(Budget::new(1)),
        Advance::Suspended {
            required_minimum: 1
        }
    );
    let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    assert_eq!(restored.state, g.state);
    let Advance::AwaitingDecision(Decision {
        player: PlayerId(0),
        reason: Reason::Priority,
        ..
    }) = g.advance(Budget::unlimited())
    else {
        panic!("expected next step priority")
    };
    assert_eq!(g.turn().step, TurnStep::BeginningCombat);
    assert!(g.state.rules.passes.is_empty());
}

#[test]
fn oversized_public_declarations_reject_before_handle_conversion() {
    let mut g = game();
    reach_attackers(&mut g);
    let QueryResult::Complete(QueryValue::Decision(Some(
        found @ Decision {
            reason: Reason::Attackers,
            ..
        },
    ))) = g.player_decision_for(PlayerId(0), Budget::unlimited())
    else {
        panic!("request")
    };
    let token = found.id.clone();
    let candidates = found.subjects();
    let before = g.state_digest().unwrap();
    let oversized = g.next_test_viewer_decision().attack(vec![
        (candidates[0].clone(), PlayerId(1));
        g.state.rules.objects.len() + 1
    ]);
    assert!(matches!(
        g.check_player_response(PlayerId(0), token, oversized, Budget::unlimited()),
        QueryResult::Rejected(QueryRejection::InvalidResponse)
    ));
    assert_eq!(g.state_digest().unwrap(), before);
}

#[test]
fn turn_start_consumes_control_history_facts_and_rejects_simultaneous_object_writes() {
    let mut g = game();
    g.state.rules.turn.step = TurnStep::Cleanup;
    g.state.rules.turn_owner = PlayerId(3);
    g.state.rules.frame = Frame::Transition;
    let a = object(&g, 0);
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .attack_ready = false;
    let (next, owner) = g.next_turn_state().unwrap();
    let before = g.snapshot().unwrap();
    assert!(
        g.commit_batch(
            BatchCause::TurnProgression,
            EventGroup::Simultaneous {
                occurrences: vec![
                    ProposedEvent::TurnTransition {
                        next: next.clone(),
                        owner
                    },
                    ProposedEvent::Tap { object: a }
                ]
            }
        )
        .is_err()
    );
    assert_eq!(g.snapshot().unwrap(), before);
    let batch = g
        .commit_batch(
            BatchCause::TurnProgression,
            EventGroup::Occurrence {
                proposed: ProposedEvent::TurnTransition { next, owner },
            },
        )
        .unwrap();
    assert!(
        !batch
            .before
            .objects
            .iter()
            .find(|o| o.object == a)
            .unwrap()
            .attack_ready
    );
    assert!(g.current(a).unwrap().attack_ready);
}

#[test]
fn hidden_library_order_and_opponent_hand_do_not_change_public_projection() {
    let prepared = FixtureCatalog::Base.admit(ScenarioConfig::combat_game());
    let left = Game::new(prepared);
    let mut right = left.fork();
    right
        .state
        .rules
        .libraries
        .get_mut(&PlayerId(0))
        .unwrap()
        .reverse();
    let a = right.state.rules.cards[&CardId(18)].oracle_id.clone();
    let b = right.state.rules.cards[&CardId(19)].oracle_id.clone();
    Arc::make_mut(&mut right.state.rules.cards)
        .get_mut(&CardId(18))
        .unwrap()
        .oracle_id = b;
    Arc::make_mut(&mut right.state.rules.cards)
        .get_mut(&CardId(19))
        .unwrap()
        .oracle_id = a;
    right.refresh_visibility().unwrap();
    let QueryResult::Complete(QueryValue::Observation(a)) =
        left.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation")
    };
    let QueryResult::Complete(QueryValue::Observation(b)) =
        right.observe(PlayerId(0), Budget::unlimited())
    else {
        panic!("observation")
    };
    assert_eq!(a, b);
}

#[test]
fn committed_player_losses_cannot_depart_a_player_twice() {
    let mut g = game();
    let player = PlayerId(1);
    g.state.rules.players[player.0 as usize].failed_draw = true;
    let life = g.state.rules.players[player.0 as usize].life.clone();
    let batch = g
        .commit_batch(
            BatchCause::StateBased,
            EventGroup::Simultaneous {
                occurrences: vec![ProposedEvent::Lose {
                    player,
                    reason: PlayerLossReason::FailedDraw,
                }],
            },
        )
        .unwrap();
    assert!(!g.finish_committed_player_losses(&batch).unwrap());
    assert_eq!(
        g.state.rules.players[player.0 as usize]
            .last_known
            .as_ref()
            .unwrap()
            .life,
        life
    );
    let event_count = g.trace().records.len();
    assert!(g.finish_committed_player_losses(&batch).is_err());
    assert_eq!(g.trace().records.len(), event_count);
}

fn assert_hidden_prefix_parity(
    destination: Zone,
    event: impl Fn(PlayerId, Vec<ObjectId>) -> EventGroup,
) {
    let owner = PlayerId(0);
    let catalog = FixtureCatalog::Match.get();
    let board = |names: [&str; 3]| {
        Game::new(
            Board::new(catalog.clone(), "unordered-hidden-prefix")
                .library_card(names[0], 0)
                .library_card(names[1], 0)
                .library_card(names[2], 0)
                .empty_libraries()
                .prepare(),
        )
    };
    for swap_ids in [false, true] {
        let mut left = board(["Forest", "Island", "Grizzly Bears"]);
        let mut right = if swap_ids {
            board(["Island", "Forest", "Grizzly Bears"])
        } else {
            let mut game = left.fork();
            game.state
                .rules
                .libraries
                .get_mut(&owner)
                .unwrap()
                .swap(0, 1);
            game.refresh_visibility().unwrap();
            game
        };
        for seat in (0..4).map(PlayerId) {
            assert_eq!(
                crate::support::observe(&left, seat),
                crate::support::observe(&right, seat)
            );
        }
        for game in [&mut left, &mut right] {
            let cards = game.library_prefix(owner, &2.into()).unwrap();
            let batch = game
                .commit_batch(BatchCause::Fixture, event(owner, cards))
                .unwrap();
            let count = batch
                .occurrences
                .iter()
                .map(|row| usize::from(row.actual.movement.is_some()) + row.actual.movements.len())
                .sum::<usize>();
            assert_eq!(count, 2);
            assert_eq!(game.state.rules.libraries[&owner].len(), 1);
            game.refresh_visibility().unwrap();
        }
        for seat in (0..4).map(PlayerId) {
            let a = crate::support::observe(&left, seat);
            let b = crate::support::observe(&right, seat);
            let mut names = a
                .view
                .objects
                .iter()
                .filter(|row| row.zone == destination)
                .map(|row| row.names.as_ref().unwrap()[0].as_str())
                .collect::<Vec<_>>();
            names.sort_unstable();
            assert_eq!(names, ["Forest", "Island"]);
            let pile = &a.view.players[0].graveyard;
            if matches!(destination, Zone::Graveyard { .. }) {
                let handles_in_order = a
                    .view
                    .objects
                    .iter()
                    .filter(|row| row.zone == destination)
                    .map(|row| row.handle.clone())
                    .collect::<Vec<_>>();
                assert_eq!(*pile, handles_in_order);
            } else {
                assert!(pile.is_empty());
            }
            assert_eq!(
                serde_json::to_vec(&a).unwrap(),
                serde_json::to_vec(&b).unwrap()
            );
        }
    }
}

#[test]
fn sdk_3_mill_keeps_hidden_prefix_order_private() {
    assert_hidden_prefix_parity(Zone::Graveyard { owner: PlayerId(0) }, |player, cards| {
        EventGroup::Occurrence {
            proposed: ProposedEvent::Mill {
                player,
                count: 2.into(),
                cards,
            },
        }
    });
}

#[test]
fn sdk_3_graveyard_keeps_earlier_waves_and_removes_only_exact_departures() {
    let owner = PlayerId(0);
    let graveyard = Zone::Graveyard { owner };
    let mut game = Game::new(
        Board::new(FixtureCatalog::Match.get().clone(), "graveyard-waves")
            .card("Forest", 0, 0, graveyard)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .empty_libraries()
            .prepare(),
    );
    let forest = object(&game, 0);
    let mill_one = |game: &mut Game| {
        let count = 1.into();
        let cards = game.library_prefix(owner, &count).unwrap();
        game.commit(
            ProposedEvent::Mill {
                player: owner,
                count,
                cards,
            },
            BatchCause::Fixture,
        )
        .unwrap();
    };
    mill_one(&mut game);
    let first = *game.state.rules.graveyards[0].last().unwrap();
    mill_one(&mut game);
    let second = *game.state.rules.graveyards[0].last().unwrap();
    assert_eq!(game.state.rules.graveyards[0], [forest, first, second]);
    let move_to = |game: &mut Game, object, destination| {
        game.commit(
            ProposedEvent::Move {
                object,
                destination,
            },
            BatchCause::Fixture,
        )
        .unwrap();
    };
    move_to(&mut game, first, Zone::Hand { owner });
    assert_eq!(game.state.rules.graveyards[0], [forest, second]);
    let in_hand = game.object_id(first.card).unwrap();
    move_to(&mut game, in_hand, graveyard);
    let returned = game.object_id(first.card).unwrap();
    assert_ne!(returned, first);
    assert_eq!(game.state.rules.graveyards[0], [forest, second, returned]);
}

#[test]
fn sdk_3_partition_keeps_hidden_prefix_order_private() {
    assert_hidden_prefix_parity(Zone::Graveyard { owner: PlayerId(0) }, |player, cards| {
        EventGroup::Occurrence {
            proposed: ProposedEvent::PartitionLibraryTop {
                player,
                looked: cards.clone(),
                top: vec![],
                selected: cards,
                destination: mtg_contracts::kir::LibraryPartitionDestination::Graveyard,
            },
        }
    });
}

#[test]
fn sdk_3_exile_keeps_hidden_prefix_order_private() {
    assert_hidden_prefix_parity(Zone::Exile, |_, cards| EventGroup::Simultaneous {
        occurrences: cards
            .into_iter()
            .map(|object| ProposedEvent::Move {
                object,
                destination: Zone::Exile,
            })
            .collect(),
    });
}

#[test]
fn unordered_hidden_entries_keep_trigger_positions_and_labels_private() {
    let catalog = FixtureCatalog::Match.get();
    let game = |names: [&str; 2]| {
        Game::new(
            Board::new(catalog.clone(), "unordered-hidden-entry")
                .library_card(names[0], 0)
                .library_card(names[1], 0)
                .library_card("Forest", 0)
                .empty_libraries()
                .prepare(),
        )
    };
    assert_hidden_entry_trigger_parity(
        game(["Elvish Visionary", "Essence Warden"]),
        game(["Essence Warden", "Elvish Visionary"]),
        2,
    );
}

#[test]
fn unordered_hidden_entries_keep_existing_observer_trigger_positions_private() {
    let owner = PlayerId(0);
    let catalog = FixtureCatalog::Match.get();
    // The copies have IDs 0 and 1 in the left game and 0 and 3 in the
    // right. The Warden is ID 2 in both games and already public.
    let left = Game::new(
        Board::new(catalog.clone(), "unordered-hidden-entry-existing-observer")
            .library_card("Elvish Visionary", 0)
            .library_card("Elvish Visionary", 0)
            .card("Essence Warden", 0, 0, Zone::Battlefield)
            .library_card("Forest", 0)
            .empty_libraries()
            .prepare(),
    );
    let mut right = Game::new(
        Board::new(catalog.clone(), "unordered-hidden-entry-existing-observer")
            .library_card("Elvish Visionary", 0)
            .library_card("Forest", 0)
            .card("Essence Warden", 0, 0, Zone::Battlefield)
            .library_card("Elvish Visionary", 0)
            .empty_libraries()
            .prepare(),
    );
    // Keep the order of card identities the same while changing which
    // physical copy enters. Both libraries are hidden to every seat.
    let left_library = &left.state.rules.libraries[&owner];
    let right_library = right.state.rules.libraries.get_mut(&owner).unwrap();
    *right_library = left_library
        .iter()
        .map(|card| match card.0 {
            1 => CardId(3),
            3 => CardId(1),
            _ => *card,
        })
        .collect();
    right.refresh_visibility().unwrap();
    assert_hidden_entry_trigger_parity(left, right, 4);
}

fn assert_hidden_entry_trigger_parity(mut left: Game, mut right: Game, count: usize) {
    let owner = PlayerId(0);
    let compare = |left: &Game, right: &Game| {
        for seat in (0..4).map(PlayerId) {
            assert_eq!(
                crate::support::observe(left, seat),
                crate::support::observe(right, seat)
            );
        }
    };
    compare(&left, &right);
    for game in [&mut left, &mut right] {
        let cards = game.library_prefix(owner, &2.into()).unwrap();
        let batch = game
            .commit_batch(
                BatchCause::Fixture,
                EventGroup::Simultaneous {
                    occurrences: cards
                        .into_iter()
                        .map(|object| ProposedEvent::Move {
                            object,
                            destination: Zone::Battlefield,
                        })
                        .collect(),
                },
            )
            .unwrap();
        assert_eq!(
            batch
                .occurrences
                .iter()
                .filter(|row| row.actual.movement.is_some())
                .count(),
            2
        );
        game.stabilize().unwrap();
    }
    let mut ordered = false;
    for _ in 0..100 {
        let a = left.advance(Budget::new(1));
        let b = right.advance(Budget::new(1));
        compare(&left, &right);
        match (a, b) {
            (Advance::Suspended { .. }, Advance::Suspended { .. }) => {}
            (Advance::AwaitingDecision(a), Advance::AwaitingDecision(b))
                if a.reason == Reason::OrderTriggers && b.reason == Reason::OrderTriggers =>
            {
                assert!(!ordered);
                for (game, decision) in [(&mut left, a), (&mut right, b)] {
                    assert_eq!(decision.candidates.len(), count);
                    game.respond(
                        owner,
                        decision.id,
                        Answer::Order {
                            order: (0..count).rev().map(|index| index as u32).collect(),
                        },
                    )
                    .unwrap();
                }
                ordered = true;
            }
            (Advance::AwaitingDecision(a), Advance::AwaitingDecision(b))
                if a.reason == Reason::Priority && b.reason == Reason::Priority =>
            {
                assert!(ordered);
                assert_eq!(
                    crate::support::observe(&left, owner).view.stack.len(),
                    count
                );
                return;
            }
            (a, b) => panic!("trigger placement diverged: {a:?} / {b:?}"),
        }
    }
    panic!("no priority after ordering triggers");
}

#[test]
fn mill_keeps_the_known_top_and_hides_the_rest_of_a_shared_wave() {
    let owner = PlayerId(0);
    let other_owner = PlayerId(1);
    let informed = PlayerId(2);
    let catalog = FixtureCatalog::Match.get();
    let mut left = Game::new(
        Board::new(catalog.clone(), "partly-known-mill")
            .library_card("Forest", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .library_card("Swamp", 1)
            .empty_libraries()
            .prepare(),
    );
    let top = left.library_prefix(owner, &1.into()).unwrap()[0];
    left.state.knowledge.visibility[informed.0 as usize]
        .looked_library
        .insert(top);
    left.refresh_visibility().unwrap();
    let mut right = left.fork();
    right
        .state
        .rules
        .libraries
        .get_mut(&owner)
        .unwrap()
        .swap(1, 2);
    right.refresh_visibility().unwrap();
    let compare = |left: &Game, right: &Game| {
        for seat in (0..4).map(PlayerId) {
            assert_eq!(
                crate::support::observe(left, seat),
                crate::support::observe(right, seat)
            );
        }
    };
    compare(&left, &right);
    let prior = crate::support::observe(&left, informed);
    assert_eq!(prior.view.known_library_positions.len(), 1);
    assert_eq!(prior.view.known_library_positions[0].position, 1);
    assert!(
        crate::support::observe(&left, owner)
            .view
            .known_library_positions
            .is_empty()
    );
    for game in [&mut left, &mut right] {
        let occurrences = [(owner, 3), (other_owner, 1)]
            .map(|(player, count)| ProposedEvent::Mill {
                player,
                count: count.into(),
                cards: game.library_prefix(player, &count.into()).unwrap(),
            })
            .into();
        let batch = game
            .commit_batch(
                BatchCause::Fixture,
                EventGroup::Simultaneous { occurrences },
            )
            .unwrap();
        assert_eq!(batch.occurrences[0].actual.movements.len(), 3);
        assert_eq!(batch.occurrences[1].actual.movements.len(), 1);
        game.refresh_visibility().unwrap();
        assert!(
            crate::support::observe(game, informed)
                .view
                .known_library_positions
                .is_empty()
        );
    }
    compare(&left, &right);
    for seat in (0..4).map(PlayerId) {
        let view = crate::support::observe(&left, seat).view;
        assert_eq!(view.players[0].graveyard.len(), 3);
        assert_eq!(view.players[1].graveyard.len(), 1);
        assert!(view.players[2..].iter().all(|row| row.graveyard.is_empty()));
    }
}

#[test]
fn identical_copies_stay_interchangeable_after_a_public_copy_is_concealed() {
    let owner = PlayerId(0);
    let viewer = PlayerId(1);
    let library = Zone::Library { owner };
    let graveyard = Zone::Graveyard { owner };
    let mut left = Game::new(
        Board::new(
            FixtureCatalog::Match.get().clone(),
            "milled-identical-copies",
        )
        .seed([21; 32])
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Forest", 0)
        .empty_libraries()
        .prepare(),
    );
    let revealed = object(&left, 0);
    let old_handle = left.handle_for(viewer, revealed).unwrap();
    left.commit(
        ProposedEvent::Move {
            object: revealed,
            destination: library,
        },
        BatchCause::Fixture,
    )
    .unwrap();
    left.commit(
        ProposedEvent::ShuffleLibrary { player: owner },
        BatchCause::Fixture,
    )
    .unwrap();
    left.refresh_visibility().unwrap();
    assert!(left.resolve_handle(viewer, &old_handle).is_err());
    let mut right = left.fork();
    let reverse = |game: &mut Game| {
        game.state
            .rules
            .libraries
            .get_mut(&owner)
            .unwrap()
            .reverse()
    };
    let compare = |left: &Game, right: &Game| {
        for seat in (0..4).map(PlayerId) {
            assert_eq!(
                crate::support::observe(left, seat),
                crate::support::observe(right, seat)
            );
        }
    };
    for _ in 0..2 {
        reverse(&mut right);
        compare(&left, &right);
        let mut picked = Vec::new();
        for game in [&mut left, &mut right] {
            let cards = game.library_prefix(owner, &2.into()).unwrap();
            game.commit(
                ProposedEvent::Mill {
                    player: owner,
                    count: 2.into(),
                    cards,
                },
                BatchCause::Fixture,
            )
            .unwrap();
            game.refresh_visibility().unwrap();
            let observed = crate::support::observe(game, viewer);
            let pile = &observed.view.players[0].graveyard;
            assert_eq!(pile.len(), 2);
            let selected = pile.last().unwrap().clone();
            let id = game.resolve_handle(viewer, &selected).unwrap();
            assert_eq!(game.zone(id), Some(graveyard));
            picked.push((selected, id));
        }
        compare(&left, &right);
        assert_eq!(picked[0].0, picked[1].0);
        assert_ne!(picked[0].1.card, picked[1].1.card);
        for (game, (_, selected)) in [&mut left, &mut right].into_iter().zip(picked) {
            game.commit(
                ProposedEvent::Move {
                    object: selected,
                    destination: Zone::Exile,
                },
                BatchCause::Fixture,
            )
            .unwrap();
            game.refresh_visibility().unwrap();
        }
        compare(&left, &right);
        for game in [&mut left, &mut right] {
            for card in [0, 1] {
                game.commit(
                    ProposedEvent::Move {
                        object: object(game, card),
                        destination: library,
                    },
                    BatchCause::Fixture,
                )
                .unwrap();
            }
            game.commit(
                ProposedEvent::ShuffleLibrary { player: owner },
                BatchCause::Fixture,
            )
            .unwrap();
            game.refresh_visibility().unwrap();
        }
    }
}

#[test]
fn cleanup_discards_publish_the_same_set_across_private_orders() {
    use crate::support::{observe, submit};

    let owner = PlayerId(0);
    let seats = [PlayerId(1), PlayerId(2), PlayerId(3)];
    let [mut left, mut right] =
        [["Grizzly Bears", "Island"], ["Island", "Grizzly Bears"]].map(|hand| {
            let mut board = Board::new(FixtureCatalog::Match.get().clone(), "paired-cleanup")
                .step(TurnStep::End)
                .library_card("Forest", 1);
            for name in hand.into_iter().chain(["Forest"; 7]) {
                board = board.permanent_or_hand(name, 0, 0, true);
            }
            let mut game = Game::new(board.empty_libraries().prepare());
            for _ in 0..4 {
                Driver::pass(&mut game);
            }
            let discard = Driver::request(&mut game, 1);
            assert_eq!((discard.reason, discard.player), (Reason::Discard, owner));
            game
        });
    let compare = |left: &Game, right: &Game| {
        for seat in seats {
            assert_eq!(observe(left, seat), observe(right, seat));
        }
    };
    compare(&left, &right);
    for (game, reverse) in [(&mut left, false), (&mut right, true)] {
        let view = observe(game, owner);
        let mut picks = ["Grizzly Bears", "Island"].map(|name| {
            view.view
                .objects
                .iter()
                .find(|row| {
                    row.zone == (Zone::Hand { owner })
                        && row
                            .names
                            .as_ref()
                            .is_some_and(|names| names.iter().any(|n| n == name))
                })
                .unwrap()
                .handle
                .clone()
        });
        if reverse {
            picks.reverse();
        }
        submit(game, view.decision.unwrap().pick_objects(picks.into()));
    }
    let mut finished = false;
    for _ in 0..100 {
        let a = left.advance(Budget::new(1));
        let b = right.advance(Budget::new(1));
        compare(&left, &right);
        match (a, b) {
            (Advance::AwaitingDecision(_), Advance::AwaitingDecision(_)) => {
                finished = true;
                break;
            }
            (Advance::Suspended { .. }, Advance::Suspended { .. }) => {}
            (a, b) => panic!("cleanup diverged: {a:?} / {b:?}"),
        }
    }
    assert!(finished, "cleanup did not reach the next decision");
    let view = observe(&left, seats[0]);
    let graveyard = view
        .view
        .objects
        .iter()
        .filter(|row| row.zone == (Zone::Graveyard { owner }));
    assert_eq!(graveyard.count(), 2);
    for game in [&left, &right] {
        mtg_core::testkit::assert_recoverable(game.into());
    }
}
