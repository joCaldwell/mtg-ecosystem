//! CR 105.2b, 601.2i: "Whenever you cast a multicolored spell" matches a
//! spell with two or more colours as it became cast. A hybrid card has each
//! of its colours (CR 202.2d); a colourless spell (CR 105.2c), a one-colour
//! spell and a spell cast face down (colourless as it is cast, CR 708.2a)
//! do not match, nor does an opponent's spell. Hero of Precinct One creates
//! a token, Lobber Crew untaps, and Mana Cannons deals damage equal to the
//! spell's colours.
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

const HERO: &str = record!("5a66802a-76f9-4a31-a776-24110dcfca64");
const LOBBER_CREW: &str = record!("84dffb4b-02d7-48e4-9a95-43f88cd52bf3");
const MANA_CANNONS: &str = record!("26d28b68-e03b-4367-ae4b-5e54f42f8a88");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const GROWTH_SPIRAL: &str = record!("34bcc217-dd91-45a0-90d7-a94d02f1f317");
const SAGU_MAULER: &str = record!("8d877ee9-1751-48a1-9f2f-02897dae153b");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

// Seat 0 holds cards 0-11; seat 1 holds 12-14. Card 0 is the observer.
const OBSERVER: u32 = 0;
const BOLT: u32 = 1;
const SOL_RING: u32 = 2;
const RECRUIT: u32 = 3;
const SPIRAL: u32 = 4;
const MAULER: u32 = 5;
const FOREST: u32 = 6;
const ISLAND: u32 = 7;
const MOUNTAINS: [u32; 4] = [8, 9, 10, 11];
const THEIR_SPIRAL: u32 = 12;
const THEIR_LANDS: [u32; 2] = [13, 14];

fn game(observer: &str) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in [
        HERO,
        LOBBER_CREW,
        MANA_CANNONS,
        BOROS_RECRUIT,
        GROWTH_SPIRAL,
        SAGU_MAULER,
    ] {
        let result = mtg_witness::compile_pinned(card);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen multicolored-cast witness did not lower: {result:?}");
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
    let board = Board::new(catalog, "multicolored-casts")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand(observer, 0, 0, false)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 0, true)
        .permanent_or_hand("Boros Recruit", 0, 0, true)
        .permanent_or_hand("Growth Spiral", 0, 0, true)
        .permanent_or_hand("Sagu Mauler", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Growth Spiral", 1, 1, true)
        .permanent_or_hand("Forest", 1, 1, false)
        .permanent_or_hand("Island", 1, 1, false)
        .libraries("Island", 6);
    Game::new(board.prepare())
}

fn trigger_pending(game: &Game) -> bool {
    let observer = Driver::object(game, OBSERVER);
    game.state
        .rules
        .stack
        .iter()
        .any(|entry| entry.source == Some(observer))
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

/// Pass priority until the observer's trigger has resolved and seat 0 has
/// priority again, leaving the spell. A target for the trigger is seat 1.
fn resolve_trigger(game: &mut Game) {
    for _ in 0..8 {
        let decision = Driver::request(game, 1);
        if let Reason::Targets { .. } = decision.reason {
            let answer = decision
                .pick_one(&Candidate::Player { player: P1 })
                .unwrap();
            game.respond(decision.player, decision.id, answer).unwrap();
            continue;
        }
        assert_eq!(decision.reason, Reason::Priority);
        if !trigger_pending(game) && decision.player == P0 {
            return;
        }
        let pass = mtg_witness::temporary::pass(&decision);
        game.respond(decision.player, decision.id, pass).unwrap();
    }
    panic!("the multicolored-cast trigger did not resolve");
}

/// The battlefield tokens.
fn tokens(game: &Game) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Battlefield && game.state.rules.tokens.contains_key(&o.id.card))
        .count()
}

/// Two colours and a one-symbol hybrid card trigger Hero of Precinct One; one
/// colour and no colour do not.
#[test]
fn hero_creates_a_human_for_each_multicolored_spell_you_cast() {
    for (card, lands, multicolored) in [
        (SPIRAL, &[FOREST, ISLAND][..], true),
        // CR 202.2d: {R/W} is red and white, whichever mana paid it.
        (RECRUIT, &[MOUNTAINS[0]][..], true),
        (BOLT, &[MOUNTAINS[0]][..], false),
        // CR 105.2c: a colourless spell has no colour.
        (SOL_RING, &[MOUNTAINS[0]][..], false),
    ] {
        let mut game = game("Hero of Precinct One");
        cast(&mut game, card, lands);
        assert_eq!(trigger_pending(&game), multicolored, "{card}");
        if multicolored {
            resolve_trigger(&mut game);
        }
        assert_eq!(tokens(&game), usize::from(multicolored), "{card}");
        assert_recoverable((&game).into());
    }
}

/// CR 601.2i, 708.2a: a spell cast face down is colourless as it becomes
/// cast, so Sagu Mauler ({4}{G}{U}) does not trigger Hero face down and
/// does face up.
#[test]
fn hero_reads_the_colours_a_spell_has_as_it_is_cast() {
    let mut game = game("Hero of Precinct One");
    let card = Driver::object(&game, MAULER);
    Driver::action(&mut game, Action::CastFaceDown { card });
    Driver::request(&mut game, u64::MAX);
    Driver::pay(&mut game, &MOUNTAINS[..3]);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert!(!trigger_pending(&game));

    let mut game = game_face_up();
    assert!(trigger_pending(&game));
    resolve_trigger(&mut game);
    assert_eq!(tokens(&game), 1);
}

fn game_face_up() -> Game {
    let mut game = game("Hero of Precinct One");
    let mut lands = vec![FOREST, ISLAND];
    lands.extend(MOUNTAINS);
    cast(&mut game, MAULER, &lands);
    game
}

/// CR 601.2i: "you" is the caster; seat 1's Growth Spiral, cast in response
/// to seat 0's Bolt, does not trigger seat 0's Hero.
#[test]
fn an_opponents_multicolored_spell_does_not_trigger_hero() {
    let mut game = game("Hero of Precinct One");
    cast(&mut game, BOLT, &[MOUNTAINS[0]]);
    Driver::pass(&mut game);
    let decision = Driver::request(&mut game, u64::MAX);
    assert_eq!(decision.player, P1);
    Driver::cast(&mut game, CardId(THEIR_SPIRAL));
    Driver::pay(&mut game, &THEIR_LANDS);
    assert_eq!(game.state.rules.stack.len(), 2);
    assert!(!trigger_pending(&game));
    assert_recoverable((&game).into());
}

/// The trigger survives a restore while it waits on the stack above the
/// spell, then makes its token.
#[test]
fn hero_restores_with_its_trigger_on_the_stack() {
    let mut game = game("Hero of Precinct One");
    cast(&mut game, SPIRAL, &[FOREST, ISLAND]);
    assert!(trigger_pending(&game));
    assert_recoverable_pending(&game);
    game = restore_snapshot(&game, &game.snapshot().unwrap());
    resolve_trigger(&mut game);
    assert_eq!(tokens(&game), 1);
    assert_eq!(game.state.rules.stack.len(), 1);
    assert_recoverable((&game).into());
}

/// "{T}: This creature deals 1 damage to each opponent." then "Whenever you
/// cast a multicolored spell, untap this creature."
#[test]
fn lobber_crew_untaps_when_you_cast_a_multicolored_spell() {
    for (card, lands, multicolored) in [
        (SPIRAL, &[FOREST, ISLAND][..], true),
        (BOLT, &[MOUNTAINS[0]][..], false),
    ] {
        let mut game = game("Lobber Crew");
        let crew = Driver::object(&game, OBSERVER);
        let life = game.state.rules.players[1].life.clone();
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: crew,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        resolve_trigger(&mut game);
        let mut expected = life;
        expected.subtract(&Quantity::from(1));
        assert_eq!(game.state.rules.players[1].life, expected, "{card}");
        assert!(game.current(crew).unwrap().tapped, "{card}");
        cast(&mut game, card, lands);
        assert_eq!(trigger_pending(&game), multicolored, "{card}");
        if multicolored {
            resolve_trigger(&mut game);
        }
        assert_eq!(game.current(crew).unwrap().tapped, !multicolored, "{card}");
        assert_recoverable((&game).into());
    }
}

/// "Whenever you cast a multicolored spell, this enchantment deals X damage
/// to any target, where X is the number of colors that spell is."
#[test]
fn mana_cannons_deals_damage_equal_to_a_multicolored_spells_colours() {
    for (card, lands, damage) in [
        (SPIRAL, &[FOREST, ISLAND][..], Some(2)),
        (RECRUIT, &[MOUNTAINS[0]][..], Some(2)),
        (BOLT, &[MOUNTAINS[0]][..], None),
    ] {
        let mut game = game("Mana Cannons");
        let mut life = game.state.rules.players[1].life.clone();
        cast(&mut game, card, lands);
        assert_eq!(trigger_pending(&game), damage.is_some(), "{card}");
        if let Some(damage) = damage {
            resolve_trigger(&mut game);
            life.subtract(&Quantity::from(damage));
        }
        assert_eq!(game.state.rules.players[1].life, life, "{card}");
        assert_recoverable((&game).into());
    }
}
