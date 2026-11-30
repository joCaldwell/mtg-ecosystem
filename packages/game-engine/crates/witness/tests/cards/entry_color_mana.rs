//! "As this land enters, choose a color other than green" and "{T}: Add
//! {G} or one mana of the chosen color" (CR 105.1, 106.1a, 607.2d,
//! 614.12): the entry choice offers only the colors the land does not
//! exclude, and the mana ability offers its printed color plus the linked
//! chosen one. Witnessed from frozen R7-2 source; every decision replays in
//! all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{EntryChoiceSpec, StaticEffect, Tiers, definition_tiers};
use mtg_contracts::{Definition, ManaProduction};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r7/",
            "27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

const THRIVING_GROVE: &str = r7!("a8052556-8962-4130-86a8-6fb7b6a324f7");
const THRIVING_ISLE: &str = r7!("69fc70b8-b143-4662-ac95-e2743037239d");

const P0: PlayerId = PlayerId(0);
const FIVE: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

fn lowered(card: &str) -> Definition {
    let result = mtg_witness::compile_pinned(card);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("entry-color witness failed to lower: {result:?}");
    };
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    *definition
}

fn board(card: &str) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.push(lowered(card));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "entry-color-mana")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([29; 32])
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
    assert_recoverable(g.into());
}

fn colors(colors: impl IntoIterator<Item = Color>) -> Vec<Candidate<Rules>> {
    colors
        .into_iter()
        .map(|color| Candidate::Color { color })
        .collect()
}

/// Play card 0 from hand; the entry choice offers every color but
/// `excluded`, and `chosen` is answered.
fn play(g: &mut Game, excluded: Color, chosen: Color) {
    let land = Driver::object(g, 0);
    Driver::action(g, Action::PlayLand { object: land });
    let d = Driver::request(g, 1);
    // The decision also shows the entering card itself (CR 614.12).
    let offered: Vec<_> = d
        .candidates
        .iter()
        .filter(|c| matches!(c, Candidate::Color { .. }))
        .cloned()
        .collect();
    assert_eq!(offered, colors(FIVE.into_iter().filter(|&c| c != excluded)));
    assert!(d.pick_one(&Candidate::Color { color: excluded }).is_err());
    checked(g);
    let answer = d.pick_one(&Candidate::Color { color: chosen }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    Driver::request(g, 1);
}

/// Pass priority until P0's next precombat main phase, after every other
/// seat's turn: its untap step untaps the land that entered tapped (CR 502.3).
fn next_turn(g: &mut Game) {
    let start = g.state.rules.turn.number;
    for _ in 0..200 {
        let d = Driver::request(g, u64::MAX);
        match d.reason {
            // The active player receives priority first in each step.
            Reason::Priority
                if g.state.rules.turn.number > start
                    && g.state.rules.turn.step == TurnStep::PrecombatMain
                    && g.state.rules.active == Some(P0) =>
            {
                assert_eq!(d.player, P0);
                return;
            }
            Reason::Priority => {
                let pass = mtg_witness::temporary::pass(&d);
                g.respond(d.player, d.id, pass).unwrap();
            }
            Reason::Attackers => g.respond(d.player, d.id, d.attack(vec![])).unwrap(),
            reason => panic!("unexpected decision {reason:?}"),
        }
    }
    panic!("no next turn");
}

fn pool(g: &Game) -> Vec<(Color, Quantity)> {
    g.state.rules.players[0]
        .mana
        .iter()
        .filter(|(_, n)| **n > Quantity::zero())
        .map(|(c, n)| (*c, n.clone()))
        .collect()
}

/// Thriving Grove and Thriving Isle: the entry choice excludes the land's
/// own color, the land enters tapped, and once untapped its ability offers
/// exactly its printed color and the chosen one.
#[test]
fn thriving_lands_choose_another_color_and_tap_for_either() {
    for (card, name, own, chosen) in [
        (THRIVING_GROVE, "Thriving Grove", Color::G, Color::R),
        (THRIVING_ISLE, "Thriving Isle", Color::U, Color::B),
    ] {
        let definition = lowered(card);
        assert!(definition.static_abilities.iter().any(|a| matches!(
            &a.effect,
            StaticEffect::ChooseOnEntry {
                choice: EntryChoiceSpec::Color { excluding }
            } if *excluding == [own]
        )));
        assert!(
            definition
                .static_abilities
                .iter()
                .any(|a| a.effect == StaticEffect::EntersTapped)
        );
        assert_eq!(
            definition.mana_abilities[0].production,
            ManaProduction::Choose {
                colors: vec![own],
                amount: 1.into(),
                source_chosen: true,
            }
        );

        for take in [own, chosen] {
            let mut g = Game::new(
                board(card)
                    .permanent_or_hand(name, 0, 0, true)
                    .libraries("Island", 8)
                    .prepare(),
            );
            play(&mut g, own, chosen);
            let land = Driver::object(&g, 0);
            assert!(g.current(land).unwrap().tapped);
            next_turn(&mut g);
            assert!(!g.current(land).unwrap().tapped);
            let answer = g.next_test_decision().activate_mana(land);
            Driver::answer(&mut g, u64::MAX, answer);
            let d = Driver::request(&mut g, 1);
            assert!(matches!(d.reason, Reason::ManaColor { .. }));
            // The printed color first, then the chosen one.
            assert_eq!(d.candidates, colors([own, chosen]));
            checked(&g);
            let answer = d.pick_one(&Candidate::Color { color: take }).unwrap();
            g.respond(d.player, d.id, answer).unwrap();
            Driver::request(&mut g, 1);
            assert_eq!(pool(&g), vec![(take, 1.into())]);
            checked(&g);
        }
    }
}

/// Interaction: the chosen color pays a spell's colored cost (CR 601.2g-h).
/// Thriving Grove names white and pays Soul's Attendant's {W}.
#[test]
fn thriving_grove_pays_a_spell_of_its_chosen_color() {
    let mut g = Game::new(
        board(THRIVING_GROVE)
            .permanent_or_hand("Thriving Grove", 0, 0, true)
            .permanent_or_hand("Soul's Attendant", 0, 0, true)
            .libraries("Island", 8)
            .prepare(),
    );
    play(&mut g, Color::G, Color::W);
    next_turn(&mut g);
    let land = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, 1);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: land },
        })
        .unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    let d = Driver::request(&mut g, 1);
    assert_eq!(d.candidates, colors([Color::G, Color::W]));
    let answer = d.pick_one(&Candidate::Color { color: Color::W }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
    checked(&g);
    Driver::answer(
        &mut g,
        1,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    for _ in 0..8 {
        let d = Driver::request(&mut g, 1);
        if g.zone(Driver::object(&g, 1)) == Some(Zone::Battlefield) {
            break;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::SpendMana { .. } => Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: [(Color::W, Quantity::from(1))].into(),
                },
            },
            reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert_eq!(g.zone(Driver::object(&g, 1)).unwrap(), Zone::Battlefield);
    checked(&g);
}

/// Negative neighbours: a land put onto the battlefield without entering
/// through its replacement has no chosen color, so it offers only its
/// printed one (CR 607.2d); the engine refuses an excluded or colorless
/// answer to the entry choice; and KIR rejects an exclusion that leaves
/// no color.
#[test]
fn excluded_colors_and_unchosen_lands_stay_bounded() {
    let mut g = Game::new(
        board(THRIVING_GROVE)
            .permanent_or_hand("Thriving Grove", 0, 0, false)
            .libraries("Island", 8)
            .prepare(),
    );
    let placed = Driver::object(&g, 0);
    assert!(g.current(placed).unwrap().entry_selection.is_none());
    let answer = g.next_test_decision().activate_mana(placed);
    Driver::answer(&mut g, u64::MAX, answer);
    let d = Driver::request(&mut g, 1);
    assert!(!matches!(d.reason, Reason::ManaColor { .. }));
    assert_eq!(pool(&g), vec![(Color::G, 1.into())]);
    checked(&g);

    let spec = EntryChoiceSpec::Color {
        excluding: vec![Color::G],
    };
    assert!(spec.admits_color(Color::W));
    assert!(!spec.admits_color(Color::G));
    assert!(!spec.admits_color(Color::C));

    let mut definition = lowered(THRIVING_GROVE);
    for excluding in [FIVE.to_vec(), vec![Color::C], vec![Color::G, Color::G]] {
        for ability in &mut definition.static_abilities {
            if let StaticEffect::ChooseOnEntry { choice } = &mut ability.effect {
                *choice = EntryChoiceSpec::Color {
                    excluding: excluding.clone(),
                };
            }
        }
        assert!(definition_tiers(&definition).is_err());
    }
}
