//! A token copy's entry (CR 614.12, 614.12a, 707.2, 707.5): Oltec
//! Matterweaver's "create a token that's a copy of target artifact token you
//! control" makes a token that asks its own entry choice as it is created,
//! before it exists, and enters with its own entry counters (CR 122.6). It
//! reads no cast facts: it wasn't cast, so its X and its kicks count zero
//! (CR 107.3m, 702.33d). The original artifact tokens are Jin-Gitaxias,
//! Progress Tyrant's copies of artifact spells, which become tokens as they
//! resolve (CR 707.10, 707.10f) and so keep the copied spell's X and kicks.
//!
//! Four seats in seat 0's first precombat main phase, each with a library of
//! twenty Forests; every witness stays in that one turn, and each question is
//! checked for restore and recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Definition;
use mtg_contracts::kir::CounterKind;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Whenever you cast an artifact, instant, or sorcery spell, copy that
/// spell. ... This ability triggers only once each turn. (A copy of a
/// permanent spell becomes a token.) ..."
const JIN_GITAXIAS: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
/// "Whenever you cast a creature spell, choose one — ... • Create a token
/// that's a copy of target artifact token you control."
const OLTEC_MATTERWEAVER: &str = record!("3cb91696-242f-4e91-806b-61b1bb45a20c");
/// "As this artifact enters, choose a color. {T}: Add one mana of the chosen
/// color."
const SOL_GRAIL: &str = record!("0396ef40-3774-4684-9971-160aaccf6ac6");
/// "This artifact enters with three charge counters on it. {1}, {T}, Remove
/// a charge counter from this artifact: Destroy target creature. Its
/// controller creates a 2/4 white Ox creature token. Activate only as a
/// sorcery."
const TRANSMOGRIFYING_WAND: &str = record!("921345ce-2eaf-4b95-b65d-1c27204665ed");
/// "This artifact enters with X gem counters on it."
const BRIBERS_PURSE: &str = record!("bb2cc0f4-6abd-48d6-b442-76eafbfd2309");
/// "Multikicker {2} ... This artifact enters with a charge counter on it
/// for each time it was kicked."
const EVERFLOWING_CHALICE: &str = record!("0a79237e-0811-4a8a-bd4d-db3ca91bff22");
/// "If an effect would create one or more tokens under your control, it
/// creates twice that many of those tokens instead. If an effect would put
/// one or more counters on a permanent you control, it puts twice that many
/// of those counters on that permanent instead."
const DOUBLING_SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");

const P0: PlayerId = PlayerId(0);

fn lowered(raw: &str) -> Definition {
    let mtg_compiler::CompileResult::Lowered { definition } = mtg_witness::compile_pinned(raw)
    else {
        panic!("token entry witness card did not lower");
    };
    *definition
}

/// Seat 0's first precombat main phase: Jin-Gitaxias and Oltec Matterweaver
/// (board ids 0 and 1), then `cards`, with `rows` added to the catalog.
fn game(rows: &[&str], cards: impl FnOnce(Board) -> Board) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [JIN_GITAXIAS, OLTEC_MATTERWEAVER].iter().chain(rows) {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let board = Board::new(catalog, "token-entry")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Jin-Gitaxias, Progress Tyrant", 0, 0, false)
        .permanent_or_hand("Oltec Matterweaver", 0, 0, false);
    let mut g = Game::with_trace(
        cards(board).libraries("Forest", 20).prepare(),
        TraceMode::Detailed,
    );
    Driver::settle(&mut g, u64::MAX);
    assert_eq!(g.state.rules.turn.number, 1);
    assert_eq!(g.state.rules.turn.step, TurnStep::PrecombatMain);
    assert_eq!(g.active_player(), Some(P0));
    g
}

/// Seat 0's `count` untapped Forests.
fn forests(mut board: Board, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    board
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_restorable(g);
}

/// Every decision until the stack is empty: priority passes, and `answer`
/// answers the rest, each checked for restore and recovery first.
fn resolve(g: &mut Game, mut answer: impl FnMut(&Game, &Decision<Rules>) -> Answer) {
    for _ in 0..60 {
        let d = Driver::request(g, u64::MAX);
        let reply = match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            _ => {
                assert_eq!(d.player, P0, "{d:?}");
                checked(g);
                assert_recoverable_pending(g);
                answer(g, &d)
            }
        };
        g.respond(d.player, d.id, reply).unwrap();
    }
    panic!("stack did not resolve");
}

fn unexpected(_: &Game, d: &Decision<Rules>) -> Answer {
    panic!("unexpected decision {d:?}")
}

/// Cast board card `id`, answer its announcement with `announce`, pay with
/// `lands`, and resolve the stack with `answer`.
fn cast(
    g: &mut Game,
    id: u32,
    announce: Option<Answer>,
    lands: &[u32],
    answer: impl FnMut(&Game, &Decision<Rules>) -> Answer,
) {
    Driver::cast(g, CardId(id));
    if let Some(announce) = announce {
        let d = Driver::request(g, u64::MAX);
        g.respond(d.player, d.id, announce).unwrap();
    }
    Driver::pay(g, lands);
    resolve(g, answer);
}

/// Cast Grizzly Bears (board card `bears`) with `lands`, choose Oltec's copy
/// mode and target `original`; `answer` answers the copy's entry.
fn copy_with_oltec(
    g: &mut Game,
    bears: u32,
    lands: &[u32],
    original: ObjectId,
    mut answer: impl FnMut(&Game, &Decision<Rules>) -> Answer,
) {
    cast(g, bears, None, lands, |g, d| match d.reason {
        Reason::ChooseModes => {
            let copy = d
                .candidates
                .iter()
                .find(|c| matches!(c, Candidate::Modes { mask: 2, .. }))
                .unwrap()
                .clone();
            d.pick_one(&copy).unwrap()
        }
        Reason::Targets { .. } => d.pick_one(&Candidate::Object { object: original }).unwrap(),
        _ => answer(g, d),
    });
}

/// Seat 0's battlefield tokens in creation order.
fn tokens(g: &Game) -> Vec<ObjectId> {
    let mut ids: Vec<_> = g
        .state
        .rules
        .tokens
        .keys()
        .filter_map(|card| g.state.rules.objects.get(card))
        .filter(|o| o.zone == Zone::Battlefield && o.controller == P0)
        .map(|o| o.id)
        .collect();
    ids.sort();
    ids
}

fn counters(g: &Game, object: ObjectId, name: &str) -> Quantity {
    g.current(object)
        .unwrap()
        .counter_count(&CounterKind::Named { name: name.into() })
}

fn chosen(g: &Game, object: ObjectId) -> Option<EntrySelection> {
    g.current(object).unwrap().entry_selection
}

fn color(color: Color) -> Candidate<Rules> {
    Candidate::Color { color }
}

fn picked(color: Color) -> Option<EntrySelection> {
    Some(EntrySelection::Color { color })
}

/// A copy's color question: asked of its controller as a replacement with
/// no affected object, because the token doesn't exist yet (CR 614.12a),
/// offering exactly the five colors.
fn copy_color_question(d: &Decision<Rules>) {
    assert_eq!(d.reason, Reason::Replacement { affected: None }, "{d:?}");
    assert_eq!(
        d.candidates,
        [Color::W, Color::U, Color::B, Color::R, Color::G].map(color)
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}");
    };
    assert!(slots.iter().all(|slot| slot.subject.is_none()), "{d:?}");
}

/// Sol Grail cast under Jin-Gitaxias: the spell copy resolves into a token
/// and chooses its own color, then the original. Oltec's copy of that token
/// asks its own color afresh, with no subject, and taps for it; the token it
/// copies keeps its choice, which a copy never copies (CR 707.2).
#[test]
fn a_copied_sol_grail_asks_its_own_color() {
    let mut g = game(&[SOL_GRAIL], |b| {
        forests(
            b.permanent_or_hand("Sol Grail", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true),
            5,
        )
    });
    let mut asked = vec![];
    cast(&mut g, 2, None, &[4, 5, 6], |_, d| {
        let Reason::Replacement {
            affected: Some(TargetEntity::Object { object: entrant }),
        } = d.reason
        else {
            panic!("{d:?}");
        };
        asked.push(entrant);
        let pick = if entrant.card == CardId(2) {
            Color::G
        } else {
            Color::U
        };
        d.pick_one(&color(pick)).unwrap()
    });
    let [jin_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    let original = Driver::object(&g, 2);
    // Each is asked about the spell that becomes it (CR 614.12).
    let asked: Vec<_> = asked.iter().map(|o| o.card).collect();
    assert_eq!(asked, vec![jin_copy.card, original.card]);
    assert_eq!(chosen(&g, jin_copy), picked(Color::U));
    assert_eq!(chosen(&g, original), picked(Color::G));

    let mut questions = 0;
    copy_with_oltec(&mut g, 3, &[7, 8], jin_copy, |_, d| {
        questions += 1;
        copy_color_question(d);
        d.pick_one(&color(Color::R)).unwrap()
    });
    assert_eq!(questions, 1);
    let [_, oltec_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    assert_eq!(chosen(&g, oltec_copy), picked(Color::R));
    assert_eq!(chosen(&g, jin_copy), picked(Color::U));
    assert_eq!(chosen(&g, original), picked(Color::G));

    Driver::action(&mut g, Action::ActivateMana { object: oltec_copy });
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    let pool = &g.state.rules.players[0].mana;
    assert_eq!(pool.get(&Color::R), Some(&1.into()));
    assert_eq!(pool.get(&Color::U), None);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Transmogrifying Wand under Jin-Gitaxias: the original and its spell copy
/// each enter with three charge counters. One is spent from the spell copy,
/// then Oltec copies it: the new token enters with its own three, not the
/// two its original has now (CR 122.6, 707.2).
#[test]
fn a_copied_wand_enters_with_its_own_counters() {
    let mut g = game(&[TRANSMOGRIFYING_WAND], |b| {
        forests(
            b.permanent_or_hand("Transmogrifying Wand", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false),
            6,
        )
    });
    cast(&mut g, 2, None, &[5, 6, 7], unexpected);
    let [jin_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    let original = Driver::object(&g, 2);
    assert_eq!(counters(&g, original, "charge"), 3.into());
    assert_eq!(counters(&g, jin_copy, "charge"), 3.into());

    let victim = Driver::object(&g, 4);
    let d = Driver::request(&mut g, u64::MAX);
    let activate = d
        .candidates
        .iter()
        .find(|c| {
            matches!(c, Candidate::Action { action: Action::ActivateAbility { object, .. } }
                if *object == jin_copy)
        })
        .unwrap()
        .clone();
    g.respond(d.player, d.id, d.pick_one(&activate).unwrap())
        .unwrap();
    Driver::pick_object(&mut g, victim);
    Driver::pay(&mut g, &[8]);
    resolve(&mut g, unexpected);
    assert!(!g.current(victim).is_ok_and(|o| o.zone == Zone::Battlefield));
    assert_eq!(counters(&g, jin_copy, "charge"), 2.into());

    copy_with_oltec(&mut g, 3, &[9, 10], jin_copy, unexpected);
    let [_, oltec_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    assert_eq!(counters(&g, oltec_copy, "charge"), 3.into());
    assert_eq!(counters(&g, jin_copy, "charge"), 2.into());
    assert_eq!(counters(&g, original, "charge"), 3.into());
    checked(&g);
    assert_recoverable((&g).into());
}

/// Briber's Purse cast with X = 2 and Everflowing Chalice kicked once, each
/// under Jin-Gitaxias: the original and its spell copy enter with the cast's
/// counters (CR 707.10), and Oltec's copy of the spell copy, which wasn't
/// cast, enters with none (CR 107.3m, 702.33d).
#[test]
fn a_copied_token_reads_no_cast_facts() {
    for (raw, name, kind, announce, cast_count) in [
        (
            BRIBERS_PURSE,
            "Briber's Purse",
            "gem",
            Answer::Number { value: 2.into() },
            Quantity::from(2),
        ),
        (
            EVERFLOWING_CHALICE,
            "Everflowing Chalice",
            "charge",
            Answer::Pick {
                picks: vec![vec![0]],
            },
            Quantity::from(1),
        ),
    ] {
        let mut g = game(&[raw], |b| {
            forests(
                b.permanent_or_hand(name, 0, 0, true).permanent_or_hand(
                    "Grizzly Bears",
                    0,
                    0,
                    true,
                ),
                4,
            )
        });
        cast(&mut g, 2, Some(announce), &[4, 5], unexpected);
        let [jin_copy] = tokens(&g)[..] else {
            panic!("{name}: {:?}", tokens(&g));
        };
        let original = Driver::object(&g, 2);
        assert_eq!(counters(&g, original, kind), cast_count, "{name}");
        assert_eq!(counters(&g, jin_copy, kind), cast_count, "{name}");

        copy_with_oltec(&mut g, 3, &[6, 7], jin_copy, unexpected);
        let [_, oltec_copy] = tokens(&g)[..] else {
            panic!("{name}: {:?}", tokens(&g));
        };
        assert!(g.current(oltec_copy).unwrap().counters.is_empty(), "{name}");
        assert_eq!(counters(&g, jin_copy, kind), cast_count, "{name}");
        checked(&g);
        assert_recoverable((&g).into());
    }
}

/// Briber's Purse (X = 2) under Jin-Gitaxias: the spell copy becomes a token
/// that shows the Purse to every seat (CR 707.10, 707.2), and Oltec's token
/// copy of that token shows it too (CR 707.3), before and after a restore. A
/// snapshot naming another card, or none, on either is refused, for the
/// spell copy's own form as for the token copy's.
#[test]
fn a_spell_copy_token_and_its_copy_show_the_copied_card() {
    use crate::permanent_copies::{assert_forged_printed_refused, oracle_of, shown, shown_to_all};
    let mut g = game(&[BRIBERS_PURSE], |b| {
        forests(
            b.permanent_or_hand("Briber's Purse", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true),
            4,
        )
    });
    cast(
        &mut g,
        2,
        Some(Answer::Number { value: 2.into() }),
        &[4, 5],
        unexpected,
    );
    let [jin_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    let purse = oracle_of(&g, CardId(2));
    assert!(matches!(
        &g.state.rules.tokens[&jin_copy.card].spec,
        tokens::TokenTemplate::SpellCopy { copied_oracle_id: Some(printed), .. } if *printed == purse
    ));
    assert_eq!(shown(&g), shown_to_all(&[Some(&purse)]));
    let jin = oracle_of(&g, CardId(0));
    assert_forged_printed_refused(&g, jin_copy, Some(&jin));
    assert_forged_printed_refused(&g, jin_copy, None);

    copy_with_oltec(&mut g, 3, &[6, 7], jin_copy, unexpected);
    let [_, oltec_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    assert_eq!(shown(&g), shown_to_all(&[Some(&purse), Some(&purse)]));
    // The untagged template round-trips each copy form with its saved card.
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for token in [jin_copy, oltec_copy] {
        assert_eq!(
            restored.state.rules.tokens[&token.card].spec,
            g.state.rules.tokens[&token.card].spec
        );
    }
    assert!(matches!(
        restored.state.rules.tokens[&oltec_copy.card].spec,
        tokens::TokenTemplate::TokenCopy { .. }
    ));
    assert_eq!(shown(&restored), shown(&g));
    assert_forged_printed_refused(&g, oltec_copy, Some(&jin));
    assert_forged_printed_refused(&g, oltec_copy, None);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Doubling Season with a copy's entry (CR 614.5, 616.1): the spell copy
/// isn't created, so it stays one token, and its entry counters double.
/// Oltec's copy is created twice, and each of the two tokens enters with its
/// own doubled counters and asks its own color.
#[test]
fn doubling_season_doubles_a_copied_entry() {
    let mut g = game(&[TRANSMOGRIFYING_WAND, DOUBLING_SEASON], |b| {
        forests(
            b.permanent_or_hand("Doubling Season", 0, 0, false)
                .permanent_or_hand("Transmogrifying Wand", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true),
            5,
        )
    });
    cast(&mut g, 3, None, &[5, 6, 7], unexpected);
    let [jin_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    assert_eq!(counters(&g, Driver::object(&g, 3), "charge"), 6.into());
    assert_eq!(counters(&g, jin_copy, "charge"), 6.into());
    copy_with_oltec(&mut g, 4, &[8, 9], jin_copy, unexpected);
    let [_, first, second] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    assert_eq!(counters(&g, first, "charge"), 6.into());
    assert_eq!(counters(&g, second, "charge"), 6.into());
    checked(&g);
    assert_recoverable((&g).into());

    let mut g = game(&[SOL_GRAIL, DOUBLING_SEASON], |b| {
        forests(
            b.permanent_or_hand("Doubling Season", 0, 0, false)
                .permanent_or_hand("Sol Grail", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, true),
            5,
        )
    });
    cast(&mut g, 3, None, &[5, 6, 7], |_, d| {
        d.pick_one(&color(Color::U)).unwrap()
    });
    let [jin_copy] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    let mut answers = [Color::W, Color::B].into_iter();
    copy_with_oltec(&mut g, 4, &[8, 9], jin_copy, |_, d| {
        copy_color_question(d);
        d.pick_one(&color(answers.next().unwrap())).unwrap()
    });
    assert_eq!(answers.next(), None);
    let [_, first, second] = tokens(&g)[..] else {
        panic!("{:?}", tokens(&g));
    };
    let mut colors = [chosen(&g, first), chosen(&g, second)];
    colors.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(colors, [picked(Color::B), picked(Color::W)]);
    assert_eq!(chosen(&g, jin_copy), picked(Color::U));
    checked(&g);
    assert_recoverable((&g).into());
}
