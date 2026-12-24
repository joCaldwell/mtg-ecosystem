//! "Named" and "not named" filters across zones and nameless face-down permanents.
//! CR 201.2, 201.3, 608.2n, 708.2a.
use mtg_witness::{check, exec, record, run, run_cases, setup};

const CONJURER: &str = record!("628e59e2-3665-40dd-ba4f-11ab5824de22");
const KNOWLEDGE: &str = record!("1ca25379-d194-4670-a7bf-525ad11cf436");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");

/// CR 201.2, 201.3, 608.2n, 708.2a: Clever Conjurer excludes all Clever Conjurers (incl. self)
/// while allowing nameless face-down permanents; Accumulated Knowledge counts both graveyards
/// excluding the resolving copy on the stack.
#[test]
fn name_filters_exclude_same_name_allow_face_down_and_count_graveyards() {
    let mut g = setup(
        &[CONJURER, HERMIT],
        "any; 0B Clever Conjurer*2; 0H Thelonite Hermit; 0B Forest*3; 1B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "cast_down 2; pay 3,4,5; settle_stack");
    check(&g, "face_down 2=y; tap 3=y");
    exec(
        &mut g,
        "act 0; chk reason=0:Targets; chk no_offer=0; chk no_offer=1; chk has_offer=2; chk has_offer=3; \
         chk has_offer=6; t 3; recover; settle_stack; recover",
    );
    check(&g, "tap 3=n; tap 0=y");

    run(
        &[KNOWLEDGE],
        "any; 0H Accumulated Knowledge; 0B Island*2; 0G Accumulated Knowledge; 1G Accumulated Knowledge; libs Island*6",
        "play 0 pay=1,2 check",
        "hand 0=3",
    );
}

const PITHING_NEEDLE: &str = record!(witness_only "a188fe7e-68de-4c7c-806c-bfe8fc7b44bf");
const PHYREXIAN_REVOKER: &str = record!(witness_only "786b3657-b595-4b38-83f2-d40915e51e2b");
const MEDDLING_MAGE: &str = record!(witness_only "a5d02339-9f6d-486e-87d8-5ec2274cf680");
const GIDEONS_INTERVENTION: &str = record!(witness_only "02fe8ed4-3c5d-4875-b584-b33b819c47be");
const CABAL_THERAPY: &str = record!(witness_only "018107d1-ebf7-4657-bc91-c8374af55cc5");
const PREDICT: &str = record!(witness_only "72a7faa0-cb0c-4841-84f3-e340b19fe045");
const CURSED_SCROLL: &str = record!(witness_only "514752ea-d453-41d4-97cf-b1dcdb4b4a08");
const FIRE_ICE: &str = record!(witness_only "ae92942b-919c-4ea9-b693-85fcef765d5a");
const MIRAGE_MIRROR: &str = record!("6a84eda1-7e72-4b5a-849f-b6e177565aeb");
const SOL_RING: &str = record!("6ad8011d-3471-4369-9d68-b264cc027487");

/// CR 201.4, 602.5, 607.2d, 608.2c-d, 615.1a: any card's name, chosen by a permanent as
/// it enters or by a resolving spell or ability.
#[test]
fn a_chosen_name() {
    run_cases(&[
        (
            "sources with it can't use their abilities, except for mana",
            &[PITHING_NEEDLE, MIRAGE_MIRROR],
            "any; 0H Pithing Needle*2; 0B Mirage Mirror; 0B Island*6; libs Island*8",
            "cast 0; pay 3; choice; recover; name Mirage Mirror; settle; chk can_act 2=n; cast 1; pay 4; choice; name Island; settle; req",
            "can_act 2=n; tap 4=y; can_mana 5=y",
        ),
        (
            "nonland only, and its mana abilities too",
            &[PHYREXIAN_REVOKER, SOL_RING],
            "any; 0H Phyrexian Revoker; 0B Sol Ring; 0B Island*2; libs Island*8",
            "cast 0; pay 2,3; choice; name Sol Ring; settle; req",
            "can_mana 1=n",
        ),
        (
            "spells with it can't be cast",
            &[MEDDLING_MAGE],
            "any; 0H Meddling Mage; 0B Plains; 0B Island; 1H Lightning Bolt; 1H Grizzly Bears; 1B Mountain; 1B Forest; libs Island*8",
            "cast 0; pay 1,2; choice; name Lightning Bolt; settle; to_main 1; mana 5; mana 6; req",
            "can_cast 3=n; can_cast 4=y",
        ),
        (
            "damage by sources with it is prevented",
            &[GIDEONS_INTERVENTION],
            "any; life 0=20; 0H Gideon's Intervention; 0B Plains*4; 1B Grizzly Bears; libs Island*8",
            "cast 0; pay 1..=4; choice; name Grizzly Bears; settle; to_turn 1; to Attackers; atk 5->0; to PostcombatMain",
            "life 0=20",
        ),
        (
            "every card with it is discarded",
            &[CABAL_THERAPY],
            "any; 0H Cabal Therapy; 0B Swamp; 1H Lightning Bolt*2; 1H Grizzly Bears; libs Island*8",
            "cast 0; t p1; pay 1; choice; name Lightning Bolt; settle",
            "hand 1=1; zone 2=G1; zone 3=G1",
        ),
        (
            "one half of a split card",
            &[PREDICT, FIRE_ICE],
            "any; 0H Predict; 0B Island*2; 1L Fire; libs Island*8",
            "cast 0; t p1; pay 1,2; choice; name Ice; settle",
            "hand 0=2",
        ),
        (
            "no card with it was milled",
            &[PREDICT, FIRE_ICE],
            "any; 0H Predict; 0B Island*2; 1L Fire; libs Island*8",
            "cast 0; t p1; pay 1,2; choice; name Island; settle",
            "hand 0=1",
        ),
        (
            "a card revealed at random has it",
            &[CURSED_SCROLL],
            "any; life 1=20; 0B Cursed Scroll; 0B Island*3; 0H Grizzly Bears; libs Island*8",
            "act 0; t p1; pay 1..=3; choice; name Grizzly Bears; settle",
            "life 1=18",
        ),
    ]);
}
