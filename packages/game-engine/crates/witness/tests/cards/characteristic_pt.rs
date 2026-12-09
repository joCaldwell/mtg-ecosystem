//! Characteristic-defining power and toughness from exact current-cut source.
//! Pinned CR 107.3, 208.2a, 604.3, 613.4a, 613.4c, 704.5f:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

use mtg_witness::record;

const TARMOGOYF: &str = record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd");
const GODHEAD_OF_AWE: &str = record!("1ed5751a-4b45-4cd2-b19c-ac84508de4f8");
const NISHOBA_BRAWLER: &str = record!("c501e577-5137-4dd6-b923-95408b78258a");

fn game(cards: &[&str], setup: impl FnOnce(Board) -> Board) -> Game {
    setup(Board::from_catalog(
        mtg_witness::catalog(cards),
        "characteristic-pt-witness",
    ))
    .libraries("Island", 4)
    .game(TraceMode::Detailed)
}

/// Pass priority until the stack and pending triggers are empty.
fn settle(g: &mut Game) {
    g.resolve_with(|_, d| panic!("expected Priority, got {d:?}"));
    assert_restorable(g);
}

/// CR 604.3, 613.4a, 613.4c: Tarmogoyf's value is read whenever it is
/// looked at. A Bolt on the stack is in no graveyard; once it resolves the
/// dead creature and the instant are, and the 7a value takes Glorious
/// Anthem's +1/+1 after it.
#[test]
fn tarmogoyf_follows_the_graveyards_before_an_anthem() {
    let mut g = game(&[TARMOGOYF], |b| {
        b.battlefield(0, "Tarmogoyf")
            .battlefield(0, "Glorious Anthem")
            .battlefield(1, "Grizzly Bears")
            .hand(0, "Lightning Bolt")
            .battlefield(0, "Mountain")
    });
    // 0/1 printed star values plus the anthem.
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(1), Quantity::from(2)));
    Driver::cast(&mut g, CardId(3));
    let r = g.req();
    g.reply(&r, r.targets(vec![g.obj(2)]));
    Driver::pay(&mut g, &[4]);
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(1), Quantity::from(2)));
    settle(&mut g);
    assert_eq!(g.card_zone(2), Some(Zone::Graveyard { owner: PlayerId(1) }));
    assert_eq!(g.card_zone(3), Some(Zone::Graveyard { owner: PlayerId(0) }));
    // Creature and instant: 2/3, then +1/+1.
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(3), Quantity::from(4)));
    assert_recoverable((&g).into());
}

/// CR 205.3i, 305.6: domain counts the basic land types among lands its
/// controller controls; a nonbasic land without a basic land type and an
/// opponent's Mountain add nothing.
#[test]
fn domain_counts_basic_land_types_you_control() {
    let g = game(&[NISHOBA_BRAWLER], |b| {
        b.battlefield(0, "Nishoba Brawler")
            .battlefield_n(0, "Forest", 2)
            .battlefield(0, "Island")
            .battlefield(0, "Yavimaya Coast")
            .battlefield(1, "Mountain")
    });
    assert_eq!(g.pt(g.obj(0)).0, Quantity::from(2));
    assert_restorable(&g);
}

/// CR 613.4a-c: Godhead of Awe's base 1/1 (layer 7b) overrides the CDA's
/// 7a value, and Glorious Anthem's +1/+1 (7c) still applies after it.
#[test]
fn a_later_base_setter_overrides_the_cda() {
    let g = game(&[TARMOGOYF, GODHEAD_OF_AWE], |b| {
        b.battlefield(0, "Tarmogoyf")
            .battlefield(1, "Godhead of Awe")
            .battlefield(0, "Glorious Anthem")
            .graveyard(1, "Grizzly Bears")
            .graveyard(1, "Lightning Bolt")
    });
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(2), Quantity::from(2)));
    // Without the setter the 7a value is 2/3, plus the anthem.
    let g = game(&[TARMOGOYF], |b| {
        b.battlefield(0, "Tarmogoyf")
            .battlefield(0, "Glorious Anthem")
            .graveyard(1, "Grizzly Bears")
            .graveyard(1, "Lightning Bolt")
    });
    assert_eq!(g.pt(g.obj(0)), (Quantity::from(3), Quantity::from(4)));
    assert_restorable(&g);
}
