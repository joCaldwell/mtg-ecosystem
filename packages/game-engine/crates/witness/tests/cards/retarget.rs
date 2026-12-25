//! Retargeting spells & abilities: modal tuples, Wild Ricochet copy, Ward attribution,
//! Unsubstantiate branch switch, ability retargeting, and Willbender.
//! CR 115.5, 115.7, 115.8, 702.21a, 707.10.
use mtg_witness::{record, run_cases};

const REDIRECT: &str = record!("74a7d880-5a49-412b-af4d-0b4cdb8453ee");
const SHUNT: &str = record!("e714bcfb-b451-4b7b-ab60-4cb845c75647");
const WILD_RICOCHET: &str = record!("8c35fd11-be45-4984-bd83-6e4f3fbc47a9");
const GUARD: &str = record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const PRIMAL_COMMAND: &str = record!("350f5c0a-563f-41c5-8f7b-10f409bb4d3b");
const SWAT: &str = record!("ae120613-97d6-4393-b39d-c3e6c076f5d6");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const WILLBENDER: &str = record!("0aae277e-e58e-4115-b5fd-0459451e17ec");
const PATCH_UP: &str = record!("34a7026f-c6ca-4d89-8364-fd60fb613634");
const SPHINX: &str = record!("516101be-be39-4d84-8fee-d8a79930dd0a");

#[test]
fn spell_and_ability_retargeting_scenarios() {
    run_cases(&[
        (
            "redirect changes modal primal command targets while keeping modes",
            &[REDIRECT, PRIMAL_COMMAND],
            "any; 0H Primal Command; 1H Redirect; 0B Sol Ring; 1B Sol Ring; 1B Grizzly Bears; 0B Forest*5; 1B Island*2; libs Forest*8",
            "cast 0; mode 0,1; t p0,2; pay 5..=9; pass; cast 1; t s0; pay 10,11; choice; chk slot_modes 1=Target player gains 7 life.|Put target noncreature permanent on top of its owner's library.; chk no_offer=4; t p1,3; restore; settle",
            "life 1=47; zone 2=B; zone 3=L1",
        ),
        (
            "wild ricochet changes original and copies changed target; shunt redirects copy",
            &[WILD_RICOCHET, SHUNT],
            "any; 0H Unsummon; 1H Wild Ricochet; 0B Grizzly Bears; 1B Llanowar Elves; 0B Island; 1B Mountain*4; 0H Shunt; 0B Mountain*3; libs Forest*8",
            "play 0 t=2 pay=4 prio; pass; cast 1; t s0; pay 5..=8; choice; t 3; choice; restore; t -; req; cast 9; t s1; pay 10..=12; choice; t 2; req; restore; settle",
            "zone 2=H0; zone 3=H1",
        ),
        (
            "redirect onto opponent's ward creature attributes ward to affected spell's controller",
            &[REDIRECT, GUARD],
            "any; 0H Unsummon; 1H Redirect; 0B Grizzly Bears; 1B Tomakul Honor Guard; 0B Island; 1B Island*2; libs Forest*8",
            "play 0 t=2 pay=4 prio; pass; cast 1; t s0; pay 5,6; choice; t 3; req; restore; chk stack=2; choice; chk reason=0:OptionalEffect; flag decline; settle",
            "zone 3=B",
        ),
        (
            "redirect switches unsubstantiate from stack spell target to battlefield creature",
            &[REDIRECT, UNSUBSTANTIATE],
            "any; 0H Lightning Bolt; 1H Unsubstantiate; 0H Redirect; 0B Grizzly Bears; 0B Sol Ring; 0B Mountain; 0B Island*2; 1B Island*2; libs Forest*8",
            "play 0 t=p1 pay=5 prio; pass; cast 1; t s0; pay 8,9; pass 3; cast 2; t s1; pay 6,7; choice; chk prompt 0=New target for Unsubstantiate · was Lightning Bolt; chk no_offer=4; t 3; req; restore; settle",
            "zone 3=H0; life 1=37",
        ),
        (
            "deflecting swat retargets triggered ability onto ward creature",
            &[SWAT, EXCLUSION_MAGE, GUARD],
            "any; 0H Exclusion Mage; 0B Island*3; 1B Grizzly Bears; 1H Deflecting Swat; 1B Mountain*3; 1B Tomakul Honor Guard; libs Forest*8",
            "play 0 pay=1..=3 prio; choice; t 4; pass; cast 5; t s0; pay 6..=8; choice; t 9; req; restore; chk stack=2; choice; chk reason=0:OptionalEffect; flag decline; settle",
            "stack=0; zone 9=B",
        ),
        (
            "willbender morph trigger retargets lightning bolt",
            &[WILLBENDER],
            "any; 0H Willbender; 1H Lightning Bolt; 0B Grizzly Bears; 1B Grizzly Bears; 0B Island*5; 1B Mountain; libs Forest*8",
            "cast_down 0; req; pay 4..=6; settle; pass; play 1 t=2 pay=9 prio; pass 3; face_up 0; pay 7,8; t s0; restore; choice; t 3; req; restore; settle",
            "zone 2=B; zone 3=G1",
        ),
        (
            "CR 115.7a: shunt can't move a target to a card its group's total refuses",
            &[SHUNT, PATCH_UP, SPHINX],
            "any; 0H Patch Up; 0G Grizzly Bears; 0G Sphinx of the Second Sun; 0B Plains*3; 1H Shunt; 1B Mountain*3; libs Forest*8",
            "cast 0; t 1; pay 3,4,5; pass; cast 6; t s0; pay 7,8,9; settle",
            "zone 1=B; zone 2=G0",
        ),
    ]);
}
