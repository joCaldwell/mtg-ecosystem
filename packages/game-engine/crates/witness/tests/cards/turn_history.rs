//! Frozen witnesses for settled turn history at CR 602.5 and 603.4.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::{HistoryFact, testkit::*};

use mtg_witness::record;

const VULTURE: &str = record!("169d24f3-a308-4a2e-ae25-85dae448994e");
const CLAW: &str = record!("031cfc7d-8bda-454b-b88a-15d3f5fe47e2");
const RESPONSE: &str = record!("0fe66bc0-8eda-4625-a068-6a5de826466f");
const MIRAGE: &str = record!("60733a3a-dfc9-429a-af2d-f0ce9a58d533");
const RECLUSE: &str = record!("9ad999fe-889a-426a-86b3-c0c311b82041");
const PROWLER: &str = record!("63e86054-5e9c-48fe-92a1-b71aeb6ee57f");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const GREED: &str = record!("1ff62220-be95-4901-b8d8-812b9a1a1b0a");
const NEONATE: &str = record!("a9a1d92d-150b-48e1-b41b-dd746b7c1626");

fn board(cards: &[&str]) -> Board {
    let catalog = mtg_witness::catalog_defs(cards.iter().copied().map(|raw| {
        let definition = mtg_witness::lower(raw);
        assert!(
            definition_tiers(&definition)
                .unwrap()
                .admits(ExecutionTier::Executes),
            "{}",
            definition.name
        );
        definition
    }));
    Board::from_catalog(catalog, "turn-history")
}

fn pass_until(game: &mut Game, stop: impl Fn(&Game, &Decision<Rules>) -> bool) {
    for _ in 0..160 {
        let decision = Driver::request(game, 1);
        if stop(game, &decision) {
            return;
        }
        let answer = match decision.reason {
            Reason::Priority => default_answer(&decision),
            Reason::Attackers => decision.attack(vec![]),
            Reason::Blockers => decision.block(vec![]),
            _ => panic!("unexpected decision: {decision:?} at {:?}", game.turn()),
        };
        game.reply(&decision, answer);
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
    game.reply(&decision, answer);
}

fn cast(game: &mut Game, card: u32, entity: Option<TargetEntity>, mana: &[u32]) {
    let object = game.obj(card);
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
        object: game.obj(card),
        ability: ActivatedAbilityIdentity::Printed { index },
    }
}

fn checkpoint(game: &mut Game, card: u32, triggers: bool) {
    let source = game.obj(card);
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
                .battlefield(0, "Lion Vulture")
                .battlefield(0, "Hired Claw")
                .hand(0, "Lightning Bolt")
                .hand(0, "Healing Salve")
                .battlefield(0, "Mountain")
                .battlefield(0, "Plains")
                .battlefield(1, "Greed")
                .battlefield(1, "Swamp")
                .battlefield(0, "Mountain")
                .battlefield(0, "Sol Ring")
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
        assert_eq!(
            game.counters(game.obj(0), mtg_contracts::kir::CounterKind::PlusOnePlusOne),
            i64::from(triggers).into()
        );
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
fn last_turn_is_the_previous_table_turn_and_ages_out() {
    let mut game = Game::new(
        board(&[RESPONSE])
            .battlefield(0, "First Response")
            .hand(0, "Lightning Bolt")
            .hand(1, "Lightning Bolt")
            .battlefield(0, "Mountain")
            .battlefield(1, "Mountain")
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
fn discard_history_survives_restore_and_a_plain_hand_move_does_not_count() {
    for (source, record) in [("Mysterio's Mirage", MIRAGE), ("Ragged Recluse", RECLUSE)] {
        for discarded in [false, true] {
            let mut game = Game::new(
                board(&[record, PROWLER, NEONATE])
                    .battlefield(0, source)
                    .battlefield(0, "Gilt-Blade Prowler")
                    .battlefield(0, "Insolent Neonate")
                    .hand(0, "Mountain")
                    .battlefield(0, "Swamp")
                    .libraries("Forest", 6)
                    .prepare(),
            );
            let prowler = Candidate::Action {
                action: activation(&game, 1, 0),
            };
            assert!(Driver::request(&mut game, 1).index(&prowler).is_none());
            let from_hand = game.obj(3);
            if discarded {
                let neonate = activation(&game, 2, 0);
                Driver::action(&mut game, neonate);
                Driver::pick_object(&mut game, from_hand);
                let order = Driver::request(&mut game, 1);
                assert_eq!(order.reason, Reason::OrderCosts);
                let answer = order
                    .pick_one(&Candidate::CostTerm { order: vec![0, 1] })
                    .unwrap();
                game.reply(&order, answer);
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
                    game.current(game.obj(0)).unwrap().face(),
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
