//! CR 119.3, 120.3, 603.4, 800.4i: "if a player lost 4 or more life this
//! turn" reads one player's settled loss, in points, over this turn's rows,
//! departed players included. Gains never offset it, and infect damage to a
//! player loses no life (CR 120.3b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

fn life(game: &Game, seat: usize) -> Quantity {
    game.state.rules.players[seat].life.clone()
}

fn draws(game: &Game, seat: usize) -> usize {
    turn_history(game, seat)
        .filter(|fact| matches!(fact, HistoryFact::Drew {}))
        .count()
}

/// Attack seat 1 with `card` in seat 0's combat; nobody blocks.
fn attack(game: &mut Game, card: u32) {
    let attacker = Driver::object(game, card);
    pass_until(game, |_, decision| decision.reason == Reason::Attackers);
    let decision = Driver::request(game, 1);
    let answer = decision.attack(vec![(attacker, PlayerId(1))]);
    game.respond(decision.player, decision.id, answer).unwrap();
}

/// `seat` pays 2 life to Greed once, with priority in its own main phase.
fn greed(game: &mut Game, card: u32, swamp: u32) {
    let greed = activation(game, card, 0);
    Driver::action(game, greed);
    Driver::pay(game, &[swamp]);
    settle(game);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Loss {
    /// Four combat damage from the pumped Knight.
    Damage,
    /// The same attack with infect gives poison and loses no life.
    Infect,
    /// One Lightning Bolt: three points.
    Short,
    /// Two payments of two with a gain of three between them.
    PaidAroundGain,
    /// Four combat damage, then the loser concedes before the end step.
    Departed,
}

#[test]
fn knight_reads_one_players_settled_loss_at_its_end_step() {
    for loss in [
        Loss::Damage,
        Loss::Infect,
        Loss::Short,
        Loss::PaidAroundGain,
        Loss::Departed,
    ] {
        let mut game = Game::new(
            board(&[KNIGHT, TAINTED_STRIKE, SALVE, GREED])
                .permanent_or_hand("Knight of the Ebon Legion", 0, 0, false)
                .permanent_or_hand("Tainted Strike", 0, 0, true)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Healing Salve", 0, 0, true)
                .permanent_or_hand("Greed", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .libraries("Island", 6)
                .prepare(),
        );
        match loss {
            Loss::Damage | Loss::Infect | Loss::Departed => {
                let pump = activation(&game, 0, 0);
                Driver::action(&mut game, pump);
                Driver::pay(&mut game, &[5, 6, 7]);
                settle(&mut game);
                if loss == Loss::Infect {
                    let knight = Driver::object(&game, 0);
                    cast(
                        &mut game,
                        1,
                        Some(TargetEntity::Object { object: knight }),
                        &[8],
                    );
                }
                attack(&mut game, 0);
                step(&mut game, 1, TurnStep::PostcombatMain);
                let infect = loss == Loss::Infect;
                assert_eq!(life(&game, 1), if infect { 40 } else { 36 }.into());
                assert_eq!(
                    game.state.rules.players[1].poison_counters,
                    if infect { 5 } else { 0 }.into()
                );
                if loss == Loss::Departed {
                    game.concede(PlayerId(1)).unwrap();
                }
            }
            Loss::Short => cast(
                &mut game,
                2,
                Some(TargetEntity::Player {
                    player: PlayerId(1),
                }),
                &[9],
            ),
            Loss::PaidAroundGain => {
                greed(&mut game, 4, 5);
                healing_salve(&mut game, 3, 0, 1, &[10]);
                greed(&mut game, 4, 6);
                assert_eq!(life(&game, 0), 39.into());
            }
        }
        let triggers = !matches!(loss, Loss::Infect | Loss::Short);
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, triggers);
        settle(&mut game);
        assert_eq!(counters(&game, 0), i64::from(triggers).into(), "{loss:?}");
        assert_recoverable((&game).into());
    }
}

#[test]
fn knight_does_not_carry_an_opponents_turn_into_its_own() {
    let mut game = Game::new(
        board(&[KNIGHT, GREED])
            .permanent_or_hand("Knight of the Ebon Legion", 0, 0, false)
            .permanent_or_hand("Greed", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .libraries("Island", 8)
            .prepare(),
    );
    step(&mut game, 2, TurnStep::PrecombatMain);
    greed(&mut game, 1, 2);
    greed(&mut game, 1, 3);
    assert_eq!(life(&game, 1), 36.into());
    step(&mut game, 2, TurnStep::End);
    checkpoint(&mut game, 0, false);
    step(&mut game, 5, TurnStep::End);
    checkpoint(&mut game, 0, false);
    settle(&mut game);
    assert_eq!(counters(&game, 0), 0.into());
    assert_recoverable((&game).into());
}

#[test]
fn yshtola_needs_one_player_at_four_not_three_players_at_two() {
    for greeds in [1, 2] {
        let mut game = Game::new(
            board(&[YSHTOLA, GREED])
                .permanent_or_hand("Y'shtola, Night's Blessed", 0, 0, false)
                .permanent_or_hand("Greed", 0, 0, true)
                .permanent_or_hand("Greed", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .libraries("Island", 8)
                .prepare(),
        );
        cast(&mut game, 1, None, &[3, 4, 5, 6]);
        if greeds == 2 {
            cast(&mut game, 2, None, &[7, 8, 9, 10]);
        }
        let lost = 2 * greeds;
        for seat in 1..4 {
            assert_eq!(life(&game, seat), (40 - lost).into());
        }
        let triggers = greeds == 2;
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, triggers);
        settle(&mut game);
        assert_eq!(draws(&game, 0), usize::from(triggers));
        // Seat 1's end step: last turn's losses are outside this turn.
        step(&mut game, 2, TurnStep::End);
        checkpoint(&mut game, 0, false);
        assert_recoverable((&game).into());
    }
}

#[test]
fn yshtola_triggers_at_an_opponents_end_step_and_draws_for_its_controller() {
    let mut game = Game::new(
        board(&[YSHTOLA, GREED])
            .permanent_or_hand("Y'shtola, Night's Blessed", 0, 0, false)
            .permanent_or_hand("Greed", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .permanent_or_hand("Swamp", 1, 1, false)
            .libraries("Island", 8)
            .prepare(),
    );
    step(&mut game, 2, TurnStep::PrecombatMain);
    greed(&mut game, 1, 2);
    greed(&mut game, 1, 3);
    let seat_one = draws(&game, 1);
    assert_eq!(draws(&game, 0), 0);
    step(&mut game, 2, TurnStep::End);
    checkpoint(&mut game, 0, true);
    settle(&mut game);
    assert_eq!(draws(&game, 0), 1);
    assert_eq!(draws(&game, 1), seat_one);
    assert_recoverable((&game).into());
}

/// CR 119.3, 603.4: Sygg, River Cutthroat reads an opponent's settled loss
/// at its controller's end step; the controller's own loss is not an
/// opponent's. "You may draw" asks its controller after the recheck.
#[test]
fn sygg_reads_an_opponents_loss_and_not_its_controllers() {
    for opponent in [true, false] {
        let mut game = Game::new(
            board(&[SYGG, GREED])
                .permanent_or_hand("Sygg, River Cutthroat", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Greed", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .libraries("Island", 8)
                .prepare(),
        );
        if opponent {
            let seat = Some(TargetEntity::Player {
                player: PlayerId(1),
            });
            cast(&mut game, 1, seat, &[5]);
            assert_eq!(life(&game, 1), 37.into());
        } else {
            greed(&mut game, 2, 3);
            greed(&mut game, 2, 4);
            assert_eq!(life(&game, 0), 36.into());
        }
        step(&mut game, 1, TurnStep::End);
        checkpoint(&mut game, 0, opponent);
        let before = draws(&game, 0);
        if opponent {
            pass_until(&mut game, |_, decision| {
                decision.reason == Reason::OptionalEffect
            });
            let decision = Driver::request(&mut game, 1);
            assert_eq!(decision.player, PlayerId(0));
            let accept = decision
                .pick_one(&Candidate::Flag { flag: Flag::Accept })
                .unwrap();
            game.respond(decision.player, decision.id, accept).unwrap();
        }
        settle(&mut game);
        assert_eq!(draws(&game, 0), before + usize::from(opponent));
        assert_recoverable((&game).into());
    }
}
