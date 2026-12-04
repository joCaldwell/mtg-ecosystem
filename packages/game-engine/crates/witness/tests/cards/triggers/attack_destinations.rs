//! CR 508.3a–e and 508.5: a declaration commits creature, destination and
//! defending seat, with different multiplicities for different triggers.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Amount, CounterKind, EventPlayerRole, PlayerExpr, Verb};

const GAHIJI: &str = record!("110d5d45-7174-4d1b-9e9c-e1ccd950ee3b");
const DECREE: &str = record!("e4ab5ee4-4683-4219-9e15-31975e69efbb");
const SENSOR: &str = record!("358297cd-4a9f-48e2-aaa5-131b0849f8dc");
const OATH: &str = record!("8b3febb9-0597-46af-b005-982f1a31c83e");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const CHANDRA: &str = record!("882619f7-69b4-4ce0-be4e-1e34e608f925");
const BAIRD: &str = record!("69aa6809-5468-413a-94c9-562e6de93957");
const CRUSHER: &str = record!("597bce51-af89-4d13-9a97-667b4f4f4694");
const RESCUE: &str = record!("f0ae687a-7222-4521-a514-ba10373fed7e");
const SABOTAGE: &str = record!("1b788680-28e3-4378-9607-bd42acb4fbad");
const WARMONGER: &str = record!("9cb741ae-14d6-4a8d-bfad-703abfe3682c");
const DISTURBANCE: &str = record!("6cbd36d9-de47-41b0-9ef4-a72ca01adccd");
const PREDATION: &str = record!("69ea4ce2-f749-4d5b-a392-efcfdce14a30");
const TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");
const CATHEDRAL: &str = record!("5ff647e4-730a-498f-8f2c-5bd64d5a9780");
const SHARPSHOOTER: &str = record!("40d6e1ff-995b-42fc-8146-8d5e5f1adcd9");
const LICH: &str = record!("7264d3b3-fd46-4ea3-a85d-f0b068c331ad");

fn declare(g: &mut Game, attacks: &[(ObjectId, Candidate<Rules>)]) {
    let d = (0..16)
        .find_map(|_| {
            let decision = Driver::request(g, u64::MAX);
            if decision.reason == Reason::Attackers {
                return Some(decision);
            }
            assert_eq!(decision.reason, Reason::Priority);
            Driver::pass(g);
            None
        })
        .expect("the attack decision");
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected an attacker pick");
    };
    let picks = slots
        .iter()
        .map(|slot| {
            attacks
                .iter()
                .find(|(attacker, _)| {
                    slot.subject == d.index(&Candidate::Object { object: *attacker })
                })
                .map_or_else(Vec::new, |(_, target)| vec![d.index(target).unwrap()])
        })
        .collect();
    g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
}

fn put_triggers_on_stack(g: &mut Game) {
    drive(g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
}

fn triggers_from(g: &Game, source: ObjectId) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|item| {
            item.source == Some(source) && matches!(item.kind, StackKind::Triggered { .. })
        })
        .count()
}

fn add_bears(board: Board, count: usize) -> Board {
    (0..count).fold(board, |board, _| {
        board.card("Grizzly Bears", 0, 0, Zone::Battlefield)
    })
}

/// CR 508.1b, 508.5: attacking another opponent marks the attacked seat.
/// An attack on the Lich's controller or on an opponent's planeswalker
/// does not satisfy its printed player test.
#[test]
fn calculating_lich_reads_only_the_directly_attacked_opponent() {
    let board = board(&[LICH, JACE], TurnStep::BeginningCombat)
        .seats(3)
        .card("Calculating Lich", 1, 1, Zone::Battlefield)
        .card("Jace Beleren", 2, 2, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(add_bears(board, 3)), TraceMode::Detailed);
    let [lich, jace, first, second, third] = [0, 1, 2, 3, 4].map(|id| Driver::object(&g, id));
    let before = [0, 1, 2].map(|seat| life(&g, seat));
    declare(
        &mut g,
        &[
            (
                first,
                Candidate::Player {
                    player: PlayerId(2),
                },
            ),
            (
                second,
                Candidate::Player {
                    player: PlayerId(1),
                },
            ),
            (third, Candidate::Object { object: jace }),
        ],
    );
    put_triggers_on_stack(&mut g);
    assert_eq!(triggers_from(&g, lich), 1);
    assert_recoverable_pending(&g);
    settle(&mut g);
    assert_eq!(life(&g, 0), before[0]);
    assert_eq!(life(&g, 1), before[1]);
    assert_eq!(life(&g, 2), plus(&before[2], -1));
    assert_recoverable((&g).into());
}

/// One checked invocation reads both players of a single attack. A saved
/// result must reproduce both facts from the same match witness.
#[test]
fn an_attack_binding_keeps_the_attacker_and_defender_distinct() {
    let mut lich = compiled(&[LICH], true).remove(0);
    let instructions = &mut lich.triggered[0].program.instructions;
    let source_block = instructions[0].source_block();
    instructions.push(Instruction::act(
        Verb::GainLife {
            player: PlayerExpr::event(EventPlayerRole::AttackingPlayer),
            amount: Amount::fixed(2),
        },
        source_block,
    ));
    lich.capabilities = lich.requirements();
    lich.validate().unwrap();
    let board = board_with(vec![lich], TurnStep::BeginningCombat)
        .seats(3)
        .card("Calculating Lich", 1, 1, Zone::Battlefield);
    let prepared = prepare(add_bears(board, 1));
    let mut g = Game::with_trace(prepared.clone(), TraceMode::Detailed);
    let bear = Driver::object(&g, 1);
    let before = [0, 1, 2].map(|seat| life(&g, seat));
    declare(
        &mut g,
        &[(
            bear,
            Candidate::Player {
                player: PlayerId(2),
            },
        )],
    );
    put_triggers_on_stack(&mut g);
    assert_recoverable_pending(&g);
    let raw: serde_json::Value = mtg_contracts::strict_read(&g.snapshot().unwrap()).unwrap();
    for swapped in [false, true] {
        let mut forged = raw.clone();
        let players = forged["state"]["stack"][0]["kind"]["binding"]["players"]
            .as_object_mut()
            .unwrap();
        assert_eq!(players["attacking_player"], 0);
        assert_eq!(players["defending_player"], 2);
        if swapped {
            players.insert("attacking_player".to_owned(), 2.into());
            players.insert("defending_player".to_owned(), 0.into());
        } else {
            players.remove("defending_player").unwrap();
        }
        let mut forged: Snapshot = serde_json::from_value(forged).unwrap();
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        let bytes = mtg_contracts::canonical(&forged).unwrap();
        assert!(Game::restore(prepared.clone(), &bytes).is_err());
    }
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before[0], 2));
    assert_eq!(life(&g, 1), before[1]);
    assert_eq!(life(&g, 2), plus(&before[2], -1));
    assert_recoverable((&g).into());
}

#[test]
fn printed_attack_triggers_count_their_own_kinds_of_occurrence() {
    let board = board(
        &[GAHIJI, DECREE, SENSOR, OATH, JACE, CHANDRA],
        TurnStep::BeginningCombat,
    )
    .seats(4)
    .card("Gahiji, Honored One", 0, 0, Zone::Battlefield)
    .card("Marchesa's Decree", 1, 1, Zone::Battlefield)
    .card("Long-Range Sensor", 0, 0, Zone::Battlefield)
    .card("Oath of Kaya", 1, 1, Zone::Battlefield)
    .card("Jace Beleren", 1, 1, Zone::Battlefield)
    .card("Chandra, Novice Pyromancer", 1, 1, Zone::Battlefield);
    let prepared = prepare(add_bears(board, 5));
    let mut g = Game::with_trace(prepared.clone(), TraceMode::Detailed);
    let [gahiji, decree, sensor, oath, jace, chandra] =
        [0, 1, 2, 3, 4, 5].map(|card| Driver::object(&g, card));
    let bears = [6, 7, 8, 9, 10].map(|card| Driver::object(&g, card));
    let p1 = Candidate::Player {
        player: PlayerId(1),
    };
    declare(
        &mut g,
        &[
            (bears[0], p1.clone()),
            (bears[1], p1),
            (
                bears[2],
                Candidate::Player {
                    player: PlayerId(2),
                },
            ),
            (bears[3], Candidate::Object { object: jace }),
            (bears[4], Candidate::Object { object: chandra }),
        ],
    );
    put_triggers_on_stack(&mut g);
    assert_eq!(triggers_from(&g, gahiji), 5);
    assert_eq!(triggers_from(&g, decree), 4);
    assert_eq!(triggers_from(&g, sensor), 2);
    assert_eq!(triggers_from(&g, oath), 2);
    assert_recoverable_pending(&g);
    for duplicate in [false, true] {
        let mut forged: Snapshot = mtg_contracts::strict_read(&g.snapshot().unwrap()).unwrap();
        let entry = forged
            .state
            .rules
            .stack
            .iter_mut()
            .find(|entry| entry.source == Some(oath))
            .unwrap();
        let StackKind::Triggered {
            witness: TriggerEventWitness::AttackDeclared { attackers, .. },
            ..
        } = &mut entry.kind
        else {
            panic!("Oath records a per-destination group");
        };
        if duplicate {
            attackers.push(attackers[0].clone());
        } else {
            let AttackDestination::Planeswalker { object, .. } = &mut attackers[0].defender else {
                panic!("Oath records a planeswalker destination");
            };
            *object = if *object == jace { chandra } else { jace };
        }
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        assert!(
            Game::restore(
                prepared.clone(),
                &mtg_contracts::canonical(&forged).unwrap()
            )
            .is_err()
        );
    }

    let lives = [0, 1, 2, 3].map(|seat| life(&g, seat));
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&lives[0], -8));
    assert_eq!(life(&g, 1), plus(&lives[1], 4));
    assert_eq!(life(&g, 2), lives[2]);
    assert_eq!(life(&g, 3), lives[3]);
    assert_eq!(charge(&g, sensor), 2.into());
    for bear in bears {
        assert_eq!(g.characteristics(bear).unwrap().power, Some(4.into()));
    }
    assert_recoverable((&g).into());
}

fn charge(g: &Game, sensor: ObjectId) -> Quantity {
    g.current(sensor)
        .unwrap()
        .counter_count(&CounterKind::Named {
            name: "charge".into(),
        })
}

#[test]
fn curses_distinguish_attacking_the_enchanted_player_from_their_planeswalker() {
    let board = board(&[DISTURBANCE, PREDATION, JACE], TurnStep::PrecombatMain)
        .seats(4)
        .permanent_or_hand("Curse of Disturbance", 0, 0, true)
        .permanent_or_hand("Curse of Predation", 0, 0, true)
        .card("Jace Beleren", 1, 1, Zone::Battlefield)
        .card("Swamp", 0, 0, Zone::Battlefield)
        .card("Forest", 0, 0, Zone::Battlefield);
    let board = (0..4).fold(board, |board, _| {
        board.card("Plains", 0, 0, Zone::Battlefield)
    });
    let mut g = Game::with_trace(prepare(add_bears(board, 3)), TraceMode::Detailed);
    for (aura, lands) in [(0, [3, 5, 6]), (1, [4, 7, 8])] {
        Driver::cast(&mut g, CardId(aura));
        let target = Driver::request(&mut g, u64::MAX);
        let enchanted = target
            .pick_one(&Candidate::Player {
                player: PlayerId(1),
            })
            .unwrap();
        g.respond(target.player, target.id, enchanted).unwrap();
        Driver::pay(&mut g, &lands);
        settle(&mut g);
    }
    let [disturbance, predation, jace] = [0, 1, 2].map(|card| Driver::object(&g, card));
    let bears = [9, 10, 11].map(|card| Driver::object(&g, card));
    let player = Candidate::Player {
        player: PlayerId(1),
    };
    declare(
        &mut g,
        &[
            (bears[0], player.clone()),
            (bears[1], player),
            (bears[2], Candidate::Object { object: jace }),
        ],
    );
    put_triggers_on_stack(&mut g);
    assert_eq!(triggers_from(&g, disturbance), 1);
    assert_eq!(triggers_from(&g, predation), 2);
    assert_recoverable_pending(&g);
    settle(&mut g);

    let zombies: Vec<_> = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.controller)
        .collect();
    // The attacker is the Curse's controller, who creates the first token.
    // Its instruction for each attacking opponent has no further recipient.
    assert_eq!(zombies, [PlayerId(0)]);
    assert_eq!(
        bears.map(|bear| g.current(bear).unwrap().plus_one_counters.clone()),
        [1.into(), 1.into(), 0.into()]
    );
    assert_recoverable((&g).into());
}

#[test]
fn a_grouped_destination_union_matches_once() {
    let mut definitions = compiled(&[SENSOR, JACE, CHANDRA], true);
    let sensor = &mut definitions[0];
    let mtg_contracts::TriggerCondition::Event { pattern, .. } = &mut sensor.triggered[0].condition;
    let EventPattern::AttackDeclaration {
        defender,
        per_defender,
        ..
    } = pattern
    else {
        panic!("Sensor reads the declaration");
    };
    defender.as_mut().unwrap().planeswalker_controller = Some(PlayerExpr::EachPlayer);
    *per_defender = false;
    sensor.capabilities = sensor.requirements();
    assert_eq!(definition_tiers(sensor).unwrap(), Tiers::EXECUTES);

    let board = board_with(definitions, TurnStep::BeginningCombat)
        .seats(4)
        .card("Long-Range Sensor", 0, 0, Zone::Battlefield)
        .card("Jace Beleren", 1, 1, Zone::Battlefield)
        .card("Chandra, Novice Pyromancer", 1, 1, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(add_bears(board, 4)), TraceMode::Detailed);
    let [sensor, jace, chandra] = [0, 1, 2].map(|card| Driver::object(&g, card));
    let bears = [3, 4, 5, 6].map(|card| Driver::object(&g, card));
    declare(
        &mut g,
        &[
            (bears[0], Candidate::Object { object: jace }),
            (bears[1], Candidate::Object { object: chandra }),
            (
                bears[2],
                Candidate::Player {
                    player: PlayerId(1),
                },
            ),
            (
                bears[3],
                Candidate::Player {
                    player: PlayerId(2),
                },
            ),
        ],
    );
    put_triggers_on_stack(&mut g);
    assert_eq!(triggers_from(&g, sensor), 1);
    assert!(matches!(
        &g.state.rules.stack[0].kind,
        StackKind::Triggered { witness: TriggerEventWitness::AttackDeclared { attackers, per_defender: false, .. }, .. }
            if attackers.len() == 4
    ));
    assert_recoverable_pending(&g);
    settle(&mut g);
    assert_eq!(charge(&g, sensor), 1.into());
    assert_recoverable((&g).into());
}

/// CR 508.1h, 508.3a, 508.5, 506.4c and 800.4a: conceding removes the
/// planeswalker during the cost window. The attack remembers whom it was
/// declared at when it succeeds and generates no occurrence if payment fails.
#[test]
fn a_planeswalker_that_leaves_during_payment_is_still_the_chosen_destination() {
    let board = board(&[GAHIJI, BAIRD, JACE], TurnStep::BeginningCombat)
        .seats(4)
        .card("Gahiji, Honored One", 0, 0, Zone::Battlefield)
        .card("Baird, Steward of Argive", 1, 1, Zone::Battlefield)
        .card("Jace Beleren", 1, 1, Zone::Battlefield)
        .card("Plains", 0, 0, Zone::Battlefield);
    let prepared = prepare(add_bears(board, 1));
    for finish_payment in [false, true] {
        let mut g = Game::with_trace(prepared.clone(), TraceMode::Detailed);
        let [gahiji, jace, bear] = [0, 2, 4].map(|card| Driver::object(&g, card));
        declare(&mut g, &[(bear, Candidate::Object { object: jace })]);
        let decision = Driver::request(&mut g, u64::MAX);
        assert!(matches!(&decision.shape, Shape::Pay { cost, .. } if cost.generic == 1.into()));
        if !finish_payment {
            g.respond(
                decision.player,
                decision.id,
                Answer::Pay {
                    pay: PayAnswer::Finish {
                        undo_on_failure: true,
                    },
                },
            )
            .unwrap();
            assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Attackers);
            assert!(g.state.rules.combat.is_empty());
            assert!(g.state.rules.pending_triggers.is_empty());
            assert_eq!(triggers_from(&g, gahiji), 0);
            assert_recoverable((&g).into());
            continue;
        }

        g.concede(PlayerId(1)).unwrap();
        assert!(matches!(
            Driver::request(&mut g, u64::MAX).shape,
            Shape::Pay { .. }
        ));
        assert!(g.current(jace).is_err());
        assert_recoverable_pending(&g);
        Driver::pay(&mut g, &[3]);
        put_triggers_on_stack(&mut g);
        assert!(g.state.rules.combat[0].defender_removed);
        assert_eq!(triggers_from(&g, gahiji), 1);
        assert!(matches!(
            &g.state.rules.stack[0].kind,
            StackKind::Triggered { witness: TriggerEventWitness::CreatureAttacked {
                defender: AttackDestination::Planeswalker { object, controller }, .. }, .. }
                if *object == jace && *controller == PlayerId(1)
        ));
        assert_recoverable_pending(&g);
        settle(&mut g);
        assert_eq!(g.characteristics(bear).unwrap().power, Some(4.into()));
        assert_recoverable((&g).into());
    }
}

#[test]
fn annihilator_keeps_the_defending_seat_after_the_planeswalker_leaves() {
    let board = board(&[CRUSHER, JACE, RESCUE], TurnStep::BeginningCombat)
        .card("Ulamog's Crusher", 0, 0, Zone::Battlefield)
        .card("Jace Beleren", 1, 1, Zone::Battlefield)
        .permanent_or_hand("Rescue", 1, 1, true)
        .card("Island", 1, 1, Zone::Battlefield)
        .card("Plains", 1, 1, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
    let [crusher, jace] = [0, 1].map(|card| Driver::object(&g, card));
    declare(&mut g, &[(crusher, Candidate::Object { object: jace })]);
    put_triggers_on_stack(&mut g);
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(2));
    let target = Driver::request(&mut g, u64::MAX);
    g.respond(target.player, target.id, target.targets(vec![jace]))
        .unwrap();
    Driver::pay(&mut g, &[3]);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && g.current(jace).is_err()
    });
    assert_eq!(triggers_from(&g, crusher), 1);
    assert_recoverable_pending(&g);

    let decision = (0..16)
        .find_map(|_| {
            let decision = Driver::request(&mut g, u64::MAX);
            if decision.reason == Reason::Sacrifice {
                return Some(decision);
            }
            assert_eq!(decision.reason, Reason::Priority);
            Driver::pass(&mut g);
            None
        })
        .expect("annihilator asks the defending player to sacrifice");
    assert_eq!(decision.player, PlayerId(1));
    let lands = [3, 4].map(|card| Driver::object(&g, card));
    assert_eq!(decision.objects_offered(), lands);
    assert_recoverable_pending(&g);
    let picks = vec![
        lands
            .iter()
            .map(|object| {
                decision
                    .index(&Candidate::Object { object: *object })
                    .unwrap()
            })
            .collect(),
    ];
    g.respond(decision.player, decision.id, Answer::Pick { picks })
        .unwrap();
    settle(&mut g);
    assert!(lands.into_iter().all(|land| g.current(land).is_err()));
    assert_recoverable((&g).into());
}

/// CR 508.1k, 506.5 and 702.149a: a creature sacrificed to pay for the
/// attack is no longer a companion for exalted or training.
#[test]
fn alone_and_greater_power_use_the_same_actual_attacker_rows() {
    let board = board(
        &[BAIRD, CATHEDRAL, SHARPSHOOTER, TOWER],
        TurnStep::BeginningCombat,
    )
    .card("Apprentice Sharpshooter", 0, 0, Zone::Battlefield)
    .card("Grizzly Bears", 0, 0, Zone::Battlefield)
    .card("Cathedral of War", 0, 0, Zone::Battlefield)
    .card("Phyrexian Tower", 0, 0, Zone::Battlefield)
    .card("Baird, Steward of Argive", 1, 1, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
    let [sharpshooter, bear, cathedral, tower] = [0, 1, 2, 3].map(|card| Driver::object(&g, card));
    let defender = Candidate::Player {
        player: PlayerId(1),
    };
    declare(
        &mut g,
        &[(sharpshooter, defender.clone()), (bear, defender)],
    );
    let payment = Driver::request(&mut g, u64::MAX);
    let source = payment
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: tower },
        })
        .unwrap();
    g.respond(
        payment.player,
        payment.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    let ability = Driver::request(&mut g, u64::MAX);
    let sacrifice = ability
        .pick_one(&Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
        })
        .unwrap();
    g.respond(ability.player, ability.id, sacrifice).unwrap();
    Driver::pick_object(&mut g, bear);
    Driver::pay(&mut g, &[]);
    put_triggers_on_stack(&mut g);
    assert_eq!(g.state.rules.combat.len(), 1);
    assert_eq!(g.state.rules.combat[0].attacker, sharpshooter);
    assert_eq!(triggers_from(&g, cathedral), 1);
    assert_eq!(triggers_from(&g, sharpshooter), 0);
    assert_recoverable_pending(&g);
    settle(&mut g);
    assert_eq!(
        g.characteristics(sharpshooter).unwrap().power,
        Some(2.into())
    );
    assert_eq!(
        g.current(sharpshooter).unwrap().plus_one_counters,
        Quantity::zero()
    );
    assert_recoverable((&g).into());
}

#[test]
fn grouped_creature_references_reject_at_the_trigger_grouping() {
    for source in [SABOTAGE, WARMONGER] {
        let result = mtg_witness::compile_pinned(source);
        let mtg_compiler::CompileResult::Unsupported { reason, .. } = result else {
            panic!("grouped creature event must reject: {result:?}");
        };
        assert_eq!(reason, "trigger:attacks:grouping");
    }
}

/// CR 508.4: a creature put onto the battlefield attacking never attacked.
/// Model its combat membership on the fixture after the ordinary entry.
#[test]
fn an_entering_creature_added_to_combat_does_not_declare_an_attack() {
    let board = board(&[GAHIJI, SENSOR], TurnStep::BeginningCombat)
        .seats(4)
        .card("Gahiji, Honored One", 0, 0, Zone::Battlefield)
        .card("Long-Range Sensor", 0, 0, Zone::Battlefield)
        .card("Grizzly Bears", 0, 0, Zone::Battlefield)
        .permanent_or_hand("Grizzly Bears", 0, 0, true);
    let mut g = Game::new(prepare(board));
    let [sensor, declared, entering] = [1, 2, 3].map(|card| Driver::object(&g, card));
    declare(
        &mut g,
        &[(
            declared,
            Candidate::Player {
                player: PlayerId(1),
            },
        )],
    );
    settle(&mut g);
    assert_eq!(charge(&g, sensor), 1.into());
    g.commit(
        ProposedEvent::Move {
            object: entering,
            destination: Zone::Battlefield,
        },
        BatchCause::Fixture,
    )
    .unwrap();
    let entrant = Driver::object(&g, 3);
    let mut attack = g.state.rules.combat[0].clone();
    attack.attacker = entrant;
    g.state.rules.combat.push(attack);
    assert!(g.state.rules.pending_triggers.is_empty());
    assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
    g.validate_state().unwrap();
    assert_eq!(g.characteristics(entrant).unwrap().power, Some(2.into()));
    assert_eq!(charge(&g, sensor), 1.into());
}
