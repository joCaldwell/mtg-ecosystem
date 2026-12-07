//! CR 105.2, 202.2, 608.2h: "put a +1/+1 counter on Ramos for each of that
//! spell's colors" counts the spell's colours once, as the trigger resolves:
//! from the spell on the stack, or as it last existed there once it has left.
//! A colourless spell gives none; a hybrid card has both its colours
//! (CR 202.2d). Ramos's mana ability removes five counters once each turn.
//! Crystal's "X is the number of colors that spell is" is the same count.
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
        for seat in 1..4 {
            let mut expected = before[seat].clone();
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
