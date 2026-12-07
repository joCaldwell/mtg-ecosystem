//! CR 608.2h, 701.23b, d: "search your library for up to X basic land cards,
//! where X is ..." counts X once, when the search begins, and keeps that
//! count for the rest of the search. A count beyond the matching cards finds
//! as many as there are; a count of zero finds nothing and the library is
//! still shuffled (CR 701.24a).
use super::*;

macro_rules! records {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const BOUNDLESS_REALMS: &str = records!("e6acafb7-856f-4125-a908-a620635b8ba3");
const HARVEST_SEASON: &str = records!("ec6d52f9-1c8f-48da-951c-be8d7813c7be");

fn pick_bounds(d: &Decision<Rules>) -> (u32, u32) {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    (slots[0].min, slots[0].max)
}

/// Boundless Realms with seven Forests: X is 7, the library holds three
/// basic lands, so the searcher may find up to three. The locked count is
/// the snapshot's, not a fresh count of lands.
fn boundless_realms_search() -> Game {
    let mut board = board(&[BOUNDLESS_REALMS]).permanent_or_hand("Boundless Realms", 0, 0, true);
    for _ in 0..7 {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    let prepared = board
        .library_card("Island", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Plains", 0)
        .library_card("Swamp", 0)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6, 7]);
    g
}

#[test]
fn boundless_realms_finds_as_many_basic_lands_as_there_are() {
    let mut g = boundless_realms_search();
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::SearchLibrary);
    assert_eq!(pick_bounds(&d), (0, 3));
    assert_eq!(search_progress(&g.state.rules.frame)["maximum"], 7);
    private_to(&mut g, 0, 4);
    let found = objects(&g, &[8, 10]);
    answer(&mut g, 0, Reason::SearchLibrary, &found);
    settle(&mut g);
    assert_eq!(shuffles(&g, 0), 1);
    for id in [8, 10] {
        let land = g.current(Driver::object(&g, id)).unwrap();
        assert_eq!(land.zone, Zone::Battlefield);
        assert!(land.tapped);
        assert_eq!(land.controller, PlayerId(0));
    }
    assert_eq!(library(&g, 0).len(), 2);
}

/// CR 608.2h: the search reads its locked maximum, never a recount: a
/// changed lock changes the offer while seven lands remain. A counted search
/// never waits on zero cards, and a printed maximum must stay as printed.
#[test]
fn a_counted_search_reads_its_locked_maximum() {
    let mut g = boundless_realms_search();
    assert_eq!(next_choice(&mut g).reason, Reason::SearchLibrary);
    let mut locked = g.fork();
    forge_search(&mut locked, |search| search["maximum"] = json!(2));
    assert_eq!(pick_bounds(&next_choice(&mut locked)), (0, 2));
    let mut zero = g.fork();
    forge_search(&mut zero, |search| search["maximum"] = json!(0));
    let snapshot = zero.snapshot().unwrap();
    let Err(error) = Game::restore(g.prepared.as_ref().clone(), &snapshot) else {
        panic!("restored a search waiting on zero cards");
    };
    assert_eq!(error, "snapshot search continuation invariant");

    let prepared = super::board(&[RAMPANT_GROWTH])
        .permanent_or_hand("Rampant Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Island", 0)
        .library_card("Plains", 0)
        .empty_libraries()
        .prepare();
    let mut printed = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut printed, CardId(0));
    Driver::pay(&mut printed, &[1, 2]);
    assert_eq!(next_choice(&mut printed).reason, Reason::SearchLibrary);
    assert_eq!(search_progress(&printed.state.rules.frame)["maximum"], 1);
    let mut forged = printed.fork();
    forge_search(&mut forged, |search| search["maximum"] = json!(2));
    let snapshot = forged.snapshot().unwrap();
    let Err(error) = Game::restore(printed.prepared.as_ref().clone(), &snapshot) else {
        panic!("restored a printed search with another maximum");
    };
    assert_eq!(error, "snapshot search continuation invariant");
}

/// Harvest Season counts tapped creatures. Paid with Forests, X is 0:
/// nothing is offered or found, and the library is still shuffled. Paid with
/// two Llanowar Elves, the searcher may find two of the three basic lands.
#[test]
fn harvest_season_counts_tapped_creatures() {
    for tapped in [0, 2] {
        let prepared = board(&[HARVEST_SEASON])
            .permanent_or_hand("Harvest Season", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .permanent_or_hand("Llanowar Elves", 0, 0, false)
            .library_card("Forest", 0)
            .library_card("Island", 0)
            .library_card("Plains", 0)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, if tapped == 0 { &[1, 2, 3] } else { &[1, 4, 5] });
        if tapped == 0 {
            settle(&mut g);
            assert_eq!(library(&g, 0).len(), 3);
        } else {
            let d = next_choice(&mut g);
            assert_eq!(d.reason, Reason::SearchLibrary);
            assert_eq!(pick_bounds(&d), (0, 2));
            let found = objects(&g, &[6, 8]);
            answer(&mut g, 0, Reason::SearchLibrary, &found);
            settle(&mut g);
            assert_eq!(library(&g, 0).len(), 1);
            for id in [6, 8] {
                let land = g.current(Driver::object(&g, id)).unwrap();
                assert_eq!(land.zone, Zone::Battlefield);
                assert!(land.tapped);
            }
        }
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// CR 701.23d: "up to X cards" with no stated quality is not a search the
/// searcher may fail; it stays rejected.
#[test]
fn an_unqualified_counted_search_stays_rejected() {
    let result = mtg_witness::compile_pinned(records!("dcf438a7-adc4-4658-b75a-2dd633f595a7"));
    let mtg_compiler::CompileResult::Unsupported { reason, .. } = result else {
        panic!("Diabolic Revelation compiled: {result:?}");
    };
    assert_eq!(reason, "verb:search:up_to_quantity");
}
