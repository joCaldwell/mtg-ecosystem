//! CR 614.15, 605.3b, 106.6–7: self-replacement of mana production.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_compiler::CompileResult;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/phase1-r5/",
            $id,
            ".json"
        ))
    };
}
const LEAFKIN: &str = record!("55eb9310-f24b-410b-850b-a7d0d5117946");
const RAUCOUS: &str = record!("5be6f245-31cf-4294-ace0-ca6ce3463fed");
const ILYSIAN: &str = record!("5f2be3c2-060a-43e1-b63b-9cd3c78ffcb0");
const RIVER: &str = record!("8a83d284-75a0-4901-b7d9-c4b7586ee327");

fn board(record: &str, controller: u8) -> Board {
    let result = mtg_witness::compile(mtg_witness::R5_MANIFEST, record);
    let CompileResult::Lowered { definition } = result else {
        panic!("complete conditional production rejected: {result:?}");
    };
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let name = definition.name.clone();
    catalog.definitions.push(*definition);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "conditional-mana-witness")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand(&name, 0, controller, false)
}

fn make_game(board: Board) -> Game {
    Game::new(board.libraries("Forest", 4).prepare())
}

fn activate(game: &mut Game, card: u32) {
    let source = Driver::object(game, card);
    let offer = Driver::request(game, u64::MAX);
    Driver::answer(game, u64::MAX, offer.activate_mana(source));
}

fn choose_color(game: &mut Game, expected: &[Color], color: Color) {
    let offer = Driver::request(game, u64::MAX);
    assert!(matches!(offer.reason, Reason::ManaColor { .. }));
    assert_eq!(
        offer.candidates,
        expected
            .iter()
            .map(|&color| Candidate::Color { color })
            .collect::<Vec<_>>()
    );
    assert_recoverable((&*game).into());
    Driver::answer(
        game,
        u64::MAX,
        offer.pick_one(&Candidate::Color { color }).unwrap(),
    );
}

fn produced(game: &mut Game, color: Color, amount: i64) {
    assert!(matches!(
        Driver::request(game, u64::MAX).reason,
        Reason::Priority
    ));
    assert_eq!(
        game.state.rules.players[0].mana,
        BTreeMap::from([(color, amount.into())])
    );
    assert_recoverable((&*game).into());
}

#[test]
fn conditional_mana_counts_the_source_and_excludes_opponents_creatures() {
    for (helper_controller, expected) in [(0, 2), (1, 1)] {
        let mut game = make_game(
            board(LEAFKIN, 0)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, helper_controller, false),
        );
        activate(&mut game, 0);
        produced(&mut game, Color::G, expected);
    }
}

#[test]
fn conditional_mana_tests_live_controlled_power_in_both_output_shapes() {
    for (record, expected_color) in [(RAUCOUS, Color::G), (ILYSIAN, Color::B)] {
        for (controller, expected) in [(0, 2), (1, 1)] {
            let mut game = make_game(
                board(record, 0)
                    .permanent_or_hand("Colossal Dreadmaw", 0, controller, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, false),
            );
            activate(&mut game, 0);
            if expected_color == Color::B {
                choose_color(
                    &mut game,
                    &[Color::W, Color::U, Color::B, Color::R, Color::G],
                    Color::B,
                );
            }
            produced(&mut game, expected_color, expected);
        }
    }
}

#[test]
fn conditional_mana_checks_land_play_for_production_and_could_produce() {
    for (play, expected_color) in [(false, Color::U), (true, Color::B)] {
        for through_pool in [false, true] {
            let mut game = make_game(
                board(RIVER, 0)
                    .permanent_or_hand("Forest", 0, 0, true)
                    .permanent_or_hand("Reflecting Pool", 0, 0, false),
            );
            if play {
                let object = Driver::object(&game, 1);
                Driver::action(&mut game, Action::PlayLand { object });
            }
            activate(&mut game, if through_pool { 2 } else { 0 });
            if through_pool {
                let colors = if play {
                    vec![Color::B, Color::G]
                } else {
                    vec![Color::U]
                };
                choose_color(&mut game, &colors, expected_color);
            }
            produced(&mut game, expected_color, 1);
        }
    }
}

#[test]
fn conditional_mana_ignores_land_plays_of_the_other_player_for_exotic_orchard() {
    let mut game = make_game(
        board(RIVER, 1)
            .permanent_or_hand("Forest", 0, 0, true)
            .permanent_or_hand("Exotic Orchard", 0, 0, false),
    );
    let forest = Driver::object(&game, 1);
    Driver::action(&mut game, Action::PlayLand { object: forest });
    activate(&mut game, 2);
    choose_color(&mut game, &[Color::U], Color::U);
    produced(&mut game, Color::U, 1);
}
