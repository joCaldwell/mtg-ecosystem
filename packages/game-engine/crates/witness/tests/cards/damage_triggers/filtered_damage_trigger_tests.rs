//! Complete-source Research Thief and Alpha Myr combat/replay witnesses.
//! Standalone predicate probes below use real source facts and explicitly typed
//! patterns; they do not modify or claim new semantics for a card definition.
use super::*;
use mtg_contracts::kir::EventPattern;
fn catalog() -> Catalog {
    let mut c = FixtureCatalog::Witness.get().clone();
    let manifest = include_str!("../../../../../tests/fixtures/archive-manifest-phase1-r5.json");
    for raw in [
        include_str!(
            "../../../../../tests/fixtures/phase1-r5/ba5055ce-6809-47a4-bee6-fb97a5b60f8a.json"
        ),
        include_str!(
            "../../../../../tests/fixtures/phase1-r5/4caa8e68-e599-416f-b839-3d009569ff29.json"
        ),
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } =
            mtg_witness::compile(manifest, raw)
        else {
            panic!("complete filtered-damage source must lower");
        };
        if let Some(existing) = c.definition_by_oracle_id(&definition.oracle_id) {
            assert_eq!(existing, definition.as_ref());
        } else {
            c.definitions.push(*definition);
        }
    }
    c.schema_version = mtg_contracts::CURRENT_IR_VERSION;
    c.definitions.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    c.validate().unwrap();
    c
}
fn prepared(sources: &[(&str, u8, u8, Zone)]) -> Prepared {
    let c = catalog();
    let mut board = Board::new(c, "step-program-domain-witness").step(TurnStep::PrecombatMain);
    for &(name, owner, controller, zone) in sources {
        board = board.card(name, owner, controller, zone);
    }
    board = board.libraries("Swamp", 8);
    board.prepare()
}
fn passive(g: &mut Game) {
    let r = Driver::request(g, u64::MAX);
    let (player, decision_id) = (r.player, r.id);
    let response = match r.clone() {
        Decision {
            reason: Reason::Priority,
            ..
        } => Answer::Pick {
            picks: vec![vec![0]],
        },
        Decision {
            reason: Reason::Attackers,
            ..
        } => r.attack(vec![]),
        Decision {
            reason: Reason::Blockers,
            ..
        } => r.block(vec![]),
        found @ Decision {
            reason: Reason::OrderTriggers,
            ..
        } => {
            let candidates = found
                .candidates
                .iter()
                .filter_map(|c| {
                    if let Candidate::Trigger { trigger } = c {
                        Some(*trigger)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            Answer::Order {
                order: (candidates)
                    .into_iter()
                    .map(|trigger| r.test_index(Candidate::Trigger { trigger }))
                    .collect(),
            }
        }
        found @ Decision {
            reason: Reason::Discard,
            ..
        } => {
            let count = found.required_count();
            let candidates = found.objects_offered();
            r.pick_objects(candidates.into_iter().take(count).collect())
        }
        other => panic!("unexpected passive request {other:?}"),
    };
    g.respond(player, decision_id, response).unwrap();
}
fn to_step(g: &mut Game, number: u64, step: TurnStep) {
    for _ in 0..500 {
        let _ = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number == number && g.state.rules.turn.step == step {
            return;
        }
        passive(g);
    }
    panic!("missing step {number}/{step:?}")
}
fn placed(g: &mut Game) {
    loop {
        match Driver::request(g, u64::MAX) {
            Decision {
                reason: Reason::Priority,
                ..
            } => return,
            found @ Decision {
                reason: Reason::OrderTriggers,
                ..
            } => {
                let candidates = found
                    .candidates
                    .iter()
                    .filter_map(|c| {
                        if let Candidate::Trigger { trigger } = c {
                            Some(*trigger)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                {
                    Driver::answer(
                        g,
                        u64::MAX,
                        Answer::Order {
                            order: (candidates)
                                .into_iter()
                                .map(|trigger| {
                                    g.next_test_decision()
                                        .test_index(Candidate::Trigger { trigger })
                                })
                                .collect(),
                        },
                    )
                }
            }
            r => panic!("placement {r:?}"),
        }
    }
}
fn resolve(g: &mut Game) {
    for _ in 0..g.live_players().len() {
        Driver::answer(
            g,
            u64::MAX,
            Answer::Pick {
                picks: vec![vec![0]],
            },
        );
    }
    let _ = Driver::request(g, u64::MAX);
}

fn game() -> Game {
    Game::new(prepared(&[
        ("Research Thief", 2, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
    ]))
}
fn attack(g: &mut Game, turn: u64, attacks: &[(u32, u8)]) {
    to_step(g, turn, TurnStep::DeclareAttackers);
    let attacks = attacks
        .iter()
        .map(|(id, p)| (Driver::object(g, *id), PlayerId(*p)))
        .collect();
    Driver::answer(g, u64::MAX, g.next_test_decision().attack(attacks));
}
fn pending(g: &mut Game) {
    for _ in 0..500 {
        if !g.state.rules.pending_triggers.is_empty() {
            return;
        }
        match g.advance(Budget::new(1)) {
            Advance::Suspended { .. } => (),
            Advance::AwaitingDecision(_) => passive(g),
            other => panic!("missing filtered trigger: {other:?}"),
        }
    }
    panic!("missing filtered trigger");
}
fn witness(t: &PendingTrigger) -> TriggerEventWitness {
    serde_json::from_value(serde_json::to_value(t).unwrap()["witness"].clone()).unwrap()
}

#[test]
fn grouped_combat_damage_keeps_one_trigger_per_recipient_and_only_matching_members() {
    // Synthetic KIR for the event in the frozen Thopter Spy Network text.
    // Use Research Thief's existing draw program and artifact-creature filter.
    let mut catalog = catalog();
    let definition = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Research Thief")
        .unwrap();
    let trigger = &mut definition.triggered[0];
    trigger.condition = TriggerCondition::on(EventPattern::Grouped {
        pattern: Box::new(trigger.condition.pattern().clone()),
        by: mtg_contracts::kir::EventGroupBy::Recipient,
    });
    definition.capabilities = definition.requirements();
    let mut board = Board::new(catalog, "grouped-combat-damage")
        .step(TurnStep::PrecombatMain)
        .card("Research Thief", 0, 0, Zone::Battlefield)
        .card("Alpha Myr", 0, 0, Zone::Battlefield)
        .card("Alpha Myr", 0, 0, Zone::Battlefield)
        .card("Alpha Myr", 0, 0, Zone::Battlefield)
        .card("Grizzly Bears", 0, 0, Zone::Battlefield);
    let mut attacks = vec![(1, 1), (2, 1), (3, 2), (4, 1)];
    for source in 5..21 {
        board = board.card("Alpha Myr", 0, 0, Zone::Battlefield);
        attacks.push((source, 1));
    }
    let prepared = limit_stack(board.libraries("Swamp", 8).prepare(), 2);
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    attack(&mut g, 1, &attacks);
    pending(&mut g);
    let grouped = g
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|trigger| {
            let TriggerEventWitness::Grouped {
                player: Some(player),
                members,
            } = &trigger.witness
            else {
                panic!("missing grouped witness: {:?}", trigger.witness);
            };
            assert!(members.windows(2).all(|pair| pair[0].id < pair[1].id));
            let mut sources = members
                .iter()
                .map(|member| member.witness.subject().unwrap().card.0)
                .collect::<Vec<_>>();
            sources.sort_unstable();
            (*player, sources)
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(g.state.rules.pending_triggers.len(), 2);
    assert_eq!(
        grouped,
        [
            (PlayerId(1), vec![1, 2].into_iter().chain(5..21).collect()),
            (PlayerId(2), vec![3])
        ]
        .into()
    );
    let before = g.state.rules.libraries[&PlayerId(0)].len();
    placed(&mut g);
    resolve(&mut g);
    resolve(&mut g);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), before - 2);
    assert_recoverable((&g).into());
}
#[test]
fn filtered_damage_exact_sources_separate_observer_damager_and_owner() {
    let mode = TraceMode::Detailed;
    let mut g = Game::with_trace(
        prepared(&[
            ("Research Thief", 2, 0, Zone::Battlefield),
            ("Alpha Myr", 3, 0, Zone::Battlefield),
        ]),
        mode,
    );
    attack(&mut g, 1, &[(1, 1)]);
    pending(&mut g);
    assert_eq!(g.state.rules.pending_triggers.len(), 1);
    let trigger = &g.state.rules.pending_triggers[0];
    assert_eq!(trigger.source, Some(Driver::object(&g, 0)));
    assert_eq!(trigger.controller, PlayerId(0));
    assert_eq!(trigger.source_facts.as_ref().unwrap().owner, PlayerId(2));
    assert!(
        matches!(witness(trigger),TriggerEventWitness::DamageDealt {damage,..} if damage.source.object==Driver::object(&g,1) && damage.source.owner==PlayerId(3) && damage.source.controller==PlayerId(0))
    );

    placed(&mut g);

    let count = g.state.rules.libraries[&PlayerId(0)].len();
    resolve(&mut g);
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), count - 1);
}
#[test]
fn filtered_damage_creature_type_conjunction_control_and_actual_occurrence_negatives() {
    // Standalone typed predicate probes retain exact source facts. In
    // particular the invocation controller cannot replace the damager's.
    let mut g = Game::new(prepared(&[
        ("Research Thief", 2, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
        ("Sol Ring", 0, 0, Zone::Battlefield),
        ("Alpha Myr", 0, 1, Zone::Battlefield),
        ("Grizzly Bears", 0, 0, Zone::Battlefield),
    ]));
    let original = g.definition(CardId(0)).unwrap().triggered[0]
        .condition
        .clone();
    for (id, expected) in [(1, true), (2, false), (3, false), (4, false)] {
        let mut actual = ActualDamage {
            id: DamageId(0),
            source: g.object_before(Driver::object(&g, id)).unwrap(),
            controller: PlayerId(1),
            recipient: DamageRecipient::Player {
                player: PlayerId(2),
            },
            amount: 1.into(),
        };
        assert_eq!(
            triggers::damage_matches(
                &original,
                Driver::object(&g, 0),
                PlayerId(0),
                DamageKind::Combat,
                &actual,
                Some(&actual.source)
            ),
            expected
        );
        assert!(!triggers::damage_matches(
            &original,
            Driver::object(&g, 0),
            PlayerId(0),
            DamageKind::Noncombat,
            &actual,
            Some(&actual.source)
        ));
        if id == 1 || id == 3 {
            let mut pattern = original.clone();
            let TriggerCondition::Event {
                pattern: mtg_contracts::kir::EventPattern::DealsDamage { combat, .. },
                ..
            } = &mut pattern
            else {
                panic!("filter");
            };
            *combat = false;
            assert_eq!(
                triggers::damage_matches(
                    &pattern,
                    Driver::object(&g, 0),
                    PlayerId(0),
                    DamageKind::Noncombat,
                    &actual,
                    Some(&actual.source)
                ),
                id == 1
            );
        }
        // A permanent pattern never matches an appearance in another zone;
        // the actual damage member retains its independent source facts.
        let battlefield_fact = actual.source.clone();
        actual.source.zone = Zone::Hand {
            owner: actual.source.owner,
        };
        assert!(!triggers::damage_matches(
            &original,
            Driver::object(&g, 0),
            PlayerId(0),
            DamageKind::Combat,
            &actual,
            Some(&actual.source)
        ));
        actual.source = battlefield_fact;
        actual.amount = 0.into();
        assert!(!triggers::damage_matches(
            &original,
            Driver::object(&g, 0),
            PlayerId(0),
            DamageKind::Combat,
            &actual,
            Some(&actual.source)
        ));
    }
    let ring = Driver::object(&g, 2);
    let state = g.state.clone();
    assert!(
        g.commit_combat_damage(vec![DamageOccurrence {
            source: ring,
            controller: PlayerId(0),
            recipient: DamageRecipient::Player {
                player: PlayerId(1)
            },
            amount: 1.into()
        }])
        .is_err()
    );
    assert_eq!(g.state, state);
    // Accepted combat negatives: a nonartifact creature and an artifact
    // creature owned by the observer's controller but controlled by an opponent.
    for enemy in [false, true] {
        let mut g = Game::new(prepared(&[
            ("Research Thief", 2, 0, Zone::Battlefield),
            (
                if enemy { "Alpha Myr" } else { "Grizzly Bears" },
                0,
                u8::from(enemy),
                Zone::Battlefield,
            ),
        ]));
        let turn = if enemy { 2 } else { 1 };
        attack(&mut g, turn, &[(1, if enemy { 0 } else { 1 })]);
        to_step(&mut g, turn, TurnStep::PostcombatMain);
        assert_eq!(g.state.rules.next_trigger_id, 0);
    }
}
#[test]
fn filtered_damage_two_member_commit_rolls_back_on_invalid_member_or_trigger_fault() {
    let fixture = prepared(&[
        ("Research Thief", 2, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
    ]);
    let mut g = Game::with_trace(fixture.clone(), TraceMode::Detailed);
    let damage = (1..=2)
        .map(|card| DamageOccurrence {
            source: Driver::object(&g, card),
            controller: PlayerId(0),
            recipient: DamageRecipient::Player {
                player: PlayerId(1),
            },
            amount: 2.into(),
        })
        .collect::<Vec<_>>();
    g.prepare_combat_damage(damage.clone()).unwrap();
    let transaction = g.pending_damage().unwrap();
    g.validate_damage_group(transaction).unwrap();
    let Frame::SettleBatch { batch } = &mut g.state.rules.frame else {
        panic!("missing prepared combat damage");
    };
    batch.damage_mut().unwrap().entries[1].controller = PlayerId(1);
    let before = g.snapshot().unwrap();
    assert_eq!(
        g.commit_prepared_damage().unwrap_err(),
        "invalid assigned combat source"
    );
    assert_eq!(g.snapshot().unwrap(), before);

    // Trigger collection runs after the damage writes and allocates one ID per hit.
    let mut g = Game::with_trace(fixture, TraceMode::Detailed);
    g.prepare_combat_damage(damage).unwrap();
    let transaction = g.pending_damage().unwrap();
    g.validate_damage_group(transaction).unwrap();
    g.state.rules.next_trigger_id = u64::MAX - 1;
    let mut expected_state_with_fault = g.state.clone();
    let trace = g.trace.clone();
    let fault = RuleFault::TriggerIdCapacityExceeded {
        next: u64::MAX,
        additional: 1,
    };
    assert_eq!(
        g.commit_prepared_damage().unwrap_err(),
        "trigger ID resource limit"
    );
    assert_eq!(g.state.rules.typed_fault, Some(fault.clone()));
    expected_state_with_fault.rules.typed_fault = Some(fault);
    assert_eq!(g.state, expected_state_with_fault);
    assert_eq!(g.trace, trace);
}

#[test]
fn filtered_damage_multiple_observers_and_members_retain_occurrence_multiplicity() {
    let mut g = Game::new(prepared(&[
        ("Research Thief", 2, 0, Zone::Battlefield),
        ("Research Thief", 1, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
    ]));
    attack(&mut g, 1, &[(2, 1), (3, 1)]);
    pending(&mut g);
    assert_eq!(g.state.rules.pending_triggers.len(), 4);
    let pairs = g
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|t| {
            let TriggerEventWitness::DamageDealt { damage, .. } = witness(t) else {
                panic!("damage");
            };
            (t.source, damage.source.object)
        })
        .collect::<BTreeSet<_>>();
    assert_eq!(pairs.len(), 4);

    placed(&mut g);
    let count = g.state.rules.libraries[&PlayerId(0)].len();
    while !g.state.rules.stack.is_empty() {
        resolve(&mut g);
    }
    assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), count - 4);
}

#[test]
fn trigger_capacity_fault_rolls_back_last_simultaneous_member_and_replays() {
    let fixture = prepared(&[
        ("Research Thief", 0, 0, Zone::Battlefield),
        ("Alpha Myr", 0, 0, Zone::Battlefield),
        ("Alpha Myr", 0, 0, Zone::Battlefield),
    ]);
    let mut game = Game::with_trace(limit_stack(fixture, 1), TraceMode::Detailed);
    attack(&mut game, 1, &[(1, 1), (2, 1)]);
    for _ in 0..100 {
        let before = game.fork();
        match game.advance(Budget::new(1)) {
            Advance::Suspended { .. } => (),
            Advance::AwaitingDecision(_) => passive(&mut game),
            Advance::Fault(fault) => {
                assert_eq!(fault, "stack capacity exceeded");
                assert_eq!(
                    game.state.rules.typed_fault,
                    Some(RuleFault::StackCapacityExceeded {
                        capacity: 1,
                        requested: 2
                    })
                );
                assert_eq!(game.state.rules.next_trigger_id, 0);
                assert!(game.state.rules.pending_triggers.is_empty());
                assert_eq!(game.state.rules.players[1].life, Quantity::from(40));
                assert_recoverable((&before).into());
                let mut restored =
                    Game::restore(game.prepared.as_ref().clone(), &before.snapshot().unwrap())
                        .unwrap();
                assert_eq!(restored.advance(Budget::new(1)), Advance::Fault(fault));
                assert_eq!(restored.state, game.state);
                assert_eq!(restored.trace, game.trace);
                let fault_snapshot = game.snapshot().unwrap();
                let restored =
                    Game::restore(game.prepared.as_ref().clone(), &fault_snapshot).unwrap();
                assert_eq!(restored.snapshot().unwrap(), fault_snapshot);
                return;
            }
            other => panic!("expected stack capacity fault, got {other:?}"),
        }
    }
    panic!("combat did not reach the capacity boundary");
}

#[test]
fn trigger_capacity_counts_occupied_stack_and_pending_before_the_batch() {
    let fixture = prepared(&[
        ("Research Thief", 0, 0, Zone::Battlefield),
        ("Alpha Myr", 0, 0, Zone::Battlefield),
        ("Alpha Myr", 0, 0, Zone::Battlefield),
        ("Lightning Bolt", 0, 0, Zone::Hand { owner: PlayerId(0) }),
        ("Mountain", 0, 0, Zone::Battlefield),
    ]);
    let mut game = Game::with_trace(limit_stack(fixture, 3), TraceMode::Detailed);
    let first = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(3));
    Driver::pick_object(&mut game, first);
    Driver::pay(&mut game, &[4]);

    let hits = [first, Driver::object(&game, 2)].map(|source| DamageOccurrence {
        source,
        controller: PlayerId(0),
        recipient: DamageRecipient::Player {
            player: PlayerId(1),
        },
        amount: 2.into(),
    });
    game.commit_combat_damage(hits[..1].to_vec()).unwrap();
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_eq!(game.state.rules.pending_triggers.len(), 1);
    let mut expected = game.state.clone();
    let trace = game.trace.clone();
    let fault = RuleFault::StackCapacityExceeded {
        capacity: 3,
        requested: 4,
    };
    assert_eq!(
        game.commit_combat_damage(hits.to_vec()).unwrap_err(),
        "stack capacity exceeded"
    );
    expected.rules.typed_fault = Some(fault);
    assert_eq!(game.state, expected);
    assert_eq!(game.trace, trace);
}
#[test]
fn filtered_damage_observer_and_damager_departure_preserve_frozen_witness() {
    for departing in [vec![2], vec![3], vec![2, 3]] {
        let mut g = game();
        attack(&mut g, 1, &[(1, 1)]);
        pending(&mut g);
        let frozen = witness(&g.state.rules.pending_triggers[0]);
        for player in departing {
            g.concede(PlayerId(player)).unwrap();
        }
        placed(&mut g);

        assert!(
            matches!(&g.top().unwrap().kind,StackKind::Triggered {witness,..} if witness==&frozen)
        );
        let count = g.state.rules.libraries[&PlayerId(0)].len();
        resolve(&mut g);
        assert_eq!(g.state.rules.libraries[&PlayerId(0)].len(), count - 1);
    }
}
#[test]
fn filtered_damage_coherent_damager_and_recipient_lies_cannot_authorize_recovery() {
    let mut g = Game::new(prepared(&[
        ("Research Thief", 2, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
        ("Alpha Myr", 3, 0, Zone::Battlefield),
    ]));
    attack(&mut g, 1, &[(1, 1)]);
    pending(&mut g);

    for lie in ["damager", "recipient"] {
        let mut forged: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let row = &mut forged["state"]["pending_triggers"][0];
        // A coherent forgery must alter the occurrence and its captured
        // binding. Structural validation should admit the coherent lie,
        // while replay still authenticates the actual event.
        if lie == "damager" {
            let appearance =
                serde_json::to_value(g.object_before(Driver::object(&g, 2)).unwrap()).unwrap();
            row["witness"]["damage"]["source"] = appearance.clone();
            row["witness"]["match_source"] = appearance.clone();
            row["binding"]["object"] = appearance;
        } else {
            row["witness"]["damage"]["recipient"]["player"] = 3.into();
            row["binding"]["player"] = 3.into();
        }
        let decoded: Snapshot = serde_json::from_value(forged.clone()).unwrap();
        let mut structural = g.fork();
        structural.state = decoded.state;
        structural.validate_trigger_state().unwrap();
        forged["state_sha256"] = digest(&forged["state"]).unwrap().into();
        assert!(
            Game::restore(g.prepared.as_ref().clone(), &forged.to_string()).is_err(),
            "{lie}"
        );
    }
}
#[test]
fn filtered_damage_hosting_search_remain_excluded() {
    let c = catalog();
    for (search, hosted, feature) in [
        (true, false, Feature::Search),
        (false, true, Feature::Hosting),
    ] {
        let mut profile = match_profile("commander-foundations-v1").unwrap().clone();
        profile.search = search;
        profile.hosted = hosted;
        assert!(
            matches!(profile.validate_requested_features(&c),Err(ProfileError::UnreviewedCapabilities {feature:f,capabilities}) if f==feature&&capabilities.contains(&Capability::FilteredDamageTriggerV1))
        );
    }
}
