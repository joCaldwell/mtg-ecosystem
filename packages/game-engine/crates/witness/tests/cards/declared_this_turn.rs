//! CR 508.1, 509.1: a filter reads whether the creature itself attacked or
//! blocked this turn. CR 400.7: a creature that left and came back is a new
//! object that never attacked.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 4] = [
    record!("dc1c0e8c-d0c1-445c-968f-7dec91e5d5fc"), // Relentless Assault
    record!("26a55f91-91a1-4a1e-86fe-6551fd64ea87"), // Sizzling Barrage
    record!("6879f5ce-7a1b-4606-bad1-885779b0d456"), // Cloudshift
    record!("d4bbdd0c-e578-49ed-b2f7-b1decb04ee87"), // Pressure Point
];

#[test]
fn a_filter_reads_whether_the_creature_itself_attacked_or_blocked_this_turn() {
    let mut g = setup(
        &CARDS,
        "any; 0B Grizzly Bears*3; 0H Cloudshift; 0H Pressure Point*2; 0H Relentless Assault; \
         0B Plains*5; 0B Mountain*4; libs Island*8",
    );
    exec(&mut g, "atk 0->1,1->1; to PostcombatMain");
    check(&g, "tap 0=y; tap 1=y; tap 2=n");
    let old = g.obj(1);
    exec(&mut g, "play 3 t=1");
    check(&g, "tap 1=n");
    assert_ne!(g.obj(1), old);
    exec(&mut g, "play 4 t=1; play 5 t=2");
    check(&g, "tap 0=y; tap 1=y; tap 2=y");
    exec(&mut g, "play 6; restore");
    check(&g, "stack=0; tap 0=n; tap 1=y; tap 2=y");
    assert_recoverable_pending(&g);

    let mut g = setup(
        &CARDS,
        "any; 0B Grizzly Bears; 0H Sizzling Barrage; 0B Mountain*2; 1B Grizzly Bears*2; 0B Mountain",
    );
    exec(&mut g, "atk 0->1; blk 4->0; cast 1");
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }));
    assert_eq!(d.objects_offered(), [g.obj(4)]);
    exec(&mut g, "t 4; pay 2,3; settle_stack");
    check(&g, "zone 4=G1");
    assert_recoverable_pending(&g);
}
