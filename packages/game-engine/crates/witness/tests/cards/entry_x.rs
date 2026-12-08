//! CR 107.3m, 202.3e, 400.7, 608.3f and 707.10: a permanent's entry trigger
//! reads the X of the spell that became it. A permanent's own X is 0, and
//! an entry that is not a spell's resolution supplies 0.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use history_query::HistoryFact;
use mtg_contracts::TargetDomain;
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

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
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in rows {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("entry X witness did not lower: {result:?}");
        };
        definition_tiers(&definition).unwrap();
        catalog.definitions.push(*definition);
    }
    catalog
}

fn game(catalog: Catalog, cards: impl FnOnce(Board) -> Board) -> Game {
    let mut catalog = catalog;
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let board = Board::new(catalog, "entry-x-witness").step(TurnStep::PrecombatMain);
    Game::new(cards(board).libraries("Island", LIBRARY).prepare())
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

fn draws(game: &Game) -> usize {
    turn_history(game, 0)
        .filter(|fact| matches!(fact, HistoryFact::Drew {}))
        .count()
}

fn choose_x(game: &mut Game, x: i64) {
    assert_eq!(Driver::request(game, 1).reason, Reason::AnnounceX);
    Driver::answer(game, 1, Answer::Number { value: x.into() });
}

/// Pass priority until `done` holds at a priority window.
fn pass_until(game: &mut Game, done: impl Fn(&Game) -> bool) {
    for _ in 0..32 {
        assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
        if done(game) {
            return;
        }
        Driver::pass(game);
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

fn stack_empty(game: &Game) -> bool {
    game.state.rules.stack.is_empty()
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

/// Cast Gadwick (card 0) for `x` with `x + 3` Islands, then stop with its
/// entry trigger on the stack. A `sampled` board also puts `x` Islands on
/// seat 0's library for search capture.
fn cast_gadwick(x: i64, sampled: bool) -> (Game, StackId) {
    let lands_needed = usize::try_from(x).unwrap() + 3;
    let mut game = game(catalog(&[GADWICK]), |board| {
        let mut board = lands(
            board.permanent_or_hand("Gadwick, the Wizened", 0, 0, true),
            "Island",
            lands_needed,
        );
        // A scenario keeps no own-draw memory, so search capture reads the
        // drawing seat's library after the draws as its opening library.
        for _ in 0..if sampled { x } else { 0 } {
            board = board.library_card("Island", 0);
        }
        board
    });
    Driver::cast(&mut game, CardId(0));
    choose_x(&mut game, x);
    let spell = game.state.rules.stack.last().unwrap().id;
    let paid: Vec<u32> = (1..=u32::try_from(lands_needed).unwrap()).collect();
    Driver::pay(&mut game, &paid);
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
    let (mut game, spell) = cast_gadwick(3, false);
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
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game), 3);
    // CR 107.3m: the permanent's own X is 0.
    let gadwick = Driver::object(&game, 0);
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
        lands(
            board
                .permanent_or_hand("Gadwick, the Wizened", 0, 0, true)
                .permanent_or_hand("Synthetic Permanent Spell Copier", 0, 0, true),
            "Island",
            7,
        )
    });
    Driver::cast(&mut game, CardId(0));
    choose_x(&mut game, 2);
    let original = game.state.rules.stack.last().unwrap().id;
    Driver::pay(&mut game, &[2, 3, 4, 5, 6]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    Driver::cast(&mut game, CardId(1));
    let decision = Driver::request(&mut game, 1);
    let answer = decision
        .pick_one(&Candidate::Stack { stack: original })
        .unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &[7, 8]);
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
    Driver::pass(&mut game);
    pass_until(&mut game, |game| {
        game.state.rules.stack.last().map(|entry| entry.id) == Some(original)
    });
    assert_eq!(draws(&game), 2);
}

pub(super) fn permanent_spell_copier() -> Definition {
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
    let mut game = game(catalog(&[GADWICK, REANIMATE]), |board| {
        board
            .card(
                "Gadwick, the Wizened",
                0,
                0,
                Zone::Graveyard { owner: PlayerId(0) },
            )
            .permanent_or_hand("Reanimate", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
    });
    let gadwick = Driver::object(&game, 0);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, gadwick);
    Driver::pay(&mut game, &[2]);
    pass_until(&mut game, entry_trigger_on_top);
    assert_eq!(carriers(&game), [None]);
    assert_recoverable((&game).into());
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game), 0);
}

/// CR 107.3i, 202.3e: each X in a cost is the one announced X. Walking
/// Ballista for X = 2 costs four mana, has mana value 4 on the stack and 0
/// on the battlefield, and enters with two counters (CR 107.3m). Floodwater
/// Dam for X = 2 costs five mana and taps two lands.
#[test]
fn each_x_symbol_counts_the_announced_x() {
    let mut game = game(catalog(&[WALKING_BALLISTA, FLOODWATER_DAM]), |board| {
        let board = board.permanent_or_hand("Walking Ballista", 0, 0, true);
        let board = lands(board, "Island", 4);
        let board = board.permanent_or_hand("Floodwater Dam", 0, 0, false);
        let board = lands(board, "Island", 5);
        lands(board, "Forest", 2)
    });
    Driver::cast(&mut game, CardId(0));
    choose_x(&mut game, 2);
    let d = Driver::request(&mut game, u64::MAX);
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    let spell = game.state.rules.stack.last().unwrap();
    assert_eq!(spell.total_cost.generic, 4.into());
    let QueryResult::Complete(QueryValue::Observation(view)) =
        game.observe(PlayerId(1), Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    assert_eq!(view.view.stack[0].mana_value, Some(4.into()));
    Driver::pay(&mut game, &[1, 2, 3, 4]);
    pass_until(&mut game, stack_empty);
    let ballista = game.current(Driver::object(&game, 0)).unwrap();
    assert_eq!(ballista.plus_one_counters, 2.into());
    assert_eq!(
        game.definition(ballista.id.card)
            .unwrap()
            .characteristics
            .printed_mana_value(),
        0.into()
    );

    let dam = Driver::object(&game, 5);
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: dam,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    choose_x(&mut game, 2);
    let d = Driver::request(&mut game, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let forests = vec![Driver::object(&game, 11), Driver::object(&game, 12)];
    let picks = forests
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    game.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
    let d = Driver::request(&mut game, u64::MAX);
    assert!(matches!(d.reason, Reason::Mana { .. }), "{d:?}");
    assert_eq!(
        game.state.rules.stack.last().unwrap().total_cost.generic,
        5.into()
    );
    Driver::pay(&mut game, &[6, 7, 8, 9, 10]);
    pass_until(&mut game, stack_empty);
    assert!(forests.iter().all(|f| game.current(*f).unwrap().tapped));
}
