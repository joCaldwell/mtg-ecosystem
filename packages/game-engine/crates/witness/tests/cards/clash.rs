//! CR 701.30: who wins a clash, and what reads it.
use mtg_witness::{record, run_cases};

const RELEASE_THE_ANTS: &str = record!(witness_only "b420e429-9dec-4993-a45f-3458795e5cbe");
const SYLVAN_ECHOES: &str = record!(witness_only "6d19e2bb-2e5f-4e55-bb86-de01ea35263d");

#[test]
fn a_clash_is_won_by_the_higher_mana_value() {
    let cards = &[RELEASE_THE_ANTS, SYLVAN_ECHOES];
    run_cases(&[
        (
            "a win returns the spell and triggers, after both cards are placed",
            cards,
            "any; 0H Release the Ants; 0B Sylvan Echoes; 1B Sylvan Echoes; 0B Mountain*2; 0L Grizzly Bears; 0L Island; 1L Forest*2",
            "cast 0; t p1; pay 3,4; choice; pickp 1; choice; chk prompt 0=Put Grizzly Bears on top or bottom; chk vote 0=-; inst 1; choice; recover; chk choosing 1=1,1,0,0=bottom; inst 0; choice; flag y; settle",
            "life 1=39; zone 0=H0; zone 6=H0; zone 5=L0",
        ),
        (
            "a tie has no winner",
            cards,
            "any; 0H Release the Ants; 0B Sylvan Echoes; 1B Sylvan Echoes; 0B Mountain*2; 0L Grizzly Bears; 1L Grizzly Bears",
            "cast 0; t p1; pay 3,4; choice; pickp 1; choice; inst 0; choice; inst 0; settle",
            "zone 0=G0; stack=0",
        ),
        (
            "an empty library loses even to a land, and its player places nothing",
            cards,
            "any; empty; 0H Release the Ants; 0B Sylvan Echoes; 1B Sylvan Echoes; 0B Mountain*2; 1L Forest*2",
            "cast 0; t p1; pay 3,4; choice; pickp 1; choice; inst 0; choice; flag y; settle",
            "zone 0=G0; hand 1=1",
        ),
    ]);
}
