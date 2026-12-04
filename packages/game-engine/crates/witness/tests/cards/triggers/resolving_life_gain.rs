//! The triggered ability's controller reads committed life gains at
//! resolution (CR 109.5, 608.2c), with the original target (CR 608.2b,
//! 614.15). Aerith's intervening condition also applies at trigger time
//! (CR 603.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const DOCTOR: &str = record!("b1c8fddb-d686-4b4a-8aff-d79ea747801c");
const AERITH: &str = record!("d6cba688-faff-4d9f-8148-37d389fa5fb3");
const NOURISH: &str = record!("9d5e82d3-79ac-4dbe-80e8-1db6dd6c8767");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");

const EDUCATOR: &str = record!("2b7362a9-3518-4071-ab1b-40689a50e12a");
const APPRENTICE: &str = record!("4b0e5626-0282-42e5-abef-a079b26a8e5f");

const CONTROLLER: PlayerId = PlayerId(0);
const OPPONENT: PlayerId = PlayerId(1);
const GRAVEYARD: Zone = Zone::Graveyard { owner: CONTROLLER };
const HAND: Zone = Zone::Hand { owner: CONTROLLER };
const RETURNED: u32 = 1;

fn with_graveyard(board: Board) -> Board {
    board
        .card("Grizzly Bears", 0, 0, GRAVEYARD)
        .card("Sol Ring", 0, 0, GRAVEYARD)
        .card("Grizzly Bears", 1, 1, Zone::Graveyard { owner: OPPONENT })
}

fn doctor_board() -> Board {
    let setup =
        with_graveyard(
            board_with(compiled(&[DOCTOR, AERITH], false), TurnStep::PostcombatMain)
                .permanent_or_hand("Doctor Jane Foster", 0, 0, true),
        );
    (0..4).fold(setup, |board, _| {
        board.permanent_or_hand("Plains", 0, 0, false)
    })
}

fn cast_doctor(game: &mut Game) {
    Driver::cast(game, CardId(0));
    Driver::pay(game, &[4, 5, 6, 7]);
}

fn announce_only_target(game: &mut Game, card: u32) -> ObjectId {
    drive(game, &[], |g| {
        matches!(g.state.rules.frame, Frame::TriggerTargets { .. })
    });
    let returned = Driver::object(game, card);
    let decision = Driver::request(game, 1);
    assert_eq!(decision.player, CONTROLLER);
    assert!(matches!(decision.reason, Reason::Targets { .. }));
    assert_eq!(
        decision.candidates,
        [Candidate::Object { object: returned }]
    );
    assert_recoverable((&*game).into());
    Driver::pick_object(game, returned);
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
    assert!(triggered(game));
    assert_eq!(game.state.rules.stack.len(), 1);
    returned
}

fn gain_with_talisman(game: &mut Game, card: u32) {
    let object = Driver::object(game, card);
    Driver::action(game, Action::ActivateMana { object });
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
}

fn assert_return(game: &Game, old: ObjectId, zone: Zone) {
    let returned = Driver::object(game, RETURNED);
    assert_ne!(returned, old);
    assert_eq!(game.zone(returned), Some(zone));
    assert_recoverable(game.into());
}

#[test]
fn doctor_reads_the_first_gain_after_target_announcement() {
    for gain_in_response in [false, true] {
        let mut game = Game::with_trace(
            prepare(
                doctor_board()
                    .permanent_or_hand("Pristine Talisman", 0, 0, false)
                    .card("Colossal Dreadmaw", 0, 0, GRAVEYARD),
            ),
            TraceMode::Detailed,
        );
        cast_doctor(&mut game);
        let target = announce_only_target(&mut game, RETURNED);
        assert_eq!(game.state.rules.players[0].life, 40.into());
        if gain_in_response {
            gain_with_talisman(&mut game, 8);
            assert_eq!(game.state.rules.players[0].life, 41.into());
            assert_eq!(game.zone(target), Some(GRAVEYARD));
            assert_recoverable((&game).into());
        }
        settle(&mut game);
        assert_return(
            &game,
            target,
            if gain_in_response {
                Zone::Battlefield
            } else {
                HAND
            },
        );
    }
}

#[test]
fn opponent_life_gain_reaches_neither_condition() {
    let mut game = Game::with_trace(
        prepare(
            doctor_board()
                .permanent_or_hand("Pristine Talisman", 1, 1, false)
                .permanent_or_hand("Aerith, Last Ancient", 0, 0, false)
                .card("Grizzly Bears", 0, 0, GRAVEYARD),
        ),
        TraceMode::Detailed,
    );
    cast_doctor(&mut game);
    // The last card is also a legal target. Leave it in the graveyard so
    // Aerith could announce it if the opponent's gain wrongly fired Raise.
    drive(&mut game, &[], |g| {
        matches!(g.state.rules.frame, Frame::TriggerTargets { .. })
    });
    let returned = Driver::object(&game, RETURNED);
    Driver::pick_object(&mut game, returned);
    Driver::pass(&mut game);
    assert_eq!(Driver::request(&mut game, 1).player, OPPONENT);
    gain_with_talisman(&mut game, 8);
    assert_eq!(game.state.rules.players[1].life, 41.into());
    assert_eq!(game.state.rules.players[0].life, 40.into());
    settle(&mut game);
    assert_return(&game, returned, HAND);
    drive(&mut game, &[], |g| g.turn().step == TurnStep::End);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert!(game.state.rules.stack.is_empty());
    assert!(game.state.rules.pending_triggers.is_empty());
    assert_eq!(game.zone(Driver::object(&game, 10)), Some(GRAVEYARD));
    assert_recoverable((&game).into());
}

fn aerith_announced() -> (Game, ObjectId) {
    let mut game = Game::with_trace(
        prepare(
            with_graveyard(
                board_with(
                    compiled(&[AERITH, NOURISH, CREMATE], false),
                    TurnStep::PostcombatMain,
                )
                .permanent_or_hand("Aerith, Last Ancient", 0, 0, false),
            )
            .permanent_or_hand("Nourish", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Pristine Talisman", 0, 0, false)
            .permanent_or_hand("Cremate", 1, 1, true)
            .permanent_or_hand("Swamp", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    Driver::cast(&mut game, CardId(4));
    Driver::pay(&mut game, &[5, 6]);
    settle(&mut game);
    assert_eq!(game.state.rules.players[0].life, 46.into());
    let returned = announce_only_target(&mut game, RETURNED);
    assert_eq!(game.turn().step, TurnStep::End);
    (game, returned)
}

#[test]
fn aerith_reads_the_seventh_gain_after_target_announcement() {
    for gain_in_response in [false, true] {
        let (mut game, target) = aerith_announced();
        if gain_in_response {
            gain_with_talisman(&mut game, 7);
            assert_eq!(game.state.rules.players[0].life, 47.into());
            assert_eq!(game.zone(target), Some(GRAVEYARD));
            assert_recoverable((&game).into());
        }
        settle(&mut game);
        assert_return(
            &game,
            target,
            if gain_in_response {
                Zone::Battlefield
            } else {
                HAND
            },
        );
    }
}

#[test]
fn aerith_returns_nothing_when_the_announced_card_is_exiled() {
    let (mut game, target) = aerith_announced();
    gain_with_talisman(&mut game, 7);
    assert_eq!(game.state.rules.players[0].life, 47.into());
    Driver::pass(&mut game);
    assert_eq!(Driver::request(&mut game, 1).player, OPPONENT);
    Driver::cast(&mut game, CardId(8));
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[9]);
    assert_recoverable((&game).into());
    settle(&mut game);
    assert_return(&game, target, Zone::Exile);
}

#[test]
fn educator_reads_life_gained_in_response_to_its_entry_trigger() {
    for gain_in_response in [false, true] {
        let mut game = Game::with_trace(
            prepare(
                board_with(compiled(&[EDUCATOR], false), TurnStep::PrecombatMain)
                    .permanent_or_hand("Old-Growth Educator", 0, 0, true)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Pristine Talisman", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1, 2, 3, 4]);
        drive(&mut game, &[], triggered);
        let source = Driver::object(&game, 0);
        assert_eq!(game.zone(source), Some(Zone::Battlefield));
        assert_eq!(game.state.rules.players[0].life, 40.into());
        assert_eq!(game.current(source).unwrap().plus_one_counters, 0.into());
        if gain_in_response {
            gain_with_talisman(&mut game, 5);
            assert_eq!(game.state.rules.players[0].life, 41.into());
            assert_recoverable((&game).into());
        }
        settle(&mut game);
        assert_eq!(
            game.current(source).unwrap().plus_one_counters,
            if gain_in_response { 2.into() } else { 0.into() },
        );
        assert_recoverable((&game).into());
    }
}

#[test]
fn apprentice_announces_an_opposing_creature_before_life_is_gained() {
    for gain_in_response in [false, true] {
        let mut game = Game::with_trace(
            prepare(
                board_with(compiled(&[APPRENTICE], false), TurnStep::PrecombatMain)
                    .permanent_or_hand("Poisoner's Apprentice", 0, 0, true)
                    .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
                    .permanent_or_hand("Sol Ring", 1, 1, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Pristine Talisman", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[4, 5, 6]);
        let target = announce_only_target(&mut game, 1);
        assert_eq!(game.state.rules.players[0].life, 40.into());
        if gain_in_response {
            gain_with_talisman(&mut game, 7);
            assert_eq!(game.state.rules.players[0].life, 41.into());
            assert_recoverable((&game).into());
        }
        settle(&mut game);
        let stats = game.characteristics(target).unwrap();
        let expected = if gain_in_response { 2 } else { 6 };
        assert_eq!(
            (stats.power, stats.toughness),
            (Some(expected.into()), Some(expected.into()))
        );
        assert_recoverable((&game).into());
    }
}
