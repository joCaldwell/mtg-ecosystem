//! "Named" and "not named" filters read one name reader (CR 201.2, 201.3,
//! 708.2a). Witnesses are exact current-cut records.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Change, StaticEffect};
use mtg_core::testkit::*;
use mtg_core::{ActivatedAbilityIdentity, GrantedAbilityId};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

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

fn lower(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        outcome => panic!("name witness did not lower: {outcome:?}"),
    }
}

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend([CONJURER, FOOD_FIGHT, KNOWLEDGE, HERMIT, BOOTS, BOOMERANG].map(lower));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "names")
        .step(TurnStep::PrecombatMain)
        .seats(2)
}

/// Cards are numbered in order: `(name, seat, in hand)`.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = board();
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::new(board.libraries("Island", 6).prepare())
}

fn checked(game: &Game) {
    game.validate_state().unwrap();
    assert_restorable(game);
    assert_recoverable(game.into());
}

fn settle_stack(game: &mut Game) {
    while !game.state.rules.stack.is_empty() {
        Driver::pass(game);
        Driver::request(game, u64::MAX);
    }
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
    let [conjurer, second] = [0, 1].map(|i| Driver::object(&game, i));
    let hermit = Driver::object(&game, 2);
    Driver::action(&mut game, Action::CastFaceDown { card: hermit });
    Driver::pay(&mut game, &[3, 4, 5]);
    settle_stack(&mut game);
    let [face_down, forest, bears] = [2, 3, 6].map(|i| Driver::object(&game, i));
    assert!(game.current(face_down).unwrap().face_down);
    assert!(game.current(forest).unwrap().tapped);

    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: conjurer,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let targets = Driver::request(&mut game, u64::MAX);
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    let allowed = targets.allowed_objects();
    // CR 201.2: neither Clever Conjurer, itself included; CR 708.2a: the
    // nameless face-down creature is "not named Clever Conjurer".
    assert!(!allowed.contains(&conjurer) && !allowed.contains(&second));
    for object in [face_down, forest, bears] {
        assert!(allowed.contains(&object), "{object:?}");
    }
    Driver::pick_object(&mut game, forest);
    checked(&game);
    settle_stack(&mut game);
    assert!(!game.current(forest).unwrap().tapped);
    assert!(game.current(conjurer).unwrap().tapped);
    checked(&game);
}

/// The grant of Food Fight card `grantor` (CR 113.10a, 613.1f).
fn food_fight_grant(game: &Game, grantor: u32) -> GrantedAbilityId<ObjectId> {
    let definition = game.definition(CardId(grantor)).unwrap();
    let (static_ability, change) = definition
        .static_abilities
        .iter()
        .enumerate()
        .find_map(|(s, a)| match &a.effect {
            StaticEffect::Continuous { changes, .. } => changes
                .iter()
                .position(|c| matches!(c, Change::GrantAbility { .. }))
                .map(|c| (s as u32, c as u32)),
            _ => None,
        })
        .expect("a quoted grant");
    GrantedAbilityId {
        grantor: Driver::object(game, grantor),
        static_ability,
        change,
    }
}

/// Seat 0 sacrifices Swiftfoot Boots with two Food Fights out, aiming at
/// seat 1; with `bounce`, seat 0 Boomerangs a Food Fight in response.
/// Returns seat 1's life after resolution.
fn food_fight(bounce: bool) -> Quantity {
    let mut game = game(&[
        ("Food Fight", 0, false),
        ("Food Fight", 0, false),
        ("Swiftfoot Boots", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Island", 0, false),
        ("Boomerang", 0, true),
    ]);
    let boots = Driver::object(&game, 2);
    let grant = food_fight_grant(&game, 0);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: boots,
            ability: ActivatedAbilityIdentity::Granted { grant },
        },
    );
    let targets = Driver::request(&mut game, u64::MAX);
    assert!(matches!(targets.reason, Reason::Targets { .. }));
    let answer = targets.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(targets.player, targets.id, answer).unwrap();
    Driver::pay(&mut game, &[3, 4]);
    assert_eq!(game.zone(boots), None);
    checked(&game);
    if bounce {
        Driver::cast(&mut game, CardId(7));
        let bounced = Driver::object(&game, 1);
        Driver::pick_object(&mut game, bounced);
        Driver::pay(&mut game, &[5, 6]);
        // Boomerang resolves first; the Food Fight is back in hand.
        while game.state.rules.stack.len() > 1 {
            Driver::pass(&mut game);
            Driver::request(&mut game, u64::MAX);
        }
        assert_eq!(
            game.zone(Driver::object(&game, 1)),
            Some(Zone::Hand { owner: PlayerId(0) })
        );
    }
    settle_stack(&mut game);
    checked(&game);
    game.state.rules.players[1].life.clone()
}

#[test]
fn food_fight_counts_permanents_named_food_fight_on_resolution() {
    // From 40 life (CR 903.7). CR 608.2h: 1 plus two Food Fights.
    assert_eq!(food_fight(false), 37.into());
    // One Food Fight left the battlefield before resolution.
    assert_eq!(food_fight(true), 38.into());
}

#[test]
fn accumulated_knowledge_counts_its_name_in_every_graveyard() {
    let mut game = Game::new(
        board()
            .permanent_or_hand("Accumulated Knowledge", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .card(
                "Accumulated Knowledge",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .card(
                "Accumulated Knowledge",
                1,
                1,
                Zone::Graveyard { owner: PlayerId(1) },
            )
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
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    // The resolving copy is on the stack, not in a graveyard (CR 608.2n).
    settle_stack(&mut game);
    assert_eq!(hand(&game), before - 1 + 3);
    checked(&game);
}
