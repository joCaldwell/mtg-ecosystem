use super::*;
use mtg_contracts::kir::{EventGroupBy, EventPattern};

fn catalog() -> Catalog {
    FixtureCatalog::Match.get().clone()
}
fn game() -> Game {
    Game::new(witness_scenario(catalog(), ScenarioConfig::triggers()))
}
fn movement(g: &Game, card: u32, destination: Zone) -> ProposedEvent {
    ProposedEvent::Move {
        object: g.object_id(CardId(card)).unwrap(),
        destination,
    }
}
fn leaf(proposed: ProposedEvent) -> EventGroup {
    EventGroup::Occurrence { proposed }
}
fn grave(g: &Game, card: u32) -> ProposedEvent {
    movement(
        g,
        card,
        Zone::Graveyard {
            owner: g.state.rules.cards[&CardId(card)].owner,
        },
    )
}
fn visionary_placement() -> Game {
    let mut g = game();
    {
        let selected_answer = g.next_test_decision().cast(CardId(4));
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    for card in [8, 9] {
        let object = g.object_id(CardId(card)).unwrap();
        {
            let selected_answer = g.next_test_decision().activate_mana(object);
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
    }
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        };
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: [(Color::G, 2.into())].into(),
            },
        };
        Driver::answer(&mut g, u64::MAX, selected_answer)
    };
    for _ in 0..4 {
        {
            let selected_answer = Answer::Pick {
                picks: vec![vec![0]],
            };
            Driver::answer(&mut g, u64::MAX, selected_answer)
        };
    }
    assert!(matches!(
        Driver::request(&mut g, u64::MAX),
        Decision {
            reason: Reason::OrderTriggers,
            ..
        }
    ));
    assert_eq!(g.state.rules.pending_triggers.len(), 4);
    g
}

#[test]
fn simultaneous_deaths_share_lookback_observers_including_both_dying_artists() {
    let mut g = game();
    let facts = [1, 16].map(|card| g.object_before(g.object_id(CardId(card)).unwrap()).unwrap());
    let events = [1, 16].map(|card| grave(&g, card)).to_vec();
    let receipt = g
        .commit_batch(
            BatchCause::Fixture,
            EventGroup::Simultaneous {
                occurrences: events,
            },
        )
        .unwrap();
    assert_eq!(g.state.rules.pending_triggers.len(), 10);
    assert_eq!(g.state.rules.next_trigger_id, 10);
    for fact in facts {
        let captured: Vec<_> = g
            .state
            .rules
            .pending_triggers
            .iter()
            .filter(|t| t.source == Some(fact.object))
            .collect();
        assert_eq!(captured.len(), 2);
        assert!(
            captured
                .iter()
                .all(|t| t.source_facts.as_ref() == Some(&fact) && t.controller == fact.controller)
        );
    }
    for occurrence in receipt.occurrences {
        let EventFacts {
            movement: Some(movement),
            ..
        } = &occurrence.actual
        else {
            panic!("missing death movement")
        };
        assert!(
            g.trace()
                .diagnostics()
                .filter_map(|event| match event {
                    Event::TriggerCollected {
                        occurrence: id,
                        witness: subject,
                        ..
                    } if *id == TriggerOccurrenceId::Batch(occurrence.id.clone()) =>
                        Some(subject.subject().unwrap()),
                    _ => None,
                })
                .all(|subject| subject == movement.previous)
        );
        assert_eq!(g.trace().diagnostics().filter(|event| matches!(event, Event::TriggerCollected { occurrence: id, .. } if *id == TriggerOccurrenceId::Batch(occurrence.id.clone()))).count(), 5);
    }
    g.validate_trigger_state().unwrap();
    // Ordered deaths use their respective before-event views: the first
    // Artist is no longer present to observe the second death (CR 603.10).
    let mut ordered = game();
    let children = [1, 16].map(|card| leaf(grave(&ordered, card))).to_vec();
    ordered
        .commit_batch(BatchCause::Fixture, EventGroup::Ordered { children })
        .unwrap();
    assert_eq!(ordered.state.rules.pending_triggers.len(), 9);
}

#[test]
fn enters_use_resulting_battlefield_and_other_excludes_exact_source() {
    let mut g = game();
    let enter = movement(&g, 4, Zone::Battlefield);
    g.commit_batch(BatchCause::Fixture, leaf(enter)).unwrap();
    let successor = g.object_id(CardId(4)).unwrap();
    assert!(
        g.trace()
            .diagnostics()
            .filter_map(|event| match event {
                Event::TriggerCollected {
                    witness: subject, ..
                } => Some(subject.subject().unwrap()),
                _ => None,
            })
            .all(|subject| subject == successor)
    );
    let sources: BTreeSet<_> = g
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|t| t.source.unwrap().card)
        .collect();
    assert_eq!(
        sources,
        [CardId(3), CardId(4), CardId(17), CardId(29)].into()
    );
    let visionary = g
        .state
        .rules
        .pending_triggers
        .iter()
        .find(|t| t.source.unwrap().card == CardId(4))
        .unwrap();
    assert_eq!(visionary.source.unwrap().incarnation, 1);
    assert_eq!(
        visionary.source_facts.as_ref().unwrap().zone,
        Zone::Battlefield
    );
    let mut g = game();
    let leave = movement(&g, 3, Zone::Hand { owner: PlayerId(0) });
    g.commit_batch(BatchCause::Fixture, leaf(leave)).unwrap();
    let enter = movement(&g, 3, Zone::Battlefield);
    g.commit_batch(BatchCause::Fixture, leaf(enter)).unwrap();
    assert_eq!(
        g.state
            .rules
            .pending_triggers
            .iter()
            .map(|t| t.source.unwrap().card)
            .collect::<BTreeSet<_>>(),
        [CardId(17), CardId(29)].into()
    );
}

#[test]
fn nondeath_moves_and_noncreatures_do_not_emit_dies_triggers() {
    for (card, destination) in [
        (1, Zone::Exile),
        (1, Zone::Hand { owner: PlayerId(0) }),
        (4, Zone::Graveyard { owner: PlayerId(0) }),
        (8, Zone::Graveyard { owner: PlayerId(0) }),
    ] {
        let mut g = game();
        let proposed = movement(&g, card, destination);
        g.commit_batch(BatchCause::Fixture, leaf(proposed)).unwrap();
        assert!(g.state.rules.pending_triggers.is_empty());
        assert_eq!(g.state.rules.next_trigger_id, 0);
        assert!(
            !g.trace()
                .diagnostics()
                .any(|e| matches!(e, Event::TriggerCollected { .. }))
        );
    }
}

#[test]
fn rejected_ordered_batch_and_trigger_resource_overflow_roll_back_collection() {
    let initial = game();
    let enter = movement(&initial, 4, Zone::Battlefield);
    let invalid = ProposedEvent::Move {
        object: ObjectId {
            face: Default::default(),
            card: CardId(999),
            incarnation: 0,
        },
        destination: Zone::Exile,
    };
    let mut g = initial.fork();
    let token = g.state_token.clone();
    assert!(
        g.commit_batch(
            BatchCause::Fixture,
            EventGroup::Ordered {
                children: vec![leaf(enter.clone()), leaf(invalid)]
            }
        )
        .is_err()
    );
    assert_eq!(g.state, initial.state);
    assert_eq!(g.trace, initial.trace);
    assert!(Arc::ptr_eq(&token, &g.state_token));
    let mut g = initial.fork();
    g.state.rules.next_trigger_id = u64::MAX;
    let before = g.fork();
    assert!(g.commit_batch(BatchCause::Fixture, leaf(enter)).is_err());
    assert!(matches!(
        g.typed_fault(),
        Some(RuleFault::TriggerIdCapacityExceeded { .. })
    ));
    g.state.rules.typed_fault = before.state.rules.typed_fault.clone();
    assert_eq!(g.state, before.state);
    assert_eq!(g.trace, before.trace);
}

#[test]
fn natural_pending_trigger_snapshots_reject_rehashed_provenance_forgeries() {
    let g = visionary_placement();

    type Mutation = fn(&mut serde_json::Value);
    let mutations: Vec<Mutation> = vec![
        |t| t["controller"] = serde_json::json!(3),
        |t| t["ability"]["index"] = serde_json::json!(99),
        |t| t["id"] = serde_json::json!(99),
        |t| t["source"]["card"] = serde_json::json!(999),
        |t| t["source_facts"]["owner"] = serde_json::json!(3),
        |t| t["source_facts"]["controller"] = serde_json::json!(3),
        |t| t["source_facts"]["default_controller"] = serde_json::json!(3),
        |t| t["source_facts"]["tapped"] = serde_json::json!(true),
        |t| t["source_facts"]["marked_damage"] = serde_json::json!("1"),
        |t| t["source_handles"] = serde_json::json!([]),
        |t| t["event"]["batch"] = serde_json::json!(999),
        |t| t["event"]["path"] = serde_json::json!([99]),
        |t| t["witness"]["movement"]["previous"]["incarnation"] = serde_json::json!(99),
        |t| t["witness"]["movement"]["destination"] = serde_json::json!({"zone":"exile"}),
    ];
    for mutate in mutations {
        let mut value = serde_json::to_value(&g.state).unwrap();
        mutate(&mut value["pending_triggers"][0]);
        let mut saved: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
        saved.state = serde_json::from_value(value).unwrap();
        saved.state_sha256 = digest(&saved.state).unwrap();
        assert!(Game::restore(g.prepared.as_ref().clone(), &canonical(&saved).unwrap()).is_err());
    }
}

/// Essence Warden's "another creature enters" trigger, grouped by event
/// (CR 603.2c), as Marneus Calgar's printed grouped entry lowers.
fn grouped_warden_game(mode: TraceMode) -> Game {
    let mut catalog = catalog();
    let definition = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Essence Warden")
        .unwrap();
    let trigger = &mut definition.triggered[0];
    trigger.condition = TriggerCondition::on(EventPattern::Grouped {
        pattern: Box::new(trigger.condition.pattern().clone()),
        by: EventGroupBy::Event,
    });
    definition.capabilities = definition.requirements();
    let mut g = Game::with_trace(witness_scenario(catalog, ScenarioConfig::triggers()), mode);
    let bounce = movement(&g, 5, Zone::Hand { owner: PlayerId(0) });
    g.commit_batch(BatchCause::Fixture, leaf(bounce)).unwrap();
    assert!(g.state.rules.pending_triggers.is_empty());
    g
}
fn warden_groups(g: &Game) -> Vec<Vec<EventId>> {
    g.state
        .rules
        .pending_triggers
        .iter()
        .filter(|t| [3, 17, 29].contains(&t.source.unwrap().card.0))
        .map(|t| {
            let TriggerEventWitness::Grouped {
                player: None,
                members,
            } = &t.witness
            else {
                panic!("missing grouped witness: {:?}", t.witness);
            };
            members.iter().map(|member| member.id.clone()).collect()
        })
        .collect()
}
/// Two creatures entering in one simultaneous node: one trigger per Warden,
/// whose members span the node's two leaf occurrences.
fn simultaneous_entry(mode: TraceMode) -> Game {
    let mut g = grouped_warden_game(mode);
    let occurrences = vec![
        movement(&g, 4, Zone::Battlefield),
        movement(&g, 5, Zone::Battlefield),
    ];
    g.commit_batch(
        BatchCause::Fixture,
        EventGroup::Simultaneous { occurrences },
    )
    .unwrap();
    let groups = warden_groups(&g);
    assert_eq!(groups.len(), 3);
    for members in &groups {
        let paths: Vec<_> = members
            .iter()
            .map(|id| id.occurrence.path.clone())
            .collect();
        assert_eq!(paths, [vec![0], vec![1]]);
    }
    g
}
fn restores(g: &Game, mutate: impl Fn(&mut serde_json::Value)) -> bool {
    let mut value = serde_json::to_value(&g.state).unwrap();
    let index = g
        .state
        .rules
        .pending_triggers
        .iter()
        .position(|t| t.source.unwrap().card == CardId(3))
        .unwrap();
    mutate(&mut value["pending_triggers"][index]);
    let mut saved: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    saved.state = serde_json::from_value(value).unwrap();
    saved.state_sha256 = digest(&saved.state).unwrap();
    // Fixture batches are not replayable inputs, so read the snapshot's
    // structural admission, which runs before restore's replay comparison.
    Game::read_snapshot(g.prepared.as_ref().clone(), &canonical(&saved).unwrap()).is_ok()
}

#[test]
fn grouped_entry_spanning_simultaneous_occurrences_restores() {
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        let g = simultaneous_entry(mode);
        assert!(restores(&g, |_| {}));
        let (restored, _) =
            Game::read_snapshot(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
        assert_eq!(restored.state, g.state);
        assert_eq!(restored.trace(), g.trace());
    }
}

#[test]
fn grouped_restore_refuses_members_outside_one_publication() {
    let g = simultaneous_entry(TraceMode::Detailed);
    type Mutation = fn(&mut serde_json::Value);
    let mutations: Vec<Mutation> = vec![
        // A same-batch sibling under another parent, or at another depth.
        |t| t["witness"]["members"][1]["id"]["occurrence"]["path"] = serde_json::json!([1, 0]),
        |t| t["witness"]["members"][1]["id"]["occurrence"]["path"] = serde_json::json!([0, 0]),
        // Another batch.
        |t| {
            let batch = t["witness"]["members"][1]["id"]["occurrence"]["batch"]
                .as_u64()
                .unwrap();
            t["witness"]["members"][1]["id"]["occurrence"]["batch"] = serde_json::json!(batch - 1)
        },
        // A repeated member under a new index.
        |t| {
            let mut repeat = t["witness"]["members"][1].clone();
            repeat["id"]["member"] = serde_json::json!(1);
            t["witness"]["members"].as_array_mut().unwrap().push(repeat);
        },
        // The trigger's event is not its first member's occurrence.
        |t| t["event"]["path"] = serde_json::json!([1]),
    ];
    for mutate in mutations {
        assert!(!restores(&g, mutate));
    }
}

#[test]
fn grouped_entry_reads_the_entrant_on_the_battlefield_like_ungrouped() {
    // Collection re-run with the entrant's row moved off the battlefield:
    // neither the grouped nor the ungrouped matcher admits it.
    for grouped in [true, false] {
        let mut g = if grouped {
            grouped_warden_game(TraceMode::Detailed)
        } else {
            let mut g = game();
            let bounce = movement(&g, 5, Zone::Hand { owner: PlayerId(0) });
            g.commit_batch(BatchCause::Fixture, leaf(bounce)).unwrap();
            g
        };
        let before = g.fork();
        let batch = g
            .commit_batch(
                BatchCause::Fixture,
                leaf(movement(&g, 5, Zone::Battlefield)),
            )
            .unwrap();
        let wardens = |g: &Game| {
            g.state
                .rules
                .pending_triggers
                .iter()
                .filter(|t| [3, 17, 29].contains(&t.source.unwrap().card.0))
                .count()
        };
        assert_eq!(wardens(&g), 3);
        g.state.rules.pending_triggers.clear();
        let entrant = g.object_id(CardId(5)).unwrap();
        g.state.rules.objects.get_mut(&entrant.card).unwrap().zone =
            Zone::Graveyard { owner: PlayerId(0) };
        g.collect_triggers(&BatchCause::Fixture, &before, &batch.occurrences)
            .unwrap();
        assert_eq!(wardens(&g), 0, "grouped: {grouped}");
    }
}
