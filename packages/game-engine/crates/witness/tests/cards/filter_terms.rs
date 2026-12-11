//! CAP-98: one filter-term lowering read at every site.
//! CR 205.3, 607.2d, 608.2c-d, 611.3a, 903.3.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, setup};

const BASTION_PROTECTOR: &str = record!("858f53ef-3fec-4aa0-867d-b7f040614b3c");
const KINDRED_DOMINANCE: &str = record!("ccaa44f2-96be-44e2-884f-c31baa3908d5");

/// CR 903.3, 611.3a: "commander creatures" in a static's scope; CR 608.2c-d:
/// "that aren't of the chosen type" reads the resolution's choice.
#[test]
fn commander_scope_and_negated_chosen_type() {
    let mut g = setup(
        &[BASTION_PROTECTOR],
        "0B! Isamaru, Hound of Konda; 0B Grizzly Bears; 0B Bastion Protector; libs Forest*8",
    );
    exec(
        &mut g,
        "chk pt 0=4/4; chk has_kw 0=indestructible; chk pt 1=2/2; chk no_kw 1=indestructible; recover",
    );

    let mut g = setup(
        &[KINDRED_DOMINANCE],
        "0H Kindred Dominance; 0B Grizzly Bears; 1B Isamaru, Hound of Konda; 0B Swamp*7; libs Forest*8",
    );
    exec(&mut g, "play 0 pay=3,4,5,6,7,8,9 prio; choice");
    let d = g.req();
    let bear = mtg_contracts::kir::CreatureType::from_name("Bear").unwrap();
    let ans = d.pick_one(&Candidate::CreatureType { kind: bear }).unwrap();
    g.reply(&d, ans);
    exec(
        &mut g,
        "settle; chk zone 1=B; chk zone 2=G1; restore; recover",
    );
}
