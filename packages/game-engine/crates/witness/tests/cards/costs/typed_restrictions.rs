//! Typed "Activate only if" conditions from frozen R7 (CR 602.5, 506.4,
//! 603.4 turn history). Each restriction is read from its parsed condition,
//! not its printed words: a source that is attacking, and an artifact or a
//! creature having entered under the activator's control this turn.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const R7_MANIFEST: &str = include_str!(
    "../../../../../tests/fixtures/archive-manifest-r7-candidate-0afa21ef4e5f422c8594140c27e7c87e4c0680a3301594a47ac285e9c5f90322.json"
);

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/phase1-r7/",
            $id,
            ".json"
        ))
    };
}

const GERRARD: &str = r7!("27521e70-3a1f-4819-a111-c38216ffe7c3");
const FIXER: &str = r7!("a47b71df-9357-4118-90c0-f86fca6d362b");
const DECOY: &str = r7!("b22e55ef-fb74-4991-a43b-9d3ce06c23e5");

/// A two-seat main-phase board whose catalog adds frozen R7 `cards`.
fn r7_board(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in cards {
        let result = mtg_witness::compile(R7_MANIFEST, raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen R7 restriction witness failed: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r4-cost-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2)
}

fn offered(g: &Game, object: ObjectId) -> bool {
    g.validate_activation(PlayerId(0), object, 0).is_ok()
}

/// Fixer, Techno Terror: "{T}, Pay 2 life: Draw a card. Activate only if an
/// artifact entered the battlefield under your control this turn."
/// Zhalfirin Decoy: "{T}: Tap target creature. Activate only if you had a
/// creature enter the battlefield under your control this turn." Neither is
/// offered on an empty turn; a noncreature artifact entering opens only the
/// Fixer, and a creature entering then opens the Decoy.
#[test]
fn entered_this_turn_restrictions_read_their_own_kind() {
    let prepared = r7_board(&[FIXER, DECOY])
        .permanent_or_hand("Fixer, Techno Terror", 0, 0, false)
        .permanent_or_hand("Zhalfirin Decoy", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Darksteel Relic", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Forest", 3)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let [fixer, decoy] = [0, 1].map(|i| Driver::object(&g, i));
    assert!(!offered(&g, fixer) && !offered(&g, decoy));
    let relic = Driver::object(&g, 4);
    Driver::cast(&mut g, relic.card);
    Driver::pay(&mut g, &[]);
    settle(&mut g);
    assert!(offered(&g, fixer) && !offered(&g, decoy));
    let bears = Driver::object(&g, 5);
    Driver::cast(&mut g, bears.card);
    Driver::pay(&mut g, &[2, 3]);
    settle(&mut g);
    assert!(offered(&g, decoy));
    let before = life(&g, 0);
    Driver::action(&mut g, activate(fixer, 0));
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before, -2));
    let target = Driver::object(&g, 6);
    Driver::action(&mut g, activate(decoy, 0));
    Driver::pick_object(&mut g, target);
    settle(&mut g);
    assert!(g.current(target).unwrap().tapped);
}

/// Gerrard Capashen: "{3}{W}: Tap target creature. Activate only if Gerrard
/// Capashen is attacking." Not offered in the main phase, offered once it is
/// declared as an attacker (CR 506.4), and not offered after combat ends.
#[test]
fn gerrard_activates_only_while_attacking() {
    let mut b = r7_board(&[GERRARD]).permanent_or_hand("Gerrard Capashen", 0, 0, false);
    for _ in 0..4 {
        b = b.permanent_or_hand("Plains", 0, 0, false);
    }
    let prepared = b
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .libraries("Forest", 3)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let gerrard = Driver::object(&g, 0);
    let target = Driver::object(&g, 5);
    assert!(!offered(&g, gerrard));
    let blocks = crate::evasion::attack(&mut g, &[0]);
    g.respond(blocks.player, blocks.id, blocks.block(vec![]))
        .unwrap();
    assert!(actions(&mut g).contains(&activate(gerrard, 0)));
    Driver::action(&mut g, activate(gerrard, 0));
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    settle(&mut g);
    assert!(g.current(target).unwrap().tapped);
    while g.state.rules.turn.step != TurnStep::PostcombatMain {
        Driver::pass(&mut g);
    }
    assert!(!offered(&g, gerrard));
    checked(&g);
}
