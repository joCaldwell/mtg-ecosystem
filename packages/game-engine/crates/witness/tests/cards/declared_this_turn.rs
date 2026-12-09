//! CR 508.1, 509.1: a filter reads whether the creature itself attacked or
//! blocked this turn. CR 400.7: a creature that left and came back is a new
//! object that never attacked.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::definition_tiers;
use mtg_core::testkit::*;
use mtg_witness::record;

const CARDS: [&str; 4] = [
    record!("dc1c0e8c-d0c1-445c-968f-7dec91e5d5fc"), // Relentless Assault
    record!("26a55f91-91a1-4a1e-86fe-6551fd64ea87"), // Sizzling Barrage
    record!("6879f5ce-7a1b-4606-bad1-885779b0d456"), // Cloudshift
    record!("d4bbdd0c-e578-49ed-b2f7-b1decb04ee87"), // Pressure Point
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn catalog() -> Catalog {
    mtg_witness::catalog_defs(CARDS.into_iter().map(|raw| {
        let def = mtg_witness::lower(raw);
        definition_tiers(&def).unwrap();
        def
    }))
}

/// Seat 0's precombat main phase. Each entry is (name, seat, in hand);
/// object ids follow the order.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::from_catalog(catalog(), "declared-this-turn");
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    board.libraries("Island", 8).start()
}

/// Pass to seat 0's priority in `step` with an empty stack. Seat 0 attacks
/// seat 1 with board ids `attackers`; seat 1 blocks with (blocker, attacker)
/// board ids `blocks`.
fn to(g: &mut Game, step: TurnStep, attackers: &[u32], blocks: &[(u32, u32)]) {
    for _ in 0..100 {
        let d = Driver::request(g, 1);
        if d.reason == Reason::Priority
            && d.player == P0
            && g.state.rules.stack.is_empty()
            && g.state.rules.turn.step == step
        {
            return;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(
                attackers
                    .iter()
                    .map(|id| (Driver::object(g, *id), P1))
                    .collect(),
            ),
            Reason::Blockers => d.block(
                blocks
                    .iter()
                    .map(|(b, a)| (Driver::object(g, *b), Driver::object(g, *a)))
                    .collect(),
            ),
            _ => default_answer(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never reached {step:?}");
}

/// Seat 0 casts board id `spell`, whose target decision is returned.
fn cast(g: &mut Game, spell: u32) -> Decision<Rules> {
    Driver::action(
        g,
        Action::Cast {
            card: Driver::object(g, spell),
        },
    );
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    d
}

/// Seat 0 casts board id `spell` at board id `target` and it resolves.
fn cast_at(g: &mut Game, spell: u32, target: u32) {
    let target = g.obj(target);
    g.play_spell(spell).target_obj(target).resolve();
}

fn tapped(g: &Game, id: u32) -> bool {
    g.state.rules.objects[&Driver::object(g, id).card].tapped
}

#[test]
fn a_filter_reads_whether_the_creature_itself_attacked_or_blocked_this_turn() {
    // Relentless Assault: bears 0 and 1 attack, bear 2 does not. Bear 1
    // leaves and returns (CR 400.7) and is tapped again with bear 2 (CR
    // 110.5b); only bear 0 untaps.
    let mut cards = vec![
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 0, false),
        ("Grizzly Bears", 0, false),
        ("Cloudshift", 0, true),
        ("Pressure Point", 0, true),
        ("Pressure Point", 0, true),
        ("Relentless Assault", 0, true),
    ];
    cards.extend(std::iter::repeat_n(("Plains", 0, false), 5));
    cards.extend(std::iter::repeat_n(("Mountain", 0, false), 4));
    let mut g = game(&cards);
    to(&mut g, TurnStep::PostcombatMain, &[0, 1], &[]);
    assert!(tapped(&g, 0) && tapped(&g, 1) && !tapped(&g, 2));
    cast_at(&mut g, 3, 1);
    assert!(!tapped(&g, 1));
    cast_at(&mut g, 4, 1);
    cast_at(&mut g, 5, 2);
    assert!(tapped(&g, 0) && tapped(&g, 1) && tapped(&g, 2));
    g.play_spell(6).resolve();
    assert!(g.state.rules.stack.is_empty());
    assert_eq!(
        (tapped(&g, 0), tapped(&g, 1), tapped(&g, 2)),
        (false, true, true)
    );
    assert_restorable(&g);
    assert_recoverable_pending(&g);

    // Sizzling Barrage, after blockers: seat 1's bear 4 blocked and bear 5
    // did not; seat 0's attacking bear 0 did not block.
    let mut g = game(&[
        ("Grizzly Bears", 0, false),
        ("Sizzling Barrage", 0, true),
        ("Mountain", 0, false),
        ("Mountain", 0, false),
        ("Grizzly Bears", 1, false),
        ("Grizzly Bears", 1, false),
        ("Mountain", 0, false),
    ]);
    to(&mut g, TurnStep::DeclareBlockers, &[0], &[(4, 0)]);
    let d = cast(&mut g, 1);
    let offered = |id| {
        d.index(&Candidate::Object {
            object: Driver::object(&g, id),
        })
    };
    assert!(offered(4).is_some(), "{d:?}");
    assert!(offered(5).is_none() && offered(0).is_none(), "{d:?}");
    let blocker = g.obj(4);
    g.reply(&d, d.targets(vec![blocker]));
    g.finish_pay().resolve();
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Graveyard { owner: P1 })
    );
    assert_restorable(&g);
    assert_recoverable_pending(&g);
}
