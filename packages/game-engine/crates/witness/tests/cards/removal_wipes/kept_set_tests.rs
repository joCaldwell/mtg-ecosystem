//! A kept set chosen for each player in APNAP order, then the rest
//! sacrificed in one event. CR 101.4, 101.4b, 701.21a.
use mtg_witness::{check, exec, record, setup};

const TRAGIC: &str = record!("8a29bd35-33ef-4317-9fe5-8aaff5d7d64d");
const ARCHFIEND: &str = record!("af247e2f-b271-4f5b-ab98-4579d2c17c21");

/// Tragic Arrogance (ruling 2015-06-22): the Myr fills both the forced
/// artifact slot and the chosen creature slot, but is kept only once.
#[test]
fn tragic_arrogance_keeps_one_permanent_for_two_types() {
    let mut g = setup(
        &[TRAGIC],
        "any; 0H Tragic Arrogance; 0B Plains*5; 1B Darksteel Myr; 1B Grizzly Bears; 1B Forest; 3B Grizzly Bears*2",
    );
    exec(&mut g, "play 0 pay=1,2,3,4,5 prio; pass 4; req");
    check(
        &g,
        "prompt 0=Keep a creature for Seat 2; choosing 1=0,1,1,k",
    );
    exec(&mut g, "concede 2; chk offer_objs=6,7; pickc 6; req");
    check(&g, "choosing 1=0,3,1,k");
    exec(&mut g, "pickc 9; settle; chk zone 10=G3");
    check(&g, "zone 6=B; zone 7=G1; zone 8=B; choosing 1=-");
}

/// Archfiend of Depravity: the opponent keeps up to two creatures at their
/// end step and sacrifices the third.
#[test]
fn archfiend_of_depravity_keeps_two_creatures() {
    let mut g = setup(
        &[ARCHFIEND],
        "any; 0B Archfiend of Depravity; 1B Grizzly Bears*3",
    );
    exec(&mut g, "to_turn 1; to_choice; req");
    check(&g, "prompt 1=Keep creatures for you; choosing 0=1,1,0");
    exec(&mut g, "chk offer_objs=1,2,3; pickc 1,3; settle");
    check(&g, "zone 1=B; zone 2=G1; zone 3=B");
}
