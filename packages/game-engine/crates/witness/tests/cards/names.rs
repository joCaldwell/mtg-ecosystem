//! "Named" and "not named" filters read one name reader (CR 201.2, 201.3,
//! 708.2a). Witnesses are exact current-cut records.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::ActivatedAbilityIdentity;
use mtg_core::testkit::*;

use mtg_witness::record;

/// "Mage Hand — {T}: Untap target permanent not named Clever Conjurer.
/// Activate only as a sorcery."
const CONJURER: &str = record!("628e59e2-3665-40dd-ba4f-11ab5824de22");
/// "Artifacts you control have \"{2}, Sacrifice this artifact: It deals
/// damage to any target equal to 1 plus the number of permanents named Food
/// Fight you control.\""
const FOOD_FIGHT: &str = record!("00571e7f-4e40-4a07-a529-34580e942338");
/// "Draw a card, then draw cards equal to the number of cards named
/// Accumulated Knowledge in all graveyards."
const KNOWLEDGE: &str = record!("1ca25379-d194-4670-a7bf-525ad11cf436");
/// Thelonite Hermit, morph {3}{G}{G}.
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
/// Equipment: an artifact that is not a creature.
const BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
/// "Return target permanent to its owner's hand."
const BOOMERANG: &str = record!("dc4a4996-108a-4aac-850f-2d9f76403446");

fn board() -> Board {
    let catalog = mtg_witness::catalog_defs(
        [CONJURER, FOOD_FIGHT, KNOWLEDGE, HERMIT, BOOTS, BOOMERANG].map(mtg_witness::lower),
    );
    Board::from_catalog(catalog, "names")
}

/// Cards are numbered in order: `(name, seat, in hand)`.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = board();
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::new(board.libraries("Island", 6).prepare())
}

#[test]
fn clever_conjurer_untaps_anything_not_named_clever_conjurer() {
    let mut game = game(&[
        ("Clever Conjurer", 0, false),
        ("Clever Conjurer", 0, false),
        ("Thelonite Hermit", 0, true),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Forest", 0, false),
        ("Grizzly Bears", 1, false),
    ]);
    let [conjurer, second] = [0, 1].map(|i| game.obj(i));
    let hermit = game.obj(2);
    Driver::action(&mut game, Action::CastFaceDown { card: hermit });
    Driver::pay(&mut game, &[3, 4, 5]);
    game.settle_stack();
    let [face_down, forest, bears] = [2, 3, 6].map(|i| game.obj(i));
    assert!(game.current(face_down).unwrap().face_down);
    assert!(game.current(forest).unwrap().tapped);

    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: conjurer,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let targets = game.req();
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    let allowed = targets.allowed_objects();
    // CR 201.2: neither Clever Conjurer, itself included; CR 708.2a: the
    // nameless face-down creature is "not named Clever Conjurer".
    assert!(!allowed.contains(&conjurer) && !allowed.contains(&second));
    for object in [face_down, forest, bears] {
        assert!(allowed.contains(&object), "{object:?}");
    }
    Driver::pick_object(&mut game, forest);
    game.checked_recoverable();
    game.settle_stack();
    assert!(!game.current(forest).unwrap().tapped);
    assert!(game.current(conjurer).unwrap().tapped);
    game.checked_recoverable();
}

#[test]
fn accumulated_knowledge_counts_its_name_in_every_graveyard() {
    let mut game = Game::new(
        board()
            .hand(0, "Accumulated Knowledge")
            .battlefield_n(0, "Island", 2)
            .graveyard(0, "Accumulated Knowledge")
            .graveyard(1, "Accumulated Knowledge")
            .libraries("Island", 6)
            .prepare(),
    );
    let hand = |game: &Game| {
        game.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
            .count()
    };
    let before = hand(&game);
    game.play_spell(0).pay(&[1, 2]).to_priority();
    // The resolving copy is on the stack, not in a graveyard (CR 608.2n).
    game.settle_stack();
    assert_eq!(hand(&game), before - 1 + 3);
    game.checked_recoverable();
}
