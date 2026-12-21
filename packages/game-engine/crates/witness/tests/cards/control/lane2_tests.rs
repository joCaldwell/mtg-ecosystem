//! CR 608.2b: grouped multi-target destruction destroys all remaining legal targets simultaneously.
use mtg_witness::{record as r7, run_cases};

const DECIMATE: &str = r7!("a4e5693f-12a0-451e-818d-d6efc7b4ed25");
const ORNITHOPTER: &str = r7!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");

#[test]
fn decimate_grouped_destruction() {
    run_cases(&[
        (
            "decimate destroys all four targets",
            &[DECIMATE, ORNITHOPTER],
            "any; profile=decimate-witness; unstarted; 0H Decimate; 0B Mountain; 0B Forest*3; 1B Ornithopter; 1B Grizzly Bears; 1B Glorious Anthem; 1B Forest; libs Island*2",
            "cast 0; t 5 | 6 | 7 | 8; pay 1..=4; settle; recover",
            "zone 5=G1; zone 6=G1; zone 7=G1; zone 8=G1",
        ),
        (
            "decimate resolves on remaining three legal targets after one is bounced",
            &[DECIMATE, ORNITHOPTER],
            "any; profile=decimate-witness; unstarted; 0H Decimate; 0B Mountain; 0B Forest*3; 1B Ornithopter; 1B Grizzly Bears; 1B Glorious Anthem; 1B Forest; 0H Unsummon; 0B Island; libs Island*2",
            "cast 0; t 5 | 6 | 7 | 8; pay 1..=4; cast 9; t 6; pay 10; settle; recover",
            "zone 5=G1; zone 6=H1; zone 7=G1; zone 8=G1",
        ),
    ]);
}
