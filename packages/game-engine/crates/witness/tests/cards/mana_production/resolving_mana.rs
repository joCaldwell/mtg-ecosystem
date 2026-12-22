//! CR 106.4, 605.1b, 605.5a, 608.2d, 608.2h: spells and stack abilities that
//! count, ask for and give mana as they resolve.
use super::*;

const CULLING_RITUAL: &str = record!("15e5136e-ed15-49a8-b027-e09436673fb4");
const COALITION_RELIC: &str = record!("008cb342-79f5-4df6-a6b7-0e9e22ed693f");
const PHOTON: &str = record!("c46d6f42-5e50-4c0d-8908-360337285f83");
const ROUSING_REFRAIN: &str = record!("515c522f-51d5-4f6d-b9b1-ea3c7f6a378e");
const BLINKMOTH_URN: &str = record!("08497e8f-3521-48e4-a1e7-c192b485d891");
const DARKSTEEL_RELIC: &str = record!("2bda1fb1-528c-4e66-89f1-bb1a85e9181e");
const ICY_MANIPULATOR: &str = record!("3608f1f7-8dc5-4dd1-ae91-c830e1de9529");
const SEEDBORN_MUSE: &str = record!("463865bc-087e-477b-9e86-84e77f1ad931");

#[test]
fn resolving_mana_is_counted_asked_and_given_as_it_resolves() {
    run_cases(&[
        (
            "culling ritual splits one mana for each permanent it destroyed",
            &[CULLING_RITUAL, SOL_RING, DARKSTEEL_RELIC],
            "any; 0H Culling Ritual; 0B Swamp*2; 0B Forest*2; 0B Llanowar Elves; 1B Sol Ring*2; 1B Darksteel Relic",
            "play 0 pay=1..=4 prio; pass 4; chk reason=0:ManaColor; restore; cols B,G,G; req",
            "reason=Priority; mana 0=B:1,G:2; zone 0=G0; zone 5=G0; zone 6=G1; zone 8=B",
        ),
        (
            "culling ritual asks nothing when it destroys nothing",
            &[CULLING_RITUAL, DARKSTEEL_RELIC],
            "any; 0H Culling Ritual; 0B Swamp*2; 0B Forest*2; 1B Darksteel Relic",
            "play 0 pay=1..=4 prio; pass 4; req",
            "reason=Priority; stack=0; mana 0=-; zone 0=G0; zone 5=B",
        ),
        (
            "coalition relic names a color for each counter it removed",
            &[COALITION_RELIC, SEEDBORN_MUSE],
            "any; 0B Coalition Relic; 0B Seedborn Muse; libs Forest*8",
            "use 0; to_turn 1; pass 3; use 0; chk ctr 0:charge=2; to_choice; chk reason=0:ManaColor; restore; cols U,R; req",
            "reason=Priority; step=PrecombatMain; ctr 0:charge=0; mana 0=U:1,R:1",
        ),
        (
            "coalition relic asks nothing without counters",
            &[COALITION_RELIC],
            "any; 0B Coalition Relic; step=Upkeep",
            "to PrecombatMain; chk stack=1; pass 4; req",
            "reason=Priority; stack=0; mana 0=-",
        ),
        (
            "photon adds its damage in one color, which later steps keep",
            &[PHOTON],
            "any; 0B Photon, Mighty Marvel",
            "atk 0->1; to_choice; chk reason=0:ManaColor; restore; col G; to Main2",
            "life 1=38; mana 0=G:2",
        ),
        (
            "rousing refrain counts the hand as it resolves and exiles itself with time counters",
            &[ROUSING_REFRAIN],
            "any; 0H Rousing Refrain; 0B Mountain*5; 1H Lightning Bolt; 1H Island*2; 1B Mountain",
            "play 0 t=p1 pay=1..=5 prio; pass; play 6 t=p0 pay=9 prio; pass 4; req; pass 4; req; to Main2",
            "mana 0=R:2; zone 0=E; ctr 0:time=3",
        ),
        (
            "blinkmoth urn gives each player mana for their own artifacts",
            &[BLINKMOTH_URN, SOL_RING],
            "any; 0B Blinkmoth Urn; 1B Sol Ring*2",
            "to_main 1; chk stack=1; settle_stack",
            "mana 0=-; mana 1=C:2",
        ),
        (
            "blinkmoth urn tapped in response gives nothing",
            &[BLINKMOTH_URN, ICY_MANIPULATOR, SOL_RING],
            "any; 0B Blinkmoth Urn; 0B Icy Manipulator; 0B Plains; 1B Sol Ring",
            "to_main 1; pass 3; use 1 t=0 pay=2; settle_stack",
            "tap 0=y; stack=0; mana 1=-",
        ),
    ]);
}
