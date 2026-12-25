//! CR 723.2b, 723.3a,c and 601.2i.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

#[test]
fn preparation() {
    run_cases(&[
        (
            "the inset is cast only as a copy, and each painter triggers once for simultaneous token hits",
            &[record!("d751580b-bb72-4d1d-be27-d0410f883b2a")],
            "any; 0H Inspired Skypainter; 0B Island; 0B Mountain; 0B Island*4; 0B Mountain; 0B Island*4; 0B Mountain",
            "chk can_cast_back 0=n; cast 0; pay 1,2; settle; chk bears 0=prepared; chk zone T0=E; chk can_cast T0=y; cast T0; t 0; req; chk cost=3+U,R; chk bears 0=prepared; pay 3..=7; req; chk bears 0=-; recover; settle; chk bears T1=prepared; chk zone T2=E; cast T2; t 0; pay 8..=12; settle; atk T1->1,T3->1; to CombatDamage; chk stack=3; settle",
            "bears 0=prepared; bears T1=prepared; bears T3=prepared; exile=3; zone T0=gone",
        ),
        (
            "leaving ends both the exile copy and its cast offer",
            &[record!("09b7ea91-2620-4c45-af3c-60bbeab89966")],
            "any; 1>0B Eiganjo Dynastorian; 0B Grizzly Bears; 0H Unsummon; 0B Island",
            "atk 0->1,1->1; to PostcombatMain; chk bears 0=prepared; chk zone T0=E; chk can_cast T0=y; recover; cast 2; t 0; pay 3; settle",
            "zone 0=H1; zone T0=gone; exile=0; reason=0:Priority; offer_count=1",
        ),
        (
            "\"it\" in an attack trigger becomes prepared",
            &[record!(witness_only "d6accaed-ff35-4324-b31b-35e6837bc079")],
            "any; 0B Encouraging Aviator",
            "atk 0->1; to PostcombatMain; recover",
            "life 1=38; bears 0=prepared; zone T0=E; can_cast T0=y",
        ),
    ]);

    let mut g = setup(
        &[record!("1bf505a7-292e-4642-83b6-8ff41ebe5d51")],
        "any; 0H Blazing Firesinger; 0B Mountain*3",
    );
    exec(&mut g, "cast 0; pay 1..=3");
    let seats = g.capture_table_events(|g| exec(g, "settle"));
    check(&g, "bears 0=prepared; zone T0=E; can_cast T0=y; exile=1");
    g.checked_recoverable();
    for (seat, events) in seats.iter().enumerate() {
        use VisibleTableEvent as E;
        let view = g.observe_seat(seat as u8).view;
        let copy = view.objects.iter().find(|o| o.zone == Zone::Exile).unwrap();
        assert!(matches!(events.as_slice(), [
            E::Resolving { .. },
            E::Departed { handle, successor: Some(id), .. },
            E::Batch { cause: VisibleBatchCause::Resolution { stack } },
            E::PrepareCopyCreated { creator: PlayerId(0), object, source }
        ] if handle == stack && id == source && *object == copy.handle));
    }
}
