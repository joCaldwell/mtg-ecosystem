//! Characteristic-defining power and toughness from exact current-cut source.
//! Pinned CR 107.3, 208.2a, 604.3, 613.4a, 613.4c, 704.5f:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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

const TARMOGOYF: &str = record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd");
const GODHEAD_OF_AWE: &str = record!("1ed5751a-4b45-4cd2-b19c-ac84508de4f8");
const NISHOBA_BRAWLER: &str = record!("c501e577-5137-4dd6-b923-95408b78258a");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen CDA witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn game(cards: &[&str], setup: impl FnOnce(Board) -> Board) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend(cards.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let board = Board::new(catalog, "characteristic-pt-witness").step(TurnStep::PrecombatMain);
    Game::with_trace(
        setup(board).libraries("Island", 4).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
}

/// Pass priority until the stack and pending triggers are empty.
fn settle(g: &mut Game) {
    for _ in 0..256 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
        {
            checked(g);
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the board never settled");
}

fn pt(g: &Game, id: u32) -> (Quantity, Quantity) {
    let c = g.characteristics(Driver::object(g, id)).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

fn q(value: i64) -> Quantity {
    Quantity::from(value)
}

fn graveyard(owner: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(owner),
    }
}

/// CR 604.3, 613.4a, 613.4c: Tarmogoyf's value is read whenever it is
/// looked at. A Bolt on the stack is in no graveyard; once it resolves the
/// dead creature and the instant are, and the 7a value takes Glorious
/// Anthem's +1/+1 after it.
#[test]
fn tarmogoyf_follows_the_graveyards_before_an_anthem() {
    let mut g = game(&[TARMOGOYF], |b| {
        b.permanent_or_hand("Tarmogoyf", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
    });
    // 0/1 printed star values plus the anthem.
    assert_eq!(pt(&g, 0), (q(1), q(2)));
    Driver::cast(&mut g, CardId(3));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![Driver::object(&g, 2)]))
        .unwrap();
    Driver::pay(&mut g, &[4]);
    assert_eq!(pt(&g, 0), (q(1), q(2)));
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 2)), Some(graveyard(1)));
    assert_eq!(g.zone(Driver::object(&g, 3)), Some(graveyard(0)));
    // Creature and instant: 2/3, then +1/+1.
    assert_eq!(pt(&g, 0), (q(3), q(4)));
    assert_recoverable((&g).into());
}

/// CR 205.3i, 305.6: domain counts the basic land types among lands its
/// controller controls; a nonbasic land without a basic land type and an
/// opponent's Mountain add nothing.
#[test]
fn domain_counts_basic_land_types_you_control() {
    let g = game(&[NISHOBA_BRAWLER], |b| {
        b.permanent_or_hand("Nishoba Brawler", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Yavimaya Coast", 0, 0, false)
            .permanent_or_hand("Mountain", 1, 1, false)
    });
    assert_eq!(pt(&g, 0).0, q(2));
    checked(&g);
}

/// CR 613.4a-c: Godhead of Awe's base 1/1 (layer 7b) overrides the CDA's
/// 7a value, and Glorious Anthem's +1/+1 (7c) still applies after it.
#[test]
fn a_later_base_setter_overrides_the_cda() {
    let g = game(&[TARMOGOYF, GODHEAD_OF_AWE], |b| {
        b.permanent_or_hand("Tarmogoyf", 0, 0, false)
            .permanent_or_hand("Godhead of Awe", 1, 1, false)
            .permanent_or_hand("Glorious Anthem", 0, 0, false)
            .card("Grizzly Bears", 1, 1, graveyard(1))
            .card("Lightning Bolt", 1, 1, graveyard(1))
    });
    assert_eq!(pt(&g, 0), (q(2), q(2)));
    // Without the setter the 7a value is 2/3, plus the anthem.
    let g = game(&[TARMOGOYF], |b| {
        b.permanent_or_hand("Tarmogoyf", 0, 0, false)
            .permanent_or_hand("Glorious Anthem", 0, 0, false)
            .card("Grizzly Bears", 1, 1, graveyard(1))
            .card("Lightning Bolt", 1, 1, graveyard(1))
    });
    assert_eq!(pt(&g, 0), (q(3), q(4)));
    checked(&g);
}
