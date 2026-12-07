//! CR 105.2, 202.2, 608.2h: "put a +1/+1 counter on Ramos for each of that
//! spell's colors" counts the spell's colours once, as the trigger resolves:
//! from the spell on the stack, or as it last existed there once it has left.
//! A colourless spell gives none; a hybrid card has both its colours
//! (CR 202.2d). Ramos's mana ability removes five counters once each turn.
//! Crystal's "X is the number of colors that spell is" is the same count.
//! Soul of Ravnica's "draw a card for each color among permanents you
//! control", from the battlefield or exiled from the graveyard, and
//! Luminollusk's life gain count the colours among a battlefield set as the
//! ability resolves.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::HybridPayment;
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const RAMOS: &str = record!("3ed41d2d-211b-4013-8562-8c64d54cc43a");
const HEROES: &str = record!("9f2f12cc-0adb-482d-bbce-05e4ce8850c4");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const CRYSTAL: &str = record!("32c14d7f-fdaa-4340-af94-1f10bf064f51");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

// Seat 0 holds cards 0-9; seat 1 holds 10-12. Card 0 is Ramos or Crystal.
const RAMOS_CARD: u32 = 0;
const BOLT: u32 = 1;
const RECRUIT: u32 = 2;
const SOL_RING: u32 = 3;
const HEROES_CARD: u32 = 4;
const PLAINS: u32 = 5;
const ISLAND: u32 = 6;
const SWAMP: u32 = 7;
const MOUNTAIN: u32 = 8;
const FOREST: u32 = 9;
const COUNTER: u32 = 10;
const THEIR_ISLANDS: [u32; 2] = [11, 12];

fn game() -> Game {
    game_with("Ramos, Dragon Engine")
}

fn game_with(first: &str) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [RAMOS, CRYSTAL, HEROES, BOROS_RECRUIT, COUNTERSPELL] {
        let result = mtg_witness::compile_pinned(card);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen colour-count witness did not lower: {result:?}");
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
    let board = Board::new(catalog, "colour-counts")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand(first, 0, 0, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Boros Recruit", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 0, true)
        .permanent_or_hand("Heroes in a Half Shell", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Counterspell", 1, 1, true)
        .permanent_or_hand("Island", 1, 1, false)
        .permanent_or_hand("Island", 1, 1, false)
        .libraries("Island", 6);
    Game::new(board.prepare())
}

fn counters(game: &Game) -> Quantity {
    game.current(Driver::object(game, RAMOS_CARD))
        .unwrap()
        .plus_one_counters
        .clone()
}

fn ramos_trigger_pending(game: &Game) -> bool {
    let ramos = Driver::object(game, RAMOS_CARD);
    game.state
        .rules
        .stack
        .iter()
        .any(|entry| entry.source == Some(ramos))
}

/// Seat 0 casts `card`, paying with `lands`: a Bolt targets seat 1 and a
/// hybrid {R/W} is paid with red.
fn cast(game: &mut Game, card: u32, lands: &[u32]) {
    Driver::cast(game, CardId(card));
    let decision = Driver::request(game, 1);
    let pick = match decision.reason {
        Reason::Targets { .. } => Candidate::Player { player: P1 },
        Reason::ManaCostChoices => Candidate::HybridPayment {
            payment: HybridPayment::Mana(Color::R),
        },
        _ => return Driver::pay(game, lands),
    };
    let answer = decision.pick_one(&pick).unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(game, lands);
}

/// Pass priority until Ramos's trigger has resolved and seat 0 has
/// priority again, leaving the spell.
fn resolve_trigger(game: &mut Game) {
    for _ in 0..8 {
        let decision = Driver::request(game, 1);
        assert_eq!(decision.reason, Reason::Priority);
        if !ramos_trigger_pending(game) && decision.player == P0 {
            return;
        }
        let pass = mtg_witness::temporary::pass(&decision);
        game.respond(decision.player, decision.id, pass).unwrap();
    }
    panic!("Ramos's trigger did not resolve");
}

#[test]
fn ramos_counts_each_colour_of_the_spell_on_the_stack() {
    for (card, lands, colours) in [
        (BOLT, &[MOUNTAIN][..], 1),
        // CR 202.2d: a hybrid {R/W} card is red and white.
        (RECRUIT, &[MOUNTAIN][..], 2),
        // CR 105.2c: a colourless spell has no colour.
        (SOL_RING, &[FOREST][..], 0),
        (
            HEROES_CARD,
            &[PLAINS, ISLAND, SWAMP, MOUNTAIN, FOREST][..],
            5,
        ),
    ] {
        let mut game = game();
        cast(&mut game, card, lands);
        assert!(ramos_trigger_pending(&game), "{card}");
        resolve_trigger(&mut game);
        assert_eq!(counters(&game), Quantity::from(colours), "{card}");
        // The spell is still on the stack below.
        assert_eq!(game.state.rules.stack.len(), 1, "{card}");
        assert_recoverable((&game).into());
    }
}

/// CR 608.2h: seat 1 counters the Bolt above which Ramos's trigger waits.
/// The trigger reads the Bolt as it last existed on the stack, across a
/// restore with the trigger still on the stack.
#[test]
fn ramos_reads_a_countered_spell_as_it_last_existed_on_the_stack() {
    let mut game = game();
    let bolt = Driver::object(&game, BOLT);
    cast(&mut game, BOLT, &[MOUNTAIN]);
    assert!(ramos_trigger_pending(&game));
    let spell = game
        .state
        .rules
        .stack
        .iter()
        .find(|entry| entry.kind.is_spell())
        .unwrap()
        .id;
    // Seat 0 passes with the trigger on top; seat 1 responds.
    let decision = Driver::request(&mut game, 1);
    let pass = mtg_witness::temporary::pass(&decision);
    game.respond(decision.player, decision.id, pass).unwrap();
    Driver::cast(&mut game, CardId(COUNTER));
    let decision = Driver::request(&mut game, 1);
    let answer = decision
        .pick_one(&Candidate::Stack { stack: spell })
        .unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &THEIR_ISLANDS);
    // Every seat passes and Counterspell resolves; the trigger stays.
    for _ in 0..8 {
        if game.state.rules.stack.len() == 1 {
            break;
        }
        let decision = Driver::request(&mut game, 1);
        let pass = mtg_witness::temporary::pass(&decision);
        game.respond(decision.player, decision.id, pass).unwrap();
    }
    assert!(game.current(bolt).is_err());
    assert!(ramos_trigger_pending(&game));
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_recoverable_pending(&game);
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    resolve_trigger(&mut game);
    assert_eq!(counters(&game), Quantity::from(1));
    assert!(game.state.rules.stack.is_empty());
    assert_recoverable((&game).into());
}

/// "Remove five +1/+1 counters from Ramos: Add {W}{W}{U}{U}{B}{B}{R}{R}{G}{G}.
/// Activate only once each turn." (CR 602.5b)
#[test]
fn ramos_removes_five_counters_for_ten_mana_once_each_turn() {
    let mut game = game();
    cast(
        &mut game,
        HEROES_CARD,
        &[PLAINS, ISLAND, SWAMP, MOUNTAIN, FOREST],
    );
    resolve_trigger(&mut game);
    assert_eq!(counters(&game), Quantity::from(5));
    let activation = Action::ActivateMana {
        object: Driver::object(&game, RAMOS_CARD),
    };
    Driver::action(&mut game, activation.clone());
    game.complete_test_mana();
    assert_eq!(counters(&game), Quantity::zero());
    for color in [Color::W, Color::U, Color::B, Color::R, Color::G] {
        assert_eq!(game.mana(P0, color), Some(Quantity::from(2)), "{color:?}");
    }
    let decision = Driver::request(&mut game, u64::MAX);
    assert!(
        decision
            .index(&Candidate::Action { action: activation })
            .is_none()
    );
    assert_recoverable((&game).into());
}

fn life(game: &Game, seat: usize) -> Quantity {
    game.state.rules.players[seat].life.clone()
}

/// "Whenever you cast a noncreature spell, Crystal deals X damage to each
/// opponent, where X is the number of colors that spell is."
#[test]
fn crystal_deals_damage_equal_to_a_noncreature_spells_colours() {
    for (card, lands, colours) in [
        (BOLT, &[MOUNTAIN][..], 1),
        // CR 105.2c: a colourless spell has no colour, so X is 0.
        (SOL_RING, &[FOREST][..], 0),
    ] {
        let mut game = game_with("Crystal, Inhuman Princess");
        let before: Vec<_> = (0..4).map(|seat| life(&game, seat)).collect();
        cast(&mut game, card, lands);
        assert!(ramos_trigger_pending(&game), "{card}");
        resolve_trigger(&mut game);
        assert_eq!(life(&game, 0), before[0], "{card}");
        for (seat, mut expected) in before.into_iter().enumerate().skip(1) {
            expected.subtract(&Quantity::from(colours));
            assert_eq!(life(&game, seat), expected, "{card} seat {seat}");
        }
        assert_recoverable((&game).into());
    }
    // A creature spell does not trigger it.
    let mut game = game_with("Crystal, Inhuman Princess");
    cast(
        &mut game,
        HEROES_CARD,
        &[PLAINS, ISLAND, SWAMP, MOUNTAIN, FOREST],
    );
    assert!(!ramos_trigger_pending(&game));
    assert_eq!(game.state.rules.stack.len(), 1);
}

const SOUL: &str = record!("eb014442-5935-4333-8078-ee4896dce653");
const LUMINOLLUSK: &str = record!("c8bf2dce-7bcd-45cb-bf15-f53e24333a01");

// Seat 0 holds cards 0-13 and 16-18; seat 1 holds 14-15. Card 0 is Soul
// of Ravnica.
const SOUL_CARD: u32 = 0;
const KAMAHL: u32 = 3;
const SOUL_BOLT: u32 = 5;
const SOUL_MOUNTAIN: u32 = 6;
const SOUL_ISLANDS: [u32; 7] = [7, 8, 9, 10, 11, 12, 13];
const LUMINOLLUSK_CARD: u32 = 17;
const SOUL_FOREST: u32 = 18;

/// Seat 0 controls Soul of Ravnica (blue, or in its graveyard), Storm Crow
/// (blue), Grizzly Bears (green), Kamahl, Pit Fighter (red), Glorious Anthem
/// (a white enchantment) and Sol Ring (colourless), with Luminollusk in hand;
/// seat 1 controls Isamaru (white) and Typhoid Rats (black).
fn soul_game(soul: Zone) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [SOUL, LUMINOLLUSK] {
        let result = mtg_witness::compile_pinned(card);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen colour-count witness did not lower: {result:?}");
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
    let mut board = Board::new(catalog, "soul-of-ravnica")
        .step(TurnStep::PrecombatMain)
        .card("Soul of Ravnica", 0, 0, soul)
        .permanent_or_hand("Storm Crow", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Kamahl, Pit Fighter", 0, 0, false)
        .permanent_or_hand("Sol Ring", 0, 0, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false);
    for _ in SOUL_ISLANDS {
        board = board.permanent_or_hand("Island", 0, 0, false);
    }
    let board = board
        .permanent_or_hand("Isamaru, Hound of Konda", 1, 1, false)
        .permanent_or_hand("Typhoid Rats", 1, 1, false)
        .permanent_or_hand("Glorious Anthem", 0, 0, false)
        .permanent_or_hand("Luminollusk", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .libraries("Island", 6);
    Game::new(board.prepare())
}

fn hand(game: &Game, seat: u8) -> usize {
    let hand = Zone::Hand {
        owner: PlayerId(seat),
    };
    game.state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == hand)
        .count()
}

/// Seat 0 activates Soul's one ability its zone offers and pays {5}{U}{U}.
fn activate_soul(game: &mut Game) {
    let soul = Driver::object(game, SOUL_CARD);
    let decision = Driver::request(game, u64::MAX);
    let offered: Vec<_> = decision
        .candidates
        .iter()
        .filter_map(|candidate| match candidate {
            Candidate::Action {
                action: action @ Action::ActivateAbility { object, .. },
            } if *object == soul => Some(action.clone()),
            _ => None,
        })
        .collect();
    let [activation] = offered.as_slice() else {
        panic!("Soul offers {offered:?}");
    };
    Driver::action(game, activation.clone());
    Driver::pay(game, &SOUL_ISLANDS);
}

/// Pass priority until the stack is empty and seat 0 has priority.
fn resolve_all(game: &mut Game) {
    for _ in 0..16 {
        let decision = Driver::request(game, 1);
        assert_eq!(decision.reason, Reason::Priority);
        if game.state.rules.stack.is_empty() && decision.player == P0 {
            return;
        }
        let pass = mtg_witness::temporary::pass(&decision);
        game.respond(decision.player, decision.id, pass).unwrap();
    }
    panic!("the stack did not resolve");
}

/// "{5}{U}{U}: Draw a card for each color among permanents you control."
/// Two blue permanents count blue once, the white enchantment counts, Sol
/// Ring is colourless and the opponent's black permanent is not yours:
/// four cards.
/// A restore with the ability on the stack keeps the count.
#[test]
fn soul_draws_for_each_colour_among_permanents_you_control() {
    let mut game = soul_game(Zone::Battlefield);
    let before = hand(&game, 0);
    activate_soul(&mut game);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_recoverable_pending(&game);
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    resolve_all(&mut game);
    assert_eq!(hand(&game, 0), before + 4);
    assert_eq!(hand(&game, 1), 0);
    assert_recoverable((&game).into());
}

/// CR 608.2h: the count is read as the ability resolves. Seat 0 bolts its
/// only red permanent in response, so Soul draws three.
#[test]
fn soul_counts_the_colours_left_when_it_resolves() {
    let mut game = soul_game(Zone::Battlefield);
    let before = hand(&game, 0);
    let kamahl = Driver::object(&game, KAMAHL);
    activate_soul(&mut game);
    Driver::cast(&mut game, CardId(SOUL_BOLT));
    let decision = Driver::request(&mut game, 1);
    let answer = decision
        .pick_one(&Candidate::Object { object: kamahl })
        .unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &[SOUL_MOUNTAIN]);
    assert_eq!(game.state.rules.stack.len(), 2);
    resolve_all(&mut game);
    assert!(game.current(kamahl).is_err());
    // The Bolt left the hand; three cards came in.
    assert_eq!(hand(&game, 0), before - 1 + 3);
    assert_recoverable((&game).into());
}

/// "{5}{U}{U}, Exile this card from your graveyard: Draw a card for each
/// color among permanents you control." Soul is exiled as a cost and is no
/// permanent: blue, green, red and white remain, so four cards.
#[test]
fn soul_draws_from_the_graveyard_and_is_exiled() {
    let mut game = soul_game(Zone::Graveyard { owner: P0 });
    let before = hand(&game, 0);
    activate_soul(&mut game);
    let soul = Driver::object(&game, SOUL_CARD);
    assert_eq!(game.zone(soul), Some(Zone::Exile));
    resolve_all(&mut game);
    assert_eq!(hand(&game, 0), before + 4);
    assert_recoverable((&game).into());
}

/// "When this creature enters, you gain life equal to the number of colors
/// among permanents you control." The count includes Luminollusk itself and
/// a colour the board already has adds nothing: blue, green, red and white.
#[test]
fn luminollusk_gains_life_for_each_colour_among_your_permanents() {
    let mut game = soul_game(Zone::Battlefield);
    let theirs = life(&game, 1);
    let mut expected = life(&game, 0);
    expected.add(&Quantity::from(4));
    Driver::cast(&mut game, CardId(LUMINOLLUSK_CARD));
    Driver::pay(&mut game, &[SOUL_FOREST, 7, 8, 9]);
    resolve_all(&mut game);
    assert!(
        game.current(Driver::object(&game, LUMINOLLUSK_CARD))
            .is_ok()
    );
    assert_eq!(life(&game, 0), expected);
    assert_eq!(life(&game, 1), theirs);
    assert_recoverable((&game).into());
}
