//! CR 608.2h, 611.2c, 613.4c: signed P/T changes capture the creatures
//! identified by printed color and controller filters when they resolve.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_compiler::CompileResult;

const PLEDGE: &str =
    include_str!("../../../../../tests/fixtures/cards/32d78ffd-5bed-45e8-be6a-420149a263bb.json");
const LIGHT: &str =
    include_str!("../../../../../tests/fixtures/cards/8f7dd328-b367-4546-ba79-1efc1e97f2ab.json");

fn resolve(record: &str, name: &str) -> Game {
    let result = mtg_witness::compile_pinned(record);
    let CompileResult::Lowered { definition } = result else {
        panic!("{name} rejected: {result:?}");
    };
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "board-set-pump-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .permanent_or_hand(name, 0, 0, true)
        .permanent_or_hand("Leonin Snarecaster", 0, 0, false)
        .permanent_or_hand("Leonin Snarecaster", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false);
    for _ in 0..3 {
        board = board.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut game = Game::new(board.libraries("Plains", 4).prepare());
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[5, 6, 7]);
    for _ in 0..=2 * game.live_players().len() {
        let request = Driver::request(&mut game, u64::MAX);
        if game.state.rules.stack.is_empty() {
            return game;
        }
        assert_eq!(request.reason, Reason::Priority);
        Driver::pass(&mut game);
    }
    panic!("{name} did not resolve");
}

fn assert_pump(game: &Game, cards: &[u32], delta: i64, stats: [(i64, i64); 4]) {
    let [effect] = game.state.rules.effects.as_slice() else {
        panic!("one set pump effect")
    };
    let ResolvedEffectKind::Continuous {
        targets, changes, ..
    } = &effect.kind
    else {
        panic!("set pump")
    };
    let [ResolvedChange::PowerToughness { power, toughness }] = changes.as_slice() else {
        panic!("set pump change")
    };
    let expected: Vec<_> = cards
        .iter()
        .map(|card| Driver::object(game, *card))
        .collect();
    assert_eq!(targets, &expected);
    assert_eq!((power, toughness), (&delta.into(), &delta.into()));
    for (card, (power, toughness)) in (1..=4).zip(stats) {
        let current = game.characteristics(Driver::object(game, card)).unwrap();
        assert_eq!(
            (current.power.unwrap(), current.toughness.unwrap()),
            (power.into(), toughness.into())
        );
    }
    game.validate_effect_state().unwrap();
    assert_recoverable(game.into());
}

#[test]
fn guardians_pledge_pumps_only_white_creatures_the_caster_controls() {
    let game = resolve(PLEDGE, "Guardians' Pledge");
    assert_pump(&game, &[1], 2, [(4, 3), (2, 1), (2, 2), (6, 6)]);
}

#[test]
fn holy_light_shrinks_nonwhite_creatures_across_both_boards() {
    let game = resolve(LIGHT, "Holy Light");
    assert_pump(&game, &[3, 4], -1, [(2, 1), (2, 1), (1, 1), (5, 5)]);
}
