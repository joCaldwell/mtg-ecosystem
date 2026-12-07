//! CR 608.2c: "repeat this process" from exact current-cut source on private
//! boards. Primal Surge repeats while its controller puts each exiled
//! permanent card onto the battlefield; Zimone and Dina repeats once while
//! its controller controls eight or more lands. Force Away witnesses the
//! "if you do" read of a decision made inside a condition, which Zimone and
//! Dina's lowering generalized. Every board is checked for
//! state validity, an exact snapshot round trip and journal recovery.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
const PRIMAL_SURGE: &str = record!("44b12ccc-81cb-4ec1-891e-4bf706e53aa4");
const ZIMONE_AND_DINA: &str = record!("5bc66b18-22ac-4138-b527-fa711116e298");
const FORCE_AWAY: &str = record!("4770ec88-bc7b-457e-8f67-ae46e2cf4caa");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// The witness catalog with both consumers lowered from pinned source.
fn board(step: TurnStep) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [PRIMAL_SURGE, ZIMONE_AND_DINA, FORCE_AWAY] {
        let r = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = r else {
            panic!("no lower {r:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "repeat-process").step(step)
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority and answer each resolution decision with `answer` until
/// priority returns on an empty stack. Returns the decisions asked.
fn settle(
    g: &mut Game,
    quantum: u64,
    mut answer: impl FnMut(&Decision<Rules>) -> Answer,
) -> Vec<Reason<Rules>> {
    let mut asked = vec![];
    for _ in 0..256 {
        let d = Driver::request(g, quantum);
        match d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => return asked,
            Reason::Priority => Driver::pass(g),
            _ => {
                let response = answer(&d);
                asked.push(d.reason.clone());
                g.respond(d.player, d.id, response).unwrap();
            }
        }
    }
    panic!("no empty-stack priority");
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

/// Primal Surge (0) in seat 0's hand with ten Forests (1-10); `library`
/// is seat 0's library from the top, from card 11.
fn surge(library: &[&str], mode: TraceMode) -> Game {
    let mut board = board(TurnStep::PrecombatMain).permanent_or_hand("Primal Surge", 0, 0, true);
    for _ in 0..10 {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    for name in library {
        board = board.library_card(name, 0);
    }
    let prepared = board.library_card("Island", 1).empty_libraries().prepare();
    let mut g = Game::with_trace(prepared, mode);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &(1..=10).collect::<Vec<_>>());
    g
}

const SURGE_LIBRARY: [&str; 6] = [
    "Sol Ring",
    "Glorious Anthem",
    "Grizzly Bears",
    "Forest",
    "Lightning Bolt",
    "Island",
];

/// Accept the first `accepts` offers, then decline.
fn accepting(accepts: usize) -> impl FnMut(&Decision<Rules>) -> Answer {
    let mut offers = 0;
    move |d| {
        assert_eq!((d.player, &d.reason), (P0, &Reason::OptionalEffect));
        offers += 1;
        let flag = if offers <= accepts {
            Flag::Accept
        } else {
            Flag::Decline
        };
        d.pick_one(&Candidate::Flag { flag }).unwrap()
    }
}

/// CR 608.2c: each pass exiles the top card; while it is a permanent card
/// that its controller puts onto the battlefield, the process repeats. An
/// artifact, an enchantment, a creature and a land each enter; the first
/// nonpermanent card stays exiled with no offer, and the cards below it
/// stay in the library.
#[test]
fn primal_surge_repeats_while_each_permanent_card_enters() {
    let mut g = surge(&SURGE_LIBRARY, TraceMode::Detailed);
    let asked = settle(&mut g, u64::MAX, accepting(usize::MAX));
    assert_eq!(asked.len(), 4);
    for card in 11..=14 {
        assert_eq!(zone(&g, card), Zone::Battlefield, "{card}");
    }
    assert_eq!(zone(&g, 15), Zone::Exile);
    assert_eq!(zone(&g, 16), Zone::Library { owner: P0 });
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    checked(&g);
}

/// CR 608.2c: declining ends the process; the declined card stays exiled
/// and nothing below it is exiled.
#[test]
fn declining_a_permanent_card_ends_the_process() {
    let mut g = surge(&SURGE_LIBRARY, TraceMode::Detailed);
    let asked = settle(&mut g, u64::MAX, accepting(1));
    assert_eq!(asked.len(), 2);
    assert_eq!(zone(&g, 11), Zone::Battlefield);
    assert_eq!(zone(&g, 12), Zone::Exile);
    for card in 13..=16 {
        assert_eq!(zone(&g, card), Zone::Library { owner: P0 }, "{card}");
    }
    checked(&g);
}

/// CR 104.4b, 121.4: a library emptied by the process ends it; exiling
/// from an empty library is not a draw, so its controller has not lost.
#[test]
fn an_emptied_library_ends_the_process() {
    let mut g = surge(&["Sol Ring", "Grizzly Bears"], TraceMode::Detailed);
    let asked = settle(&mut g, u64::MAX, accepting(usize::MAX));
    assert_eq!(asked.len(), 2);
    assert_eq!(zone(&g, 11), Zone::Battlefield);
    assert_eq!(zone(&g, 12), Zone::Battlefield);
    assert!(g.is_live(P0) && g.is_live(P1));
    checked(&g);
}

/// Each pass is its own iteration however finely the engine is stepped:
/// quanta 1 and `u64::MAX` reach the same state in every trace mode.
#[test]
fn passes_replay_identically_at_every_quantum() {
    let mut digest = None;
    for mode in [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ] {
        for quantum in [1, u64::MAX] {
            let mut g = surge(&SURGE_LIBRARY, mode);
            assert_eq!(settle(&mut g, quantum, accepting(3)).len(), 4);
            let state = g.state_digest().unwrap();
            assert_eq!(*digest.get_or_insert(state.clone()), state);
        }
    }
}

/// Zimone and Dina (0) and Grizzly Bears (1) on seat 0's battlefield with
/// `lands` Forests (2..), two Forests in hand after them, and a library of
/// Islands.
fn zimone(lands: u32) -> Game {
    let mut board = board(TurnStep::PrecombatMain)
        .permanent_or_hand("Zimone and Dina", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    for _ in 0..lands {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    let prepared = board
        .permanent_or_hand("Forest", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, true)
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let zimone = Driver::object(&g, 0);
    let bears = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: zimone,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    loop {
        let d = Driver::request(&mut g, 1);
        if !matches!(
            d.reason,
            Reason::ChosenObjectCost { .. } | Reason::SacrificeCost
        ) {
            break;
        }
        let answer = d.pick_one(&Candidate::Object { object: bears }).unwrap();
        g.respond(d.player, d.id, answer).unwrap();
    }
    g
}

fn hand(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: P0 })
        .count()
}

fn lands(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && o.controller == P0
                && g.characteristics(o.id).unwrap().has_type(CardKind::Land)
        })
        .count()
}

/// Put the first land card offered onto the battlefield, or decline.
fn put_land(put: bool) -> impl FnMut(&Decision<Rules>) -> Answer {
    move |d| {
        assert_eq!(d.player, P0, "{d:?}");
        // The draw trigger's only legal target is the opponent.
        if matches!(d.reason, Reason::Targets { .. }) {
            return d.pick_one(&Candidate::Player { player: P1 }).unwrap();
        }
        let land = d.candidates.iter().find_map(|candidate| match candidate {
            Candidate::Object { object } => Some(*object),
            _ => None,
        });
        match land {
            Some(object) if put => Answer::Pick {
                picks: vec![vec![d.index(&Candidate::Object { object }).unwrap()]],
            },
            _ => Answer::Pick {
                picks: vec![vec![]],
            },
        }
    }
}

/// CR 608.2c: with seven lands, the first pass draws and puts the eighth
/// land onto the battlefield, so the process repeats exactly once more:
/// two draws and two lands. The second draw is the turn's second, so
/// Zimone and Dina's own draw trigger then drains the opponent.
#[test]
fn zimone_and_dina_repeats_once_at_eight_lands() {
    let mut g = zimone(7);
    let mut life = g.state.rules.players[1].life.clone();
    let asked = settle(&mut g, u64::MAX, put_land(true));
    // One land choice per pass, then the draw trigger's target.
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked[..2].iter().all(|r| *r == Reason::ResolveCardChoice));
    assert!(matches!(asked[2], Reason::Targets { .. }));
    assert_eq!(lands(&g), 9);
    // Two drawn Islands, no Forest left in hand.
    assert_eq!(hand(&g), 2);
    life.subtract(&Quantity::from(2));
    assert_eq!(g.state.rules.players[1].life, life);
    checked(&g);
}

/// CR 608.2c: below eight lands after the first pass, the process does not
/// repeat; and a repeat that is not taken on a later check is not owed.
#[test]
fn zimone_and_dina_below_eight_lands_performs_one_pass() {
    let mut g = zimone(6);
    let life = g.state.rules.players[1].life.clone();
    settle(&mut g, u64::MAX, put_land(true));
    assert_eq!(lands(&g), 7);
    assert_eq!(hand(&g), 2);
    assert_eq!(g.state.rules.players[1].life, life);
    checked(&g);
}

/// CR 608.2c: the condition reads the board after the pass, whatever was
/// decided in it: at eight lands, declining both lands still repeats once,
/// and "once" stops it at two passes.
#[test]
fn zimone_and_dina_reads_the_board_not_the_decision() {
    let mut g = zimone(8);
    settle(&mut g, u64::MAX, put_land(false));
    assert_eq!(lands(&g), 8);
    assert_eq!(hand(&g), 4);
    checked(&g);
}

/// Force Away (0) in seat 0's hand with Lightning Bolt (1), two Islands
/// (2, 3), seat 1's Grizzly Bears (4) and, when `ferocious`, seat 0's
/// Colossal Dreadmaw (5). Cast at the Bears.
fn force_away(ferocious: bool) -> Game {
    let mut board = board(TurnStep::PrecombatMain)
        .permanent_or_hand("Force Away", 0, 0, true)
        .permanent_or_hand("Lightning Bolt", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false);
    if ferocious {
        board = board.permanent_or_hand("Colossal Dreadmaw", 0, 0, false);
    }
    let mut g = Game::with_trace(board.libraries("Island", 4).prepare(), TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    let bears = Driver::object(&g, 4);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[2, 3]);
    g
}

/// Accept or decline the draw; discard Lightning Bolt when asked.
fn ferocious(accept: bool, bolt: ObjectId) -> impl FnMut(&Decision<Rules>) -> Answer {
    move |d| {
        assert_eq!(d.player, P0, "{d:?}");
        if d.reason == Reason::OptionalEffect {
            let flag = if accept { Flag::Accept } else { Flag::Decline };
            return d.pick_one(&Candidate::Flag { flag }).unwrap();
        }
        d.pick_one(&Candidate::Object { object: bolt }).unwrap()
    }
}

/// CR 608.2c: "If you do" reads the decision made inside the Ferocious
/// condition: accepting draws then discards; declining discards nothing.
#[test]
fn force_away_discards_only_after_the_conditional_draw() {
    for accept in [true, false] {
        let mut g = force_away(true);
        let bolt = Driver::object(&g, 1);
        let asked = settle(&mut g, u64::MAX, ferocious(accept, bolt));
        assert_eq!(asked.len(), if accept { 2 } else { 1 }, "{asked:?}");
        assert_eq!(zone(&g, 4), Zone::Hand { owner: P1 });
        let discarded = zone(&g, 1) == Zone::Graveyard { owner: P0 };
        assert_eq!(discarded, accept);
        assert_eq!(hand(&g), 1);
        checked(&g);
    }
}

/// CR 608.2c: without a power-4 creature the draw is never offered, so
/// "if you do" reads no decision and nothing is discarded.
#[test]
fn force_away_without_ferocious_neither_draws_nor_discards() {
    let mut g = force_away(false);
    let bolt = Driver::object(&g, 1);
    assert!(settle(&mut g, u64::MAX, ferocious(true, bolt)).is_empty());
    assert_eq!(zone(&g, 1), Zone::Hand { owner: P0 });
    assert_eq!(hand(&g), 1);
    checked(&g);
}
