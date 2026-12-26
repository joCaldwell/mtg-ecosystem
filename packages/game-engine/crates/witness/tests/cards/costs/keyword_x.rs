//! CR 107.3a-b, 702.33a, 702.34a: an X in the price of a keyword.
use mtg_witness::{record, run_cases};

const KANGEE: &str = record!("555f9e75-8892-4c8e-9c5e-8ab14a589118");

#[test]
fn keyword_x() {
    run_cases(&[
        (
            "a kicker of {X}{2} gives its X to what enters",
            &[KANGEE],
            "any; 0H Kangee, Aerie Keeper; 0B Plains*4; 0B Island*4; libs Forest*9",
            "cast 0; add_cost kicker; restore; x 2; pay 1..=8; settle_stack; recover",
            "zone 0=B; ctr 0:feather=2",
        ),
        (
            "without its kicker nobody is asked for an X",
            &[KANGEE],
            "any; 0H Kangee, Aerie Keeper; 0B Plains*4; 0B Island*4; libs Forest*9",
            "cast 0; add_cost -; pay 1,2,3,5; settle_stack",
            "zone 0=B; ctr 0:feather=0",
        ),
        (
            "a flashback that discards X asks for no more than the hand has",
            &[record!("0de0bc10-9699-47f9-bb98-b5bac2063756")],
            "any; 0G Conflagrate; 0H Grizzly Bears*3; 0B Mountain*2; libs Forest*9",
            "cast 0; chk x_max=3; restore; x 2; t p1; pay 4,5; pickc 1,2; settle_stack",
            "life 1=38; zone 0=E; zone 1=G0; zone 2=G0; zone 3=H0",
        ),
        (
            "a flashback of X Mountains that also pay its mana",
            &[record!("8f262a8b-2553-45c9-b37f-218a5547fcff")],
            "any; 0G Firecat Blitz; 0B Mountain*3; libs Forest*9",
            "cast 0; chk x_max=3; x 3; pay 1,2; pickc 1,2,3; settle_stack",
            "tok 0=3; zone 0=E; zone 1=G0; zone 2=G0; zone 3=G0",
        ),
    ]);
}
