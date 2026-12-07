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
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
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

#[test]
fn gadwick_cast_for_zero_draws_nothing() {
    let (mut game, spell) = cast_gadwick(0, false);
    assert_eq!(carriers(&game), [Some((spell, Quantity::zero()))]);
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game), 0);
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

#[test]
fn a_blinked_gadwick_draws_nothing() {
    let mut game = game(catalog(&[GADWICK, CLOUDSHIFT]), |board| {
        lands(
            board
                .permanent_or_hand("Gadwick, the Wizened", 0, 0, true)
                .permanent_or_hand("Cloudshift", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false),
            "Island",
            5,
        )
    });
    Driver::cast(&mut game, CardId(0));
    choose_x(&mut game, 2);
    Driver::pay(&mut game, &[3, 4, 5, 6, 7]);
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game), 2);
    Driver::cast(&mut game, CardId(1));
    let gadwick = Driver::object(&game, 0);
    Driver::pick_object(&mut game, gadwick);
    Driver::pay(&mut game, &[2]);
    pass_until(&mut game, entry_trigger_on_top);
    assert!(matches!(&carriers(&game)[..], [Some(_), None]));
    assert_recoverable((&game).into());
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game), 2);
}

/// A sampled world keeps the public X of the spell that made the entry, under
/// the sample's own stack ID, and restores it exactly.
#[test]
fn a_sampled_world_keeps_the_entry_x() {
    let (mut game, _) = cast_gadwick(3, true);
    pass_until(&mut game, stack_empty);
    assert_eq!(draws(&game), 3);
    check_sampled_completion(&game, |installed| {
        let [Some((stack_id, x))] = &carriers(installed)[..] else {
            panic!("one sampled carrier: {:?}", carriers(installed));
        };
        assert_eq!(*x, 3.into());
        assert!(stack_id.0 < installed.state.rules.next_stack_id);
    });
}

pub(super) fn check_sampled_completion(game: &Game, check: impl Fn(&Game)) {
    let witness = SearchWorldWitness::new(game);
    let island = oracle_id(&game.prepared.catalog, "Island");
    let count = |zone: Zone| {
        game.state
            .rules
            .objects
            .values()
            .filter(|object| object.zone == zone)
            .count()
    };
    let library: [usize; 4] = std::array::from_fn(|seat| {
        count(Zone::Library {
            owner: PlayerId(seat as u8),
        })
    });
    assert_eq!(library[0], LIBRARY);
    let viewer = PlayerId(0);
    for quantum in [1, u64::MAX] {
        let budget = Budget::new(quantum);
        let capture = witness.capture(viewer, budget).unwrap();
        let proposal = WorldProposal {
            proposal_version: formats::PROPOSAL_VERSION,
            context_id: capture.context_id().into(),
            sampler_version: SEARCH_SAMPLER.into(),
            world_index: 0,
            seats: std::array::from_fn(|seat| {
                let card = |kind: &str, index| HypotheticalCard {
                    symbol: format!("island-{kind}-{seat}-{index}"),
                    oracle_id: island.into(),
                };
                SeatHypothesis {
                    hidden_hand: vec![],
                    ordered_library: (0..library[seat])
                        .map(|index| card("library", index))
                        .collect(),
                }
            }),
            future_seed: [27; 32],
        };
        let mut built = witness.build(&capture, proposal, budget);
        let sample = loop {
            match built {
                SampleBuildOutcome::Complete { game, .. } => break game,
                SampleBuildOutcome::Incomplete { work, .. } => built = work.resume(budget),
                SampleBuildOutcome::Rejected(reason) => panic!("sample build: {reason:?}"),
            }
        };
        let snapshot = sample.snapshot().unwrap();
        let mut outcome = witness.restore(&capture, &snapshot, budget);
        let restored = loop {
            match outcome {
                SampleRestoreOutcome::Complete(game) => break game,
                SampleRestoreOutcome::Incomplete { work, .. } => outcome = work.resume(budget),
                SampleRestoreOutcome::Rejected(reason) => panic!("sample restore: {reason:?}"),
            }
        };
        assert_eq!(restored.snapshot().unwrap(), snapshot);
        for world in [&sample, &restored] {
            check(world.test_game());
        }
    }
}

/// "When this enchantment enters, create X 1/1 colorless Shapeshifter
/// creature tokens with changeling."
const SPRINGLEAF_PARADE: &str = record!("b1305916-53cc-4021-897e-bbefc65dce78");
/// "When Hugs enters, exile the top X cards of your library. Until the end of
/// your next turn, you may play those cards."
const HUGS: &str = record!("3c5c227a-335b-4995-9821-d4269a0a233a");
/// "When this enchantment enters, it deals X damage to each creature."
const SPITEFUL_BANDITRY: &str = record!("fde2653f-5270-4b8f-9642-0835dbb076c2");

/// Cast card 0 (`name`) for `x`, paying with every land, then resolve
/// everything. The other X-reading entry operations admitted with Gadwick.
fn cast_and_settle(
    raw: &str,
    name: &str,
    x: i64,
    lands: &[(&str, usize)],
    extra: impl FnOnce(Board) -> Board,
) -> Game {
    let total: usize = lands.iter().map(|(_, count)| count).sum();
    let mut game = game(catalog(&[raw]), |board| {
        let mut board = board.permanent_or_hand(name, 0, 0, true);
        for (land, count) in lands {
            board = self::lands(board, land, *count);
        }
        extra(board)
    });
    Driver::cast(&mut game, CardId(0));
    choose_x(&mut game, x);
    let paid: Vec<u32> = (1..=u32::try_from(total).unwrap()).collect();
    Driver::pay(&mut game, &paid);
    pass_until(&mut game, entry_trigger_on_top);
    assert_recoverable((&game).into());
    pass_until(&mut game, stack_empty);
    game
}

fn count(game: &Game, zone: Zone) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == zone)
        .count()
}

#[test]
fn springleaf_parade_creates_x_tokens() {
    let game = cast_and_settle(
        SPRINGLEAF_PARADE,
        "Springleaf Parade",
        3,
        &[("Forest", 5)],
        |b| b,
    );
    // The enchantment, five Forests and three tokens.
    assert_eq!(count(&game, Zone::Battlefield), 9);
}

#[test]
fn hugs_exiles_the_top_x_cards() {
    let game = cast_and_settle(
        HUGS,
        "Hugs, Grisly Guardian",
        2,
        &[("Mountain", 2), ("Forest", 4)],
        |b| b,
    );
    assert_eq!(count(&game, Zone::Exile), 2);
    let library = Zone::Library { owner: PlayerId(0) };
    assert_eq!(count(&game, library), LIBRARY - 2);
}

#[test]
fn spiteful_banditry_deals_x_to_each_creature() {
    let game = cast_and_settle(
        SPITEFUL_BANDITRY,
        "Spiteful Banditry",
        2,
        &[("Mountain", 4)],
        |b| {
            b.permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
        },
    );
    assert_eq!(count(&game, Zone::Graveyard { owner: PlayerId(0) }), 1);
    assert_eq!(count(&game, Zone::Graveyard { owner: PlayerId(1) }), 1);
}
