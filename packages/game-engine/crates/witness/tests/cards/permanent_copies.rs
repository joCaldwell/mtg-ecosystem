//! Token copies of any permanent (CR 707.2-707.3, 707.5, 707.8a, 708.2).
use mtg_contracts::Definition;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Create a token that's a copy of target artifact, creature, or land."
const RELMS_SKETCHING: &str = record!("dd6601c6-810d-4883-89d2-5d31419fb1cc");
/// "Create a token that's a copy of target creature you control. Flashback
/// {5}{U}{U}"
const CACKLING_COUNTERPART: &str = record!("9e2adca5-f39c-4a09-bcce-8238ebac2c4a");
/// "As this land enters, you may pay 2 life. If you don't, it enters tapped."
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");

const P0: PlayerId = PlayerId(0);

fn lowered(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        outcome => panic!("permanent copy witness card did not lower: {outcome:?}"),
    }
}

fn game(cards: impl FnOnce(Board) -> Board) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [RELMS_SKETCHING, CACKLING_COUNTERPART, BREEDING_POOL] {
        catalog.definitions.push(lowered(raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let board = Board::new(catalog, "permanent-copies").step(TurnStep::PrecombatMain);
    let mut g = Game::with_trace(
        cards(board).libraries("Forest", 20).prepare(),
        TraceMode::Detailed,
    );
    Driver::settle(&mut g, u64::MAX);
    assert_eq!(g.active_player(), Some(P0));
    g
}

fn resolve(g: &mut Game, mut answer: impl FnMut(&Game, &Decision<Rules>) -> Answer) {
    for _ in 0..60 {
        let d = Driver::request(g, u64::MAX);
        let reply = match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return,
            Reason::Priority => mtg_witness::temporary::pass(&d),
            _ => answer(g, &d),
        };
        g.respond(d.player, d.id, reply).unwrap();
    }
    panic!("stack did not resolve");
}

#[test]
fn probe() {
    let mut g = game(|mut b| {
        for _ in 0..4 {
            b = b.permanent_or_hand("Island", 0, 0, false);
        }
        b.permanent_or_hand("Relm's Sketching", 0, 0, true)
            .permanent_or_hand("Breeding Pool", 2, 2, false)
    });
    let pool = Driver::object(&g, 5);
    Driver::cast(&mut g, CardId(4));
    Driver::pick_object(&mut g, pool);
    Driver::pay(&mut g, &[0, 1, 2, 3]);
    resolve(&mut g, |_, d| {
        eprintln!("Q {:?} {:?} {:?} {:?}", d.player, d.reason, d.candidates, d.shape);
        d.pick_one(&d.candidates[0]).unwrap()
    });
    eprintln!("life {:?}", g.state.rules.players[0].life);
    for o in g.state.rules.objects.values() { if o.zone == Zone::Battlefield { eprintln!("{:?} c{:?} t{:?}", o.id, o.controller, o.tapped); } }
}
