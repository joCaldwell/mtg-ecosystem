//! CR 723.2b, 723.3a,c and 601.2i.
use mtg_witness::{record, run_cases};

#[test]
fn preparation() {
    run_cases(&[
        (
            "the inset is cast only as a copy, and each painter triggers once for simultaneous token hits",
            &[record!("d751580b-bb72-4d1d-be27-d0410f883b2a")],
            "any; 0H Inspired Skypainter; 0B Island; 0B Mountain; 0B Island*4; 0B Mountain; 0B Island*4; 0B Mountain",
            "chk can_cast_back 0=n; cast 0; pay 1,2; settle; chk prepared 0=y; chk zone T0=E; chk can_cast T0=y; cast T0; t 0; req; chk cost=3+U,R; chk prepared 0=y; pay 3..=7; req; chk prepared 0=n; recover; settle; chk prepared T1=y; chk zone T2=E; cast T2; t 0; pay 8..=12; settle; atk T1->1,T3->1; to CombatDamage; chk stack=3; settle",
            "prepared 0=y; prepared T1=y; prepared T3=y; exile=3; zone T0=gone",
        ),
        (
            "a creature that enters prepared gets its castable exile copy as it enters",
            &[record!("1bf505a7-292e-4642-83b6-8ff41ebe5d51")],
            "any; 0H Blazing Firesinger; 0B Mountain*3",
            "cast 0; pay 1..=3; settle; chk prepared 0=y; chk zone T0=E; chk can_cast T0=y; recover",
            "prepared 0=y; zone T0=E; exile=1",
        ),
        (
            "leaving ends both the exile copy and its cast offer",
            &[record!("09b7ea91-2620-4c45-af3c-60bbeab89966")],
            "any; 1>0B Eiganjo Dynastorian; 0B Grizzly Bears; 0H Unsummon; 0B Island",
            "atk 0->1,1->1; to PostcombatMain; chk prepared 0=y; chk zone T0=E; chk can_cast T0=y; recover; cast 2; t 0; pay 3; settle",
            "zone 0=H1; zone T0=gone; exile=0; reason=0:Priority; offer_count=1",
        ),
    ]);
}
