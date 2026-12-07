//! Frozen witnesses for settled turn history at CR 602.5 and 603.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{ExecutionTier, LibraryPartitionDestination, definition_tiers};
use mtg_core::{HistoryFact, testkit::*};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const VULTURE: &str = record!("169d24f3-a308-4a2e-ae25-85dae448994e");
const CLAW: &str = record!("031cfc7d-8bda-454b-b88a-15d3f5fe47e2");
const SOOTHSAYER: &str = record!("0c0940c6-8126-4d58-809e-871cf8588ef9");
const RESPONSE: &str = record!("0fe66bc0-8eda-4625-a068-6a5de826466f");
const SHADE: &str = record!("083ea8b0-ff2a-406e-90f1-668f33443747");
const EPHARA: &str = record!("5968ecb5-5728-429f-9324-0c108820ebe8");
const OATH: &str = record!("0bd7fd12-a0b7-4b4e-8a33-cace6e6bd6d1");
const MIRAGE: &str = record!("60733a3a-dfc9-429a-af2d-f0ce9a58d533");
const RECLUSE: &str = record!("9ad999fe-889a-426a-86b3-c0c311b82041");
const PROWLER: &str = record!("63e86054-5e9c-48fe-92a1-b71aeb6ee57f");
const KNIGHT: &str = record!("3b4eaa50-dff6-4825-97da-42b2f5554218");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const ANIMATE_LAND: &str = record!("b2bd58ea-b2c6-47f1-b082-7969f093bbc6");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const MEMNARCH: &str = record!("52d8e70b-7e94-4e17-811f-70afe39ff9bd");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const NEONATE: &str = record!("a9a1d92d-150b-48e1-b41b-dd746b7c1626");
const YSHTOLA: &str = record!("3268251a-8292-44f9-9267-c961b182f739");
const TAINTED_STRIKE: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const SYGG: &str = record!("cd4db500-0017-46c6-be94-1bf48f686b6a");
const TARFIRE: &str = record!("ff5502d2-37f5-4ad5-bee2-3a03ec973268");
const JYSCAL: &str = record!("52791629-0f22-4023-bb04-c829d1600568");
const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
const SPIKE_FEEDER: &str = record!("5b147eab-39dd-4c2a-8f59-d778037788aa");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");
const GEMSTONE_ARRAY: &str = record!("91303465-4b98-4ecc-82f4-cfd2f9a0f8a7");
const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const ELANOR: &str = record!("ad4c39d6-a8b3-4dd9-816d-09761fc9651d");
const TRIBUTE: &str = record!("ba0fc2ca-7084-454a-9d4e-5cbca945a7ca");

mod counters_placed;
mod greatest_life_loss;
mod sacrificed;

fn board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &card in cards {
        let result = mtg_witness::compile_pinned(card);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen turn-history witness did not lower: {result:?}");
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
    Board::new(catalog, "turn-history").step(TurnStep::PrecombatMain)
}

fn pass_until(game: &mut Game, stop: impl Fn(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..160 {
        let decision = Driver::request(game, 1);
        if stop(game, &decision) {
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => mtg_witness::temporary::pass(&decision),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Blockers => decision.block(vec![]),
            _ => panic!("unexpected decision: {decision:?} at {:?}", game.turn()),
        };
        game.respond(decision.player, decision.id, answer).unwrap();
    }
    panic!("expected decision was not reached");
}

fn step(game: &mut Game, turn: u32, step: TurnStep) {
    pass_until(game, |game, decision| {
        decision.reason == Reason::Priority
            && game.turn().number == u64::from(turn)
            && game.turn().step == step
    });
}

fn settle(game: &mut Game) {
    pass_until(game, |game, decision| {
        decision.reason == Reason::Priority && game.state.rules.stack.is_empty()
    });
}

fn target(game: &mut Game, entity: TargetEntity) {
    let decision = Driver::request(game, 1);
    let answer = decision.entity_targets(vec![entity]);
    game.respond(decision.player, decision.id, answer).unwrap();
}

fn cast(game: &mut Game, card: u32, entity: Option<TargetEntity>, mana: &[u32]) {
    let object = Driver::object(game, card);
    let decision = Driver::request(game, 1);
    assert!(
        decision
            .index(&Candidate::Action {
                action: Action::Cast { card: object }
            })
            .is_some(),
        "{card} at {:?}: {decision:?}",
        game.turn()
    );
    Driver::cast(game, CardId(card));
    if let Some(entity) = entity {
        target(game, entity);
    }
    Driver::pay(game, mana);
    settle(game);
}

fn activation(game: &Game, card: u32, index: u32) -> Action<Rules> {
    Action::ActivateAbility {
        object: Driver::object(game, card),
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

fn counters(game: &Game, card: u32) -> Quantity {
    game.current(Driver::object(game, card))
        .unwrap()
        .plus_one_counters
        .clone()
}

fn checkpoint(game: &mut Game, card: u32, triggers: bool) {
    let source = Driver::object(game, card);
    assert_eq!(
        game.state
            .rules
            .stack
            .iter()
            .any(|entry| entry.source == Some(source)),
        triggers
    );
    assert_recoverable_pending(game);
    *game = restore_snapshot(game, &game.snapshot().unwrap());
}

fn tokens_created(game: &Game) -> usize {
    turn_history(game, 0)
        .filter(|fact| matches!(fact, HistoryFact::CreatedToken {}))
        .count()
}

fn healing_salve(game: &mut Game, card: u32, seat: u8, mode: u8, mana: &[u32]) {
    Driver::cast(game, CardId(card));
    let decision = Driver::request(game, 1);
    let mode = decision
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask, .. } if *mask == mode))
        .unwrap();
    game.respond(
        decision.player,
        decision.id,
        decision.pick_one(mode).unwrap(),
    )
    .unwrap();
    target(
        game,
        TargetEntity::Player {
            player: PlayerId(seat),
        },
    );
    Driver::pay(game, mana);
    settle(game);
}

#[test]
fn opponent_life_loss_intervenes_and_permits_activation() {
    for (salve, payment, victim, triggers) in [
        (false, false, 1, true),
        (true, false, 1, false),
        (false, false, 0, false),
        (true, true, 1, true),
    ] {
        let mut game = Game::new(
            board(&[VULTURE, CLAW, SALVE, GREED])
                .permanent_or_hand("Lion Vulture", 0, 0, false)
                .permanent_or_hand("Hired Claw", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Healing Salve", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Greed", 1, 1, false)
                .permanent_or_hand("Swamp", 1, 1, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .libraries("Island", 6)
                .prepare(),
        );
        let action = Candidate::Action {
            action: activation(&game, 1, 0),
        };
        assert!(Driver::request(&mut game, 1).index(&action).is_none());
        if salve {
            healing_salve(&mut game, 3, 1, 2, &[5]);
        }
        cast(
            &mut game,
            2,
            Some(TargetEntity::Player {
                player: PlayerId(victim),
            }),
            &[4],
        );
        if payment {
            Driver::pass(&mut game);
            let greed = activation(&game, 6, 0);
            Driver::action(&mut game, greed);
            Driver::pay(&mut game, &[7]);
            settle(&mut game);
        }
        assert_eq!(
            Driver::request(&mut game, 1).index(&action).is_some(),
            triggers
        );
        assert_eq!(
            game.state.rules.players[1].life,
            if payment {
                38
            } else if !salve && victim == 1 {
                37
            } else {
                40
            }
            .into()
        );
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, triggers);
        settle(&mut game);
        assert_eq!(counters(&game, 0), i64::from(triggers).into());
        assert_eq!(
            turn_history(&game, 0)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count(),
            usize::from(triggers)
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn either_arm_of_life_change_can_collect_and_resolve_the_trigger() {
    for (gain, loss) in [(false, false), (true, false), (false, true)] {
        let mut game = Game::new(
            board(&[SOOTHSAYER, SALVE])
                .permanent_or_hand("Starlit Soothsayer", 0, 0, false)
                .permanent_or_hand("Healing Salve", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .library_card("Island", 0)
                .empty_libraries()
                .prepare(),
        );
        if gain {
            healing_salve(&mut game, 1, 0, 1, &[3]);
        }
        if loss {
            cast(
                &mut game,
                2,
                Some(TargetEntity::Player {
                    player: PlayerId(0),
                }),
                &[4],
            );
        }
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, gain || loss);
        if gain || loss {
            pass_until(&mut game, |_, decision| {
                matches!(
                    decision.reason,
                    Reason::LibraryPartition {
                        destination: LibraryPartitionDestination::Graveyard
                    }
                )
            });
            let top = Driver::object(&game, 5);
            Driver::pick_object(&mut game, top);
            settle(&mut game);
            assert_eq!(
                game.zone(Driver::object(&game, 5)),
                Some(Zone::Graveyard { owner: PlayerId(0) })
            );
        }
        assert_recoverable((&game).into());
    }
}

#[test]
fn last_turn_is_the_previous_table_turn_and_ages_out() {
    let mut game = Game::new(
        board(&[RESPONSE])
            .permanent_or_hand("First Response", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Lightning Bolt", 1, 1, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 1, 1, false)
            .libraries("Island", 6)
            .prepare(),
    );
    cast(
        &mut game,
        1,
        Some(TargetEntity::Player {
            player: PlayerId(0),
        }),
        &[3],
    );
    step(&mut game, 2, TurnStep::Upkeep);
    checkpoint(&mut game, 0, true);
    settle(&mut game);
    assert_eq!(tokens_created(&game), 1);
    step(&mut game, 3, TurnStep::Upkeep);
    checkpoint(&mut game, 0, false);
    pass_until(&mut game, |_, decision| {
        decision.reason == Reason::Priority && decision.player == PlayerId(1)
    });
    cast(
        &mut game,
        2,
        Some(TargetEntity::Player {
            player: PlayerId(0),
        }),
        &[4],
    );
    assert_eq!(tokens_created(&game), 0);
    step(&mut game, 4, TurnStep::Upkeep);
    checkpoint(&mut game, 0, true);
    settle(&mut game);
    assert_eq!(tokens_created(&game), 1);
    assert_recoverable((&game).into());
}

#[test]
fn graveyard_move_uses_the_battlefield_appearance_and_route() {
    for (permanent, spell, animate, triggers) in [
        ("Sol Ring", "Shatter", false, true),
        ("Grizzly Bears", "Lightning Bolt", false, true),
        ("Ornithopter", "Lightning Bolt", false, true),
        ("Mountain", "Lightning Bolt", true, true),
        ("Ornithopter", "Unsummon", false, false),
    ] {
        let mut game = Game::new(
            board(&[SHADE, ANIMATE_LAND, ORNITHOPTER])
                .permanent_or_hand("Ichor Shade", 0, 0, false)
                .permanent_or_hand(permanent, 1, 1, false)
                .permanent_or_hand(spell, 0, 0, true)
                .permanent_or_hand("Animate Land", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Forest", 6)
                .prepare(),
        );
        let object = Driver::object(&game, 1);
        let entity = Some(TargetEntity::Object { object });
        if animate {
            cast(&mut game, 3, entity, &[6]);
            assert!(
                game.characteristics(object)
                    .unwrap()
                    .has_type(CardKind::Creature)
            );
        }
        let mana: &[u32] = match spell {
            "Shatter" => &[4, 5],
            "Unsummon" => &[7],
            _ => &[4],
        };
        cast(&mut game, 2, entity, mana);
        assert_eq!(
            game.zone(Driver::object(&game, 1)),
            Some(if triggers {
                Zone::Graveyard { owner: PlayerId(1) }
            } else {
                Zone::Hand { owner: PlayerId(1) }
            })
        );
        if animate {
            let current = Driver::object(&game, 1);
            assert!(
                !game
                    .characteristics(current)
                    .unwrap()
                    .has_type(CardKind::Creature)
            );
        }
        assert_eq!(
            turn_history(&game, 1)
                .filter(|fact| matches!(
                    fact,
                    HistoryFact::Moved {
                        from: Some(Zone::Battlefield),
                        to: Some(Zone::Graveyard { .. }),
                        ..
                    }
                ))
                .count(),
            usize::from(triggers)
        );
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, triggers);
        settle(&mut game);
        assert_eq!(counters(&game, 0), i64::from(triggers).into());
        // Seat 0's next end step (turn 5, after seats 1-3's turns).
        step(&mut game, 5, TurnStep::End);
        checkpoint(&mut game, 0, false);
        assert_eq!(counters(&game, 0), i64::from(triggers).into());
        assert_recoverable((&game).into());
    }
}

#[test]
fn arrival_remembers_who_controlled_the_planeswalker_as_it_entered() {
    for caster in [0, 1] {
        let thief = 1 - caster;
        let mut setup = board(&[OATH, JACE, MEMNARCH])
            .permanent_or_hand("Oath of Liliana", 0, 0, false)
            .permanent_or_hand("Jace Beleren", caster, caster, true)
            .permanent_or_hand("Memnarch", thief, thief, false);
        for seat in [caster, thief] {
            for _ in 0..7 {
                setup = setup.permanent_or_hand("Island", seat, seat, false);
            }
        }
        let mut game = Game::new(setup.libraries("Forest", 6).prepare());
        let turn = u32::from(caster) + 1;
        step(&mut game, turn, TurnStep::PrecombatMain);
        cast(&mut game, 1, None, &[3, 4, 5]);
        let walker = Driver::object(&game, 1);
        assert_eq!(game.current(walker).unwrap().controller, PlayerId(caster));
        for (index, mana) in [(0, &[10, 11, 12][..]), (1, &[13, 14, 15, 16][..])] {
            pass_until(&mut game, |_, decision| {
                decision.reason == Reason::Priority && decision.player == PlayerId(thief)
            });
            let ability = activation(&game, 2, index);
            Driver::action(&mut game, ability);
            target(&mut game, TargetEntity::Object { object: walker });
            Driver::pay(&mut game, mana);
            settle(&mut game);
        }
        assert_eq!(game.current(walker).unwrap().controller, PlayerId(thief));
        let triggers = caster == 0;
        step(&mut game, turn, TurnStep::End);
        checkpoint(&mut game, 0, triggers);
        settle(&mut game);
        assert_eq!(tokens_created(&game), usize::from(triggers));
        assert_recoverable((&game).into());
    }
}

#[test]
fn previous_arrival_excludes_the_source_and_expires_after_one_turn() {
    for other in [false, true] {
        let mut game = Game::new(
            board(&[EPHARA, ORNITHOPTER])
                .permanent_or_hand("Ephara, God of the Polis", 0, 0, true)
                .permanent_or_hand("Ornithopter", 0, 0, true)
                .permanent_or_hand("Glorious Anthem", 0, 0, false)
                .permanent_or_hand("Glorious Anthem", 0, 0, false)
                .permanent_or_hand("Rhystic Study", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .libraries("Forest", 6)
                .prepare(),
        );
        cast(&mut game, 0, None, &[5, 6, 7]);
        let ephara = Driver::object(&game, 0);
        assert!(
            game.characteristics(ephara)
                .unwrap()
                .has_type(CardKind::Creature)
        );
        if other {
            cast(&mut game, 1, None, &[]);
        }
        step(&mut game, 2, TurnStep::Upkeep);
        checkpoint(&mut game, 0, other);
        settle(&mut game);
        assert_eq!(
            turn_history(&game, 0)
                .filter(|fact| matches!(fact, HistoryFact::Drew {}))
                .count(),
            usize::from(other),
        );
        step(&mut game, 3, TurnStep::Upkeep);
        checkpoint(&mut game, 0, false);
        assert_recoverable((&game).into());
    }
}

#[test]
fn discard_history_survives_restore_and_a_plain_hand_move_does_not_count() {
    for (source, record) in [("Mysterio's Mirage", MIRAGE), ("Ragged Recluse", RECLUSE)] {
        for discarded in [false, true] {
            let mut game = Game::new(
                board(&[record, PROWLER, NEONATE])
                    .permanent_or_hand(source, 0, 0, false)
                    .permanent_or_hand("Gilt-Blade Prowler", 0, 0, false)
                    .permanent_or_hand("Insolent Neonate", 0, 0, false)
                    .permanent_or_hand("Mountain", 0, 0, true)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .libraries("Forest", 6)
                    .prepare(),
            );
            let prowler = Candidate::Action {
                action: activation(&game, 1, 0),
            };
            assert!(Driver::request(&mut game, 1).index(&prowler).is_none());
            let from_hand = Driver::object(&game, 3);
            if discarded {
                let neonate = activation(&game, 2, 0);
                Driver::action(&mut game, neonate);
                Driver::pick_object(&mut game, from_hand);
                let order = Driver::request(&mut game, 1);
                assert_eq!(order.reason, Reason::OrderCosts);
                let answer = order
                    .pick_one(&Candidate::CostTerm { order: vec![0, 1] })
                    .unwrap();
                game.respond(order.player, order.id, answer).unwrap();
                settle(&mut game);
            } else {
                Driver::action(&mut game, Action::PlayLand { object: from_hand });
            }
            assert_eq!(
                Driver::request(&mut game, 1).index(&prowler).is_some(),
                discarded
            );
            step(&mut game, 1, TurnStep::End);
            checkpoint(&mut game, 0, discarded);
            settle(&mut game);
            if source == "Ragged Recluse" {
                assert_eq!(
                    game.current(Driver::object(&game, 0)).unwrap().face(),
                    if discarded {
                        CardFace::Back
                    } else {
                        CardFace::Front
                    }
                );
            } else {
                assert_eq!(tokens_created(&game), usize::from(discarded));
                // Seat 0's next end step (turn 5, after seats 1-3's turns).
                step(&mut game, 5, TurnStep::End);
                checkpoint(&mut game, 0, false);
                assert_eq!(tokens_created(&game), 0);
            }
            assert_recoverable((&game).into());
        }
    }
}
