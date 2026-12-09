//! CR 107.3m, 202.3e, 400.7, 608.3f and 707.10: a permanent's entry trigger
//! reads the X of the spell that became it. A permanent's own X is 0, and
//! an entry that is not a spell's resolution supplies 0.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use history_query::HistoryFact;
use mtg_contracts::TargetDomain;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

/// "When Gadwick enters, draw X cards." Mana cost {X}{U}{U}{U}.
const GADWICK: &str = record!("c7530ecd-e22f-41e7-a76b-de32809901c8");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
/// Mana cost {X}{X}: "This creature enters with X +1/+1 counters on it."
const WALKING_BALLISTA: &str = record!("4b515bb0-f275-4400-8032-3173b799ab40");
/// "{X}{X}{1}, {T}: Tap X target lands."
const FLOODWATER_DAM: &str = record!("a3947473-0f57-4937-bb1c-f20969144415");
/// A standard opening library, which search capture checks against setup.
const LIBRARY: usize = 92;

fn catalog(rows: &[&str]) -> Catalog {
    mtg_witness::catalog_defs(rows.iter().map(|raw| {
        let definition = mtg_witness::lower(raw);
        definition_tiers(&definition).unwrap();
        definition
    }))
}

fn game(catalog: Catalog, cards: impl FnOnce(Board) -> Board) -> Game {
    let mut catalog = catalog;
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let board = Board::from_catalog(catalog, "entry-x-witness");
    Game::new(cards(board).libraries("Island", LIBRARY).prepare())
}

fn draws(game: &Game) -> usize {
    turn_history(game, 0)
        .filter(|fact| matches!(fact, HistoryFact::Drew {}))
        .count()
}

/// Pass priority until `done` holds at a priority window.
fn pass_until(game: &mut Game, done: impl Fn(&Game) -> bool) {
    for _ in 0..32 {
        assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
        if done(game) {
            return;
        }
        exec(game, "pass");
    }
    panic!("priority window never reached");
}

fn entry_trigger_on_top(game: &Game) -> bool {
    game.state
        .rules
        .stack
        .last()
        .is_some_and(|entry| matches!(entry.kind, StackKind::Triggered { .. }))
}

/// The `completing_spell` of every retained entry row, in order.
fn carriers(game: &Game) -> Vec<Option<(StackId, Quantity)>> {
    game.state
        .rules
        .history
        .records
        .iter()
        .filter_map(|row| match &row.fact {
            HistoryFact::Moved {
                to: Some(Zone::Battlefield),
                completing_spell,
                ..
            } => Some(
                completing_spell
                    .as_ref()
                    .map(|spell| (spell.stack_id, spell.x.clone())),
            ),
            _ => None,
        })
        .collect()
}

fn cast_gadwick() -> (Game, StackId) {
    let mut game = setup(
        &[GADWICK],
        "any; 0H Gadwick, the Wizened; 0B Island*6; libs Island*92",
    );
    exec(&mut game, "cast 0; x 3; req");
    let spell = game.state.rules.stack.last().unwrap().id;
    exec(&mut game, "pay 1,2,3,4,5,6");
    pass_until(&mut game, entry_trigger_on_top);
    (game, spell)
}

fn forged_rejects(game: &Game, forge: impl FnOnce(&mut serde_json::Value), expected: &str) {
    let mut forged: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let rows = forged["state"]["history"]["records"]
        .as_array_mut()
        .unwrap();
    let row = rows
        .iter_mut()
        .find(|row| row["fact"]["completing_spell"].is_object())
        .expect("retained carrier row");
    forge(&mut row["fact"]);
    let mut snapshot: Snapshot = serde_json::from_value(forged).unwrap();
    snapshot.state_sha256 = mtg_contracts::digest(&snapshot.state).unwrap();
    let wire = mtg_contracts::canonical(&snapshot).unwrap();
    match Game::read_snapshot(game.prepared.as_ref().clone(), &wire) {
        Err(error) => assert!(error.contains(expected), "{error}"),
        Ok(_) => panic!("forged carrier was accepted"),
    }
}

#[test]
fn gadwick_draws_the_x_of_the_spell_that_became_it() {
    let (mut game, spell) = cast_gadwick();
    assert_eq!(carriers(&game), [Some((spell, 3.into()))]);
    // The pending trigger survives restore in every trace mode, and its
    // carrier and the cast's mana value (CR 202.3e) both bind X.
    assert_recoverable((&game).into());
    forged_rejects(
        &game,
        |moved| {
            moved.as_object_mut().unwrap().remove("completing_spell");
        },
        "completing spell movement invariant",
    );
    forged_rejects(
        &game,
        |moved| moved["completing_spell"]["x"] = serde_json::json!("5"),
        "completing spell movement invariant",
    );
    exec(&mut game, "settle_stack");
    assert_eq!(draws(&game), 3);
    // CR 107.3m: the permanent's own X is 0.
    let gadwick = game.obj(0);
    assert_eq!(game.zone(gadwick), Some(Zone::Battlefield));
    assert_recoverable((&game).into());
}

/// "Synthetic Permanent Spell Copier" is a test definition: Twincast's
/// frozen record with its target widened to any spell, because no copier of
/// creature spells lowers on the pinned cut. The copy has no cast row and
/// carries the original's X (CR 707.10).
#[test]
fn a_copy_of_gadwick_draws_the_copied_x() {
    let mut catalog = catalog(&[GADWICK]);
    catalog.definitions.push(permanent_spell_copier());
    let mut game = game(catalog, |board| {
        board
            .hand(0, "Gadwick, the Wizened")
            .hand(0, "Synthetic Permanent Spell Copier")
            .battlefield_n(0, "Island", 7)
    });
    exec(&mut game, "cast 0; x 2; req");
    let original = game.state.rules.stack.last().unwrap().id;
    exec(&mut game, "pay 2,3,4,5,6; cast 1; t s0; pay 7,8");
    pass_until(&mut game, entry_trigger_on_top);
    let [Some((copy, x))] = &carriers(&game)[..] else {
        panic!("one carrier: {:?}", carriers(&game));
    };
    assert_ne!(*copy, original);
    assert_eq!(*x, 2.into());
    assert!(
        game.state
            .rules
            .stack
            .iter()
            .any(|entry| entry.id == original)
    );
    assert_recoverable((&game).into());
    exec(&mut game, "pass");
    pass_until(&mut game, |game| {
        game.state.rules.stack.last().map(|entry| entry.id) == Some(original)
    });
    assert_eq!(draws(&game), 2);
}

pub(crate) fn permanent_spell_copier() -> Definition {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(TWINCAST)
    else {
        panic!("Twincast must lower")
    };
    let mut copier = *definition;
    copier.oracle_id = "c6b478b9-c6e0-4cbc-a21a-0dc774570448".into();
    copier.name = "Synthetic Permanent Spell Copier".into();
    copier.spell.as_mut().unwrap().targets[0].domain = TargetDomain::stack_spells();
    assert_eq!(definition_tiers(&copier).unwrap(), Tiers::EXECUTES);
    copier
}

#[test]
fn a_reanimated_gadwick_draws_nothing() {
    let mut game = setup(
        &[GADWICK, REANIMATE],
        "any; 0G Gadwick, the Wizened; 0H Reanimate; 0B Swamp; libs Island*92",
    );
    exec(&mut game, "play 1 t=0 pay=2 prio");
    pass_until(&mut game, entry_trigger_on_top);
    assert_eq!(carriers(&game), [None]);
    assert_recoverable((&game).into());
    exec(&mut game, "settle_stack");
    assert_eq!(draws(&game), 0);
}

/// CR 107.3i, 202.3e: each X in a cost is the one announced X. Walking
/// Ballista for X = 2 costs four mana, has mana value 4 on the stack and 0
/// on the battlefield, and enters with two counters (CR 107.3m). Floodwater
/// Dam for X = 2 costs five mana and taps two lands.
#[test]
fn each_x_symbol_counts_the_announced_x() {
    let mut game = setup(
        &[WALKING_BALLISTA, FLOODWATER_DAM],
        "any; 0H Walking Ballista; 0B Island*4; 0B Floodwater Dam; 0B Island*5; 0B Forest*2; libs Island*92",
    );
    exec(&mut game, "cast 0; x 2");
    let d = game.req();
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    let spell = game.state.rules.stack.last().unwrap();
    assert_eq!(spell.total_cost.generic, 4.into());
    let QueryResult::Complete(QueryValue::Observation(view)) =
        game.observe(PlayerId(1), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    assert_eq!(view.view.stack[0].mana_value, Some(4.into()));
    exec(&mut game, "pay 1,2,3,4");
    exec(&mut game, "settle_stack");
    let ballista = game.current(game.obj(0)).unwrap();
    assert_eq!(ballista.plus_one_counters, 2.into());
    assert_eq!(
        game.definition(ballista.id.card)
            .unwrap()
            .characteristics
            .printed_mana_value(),
        0.into()
    );

    exec(&mut game, "act 5; x 2");
    assert!(matches!(game.req().reason, Reason::Targets { .. }));
    exec(&mut game, "t 11,12");
    let d = game.req();
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    assert_eq!(
        game.state.rules.stack.last().unwrap().total_cost.generic,
        5.into()
    );
    exec(&mut game, "pay 6,7,8,9,10");
    exec(&mut game, "settle_stack");
    check(&game, "tap 11=y; tap 12=y");
}
