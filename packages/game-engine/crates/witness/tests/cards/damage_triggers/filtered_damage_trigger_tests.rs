//! Complete-source Research Thief and Alpha Myr combat/replay witnesses.
//! Standalone predicate probes below use real source facts and explicitly typed
//! patterns; they do not modify or claim new semantics for a card definition.
use super::*;
use mtg_contracts::kir::EventPattern;
fn catalog() -> Catalog {
    let mut c = FixtureCatalog::Witness.get().clone();
    let manifest = mtg_witness::CURRENT_MANIFEST;
    for raw in [
        include_str!(
            "../../../../../tests/fixtures/cards/ba5055ce-6809-47a4-bee6-fb97a5b60f8a.json"
        ),
        include_str!(
            "../../../../../tests/fixtures/cards/4caa8e68-e599-416f-b839-3d009569ff29.json"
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
                let restored = restore_snapshot(&game, &fault_snapshot);
                assert_eq!(restored.snapshot().unwrap(), fault_snapshot);
                return;
            }
            other => panic!("expected stack capacity fault, got {other:?}"),
        }
    }
    panic!("combat did not reach the capacity boundary");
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
