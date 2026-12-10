//! Counted target occurrences: exact-N distinct pick, partial vs full departure fizzle, and
//! up-to-N zero-target announcement, one simultaneous damage event. CR 115.1d, 115.3, 120.3,
//! 601.2c, 608.2b, 608.2f.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const WICKED_PACT: &str = record!("39e21a5a-b278-478a-854c-17695c0f6246");
const INTO_THE_VOID: &str = record!("4d5a970b-dd36-4871-a2aa-36ba21917cdf");
const DUAL_SHOT: &str = record!("e56056dc-637e-4229-ae2c-dfd06d24086b");

fn group_slot(d: &Decision<Rules>) -> (u32, u32) {
    assert!(matches!(&d.reason, Reason::Targets { specs } if specs.len() == 1));
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    let [slot] = slots.as_slice() else {
        panic!("{d:?}")
    };
    (slot.min, slot.max)
}

#[test]
fn counted_target_groups_distinctness_departure_and_zero_targets() {
    // Wicked Pact: exact (2,2) nonblack creatures; rejects duplicate & single; destroys both & loses 5 life.
    let mut g = setup(
        &[WICKED_PACT],
        "empty; 0H Wicked Pact; 0B Swamp*3; 1B Grizzly Bears; 1B Llanowar Elves; 1B Typhoid Rats",
    );
    exec(&mut g, "cast 0");
    let d = g.req();
    assert_eq!(group_slot(&d), (2, 2));
    assert_eq!(d.objects_offered(), [g.obj(4), g.obj(5)]);
    let i0 = d.index(&Candidate::Object { object: g.obj(4) }).unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![i0, i0]]
            }
        )
        .is_err()
    );
    assert!(
        g.respond(
            d.player,
            d.id,
            Answer::Pick {
                picks: vec![vec![i0]]
            }
        )
        .is_err()
    );
    exec(&mut g, "t 4,5; pay 1,2,3; restore; settle");
    check(&g, "zone 4=G1; zone 5=G1; zone 6=B; life 0=35");

    // One target departs -> other destroyed + lose 5 life; both depart -> fizzles, no life loss.
    for both in [false, true] {
        let mut g = setup(
            &[WICKED_PACT],
            "empty; 0H Wicked Pact; 0B Swamp*3; 1B Grizzly Bears; 3B Llanowar Elves; 1B Typhoid Rats",
        );
        let (bears, elves) = (g.obj(4), g.obj(5));
        exec(&mut g, "cast 0; t 4,5; pay 1,2,3; concede 3");
        if both {
            exec(&mut g, "concede 1");
        }
        assert_eq!(g.req().reason, Reason::Priority);
        assert!(g.current(elves).is_err() && g.current(bears).is_err() == both);
        exec(&mut g, "restore; settle");
        check(
            &g,
            if both {
                "zone 0=G0; life 0=40"
            } else {
                "zone 0=G0; zone 4=G1; life 0=35"
            },
        );
    }

    // Into the Void: slot (0,2) allows 0 targets and resolves without fizzle.
    let mut g = setup(
        &[INTO_THE_VOID],
        "empty; 0H Into the Void; 0B Island*4; 0B Isamaru, Hound of Konda; 1B Grizzly Bears",
    );
    exec(&mut g, "cast 0");
    assert_eq!(group_slot(&g.req()), (0, 2));
    exec(&mut g, "t -; pay 1,2,3,4; settle");
    check(&g, "zone 0=G0; zone 5=B; zone 6=B");

    // Dual Shot: one damage event deals 1 to each of both targets (CR 120.3, 608.2f).
    let g = run(
        &[DUAL_SHOT],
        "empty; 0H Dual Shot; 0B Mountain; 1B Grizzly Bears*2",
        "cast 0; t 2,3; pay 1; settle",
        "zone 0=G0; dmg 2=1; dmg 3=1",
    );
    let damage = |r: &&OccurrenceResult| matches!(r.proposed, ProposedEvent::Damage { .. });
    assert_eq!(
        g.trace()
            .batches()
            .flat_map(|b| &b.occurrences)
            .filter(damage)
            .count(),
        1
    );
}
