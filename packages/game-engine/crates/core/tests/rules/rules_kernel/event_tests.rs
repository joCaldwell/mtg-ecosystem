use super::*;
fn leaf(proposed: ProposedEvent) -> EventGroup {
    EventGroup::Occurrence { proposed }
}
fn land() -> ObjectId {
    ObjectId {
        face: Default::default(),
        card: CardId(0),
        incarnation: 0,
    }
}
fn mana(amount: i64) -> ProposedEvent {
    ProposedEvent::AddMana {
        player: PlayerId(0),
        source: land(),
        buckets: vec![ManaBucket {
            color: Color::U,
            amount: Quantity::from(amount),
            restriction: None,
        }],
        activation: None,
    }
}
fn batches(game: &Game) -> Vec<&CommittedBatch> {
    game.trace().batches().collect()
}
fn observe(game: &Game) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) =
        game.observe(PlayerId(1), Budget::unlimited())
    else {
        panic!()
    };
    o
}
#[test]
fn ordered_occurrences_capture_actual_prior_changes_and_nested_lineage() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let receipt = game
        .commit_batch(
            BatchCause::Fixture,
            EventGroup::Ordered {
                children: vec![
                    leaf(ProposedEvent::Tap { object: land() }),
                    EventGroup::Ordered {
                        children: vec![leaf(mana(1))],
                    },
                ],
            },
        )
        .unwrap();
    assert!(!receipt.before.objects[0].tapped);
    assert!(!receipt.occurrences[0].before.objects[0].tapped);
    assert!(receipt.occurrences[1].before.objects[0].tapped);
    assert_eq!(
        receipt.occurrences[1].id,
        OccurrenceId {
            batch: 0,
            path: vec![1, 0]
        }
    );
    assert!(
        matches!(receipt.result(&[1,0]),Some(EventFacts { mana: Some(ManaChange { production: Some(production), .. }), .. }) if production.buckets[0].amount==Quantity::from(1))
    );
    assert!(receipt.result(&[9]).is_none());
    assert_eq!(batches(&game), vec![&receipt]);
}
#[test]
fn simultaneous_independent_moves_share_pre_state_and_return_actual_successors() {
    let mut game = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let bear = game.object_id(CardId(2)).unwrap();
    let receipt = game
        .commit_batch(
            BatchCause::Fixture,
            EventGroup::Ordered {
                children: vec![EventGroup::Simultaneous {
                    occurrences: vec![
                        ProposedEvent::Move {
                            object: land(),
                            destination: Zone::Exile,
                        },
                        ProposedEvent::Move {
                            object: bear,
                            destination: Zone::Hand { owner: PlayerId(1) },
                        },
                    ],
                }],
            },
        )
        .unwrap();
    assert_eq!(receipt.before.objects.len(), 2);
    for (i, result) in receipt.occurrences.iter().enumerate() {
        assert_eq!(result.id.path, vec![0, i as u32]);
        assert_eq!(result.before.objects[0].zone, Zone::Battlefield);
        let EventFacts {
            movement: Some(movement),
            ..
        } = &result.actual
        else {
            panic!()
        };
        assert_eq!(movement.successor.incarnation, 1);
        assert_eq!(
            game.object_id(movement.successor.card),
            Some(movement.successor)
        );
        assert!(game.current(movement.previous).is_err());
    }
    assert_eq!(game.state.rules.next_batch_id, 1);
    assert_eq!(game.state.rules.next_event_sequence, 1);
    assert_eq!(game.trace().records.len(), 1);
    assert_eq!(batches(&game), vec![&receipt]);
}
#[test]
fn failed_children_conflicts_limits_and_overflows_roll_back_state_and_evidence() {
    let initial = Game::new(FixtureCatalog::Base.admit(ScenarioConfig::land_return()));
    let mut nested = leaf(mana(1));
    for _ in 0..5 {
        nested = EventGroup::Ordered {
            children: vec![nested],
        };
    }
    for group in [
        EventGroup::Ordered {
            children: vec![leaf(ProposedEvent::Tap { object: land() }), leaf(mana(-1))],
        },
        EventGroup::Simultaneous {
            occurrences: vec![ProposedEvent::Tap { object: land() }, mana(1)],
        },
        EventGroup::Simultaneous {
            occurrences: vec![mana(1), mana(1)],
        },
        EventGroup::Ordered { children: vec![] },
        EventGroup::Simultaneous {
            occurrences: vec![],
        },
        EventGroup::Ordered {
            children: (0..=capacities::EVENT_GROUP_LIMIT)
                .map(|_| leaf(mana(1)))
                .collect(),
        },
        nested,
        leaf(ProposedEvent::Move {
            object: ObjectId {
                face: Default::default(),
                card: CardId(0),
                incarnation: 99,
            },
            destination: Zone::Exile,
        }),
        leaf(ProposedEvent::LeaveGame {
            object: land(),
            departing_owner: PlayerId(0),
        }),
        leaf(ProposedEvent::PayManaSelected {
            player: PlayerId(0),
            cost: ManaCost {
                generic: Quantity::from(-1),
                colored: vec![],
            },
            spending: Default::default(),
            restricted: vec![],
        }),
        leaf(ProposedEvent::Move {
            object: land(),
            destination: Zone::Library { owner: PlayerId(1) },
        }),
    ] {
        let mut game = initial.fork();
        let token = game.state_token.clone();
        assert!(game.commit_batch(BatchCause::Fixture, group).is_err());
        let mut expected = initial.state.clone();
        expected.rules.typed_fault = game.state.rules.typed_fault.clone();
        assert_eq!(game.state, expected);
        assert_eq!(game.trace, initial.trace);
        assert!(Arc::ptr_eq(&token, &game.state_token));
    }
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        for event_counter in [false, true] {
            let mut game = Game::with_trace(
                FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
                mode,
            );
            if event_counter {
                game.state.rules.next_event_sequence = u64::MAX;
            } else {
                game.state.rules.next_batch_id = u64::MAX;
            }
            let state = game.state.clone();
            let trace = game.trace.clone();
            assert!(
                game.commit_batch(BatchCause::Fixture, leaf(mana(1)))
                    .is_err()
            );
            assert_eq!(game.state, state);
            assert_eq!(game.trace, trace);
        }
    }
}
fn run(mode: TraceMode, units: u64) -> Game {
    let expected: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/payment-inputs.json"
    ))
    .unwrap();
    let inputs: Vec<AcceptedInput> =
        serde_json::from_value(expected["accepted_inputs"].clone()).unwrap();
    let p = FixtureCatalog::Base.admit(ScenarioConfig::land_return());
    let mut game = Game::with_trace(p.clone(), mode);
    let mut index = 0;
    loop {
        match game.advance(Budget::new(units)) {
            Advance::AwaitingDecision(_) if index == inputs.len() => break,
            Advance::AwaitingDecision(r) => {
                let i = &inputs[index];
                assert_eq!(r.id, i.decision_id);
                game.respond(i.player, i.decision_id, i.answer.clone())
                    .unwrap();
                index += 1;
            }
            Advance::Suspended { .. } => {}
            other => panic!("unexpected scenario outcome: {other:?}"),
        }
        let restored = Game::restore(p.clone(), &game.snapshot().unwrap()).unwrap();
        assert_eq!(restored.state, game.state);
        assert_eq!(restored.trace, game.trace);
        game = restored;
    }
    game
}
#[test]
fn every_trace_mode_and_budget_partition_preserves_semantics_queries_and_recovery() {
    let detailed = run(TraceMode::Detailed, u64::MAX);
    let view = observe(&detailed);
    assert_eq!(detailed.trace().diagnostics().count(), 7);
    assert_eq!(batches(&detailed).len(), 5);
    assert!(matches!(
        batches(&detailed)[0].cause,
        BatchCause::ManaActivation { decision_id: 0, .. }
    ));
    assert!(matches!(
        batches(&detailed)[0].group,
        EventGroup::Ordered { .. }
    ));
    assert!(matches!(
        batches(&detailed)[3].cause,
        BatchCause::Instruction {
            source_block: 0,
            cursor: 0,
            ..
        }
    ));
    for mode in [TraceMode::Off, TraceMode::Compact, TraceMode::Detailed] {
        for units in [1, 2, 3, u64::MAX] {
            let game = run(mode, units);
            assert_eq!(game.state, detailed.state);
            assert_eq!(
                game.state_digest().unwrap(),
                detailed.state_digest().unwrap()
            );
            assert_eq!(observe(&game), view);
            if mode == TraceMode::Off {
                assert!(game.trace.verification.is_none());
            } else {
                assert_eq!(game.trace.verification, detailed.trace.verification);
            }
            if mode != TraceMode::Detailed {
                assert!(game.trace().records.is_empty());
            }
            let replay = Game::replay_with_trace(
                FixtureCatalog::Base.admit(ScenarioConfig::land_return()),
                &game.replay_journal(),
                mode,
            )
            .unwrap();
            assert_eq!(replay.trace, game.trace);
            assert_eq!(replay.state, game.state);
        }
    }
    let json: serde_json::Value = serde_json::from_str(&detailed.snapshot().unwrap()).unwrap();
    assert!(json["state"].get("trace").is_none());
    assert!(json["state"].get("events").is_none());
    assert_eq!(
        json["snapshot_version"],
        mtg_core::testkit::formats::SNAPSHOT_VERSION
    );
}
