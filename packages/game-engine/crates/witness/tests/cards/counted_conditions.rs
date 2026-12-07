//! Public counted sets at collection and resolution (CR 603.4, 608.2a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const KEZZERDRIX: &str = record!("1523671c-0cf4-442c-a5f8-c74ae31016e6");
const CRYPT: &str = record!("1573f7f9-672c-421a-b1ac-3d0d8aea59ca");
const DESERT: &str = record!("195107ad-879d-4b02-a44a-a3ba70fedf88");
const MUSE: &str = record!("2825ff5a-5340-4494-bfde-80f6f5bce5a2");
const CAMEL: &str = record!("525d1562-4fb6-4df3-ab6d-ab6a94c866e0");
const ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const REGENT: &str = record!("71b5fdf2-4475-4102-85eb-9be164a9ae29");
const STUDY: &str = record!("7bff8d4a-1c7d-48b8-b3e3-737dd6f01823");
const LESSON: &str = record!("9ae1fded-2e77-498a-98e7-4a4908447175");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const DEFENSE: &str = record!("e7e1b166-9267-426d-897d-24903327b48d");
const SENTRIES: &str = record!("fb3a0910-a582-41ef-b5b9-3cda1f1cd5ce");

fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &card in cards {
        let result = mtg_witness::compile_pinned(card);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen counted-set witness did not lower: {result:?}");
        };
        assert!(
            definition_tiers(&definition)
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "counted-conditions")
        .seats(4)
        .step(TurnStep::PrecombatMain)
}

fn pass_until(game: &mut Game, stop: impl Fn(&Game, &Decision<Rules>) -> bool) -> Decision<Rules> {
    for _ in 0..128 {
        let decision = Driver::request(game, 1);
        if stop(game, &decision) {
            return decision;
        }
        let answer = mtg_witness::temporary::pass(&decision);
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("expected decision was not reached at {:?}", game.turn());
}

fn upkeep(game: &mut Game, turn: u64, active: u8) {
    let decision = pass_until(game, |game, decision| {
        assert!(game.turn().number <= turn);
        decision.reason == Reason::Priority
            && game.turn().number == turn
            && game.turn().step == TurnStep::Upkeep
    });
    assert_eq!(decision.player, PlayerId(active));
    assert_eq!(game.active_player(), Some(PlayerId(active)));
    assert_eq!(game.live_players().len(), 4);
}

fn priority(game: &mut Game, seat: u8) {
    let turn = game.turn().clone();
    pass_until(game, |game, decision| {
        assert_eq!(*game.turn(), turn);
        decision.reason == Reason::Priority && decision.player == PlayerId(seat)
    });
}

fn on_stack(game: &Game, source: u32) -> bool {
    game.state
        .rules
        .stack
        .iter()
        .any(|entry| entry.source.is_some_and(|id| id.card == CardId(source)))
}

fn settle(game: &mut Game) {
    let turn = game.turn().clone();
    pass_until(game, |game, decision| {
        assert_eq!(*game.turn(), turn);
        decision.reason == Reason::Priority && game.state.rules.stack.is_empty()
    });
}

fn restore(game: &mut Game) {
    assert_recoverable_pending(game);
    *game = restore_snapshot(game, &game.snapshot().unwrap());
}

fn target(game: &mut Game, entity: TargetEntity) {
    let decision = Driver::request(game, 1);
    assert!(matches!(decision.reason, Reason::Targets { .. }));
    game.respond(
        decision.player,
        decision.id,
        decision.entity_targets(vec![entity]),
    )
    .unwrap();
}

fn bolt(game: &mut Game, spell: u32, victim: u32, mountain: u32) {
    Driver::cast(game, CardId(spell));
    let object = Driver::object(game, victim);
    target(game, TargetEntity::Object { object });
    Driver::pay(game, &[mountain]);
}

#[test]
fn opponents_creatures_are_counted_at_both_checks() {
    for (opponent_has_creature, responds, expected_life) in
        [(false, false, 36), (true, false, 40), (false, true, 40)]
    {
        let scenario = board(&[KEZZERDRIX, ALARM, ORNITHOPTER])
            .card("Kezzerdrix", 0, 0, Zone::Battlefield)
            .permanent_or_hand("Raise the Alarm", 3, 3, true)
            .card("Plains", 3, 3, Zone::Battlefield)
            .card("Plains", 3, 3, Zone::Battlefield);
        let scenario = if opponent_has_creature {
            // The last opponent controls a creature owned by the source's controller.
            scenario.card("Ornithopter", 0, 3, Zone::Battlefield)
        } else {
            scenario.card("Ornithopter", 3, 0, Zone::Battlefield)
        };
        let mut game = Game::new(scenario.libraries("Island", 3).prepare());
        assert_eq!(game.turn().number, 1);
        for (turn, active) in [(2, 1), (3, 2), (4, 3)] {
            upkeep(&mut game, turn, active);
            assert!(!on_stack(&game, 0));
            assert_eq!(game.state.rules.players[0].life, 40.into());
        }
        upkeep(&mut game, 5, 0);
        assert_eq!(on_stack(&game, 0), !opponent_has_creature);
        if responds {
            priority(&mut game, 3);
            Driver::cast(&mut game, CardId(1));
            Driver::pay(&mut game, &[2, 3]);
        }
        restore(&mut game);
        settle(&mut game);
        assert_eq!(game.state.rules.players[0].life, expected_life.into());
        if responds {
            assert_eq!(
                game.state
                    .rules
                    .objects
                    .values()
                    .filter(|object| object.zone == Zone::Battlefield
                        && object.controller == PlayerId(3)
                        && game.state.rules.tokens.contains_key(&object.id.card))
                    .count(),
                2
            );
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn explicit_battlefield_count_excludes_the_entering_source() {
    for other_creatures in [4, 5] {
        let mut scenario =
            board(&[REGENT, ORNITHOPTER]).permanent_or_hand("Deathbringer Regent", 0, 0, true);
        for _ in 0..7 {
            scenario = scenario.card("Swamp", 0, 0, Zone::Battlefield);
        }
        for seat in (0..4).cycle().take(other_creatures) {
            scenario = scenario.card("Ornithopter", seat, seat, Zone::Battlefield);
        }
        let mut game = Game::new(scenario.libraries("Island", 3).prepare());
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1, 2, 3, 4, 5, 6, 7]);
        let decision = pass_until(&mut game, |game, decision| {
            decision.reason == Reason::Priority
                && game.zone(Driver::object(game, 0)) == Some(Zone::Battlefield)
        });
        assert_eq!(decision.player, PlayerId(0));
        assert_eq!(on_stack(&game, 0), other_creatures == 5);
        restore(&mut game);
        settle(&mut game);
        assert_eq!(game.zone(Driver::object(&game, 0)), Some(Zone::Battlefield));
        for card in 8..8 + other_creatures as u32 {
            let expected = if other_creatures == 5 {
                Zone::Graveyard {
                    owner: PlayerId(((card - 8) % 4) as u8),
                }
            } else {
                Zone::Battlefield
            };
            assert_eq!(game.zone(Driver::object(&game, card)), Some(expected));
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn either_desert_clause_suffices_and_the_graveyard_is_rechecked() {
    for (zone, control, exile, triggers, discards) in [
        (Zone::Battlefield, 0, false, true, true),
        (Zone::Graveyard { owner: PlayerId(0) }, 0, false, true, true),
        (Zone::Graveyard { owner: PlayerId(0) }, 0, true, true, false),
        (Zone::Battlefield, 2, false, false, false),
    ] {
        let mut game = Game::new(
            board(&[CAMEL, CRYPT, DESERT])
                .card("Wretched Camel", 0, 0, Zone::Battlefield)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .card("Mountain", 0, 0, Zone::Battlefield)
                .card("Desert", 0, control, zone)
                .card("Tormod's Crypt", 2, 2, Zone::Battlefield)
                .permanent_or_hand("Forest", 3, 3, true)
                .libraries("Island", 3)
                .prepare(),
        );
        bolt(&mut game, 1, 0, 2);
        for _ in 0..4 {
            Driver::pass(&mut game);
        }
        if triggers {
            target(
                &mut game,
                TargetEntity::Player {
                    player: PlayerId(3),
                },
            );
        }
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(on_stack(&game, 0), triggers);
        if exile {
            priority(&mut game, 2);
            let object = Driver::object(&game, 4);
            Driver::action(
                &mut game,
                Action::ActivateAbility {
                    object,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            target(
                &mut game,
                TargetEntity::Player {
                    player: PlayerId(0),
                },
            );
        }
        restore(&mut game);
        if discards {
            let decision = pass_until(&mut game, |_, decision| {
                decision.reason == Reason::ResolveDiscard
            });
            assert_eq!(decision.player, PlayerId(3));
            let forest = Driver::object(&game, 5);
            game.respond(
                decision.player,
                decision.id,
                decision.pick_objects(vec![forest]),
            )
            .unwrap();
        }
        settle(&mut game);
        let expected = if discards {
            Zone::Graveyard { owner: PlayerId(3) }
        } else {
            Zone::Hand { owner: PlayerId(3) }
        };
        assert_eq!(game.zone(Driver::object(&game, 5)), Some(expected));
        if exile {
            assert!(matches!(
                game.zone(Driver::object(&game, 3)),
                Some(Zone::Exile)
            ));
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn graveyard_subtype_requires_the_ability_controllers_lesson() {
    for owner in [0, 2] {
        let mut game = Game::new(
            board(&[SENTRIES, LESSON])
                .card("Walltop Sentries", 0, 0, Zone::Battlefield)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .card("Mountain", 0, 0, Zone::Battlefield)
                .card(
                    "Introduction to Prophecy",
                    owner,
                    owner,
                    Zone::Graveyard {
                        owner: PlayerId(owner),
                    },
                )
                .libraries("Island", 3)
                .prepare(),
        );
        bolt(&mut game, 1, 0, 2);
        for _ in 0..4 {
            Driver::pass(&mut game);
        }
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(on_stack(&game, 0), owner == 0);
        restore(&mut game);
        settle(&mut game);
        assert_eq!(
            game.state.rules.players[0].life,
            if owner == 0 { 42 } else { 40 }.into()
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn public_hand_size_is_rechecked_for_the_upkeep_player() {
    for (hand_size, responds, expected_life) in [(2, false, 37), (2, true, 40), (3, false, 40)] {
        let mut scenario = board(&[MUSE, STUDY])
            .card("Lavaborn Muse", 0, 0, Zone::Battlefield)
            .permanent_or_hand("Quick Study", 1, 1, true)
            .card("Island", 1, 1, Zone::Battlefield)
            .card("Island", 1, 1, Zone::Battlefield)
            .card("Island", 1, 1, Zone::Battlefield);
        for _ in 1..hand_size {
            scenario = scenario.permanent_or_hand("Forest", 1, 1, true);
        }
        let mut game = Game::new(scenario.libraries("Island", 3).prepare());
        assert_eq!(game.turn().number, 1);
        upkeep(&mut game, 2, 1);
        assert_eq!(on_stack(&game, 0), hand_size == 2);
        if responds {
            Driver::cast(&mut game, CardId(1));
            Driver::pay(&mut game, &[2, 3, 4]);
        }
        restore(&mut game);
        settle(&mut game);
        assert_eq!(game.state.rules.players[1].life, expected_life.into());
        assert_eq!(game.state.rules.players[0].life, 40.into());
        if responds {
            assert_eq!(
                game.state
                    .rules
                    .objects
                    .values()
                    .filter(|object| { object.zone == Zone::Hand { owner: PlayerId(1) } })
                    .count(),
                3
            );
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn singular_opponent_threshold_remains_fenced_at_triggers() {
    let result = mtg_witness::compile_pinned(DEFENSE);
    assert!(
        matches!(&result, CompileResult::Unsupported { path, reason }
            if path == "abilities.condition"
                && reason.starts_with("intervening_if:control_count:")
                && reason.ends_with("condition:measure")),
        "{result:?}"
    );
}
