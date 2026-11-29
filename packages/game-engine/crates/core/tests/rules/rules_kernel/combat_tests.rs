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
            to_command: false,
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
    let transaction = g.damage_transaction().unwrap().id;
    let damage = ProposedEvent::CommitDamage { transaction };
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
                    EventGroup::Occurrence { proposed: damage },
                    EventGroup::Occurrence {
                        proposed: ProposedEvent::CommitDamage {
                            transaction: DamageTransactionId(transaction.0 + 1)
                        }
                    }
                ]
            }
        )
        .is_err()
    );
    assert_eq!(g.snapshot().unwrap(), before);
    let Frame::DamageEffects { transaction } = &mut g.state.rules.frame else {
        panic!("missing transaction")
    };
    transaction.entries[0].controller = PlayerId(3);
    let transaction = transaction.id;
    let before = g.snapshot().unwrap();
    assert!(
        g.commit(
            ProposedEvent::CommitDamage { transaction },
            BatchCause::Combat
        )
        .is_err()
    );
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
    let control_time_0 = g.state.rules.timestamps.test_allocate();
    g.state.rules.control_effects.push(ControlEffect {
        id: 0,
        timestamp: control_time_0,
        object: a,
        controller: PlayerId(1),
        source: ControlSource::Persistent,
    });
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
    let owned = object(&g, 3);
    let survivor = object(&g, 0);
    g.state
        .rules
        .objects
        .get_mut(&CardId(0))
        .unwrap()
        .controller = PlayerId(1);
    let control_time_0 = g.state.rules.timestamps.test_allocate();
    let control_time_1 = g.state.rules.timestamps.test_allocate();
    g.state.rules.control_effects = vec![
        ControlEffect {
            id: 0,
            timestamp: control_time_0,
            object: survivor,
            controller: PlayerId(1),
            source: ControlSource::Static { object: owned },
        },
        ControlEffect {
            id: 1,
            timestamp: control_time_1,
            object: survivor,
            controller: PlayerId(2),
            source: ControlSource::Persistent,
        },
    ];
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
            EvidenceRecord::Event { event } if matches!(event.as_ref(), Event::ControlEffectEnded { .. })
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
