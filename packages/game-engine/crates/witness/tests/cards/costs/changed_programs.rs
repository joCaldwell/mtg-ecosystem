//! CR 601.2b-c, 702.33, 702.174: additional costs that give the spell another program, and the gift promised to an opponent.
use super::*;

const THUNDER: &str = record!("380429d5-82db-449c-b9b9-3e82ab987972");
const FLOOD_MAW: &str = record!("8cb36a67-9206-4665-a03f-64f52ba559c4");
const OCTOMANCER: &str = record!("1cf7e5a0-cc8f-4bf7-9767-2f3bcae26339");
const FIST: &str = record!("6fd5e591-fae8-4128-a4d3-a848c8a8ffda");
const PATH: &str = record!("7b4aa101-3c8a-44b3-9d87-91a4fe4fbae4");
const SCATTER: &str = record!("13d600e6-86b4-4813-8f34-75f23717f433");
const SQUALL: &str = record!("2dfad8c3-1973-4fc8-971d-f66cacd88070");
const RETRIBUTION: &str = record!("83094dd2-b8e9-4753-a8a0-657b446def60");
const OVERLORD: &str = record!("7e64b1dc-a238-4bff-98ff-2bea44340568");
const SKEWER: &str = record!("c43b616e-ef87-4c12-810b-a1a3260168fa");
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
            "a spell that could name none of its options is copied without any",
            &[SKEWER, TWINCAST],
            "any; 0H Skewer the Critics; 0H Twincast; 0B Mountain*3; 0B Island*2",
            "cast 0; t p1; pay 2..=4; cast 1; t s0; pay 5,6; pass 4; req; recover; pick -; settle",
            "life 1=34",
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

#[test]
fn an_alternative_cost_changes_what_the_spell_does() {
    run_cases(&[
        (
            "cast normally, awaken asks for no land",
            &[PATH],
            "any; 0H Ruinous Path; 0B Swamp*7; 1B Grizzly Bears",
            "cast 0; add_cost -; t 8; pay 1..=3; settle",
            "zone 8=G1; no_pt 1=y",
        ),
        (
            "awakened, the land it also targets becomes a creature",
            &[PATH],
            "any; 0H Ruinous Path; 0B Swamp*7; 1B Grizzly Bears",
            "cast 0; add_cost awaken; t 8,1; req; chk cost=5+B,B; recover; pay 1..=7; settle",
            "zone 8=G1; pt 1=4/4; has_type 1=creature; has_type 1=land",
        ),
        (
            "awakened, a counterspell's targets are a spell and a land",
            &[SCATTER],
            "any; 0H Grizzly Bears; 0B Forest*2; 1H Scatter to the Winds; 1B Island*6",
            "cast 0; pay 1..=2; pass 1; cast 3; add_cost awaken; t s0,4; pay 4..=9; settle_stack",
            "zone 0=G0; pt 4=3/3",
        ),
        (
            "overloaded, it taps each creature its text would have targeted",
            &[SQUALL],
            "any; 0H Blustersquall; 0B Island*4; 0B Grizzly Bears; 1B Grizzly Bears*2",
            "cast 0; add_cost overload; req; chk cost=3+U; recover; pay 1..=4; settle",
            "tap 5=n; tap 6=y; tap 7=y",
        ),
        (
            "one alternative cost of the two it could be cast for",
            &[SQUALL, FIST],
            "any; 0H Blustersquall; 0B Fist of Suns; 0B Island*4; 1B Grizzly Bears; 0B Plains; 0B Swamp; 0B Mountain; 0B Forest",
            "cast 0; chk offer_count=2; chk offer_slot 0=0..1; add_cost overload; pay 2..=5; settle",
            "tap 6=y",
        ),
        (
            "no other one beside the only one that gives it a legal cast",
            &[SQUALL, FIST],
            "any; 0H Blustersquall; 0B Fist of Suns; 0B Island*4; 0B Plains; 0B Swamp; 0B Mountain; 0B Forest",
            "cast 0; req; chk reason=0:Pay; chk cost=3+U; pay 2..=5; settle",
            "zone 0=G0",
        ),
        (
            "only its cleave cost lets it destroy a creature that isn't attacking",
            &[RETRIBUTION],
            "any; 0H Fierce Retribution; 0B Plains*6; 1B Grizzly Bears",
            "cast 0; t 7; req; chk cost=5+W; recover; pay 1..=6; settle",
            "zone 7=G1",
        ),
        (
            "cast for its impending cost, it is no creature until its last time counter is gone",
            &[OVERLORD],
            "any; 0H Overlord of the Mistmoors; 0B Plains*4; libs Plains*8",
            "cast 0; add_cost impending; req; chk cost=2+W,W; recover; pay 1..=4; settle; chk tok 0=2; chk ctr 0:time=4; chk no_pt 0=y; chk kind 0=enchantment; to_turn 0; to_turn 0; to_turn 0; chk ctr 0:time=1; chk no_pt 0=y; to_turn 0",
            "ctr 0:time=0; pt 0=6/6; has_type 0=creature",
        ),
        (
            "cast normally, it enters as a creature with no counters",
            &[OVERLORD],
            "any; 0H Overlord of the Mistmoors; 0B Plains*7",
            "cast 0; add_cost -; pay 1..=7; settle",
            "ctr 0:time=0; pt 0=6/6",
        ),
    ]);
}
