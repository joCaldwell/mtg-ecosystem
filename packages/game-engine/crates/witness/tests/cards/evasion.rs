//! Evasion keywords and block restrictions from exact current-cut source.
//! Pinned CR 509.1a-c, 702.13b, 702.14c, 702.28b, 702.31b, 702.36b, 702.111b,
//! 702.118b: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) use mtg_core::testkit::assert_restorable as checked;
use mtg_core::testkit::*;
pub(super) use mtg_witness::lower as lowered;
use mtg_witness::{exec, record, setup};
use std::collections::BTreeMap;

const WEI_STRIKE_FORCE: &str = record!("002ad5fa-a20c-4d30-beef-401d89868d67");
const WHISPERING_SHADE: &str = record!("0036d062-10dc-4267-98b4-1d2f6b190a61");
const KRENKOS_ENFORCER: &str = record!("0d9787e3-f482-4a98-95af-0438ed09c96c");
const DAUTHI_MERCENARY: &str = record!("1b57c480-e2c5-44cd-820f-e208041bfd18");
const UNDERCITY_SHADE: &str = record!("28f3d535-9503-4d35-aeed-d3e59259f760");
const FURTIVE_HOMUNCULUS: &str = record!("6b59ffa2-5c8b-4549-aa09-2f2a5cabc5af");

/// A board at seat 0's first main phase. `cards` are
/// (name, controller, zone) and every object is owned by its controller.
pub(super) fn game(sources: &[&str], cards: &[(&str, u8, Zone)]) -> Game {
    let mut board = mtg_witness::board(sources);
    for &(name, controller, zone) in cards {
        board = board.card(name, controller, controller, zone);
    }
    board.libraries("Island", 8).game(TraceMode::Detailed)
}

/// Pass priority until a decision with `reason` is requested.
pub(crate) fn until(g: &mut Game, reason: &Reason<Rules>) -> Decision<Rules> {
    let d = g.pass_until(|_, d| {
        &d.reason == reason
            || !matches!(
                d.reason,
                Reason::Priority | Reason::Attackers | Reason::Blockers
            )
    });
    assert_eq!(&d.reason, reason, "{d:?}");
    d
}

/// Seat 0 attacks seat 1 with the listed board ids; returns seat 1's
/// blocker decision.
pub(crate) fn attack(g: &mut Game, attackers: &[u32]) -> Decision<Rules> {
    let attacks = attackers
        .iter()
        .map(|id| format!("{id}->1"))
        .collect::<Vec<_>>()
        .join(",");
    let attacks = if attacks.is_empty() { "-" } else { &attacks };
    exec(g, &format!("atk {attacks}; to Blockers; restore"));
    g.req()
}

/// The attackers each offered blocker may block, by board id.
pub(crate) fn offered(g: &Game, d: &Decision<Rules>) -> BTreeMap<u32, Vec<u32>> {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("blocks are picks")
    };
    let id = |c: &Candidate<Rules>| {
        let Candidate::Object { object } = c else {
            panic!("blocks name objects")
        };
        (0..64)
            .find(|i| g.obj(*i) == *object)
            .expect("board object")
    };
    slots
        .iter()
        .map(|s| {
            (
                id(&d.candidates[s.subject.unwrap() as usize]),
                s.allowed
                    .iter()
                    .map(|a| id(&d.candidates[*a as usize]))
                    .collect(),
            )
        })
        .collect()
}

/// The declaration by board ids is rejected without changing the game.
pub(super) fn refuses(g: &mut Game, d: &Decision<Rules>, blocks: &[(u32, u32)]) {
    let before = g.snapshot().unwrap();
    let blocks = blocks.iter().map(|(b, a)| (g.obj(*b), g.obj(*a))).collect();
    let answer = forged_block(d, blocks);
    assert!(g.respond(d.player, d.id, answer).is_err());
    assert_eq!(g.snapshot().unwrap(), before);
}

/// The declaration by board ids is accepted.
pub(super) fn accepts(g: &mut Game, d: &Decision<Rules>, blocks: &[(u32, u32)]) {
    let blocks = blocks.iter().map(|(b, a)| (g.obj(*b), g.obj(*a))).collect();
    g.reply(d, d.block(blocks));
    checked(g);
}

/// A complete pick answer naming candidates even where the shape omits them.
fn forged_block(d: &Decision<Rules>, blocks: Vec<(ObjectId, ObjectId)>) -> Answer {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("blocks are picks")
    };
    let index = |o: ObjectId| {
        d.candidates
            .iter()
            .position(|c| *c == Candidate::Object { object: o })
            .map(|i| i as u32)
    };
    Answer::Pick {
        picks: slots
            .iter()
            .map(|s| {
                blocks
                    .iter()
                    .filter(|(b, _)| index(*b) == s.subject)
                    .filter_map(|(_, a)| index(*a).or(Some(u32::MAX)))
                    .collect()
            })
            .collect(),
    }
}

#[test]
fn evasion_controls_the_exact_blocker_slots() {
    for (land, swamp) in [("Island", false), ("Swamp", true)] {
        let mut g = setup(
            &[WHISPERING_SHADE],
            &format!("any; 0B Whispering Shade; 1B Grizzly Bears; 1B {land}"),
        );
        let d = attack(&mut g, &[0]);
        if swamp {
            assert!(offered(&g, &d)[&1].is_empty());
            refuses(&mut g, &d, &[(1, 0)]);
        } else {
            assert_eq!(offered(&g, &d)[&1], [0]);
            accepts(&mut g, &d, &[(1, 0)]);
        }
    }

    for (cards, board, map, illegal, legal) in [
        (
            &[WEI_STRIKE_FORCE, DAUTHI_MERCENARY][..],
            "any; 0B Wei Strike Force; 0B Dauthi Mercenary; 0B Grizzly Bears; \
             1B Grizzly Bears; 1B Wei Strike Force; 1B Dauthi Mercenary",
            &[(3, &[2][..]), (4, &[0, 2]), (5, &[1])][..],
            [(3, 0), (3, 1), (5, 2)],
            [(4, 0), (5, 1), (3, 2)],
        ),
        (
            &[UNDERCITY_SHADE, KRENKOS_ENFORCER, FURTIVE_HOMUNCULUS][..],
            "any; 0B Undercity Shade; 0B Krenko's Enforcer; 0B Furtive Homunculus; \
             1B Grizzly Bears; 1B Royal Assassin; 1B Darksteel Myr; 1B Krenko's Enforcer; 1B Colossal Dreadmaw",
            &[
                (3, &[2][..]),
                (4, &[0, 2]),
                (5, &[0, 1, 2]),
                (6, &[1, 2]),
                (7, &[]),
            ],
            [(3, 0), (4, 1), (7, 2)],
            [(4, 0), (6, 1), (3, 2)],
        ),
    ] {
        let mut g = setup(cards, board);
        let d = attack(&mut g, &[0, 1, 2]);
        let slots = offered(&g, &d);
        for &(blocker, attackers) in map {
            assert_eq!(slots[&blocker], attackers);
        }
        for attempt in illegal {
            refuses(&mut g, &d, &[attempt]);
        }
        accepts(&mut g, &d, &legal);
    }
}
