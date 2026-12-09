//! Counted target occurrences and "target player or planeswalker" from
//! exact current-cut source. One printed occurrence announces exactly N, or up
//! to N, distinct objects in one pick; battlefield removal of the group is one
//! simultaneous event; a member that left before resolution is skipped and
//! the spell is countered only when every member is illegal.
//! Pinned CR 115.1, 115.1d, 115.3, 120.3, 601.2c, 608.2b, 903.9b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

use mtg_witness::record as frozen;

/// "Destroy two target nonblack creatures. You lose 5 life."
const WICKED_PACT: &str = frozen!("39e21a5a-b278-478a-854c-17695c0f6246");
/// "Return up to two target creatures to their owners' hands."
const INTO_THE_VOID: &str = frozen!("4d5a970b-dd36-4871-a2aa-36ba21917cdf");

/// The one group slot of a counted occurrence: its pick bounds.
fn group_slot(d: &Decision<Rules>) -> (u32, u32) {
    assert!(
        matches!(&d.reason, Reason::Targets { specs } if specs.len() == 1),
        "a counted occurrence is one decision slot: {d:?}"
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    let [slot] = slots.as_slice() else {
        panic!("{d:?}")
    };
    (slot.min, slot.max)
}

/// `elves` owns and controls the Llanowar Elves (card 5).
fn wicked_pact(elves: u8) -> Game {
    let prepared = board(&[(WICKED_PACT, Tiers::EXECUTES)])
        .hand(0, "Wicked Pact")
        .battlefield_n(0, "Swamp", 3)
        .battlefield(1, "Grizzly Bears")
        .battlefield(elves, "Llanowar Elves")
        .battlefield(1, "Typhoid Rats")
        .empty_libraries()
        .prepare();
    Game::with_trace(prepared, TraceMode::Detailed)
}

/// Exactly two distinct nonblack creatures are announced in one pick; the
/// same creature cannot fill both (CR 115.3, 601.2c). Both are destroyed
/// and the controller loses 5 life.
#[test]
fn wicked_pact_announces_two_distinct_targets_and_destroys_both() {
    let mut g = wicked_pact(1);
    let (bears, elves, rats) = (g.obj(4), g.obj(5), g.obj(6));
    let before = g.life(0);
    Driver::cast(&mut g, CardId(0));
    let d = targets(&mut g);
    assert_eq!(group_slot(&d), (2, 2));
    assert!(offers(&d, bears) && offers(&d, elves));
    assert!(!offers(&d, rats), "nonblack");
    let twice = d.index(&Candidate::Object { object: bears }).unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![twice, twice]]
            }
        )
        .is_err(),
        "one occurrence never names an object twice"
    );
    let single = Answer::Pick {
        picks: vec![vec![twice]],
    };
    assert!(g.respond(d.player, d.id, single).is_err(), "exactly two");
    answer_targets(&mut g, &d, &[bears, elves]);
    Driver::pay(&mut g, &[1, 2, 3]);
    assert_restorable(&g);
    g.settle_and_recover();
    assert_eq!(
        g.card_zone(4).unwrap(),
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(
        g.card_zone(5).unwrap(),
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(g.card_zone(6).unwrap(), Zone::Battlefield);
    let mut paid = before;
    paid.add(&Quantity::from(-5));
    assert_eq!(g.life(0), paid);
}

/// One target leaves before resolution: the other is still destroyed and
/// the untargeted life loss happens. When both leave, the spell is
/// countered and nothing happens (CR 608.2b).
#[test]
fn wicked_pact_skips_a_departed_target_and_fizzles_when_both_depart() {
    for both in [false, true] {
        let mut g = wicked_pact(3);
        let (bears, elves) = (g.obj(4), g.obj(5));
        let before = g.life(0);
        Driver::cast(&mut g, CardId(0));
        let d = targets(&mut g);
        answer_targets(&mut g, &d, &[bears, elves]);
        Driver::pay(&mut g, &[1, 2, 3]);
        g.concede(PlayerId(3)).unwrap();
        if both {
            g.concede(PlayerId(1)).unwrap();
        }
        let d = g.req();
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        assert!(g.current(elves).is_err());
        assert_eq!(g.current(bears).is_err(), both);
        assert_restorable(&g);
        g.settle_and_recover();
        assert_eq!(
            g.card_zone(0).unwrap(),
            Zone::Graveyard { owner: PlayerId(0) }
        );
        let mut expected = before;
        if !both {
            assert_eq!(
                g.card_zone(4).unwrap(),
                Zone::Graveyard { owner: PlayerId(1) }
            );
            expected.add(&Quantity::from(-5));
        }
        assert_eq!(g.life(0), expected, "both={both}");
    }
}

fn into_the_void(commander: bool) -> Game {
    let mut board = board(&[(INTO_THE_VOID, Tiers::EXECUTES)])
        .hand(0, "Into the Void")
        .battlefield_n(0, "Island", 4)
        .battlefield(0, "Isamaru, Hound of Konda")
        .battlefield(1, "Grizzly Bears");
    if commander {
        board = board.commander(CardId(5));
    }
    board.empty_libraries().game(TraceMode::Detailed)
}

/// "Up to two": zero targets is a legal announcement and the spell
/// resolves without being countered (CR 115.1d, 601.2c, 608.2b).
#[test]
fn into_the_void_may_announce_zero_targets() {
    let mut g = into_the_void(false);
    Driver::cast(&mut g, CardId(0));
    let d = targets(&mut g);
    assert_eq!(group_slot(&d), (0, 2));
    answer_targets(&mut g, &d, &[]);
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    g.settle_and_recover();
    assert_eq!(
        g.card_zone(0).unwrap(),
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(g.card_zone(5).unwrap(), Zone::Battlefield);
    assert_eq!(g.card_zone(6).unwrap(), Zone::Battlefield);
}
