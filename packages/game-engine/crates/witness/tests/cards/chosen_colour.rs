//! CAP-54 cell 1: "becomes the color of your choice until end of turn".
//! The colour is named as the ability resolves (CR 608.2d), so every
//! player gets priority first; the choice offers the five colours and never
//! colorless (CR 105.1, 105.2c, 105.4). The new colour replaces the
//! object's colours in layer 5 (CR 105.3, 613.1e), is saved as the effect
//! begins (CR 608.2h), the later of two setters wins (CR 613.7), and the
//! effect ends at cleanup (CR 514.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, ValueKind, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "{T}: Target creature becomes the color of your choice until end of turn."
const TIDAL_VISIONARY: &str = record!("8fc72080-8d4d-427d-ae30-065bc8ee9a28");
/// "{T}: Target permanent becomes the color of your choice until end of turn."
const DISTORTING_LENS: &str = record!("9c9579c5-7edf-41ca-8595-713ca9245576");
/// A black and green creature with no abilities.
const YARGLE_AND_MULTANI: &str = record!("980e1721-3717-4425-95a4-938dbf2ac661");
/// "{2}, {T}: Target permanent you control becomes the color of your
/// choice. (This effect lasts indefinitely.)"
const ALCHORS_TOMB: &str = record!("61473d8e-45f1-4753-918d-04918a466031");
/// "Enchanted creature has "{2}{U}: Target creature becomes the color of
/// your choice until end of turn."" and an enters-draw trigger.
const SISAYS_INGENUITY: &str = record!("3a487f20-6b1d-4be3-b51f-0c8f0a611601");
/// "Destroy target nonartifact, nonblack creature. It can't be regenerated."
const TERROR: &str = record!("b81f041d-98db-4408-9472-c483e4a502bc");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const FIVE: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

// Card ids, in board order.
const VISIONARY: u32 = 0;
const LENS: u32 = 1;
const YARGLE: u32 = 2;
const BEARS: u32 = 3;
const TERROR_CARD: u32 = 4;
const SWAMPS: [u32; 2] = [5, 6];
const TOMB: u32 = 7;

fn catalog() -> Catalog {
    catalog_of(&[
        (TIDAL_VISIONARY, Tiers::EXECUTES),
        (DISTORTING_LENS, Tiers::EXECUTES),
        (YARGLE_AND_MULTANI, Tiers::ALL),
        (TERROR, Tiers::EXECUTES),
        (ALCHORS_TOMB, Tiers::EXECUTES),
    ])
}

/// The witness catalog plus `cards`, each lowered at its expected tiers.
fn catalog_of(cards: &[(&str, Tiers)]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &(raw, tiers) in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("chosen colour witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            tiers,
            "{}",
            definition.name
        );
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's precombat main: Tidal Visionary, Distorting Lens, seat 1's
/// Yargle and Multani, seat 0's Grizzly Bears, Terror in hand, two
/// Swamps and Alchor's Tomb.
fn game() -> Game {
    let board = Board::new(catalog(), "cap54-chosen-colour")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Tidal Visionary", 0, 0, false)
        .permanent_or_hand("Distorting Lens", 0, 0, false)
        .permanent_or_hand("Yargle and Multani", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Terror", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Alchor's Tomb", 0, 0, false);
    let mut g = Game::with_trace(
        board.libraries("Island", 8).seed([54; 32]).prepare(),
        TraceMode::Detailed,
    );
    Driver::request(&mut g, u64::MAX);
    g
}

fn object(g: &Game, card: u32) -> ObjectId {
    Driver::object(g, card)
}

fn colors(g: &Game, card: u32) -> Vec<Color> {
    g.characteristics(object(g, card)).unwrap().colors
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

/// Seat 0 activates `source`'s ability at `target`.
fn activate(g: &mut Game, source: u32, target: u32) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!((d.reason.clone(), d.player), (Reason::Priority, P0));
    Driver::action(
        g,
        Action::ActivateAbility {
            object: object(g, source),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let target = object(g, target);
    g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
}

/// Pass priority until the colour is asked.
fn colour_ask(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..8 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            assert_eq!(
                d.reason,
                Reason::ChooseValue {
                    kind: ValueKind::Colors
                },
                "{d:?}"
            );
            return d;
        }
        Driver::pass(g);
    }
    panic!("no colour asked");
}

fn name(g: &mut Game, d: &Decision<Rules>, color: Color) {
    let answer = d.pick_one(&Candidate::Color { color }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

/// Pass until the stack is empty, then prove recovery from the journal.
fn settle(g: &mut Game) {
    for _ in 0..12 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            assert_restorable(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("stack never emptied");
}

fn next_turn(g: &mut Game) {
    let turn = g.state.rules.turn.number;
    for _ in 0..100 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.number > turn {
            return;
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("cleanup did not finish");
}

/// CR 608.2d: the colour is named as the ability resolves, after every
/// player had priority with the ability on the stack. The five colours are
/// offered, colorless is not (CR 105.2c), and the black-green creature
/// becomes exactly the one named colour until cleanup (CR 105.3, 514.2).
#[test]
fn tidal_visionary_names_one_colour_as_it_resolves() {
    for quantum in [1, u64::MAX] {
        let mut g = game();
        activate(&mut g, VISIONARY, YARGLE);
        Driver::pass(&mut g);
        // An opponent holds priority before any colour exists.
        let d = Driver::request(&mut g, quantum);
        assert_eq!((d.reason.clone(), d.player), (Reason::Priority, P1));
        assert_eq!(g.state.rules.stack.len(), 1);
        assert_eq!(colors(&g, YARGLE), [Color::B, Color::G]);
        let d = colour_ask(&mut g, quantum);
        assert_eq!(d.player, P0);
        let offered: Vec<_> = d
            .candidates
            .iter()
            .map(|candidate| match candidate {
                Candidate::Color { color } => *color,
                other => panic!("not a colour: {other:?}"),
            })
            .collect();
        assert_eq!(offered, FIVE);
        assert!(matches!(&d.shape, Shape::Pick { slots, .. }
            if matches!(slots.as_slice(), [slot] if (slot.min, slot.max) == (1, 1))));
        // A restore with the ask open.
        checked(&g);
        name(&mut g, &d, Color::U);
        settle(&mut g);
        assert_eq!(colors(&g, YARGLE), [Color::U]);
        // Only the target changes.
        assert_eq!(colors(&g, BEARS), [Color::G]);
        assert_eq!(colors(&g, VISIONARY), [Color::U]);
        next_turn(&mut g);
        assert_eq!(colors(&g, YARGLE), [Color::B, Color::G]);
        assert_restorable(&g);
    }
}

/// Alchor's Tomb: the named colour lasts indefinitely (CR 611.2a), past
/// cleanup and into later turns.
#[test]
fn alchors_tomb_colour_lasts_indefinitely() {
    let mut g = game();
    let tomb = object(&g, TOMB);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: tomb,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    // Only a permanent seat 0 controls.
    assert!(!d.candidates.contains(&Candidate::Object {
        object: object(&g, YARGLE)
    }));
    let bears = object(&g, BEARS);
    g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &SWAMPS);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::W);
    settle(&mut g);
    assert_eq!(colors(&g, BEARS), [Color::W]);
    next_turn(&mut g);
    next_turn(&mut g);
    assert_eq!(colors(&g, BEARS), [Color::W]);
    assert_restorable(&g);
}

/// Each of the five colours can be named.
#[test]
fn every_colour_can_be_named() {
    for color in FIVE {
        let mut g = game();
        activate(&mut g, VISIONARY, BEARS);
        let d = colour_ask(&mut g, u64::MAX);
        name(&mut g, &d, color);
        settle(&mut g);
        assert_eq!(colors(&g, BEARS), [color]);
    }
}

/// Distorting Lens reaches any permanent: a colorless artifact, here the
/// Lens itself, becomes the named colour (CR 105.2c, 105.3).
#[test]
fn distorting_lens_colours_an_artifact() {
    let mut g = game();
    assert!(colors(&g, LENS).is_empty());
    activate(&mut g, LENS, LENS);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::R);
    settle(&mut g);
    assert_eq!(colors(&g, LENS), [Color::R]);
    next_turn(&mut g);
    assert!(colors(&g, LENS).is_empty());
}

/// CR 613.7: the later effect wins. The Lens activated second resolves
/// first, so the Visionary's colour, applied later, decides.
#[test]
fn the_later_of_two_colour_changes_decides() {
    let mut g = game();
    activate(&mut g, VISIONARY, YARGLE);
    activate(&mut g, LENS, YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::G);
    let d = Driver::request(&mut g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    assert_eq!(colors(&g, YARGLE), [Color::G]);
    let d = colour_ask(&mut g, u64::MAX);
    // A restore with one effect in place and the second ask open.
    checked(&g);
    name(&mut g, &d, Color::W);
    settle(&mut g);
    assert_eq!(colors(&g, YARGLE), [Color::W]);
    assert_eq!(g.state.rules.effects.len(), 2);
}

/// CR 115.1, 601.2c: Terror's "nonblack" filter reads the current colour.
/// The black creature is no target until it is named blue; Terror then
/// destroys it.
#[test]
fn a_colour_filter_sees_the_named_colour() {
    let mut g = game();
    let yargle = object(&g, YARGLE);
    Driver::cast(&mut g, CardId(TERROR_CARD));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert!(!d.candidates.contains(&Candidate::Object { object: yargle }));
    // Start over: name it blue first.
    let mut g = game();
    activate(&mut g, VISIONARY, YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::U);
    settle(&mut g);
    Driver::cast(&mut g, CardId(TERROR_CARD));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(d.candidates.contains(&Candidate::Object { object: yargle }));
    g.respond(d.player, d.id, d.targets(vec![yargle])).unwrap();
    Driver::pay(&mut g, &SWAMPS);
    settle(&mut g);
    assert_eq!(
        g.state.rules.objects[&CardId(YARGLE)].zone,
        Zone::Graveyard { owner: P1 }
    );
}

/// A saved colour list outside the choice's bounds fails state validation:
/// colorless, two colours or none (CR 105.4, 608.2d).
#[test]
fn a_saved_colour_outside_the_choice_is_refused() {
    let mut g = game();
    activate(&mut g, VISIONARY, YARGLE);
    let d = colour_ask(&mut g, u64::MAX);
    name(&mut g, &d, Color::U);
    settle(&mut g);
    for forged in [vec![Color::C], vec![Color::U, Color::W], vec![]] {
        let mut forged_game = restore_snapshot(&g, &g.snapshot().unwrap());
        let effect = &mut forged_game.state.rules.effects[0];
        let ResolvedEffectKind::Continuous { changes, .. } = &mut effect.kind else {
            panic!("expected a continuous effect")
        };
        changes[0] = ResolvedChange::SetColors { colors: forged };
        assert!(forged_game.validate_state().is_err());
    }
}

/// CR 113.10a: Sisay's Ingenuity grants the colour ability in quotes to
/// the creature it enchants. The granted ability names its colour as it
/// resolves like a printed one (CR 608.2d), and a second activation
/// replaces the first colour (CR 613.7) with both effects restorable.
#[test]
fn a_granted_ability_names_a_colour_twice() {
    for quantum in [1, u64::MAX] {
        // Sisay's is the catalog's only colour choice, so state validation
        // finds its chosen colours inside the granted ability.
        let mut board = Board::new(
            catalog_of(&[(SISAYS_INGENUITY, Tiers::EXECUTES)]),
            "cap54-sisay",
        )
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Sisay's Ingenuity", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
        for _ in 0..7 {
            board = board.permanent_or_hand("Island", 0, 0, false);
        }
        let mut g = Game::with_trace(
            board.libraries("Island", 8).seed([54; 32]).prepare(),
            TraceMode::Detailed,
        );
        Driver::request(&mut g, u64::MAX);
        let bears = object(&g, 1);
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
        Driver::pay(&mut g, &[2]);
        settle(&mut g);
        let [grant] = g.granted_activated_abilities(bears)[..] else {
            panic!("one granted ability")
        };
        for (lands, color) in [([3, 4, 5], Color::U), ([6, 7, 8], Color::R)] {
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: bears,
                    ability: ActivatedAbilityIdentity::Granted { grant },
                },
            );
            let d = Driver::request(&mut g, u64::MAX);
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            g.respond(d.player, d.id, d.targets(vec![bears])).unwrap();
            Driver::pay(&mut g, &lands);
            let d = colour_ask(&mut g, quantum);
            checked(&g);
            name(&mut g, &d, color);
            settle(&mut g);
            assert_eq!(colors(&g, 1), [color]);
        }
        assert_eq!(g.state.rules.effects.len(), 2);
        next_turn(&mut g);
        assert_eq!(colors(&g, 1), [Color::G]);
        assert_restorable(&g);
    }
}
