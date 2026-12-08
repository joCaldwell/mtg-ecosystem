//! Cast-trigger keywords a permanent's static gives to spells: The First
//! Sliver, Imoti, Prismari and Quandrix from exact current-cut source. A
//! matching spell you cast has the keyword on the stack (CR 113.10, 611.3a),
//! so its own cast trigger fires (CR 601.2i, 702.40a, 702.85a); each grant
//! and the printed instance trigger separately (CR 702.85c). A trigger that
//! has triggered is independent of its grantor (CR 113.7a). Pinned CR
//! 113.7a, 113.10, 202.3e, 601.2i, 611.3a, 702.40a, 702.85a, 702.85c:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Cascade. Sliver spells you cast have cascade."
const FIRST_SLIVER: &str = r7!("55e4d4b2-1bd8-4c29-a21a-c014a974b715");
/// "Cascade. Spells you cast with mana value 6 or greater have cascade."
const IMOTI: &str = r7!("eca32dcd-6845-433e-a631-ed1f0ee78f25");
/// "Flying. Ward—Pay 5 life. Instant and sorcery spells you cast have
/// storm."
const PRISMARI: &str = r7!("258f5045-3aa7-4b95-a15f-3172577294a8");
/// "Flying, trample. Cascade. Instant and sorcery spells you cast from your
/// hand have cascade."
const QUANDRIX: &str = r7!("2cbccc46-bdef-4dfb-90a4-0278c5c8488a");
/// "Draw X cards."
const MIND_SPRING: &str = r7!("3428287b-cfd5-45bc-b5f9-1e3f5a425a68");
/// Sliver: "All Sliver creatures get +1/+1."
const MUSCLE_SLIVER: &str = r7!("06e0459f-d691-4470-884a-27c09b6612d2");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);
const P2: PlayerId = PlayerId(2);
const MODES: [TraceMode; 4] = [
    TraceMode::Off,
    TraceMode::Compact,
    TraceMode::Stream,
    TraceMode::Detailed,
];

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("granted cast-keyword witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(
        [
            FIRST_SLIVER,
            IMOTI,
            PRISMARI,
            QUANDRIX,
            MIND_SPRING,
            MUSCLE_SLIVER,
        ]
        .map(lowered),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    Board::new(catalog, "granted-cast-keywords")
        .step(TurnStep::PrecombatMain)
        .seed([17; 32])
}

/// Cards are numbered in order: `(name, controller, in hand)`, above
/// `library` on seat 0's library and Islands beneath.
fn game(cards: &[(&str, u8, bool)], library: &[&str], mode: TraceMode) -> Game {
    let mut b = board();
    for &(name, seat, hand) in cards {
        b = b.permanent_or_hand(name, seat, seat, hand);
    }
    for name in library {
        b = b.library_card(name, 0);
    }
    Game::with_trace(b.libraries("Island", 12).prepare(), mode)
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// The triggered abilities on the stack, bottom first: the grantor's card
/// for a granted one, `None` for a printed one.
fn triggers(g: &Game) -> Vec<Option<CardId>> {
    g.state
        .rules
        .stack
        .iter()
        .filter_map(|e| match &e.kind {
            StackKind::Triggered { ability, .. } => Some(match ability {
                EffectiveTriggerAbility::Granted { grant, .. } => Some(grant.grantor.card),
                EffectiveTriggerAbility::Intrinsic { .. } => None,
                other => panic!("unexpected trigger {other:?}"),
            }),
            _ => None,
        })
        .collect()
}

/// Request at `quantum` until priority with the cast triggers on the
/// stack; replay is checked there.
fn at_priority(g: &mut Game, quantum: u64) {
    let mut d = Driver::request(g, quantum);
    if d.reason == Reason::OrderTriggers {
        let order = (0..u32::try_from(d.candidates.len()).unwrap()).collect();
        g.respond(d.player, d.id, Answer::Order { order }).unwrap();
        d = Driver::request(g, quantum);
    }
    assert_eq!(d.reason, Reason::Priority, "{d:?}");
    checked(g);
}

/// Pass until the stack is empty, answering a cascade offer with Decline
/// and a storm copy's new target with seat 2.
fn settle(g: &mut Game, quantum: u64) {
    for _ in 0..64 {
        let d = Driver::request(g, quantum);
        match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                checked(g);
                return;
            }
            Reason::Priority => Driver::pass(g),
            Reason::OptionalEffect => {
                let a = d
                    .pick_one(&Candidate::Flag {
                        flag: Flag::Decline,
                    })
                    .unwrap();
                g.respond(d.player, d.id, a).unwrap();
            }
            Reason::ResolveEntityChoice => {
                let a = d
                    .pick_one(&Candidate::Player { player: P2 })
                    .unwrap_or_else(|e| panic!("{e}: {d:?}"));
                g.respond(d.player, d.id, a).unwrap();
            }
            other => panic!("unexpected decision {other:?}"),
        }
    }
    panic!("the stack never emptied");
}

fn bolt(g: &mut Game, card: u32, land: u32) {
    Driver::cast(g, CardId(card));
    let d = Driver::request(g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let a = d.entity_targets(vec![TargetEntity::Player { player: P1 }]);
    g.respond(d.player, d.id, a).unwrap();
    Driver::pay(g, &[land]);
}

fn mind_spring(g: &mut Game, card: u32, x: i64, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    assert_eq!(Driver::request(g, 1).reason, Reason::AnnounceX);
    Driver::answer(g, 1, Answer::Number { value: x.into() });
    Driver::pay(g, lands);
}

fn life(g: &Game, seat: u8) -> Quantity {
    g.state.rules.players[seat as usize].life.clone()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

#[test]
fn grantors_earn_the_executes_tier() {
    for raw in [FIRST_SLIVER, IMOTI, PRISMARI, QUANDRIX] {
        let definition = lowered(raw);
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
    }
}

/// 0 The First Sliver, 1 Muscle Sliver and 2 Grizzly Bears in hand, 3-6
/// Forests; Lightning Bolt (7) tops the library. Muscle Sliver (mana value
/// 2) has cascade from The First Sliver and finds the Bolt; Grizzly Bears
/// is not a Sliver and has none.
#[test]
fn the_first_sliver_gives_sliver_spells_cascade() {
    for mode in MODES {
        for quantum in [1, u64::MAX] {
            let mut g = game(
                &[
                    ("The First Sliver", 0, false),
                    ("Muscle Sliver", 0, true),
                    ("Grizzly Bears", 0, true),
                    ("Forest", 0, false),
                    ("Forest", 0, false),
                    ("Forest", 0, false),
                    ("Forest", 0, false),
                ],
                &["Lightning Bolt"],
                mode,
            );
            Driver::cast(&mut g, CardId(1));
            Driver::pay(&mut g, &[3, 4]);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [Some(CardId(0))]);
            settle(&mut g, quantum);
            assert_eq!(zone(&g, 1), Zone::Battlefield);
            assert_ne!(zone(&g, 7), Zone::Exile, "the declined Bolt returns");
            Driver::cast(&mut g, CardId(2));
            Driver::pay(&mut g, &[5, 6]);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), []);
            settle(&mut g, quantum);
        }
    }
}

/// "Spells you cast": seat 1's The First Sliver gives seat 0's Muscle
/// Sliver nothing (CR 109.5).
#[test]
fn an_opponents_grant_gives_your_spells_nothing() {
    let mut g = game(
        &[
            ("The First Sliver", 1, false),
            ("Muscle Sliver", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
        &[],
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3]);
    at_priority(&mut g, u64::MAX);
    assert_eq!(triggers(&g), []);
}

/// Casting a second The First Sliver beside the first: its printed cascade
/// and the granted one each trigger (CR 702.85c).
#[test]
fn printed_and_granted_cascade_each_trigger() {
    let mut g = game(
        &[
            ("The First Sliver", 0, false),
            ("The First Sliver", 0, true),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Swamp", 0, false),
            ("Mountain", 0, false),
            ("Forest", 0, false),
        ],
        &[],
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5, 6]);
    at_priority(&mut g, u64::MAX);
    let mut stacked = triggers(&g);
    stacked.sort();
    assert_eq!(stacked, [None, Some(CardId(0))]);
}

/// Imoti grants cascade to a spell with mana value 6 or greater, read from
/// the spell on the stack with X announced (CR 202.3e): Mind Spring with
/// X = 4 cascades, with X = 3 it does not. Quandrix also grants cascade to
/// a sorcery cast from hand, so the X = 4 Mind Spring has two triggers,
/// one per grantor (CR 702.85c).
#[test]
fn imoti_reads_the_spells_mana_value_and_two_grantors_trigger_twice() {
    for mode in MODES {
        for quantum in [1, u64::MAX] {
            let mut cards = vec![
                ("Imoti, Celebrant of Bounty", 0, false),
                ("Mind Spring", 0, true),
                ("Mind Spring", 0, true),
                ("Quandrix, the Proof", 0, false),
            ];
            cards.extend([("Island", 0, false); 11]);
            let mut g = game(&cards, &[], mode);
            mind_spring(&mut g, 1, 4, &[4, 5, 6, 7, 8, 9]);
            at_priority(&mut g, quantum);
            let mut stacked = triggers(&g);
            stacked.sort();
            assert_eq!(stacked, [Some(CardId(0)), Some(CardId(3))]);
            settle(&mut g, quantum);
            mind_spring(&mut g, 2, 3, &[10, 11, 12, 13, 14]);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [Some(CardId(3))], "only Quandrix");
            settle(&mut g, quantum);
        }
    }
}

/// Prismari gives instants storm: the first Lightning Bolt this turn has
/// nothing to copy, the second is copied once and the copy is aimed at
/// seat 2. The copy is not cast, so it neither storms nor is counted (CR
/// 702.40a, 707.10).
#[test]
fn prismari_gives_instants_storm() {
    for mode in MODES {
        for quantum in [1, u64::MAX] {
            let mut g = game(
                &[
                    ("Prismari, the Inspiration", 0, false),
                    ("Lightning Bolt", 0, true),
                    ("Lightning Bolt", 0, true),
                    ("Mountain", 0, false),
                    ("Mountain", 0, false),
                ],
                &[],
                mode,
            );
            let start = [life(&g, 1), life(&g, 2)];
            bolt(&mut g, 1, 3);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [Some(CardId(0))]);
            settle(&mut g, quantum);
            bolt(&mut g, 2, 4);
            at_priority(&mut g, quantum);
            assert_eq!(triggers(&g), [Some(CardId(0))]);
            settle(&mut g, quantum);
            let [mut one, mut two] = start;
            one.subtract(&6.into());
            two.subtract(&3.into());
            assert_eq!([life(&g, 1), life(&g, 2)], [one, two]);
        }
    }
}

/// Prismari's filter is instants and sorceries: Grizzly Bears has no storm.
#[test]
fn prismari_gives_a_creature_spell_nothing() {
    let mut g = game(
        &[
            ("Prismari, the Inspiration", 0, false),
            ("Grizzly Bears", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
        &[],
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3]);
    at_priority(&mut g, u64::MAX);
    assert_eq!(triggers(&g), []);
}

/// The granted cascade is on the stack when Unsummon returns The First
/// Sliver; the trigger still resolves and finds the Bolt (CR 113.7a).
#[test]
fn a_granted_trigger_outlives_its_grantor() {
    let mut g = game(
        &[
            ("The First Sliver", 0, false),
            ("Muscle Sliver", 0, true),
            ("Unsummon", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Island", 0, false),
        ],
        &["Lightning Bolt"],
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[3, 4]);
    at_priority(&mut g, u64::MAX);
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    let sliver = Driver::object(&g, 0);
    Driver::cast(&mut g, CardId(2));
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    g.respond(d.player, d.id, d.targets(vec![sliver])).unwrap();
    Driver::pay(&mut g, &[5]);
    for _ in 0..8 {
        if zone(&g, 0) == (Zone::Hand { owner: P0 }) {
            break;
        }
        assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
        Driver::pass(&mut g);
    }
    assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
    assert_eq!(zone(&g, 0), Zone::Hand { owner: P0 });
    assert_eq!(triggers(&g), [Some(CardId(0))]);
    checked(&g);
    let d = loop {
        let d = Driver::request(&mut g, 1);
        if d.reason != Reason::Priority {
            break d;
        }
        Driver::pass(&mut g);
    };
    assert_eq!(
        (d.player, &d.reason),
        (P0, &Reason::OptionalEffect),
        "{d:?}"
    );
    assert_eq!(zone(&g, 6), Zone::Exile);
    checked(&g);
}
