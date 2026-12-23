//! CR 601.2b-c, 702.33, 702.174: additional costs that give the spell another program, and the gift promised to an opponent.
use super::*;

const THUNDER: &str = record!("380429d5-82db-449c-b9b9-3e82ab987972");
const FLOOD_MAW: &str = record!("8cb36a67-9206-4665-a03f-64f52ba559c4");
const OCTOMANCER: &str = record!("1cf7e5a0-cc8f-4bf7-9767-2f3bcae26339");
const FIST: &str = record!("6fd5e591-fae8-4128-a4d3-a848c8a8ffda");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

#[test]
fn an_additional_cost_changes_what_the_spell_does() {
    run_cases(&[
        (
            "unkicked, it chooses only the artifact",
            &[THUNDER, FIST],
            "any; 0H Orim's Thunder; 0B Plains*3; 0B Mountain; 1B Fist of Suns; 1B Grizzly Bears",
            "cast 0; add_cost -; t 5; pay 1..=3; settle",
            "zone 5=G1; zone 6=B",
        ),
        (
            "kicked, it chooses a creature too",
            &[THUNDER, FIST],
            "any; 0H Orim's Thunder; 0B Plains*3; 0B Mountain; 1B Fist of Suns; 1B Grizzly Bears",
            "cast 0; add_cost 0; t 5,6; req; recover; pay 1..=4; settle",
            "zone 5=G1; zone 6=G1",
        ),
        (
            "only the promised spell has a target: it can't be cast without the promise",
            &[FLOOD_MAW, FIST],
            "any; 0H Into the Flood Maw; 0B Island; 1B Fist of Suns",
            "cast 0; chk offer_count=3; chk offer_slot 0=1..1; add_cost 1; t 2; pay 1; settle",
            "zone 2=H1; tok 1=0; tok 2=1; tok 3=0",
        ),
        (
            "a copy gives the same opponent another",
            &[FLOOD_MAW, FIST, TWINCAST],
            "any; 0H Into the Flood Maw; 0H Twincast; 0B Island*3; 1B Fist of Suns; 1B Grizzly Bears",
            "cast 0; chk offer_slot 0=0..1; add_cost 0; t 5; pay 2; cast 1; t s0; pay 3,4; pass 4; t 6; settle; recover",
            "zone 5=H1; zone 6=H1; tok 1=2",
        ),
        (
            "the promised opponent leaves: the spell still does the rest",
            &[FLOOD_MAW, FIST],
            "any; 0H Into the Flood Maw; 0B Island; 1B Fist of Suns",
            "cast 0; add_cost 1; t 2; pay 1; concede 2; req; recover; settle",
            "zone 2=H1; tok 0=0; tok 1=0; tok 3=0",
        ),
        (
            "a permanent gives its gift as it enters",
            &[OCTOMANCER],
            "any; 0H Octomancer; 0B Island*4; 0B Forest",
            "cast 0; add_cost 2; pay 1..=5; settle; recover",
            "zone 0=B; tok 0=0; tok 3=1",
        ),
    ]);
}
