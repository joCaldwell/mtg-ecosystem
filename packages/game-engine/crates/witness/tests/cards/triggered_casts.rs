//! Triggered casts: rebound's next-upkeep free cast, madness's discard
//! exile cast and miracle's first-draw reveal cast.
//! CR 400.7, 603.7, 603.11, 607.2a, 616.1, 702.35a, 702.88a, 702.94a.
use mtg_witness::{record, run_cases};

const TERRAMORPH: &str = record!("17a34f8d-a80f-4331-8be5-06cbb9d10d7b");

#[test]
fn triggered_cast_scenarios() {
    run_cases(&[(
        "rebound exiles a hand cast and casts it free at the next upkeep",
        &[TERRAMORPH],
        "0H Terramorph; 0B Forest*4; libs Forest*8",
        "cast 0; pay 1..=4; to_choice; chk reason=0:SearchLibrary; pick 0; settle_order; chk zone 0=E; to_choice; chk reason=0:OptionalEffect; chk step=Upkeep; chk turn=5; pick 1; pay -; to_choice; chk reason=0:SearchLibrary; pick 0; settle_order",
        "zone 0=G0",
    )]);
}
