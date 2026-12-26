//! CR 107.3, 201.2, 205.4, 208.4b, 303.4b, 509.1, 601.2c, 608.2b-c, 603.12:
//! what a thing is like and what stands to it, asked at any place that
//! describes things.
use mtg_witness::{record, run_cases};

const INTO_THE_NORTH: &str = record!("30aefabc-5fd2-451b-aa93-8e5a972c7691");
const SNOW_COVERED_FOREST: &str = record!("5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d");
const SKRED: &str = record!("026318be-e3dd-4d5c-bd77-53ce23a2e7cc");
const BEGUILER_OF_WILLS: &str = record!("20c20c86-4435-49e0-bbf3-b51c49c2eadd");
const LEGACYS_ALLURE: &str = record!("106ca7bd-6dad-43fe-af58-8667ebddb2eb");
const SPELL_BURST: &str = record!("141d9b88-5326-4e3d-8f16-5293246fab88");
const DUSKANA: &str = record!("68d97ebb-63f8-4795-bddb-03582e13b34d");
const GLACIAL_DRAGONHUNT: &str = record!("8f976399-29a9-4eb7-844d-3d3f2fdf6ea7");
const UNIFIED_STRIKE: &str = record!("4649991c-4f2c-49c8-9e18-d0ae36328553");
const ARC_SPITTER: &str = record!("9376ccf6-1b18-44e9-8f9d-c5ad38927e2f");
const PATTERN_MATCHER: &str = record!("d5b33c1a-6e15-4a08-b834-38b0465b0cfb");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const CLEMENT: &str = record!("57ce5ebd-cfac-4bb9-b010-04d0c285be27");
const REMEMBRANCE: &str = record!("02d0b0fd-ff73-4e26-be44-d85c743d51e4");
const MARTYRS_BOND: &str = record!("7de8ffa5-f6e5-4987-b3f8-6d6fc83f8fa8");
const COLFENOR: &str = record!("90dd050d-f58d-4590-9fc7-af624ee4a13f");
const TINDER_WALL: &str = record!("dd2f698c-b3b4-4dc8-9950-9be03ca7dc9e");
const WYLETH: &str = record!("35bef4d3-4473-4265-86b0-f1393c82fd1d");
const SUN_CLASP: &str = record!("cb8f5ee4-285a-4c37-adcb-514b3e4bdad3");
const RUNED_STALACTITE: &str = record!("1c169307-71f5-4679-8b5a-d60c1109b9db");
const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const COILS: &str = record!("02a8a4e6-2081-4903-81ad-96e5a949dff8");

#[test]
fn qualities_and_relations_are_read_where_things_are_described() {
    run_cases(&[
        (
            "an indexed grant belongs to the enchanted creature",
            &[record!("97e7ada6-dee1-4bb3-a42d-38a61d946bd4")],
            "any; 0H Asha's Favor; 0B Grizzly Bears; 0B Plains*3",
            "play 0 t=1 pay=2..=4",
            "has_kw 1=first-strike; no_kw 0=first-strike",
        ),
        (
            "an indexed token keyword belongs to the token",
            &[record!("3eaf1e6b-bf4c-4ea8-83ea-6827470fd802")],
            "any; 0H Hungry for More; 0B Swamp; 0B Mountain",
            "play 0 pay=1,2",
            "has_kw T0=lifelink; zone 0=G0",
        ),
        (
            "zero power exceeds the dead creature's negative power (CR 107.1b, 608.2h)",
            &[
                record!(witness_only "f687a746-4807-41d5-848d-4053ddef6a76"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
                record!("9588a7fd-bbe5-4a81-9a7e-d8e8f6c0537d"),
            ],
            "any; 0B Moorland Rescuer; 0G Ornithopter; 0H Candy Grapple; 0B Sol Ring; 0B Swamp*2",
            "cast 2; add_cost 0; t 0; pay 4,5; pickc 3; settle",
            "zone 0=E; zone 1=G0",
        ),
        (
            "only a snow land is found",
            &[INTO_THE_NORTH, SNOW_COVERED_FOREST],
            "any; 0H Into the North; 0B Forest*2; 0L Snow-Covered Forest; 0L Forest; libs Island*6",
            "cast 0; pay 1,2; choice; chk offer_objs=3; pickc 3; settle",
            "zone 3=B; tap 3=y",
        ),
        (
            "snow permanents you control are counted",
            &[SKRED, SNOW_COVERED_FOREST],
            "any; 0H Skred; 0B Mountain; 0B Snow-Covered Forest*2; 0B Forest; 1B Snow-Covered Forest; 1B Colossal Dreadmaw; libs Island*6",
            "cast 0; t 6; pay 1; settle",
            "dmg 6=2",
        ),
        (
            "a bound that falls before the ability resolves makes its target illegal",
            &[BEGUILER_OF_WILLS],
            "any; 0B Beguiler of Wills; 0B Grizzly Bears; 1B Grizzly Bears; 1B Colossal Dreadmaw; 1H Murder; 1B Swamp*3; libs Island*6",
            "act 0; chk offer_objs=0,1,2; t 2; pass 1; cast 4; t 1; pay 5,6,7; settle",
            "zone 1=G0; ctrl 2=1",
        ),
        (
            "a bound is read from the counters a sacrificed source last had",
            &[LEGACYS_ALLURE],
            "any; 0B Legacy's Allure; 1B Llanowar Elves; 1B Grizzly Bears; libs Island*8",
            "to_turn 3; to_choice; opt y; settle; to_main 0; act 0; chk offer_objs=1; t 1; settle",
            "zone 0=G0; ctrl 1=0",
        ),
        (
            "a spell is described by the X announced with the spell that counters it",
            &[SPELL_BURST],
            "any; 0H Spell Burst; 0H Lightning Bolt; 0B Island*2; 0B Mountain; libs Island*6",
            "play 1 t=p1 pay=4 prio; cast 0; add_cost -; x 1; t s0; pay 2,3; settle",
            "life 1=40; zone 1=G0",
        ),
        (
            "base power stays under a pump",
            &[DUSKANA],
            "any; 0B Duskana, the Rage Mother; 0B Grizzly Bears; 0B Llanowar Elves; 0H Giant Growth; 0B Forest; libs Island*6",
            "cast 3; t 1; pay 4; settle; chk pt 1=5/5; atk 1->1,2->1; req; chk stack=1; pass 4; req",
            "pt 1=8/8; pt 2=1/1",
        ),
        (
            "a land discarded this way triggers nothing",
            &[GLACIAL_DRAGONHUNT],
            "any; 0H Glacial Dragonhunt; 0H Island; 0H Lightning Bolt; 0B Island; 0B Mountain; 1B Grizzly Bears; libs Island*6",
            "cast 0; pay 3,4; choice; opt y; choice; pickc 1; settle",
            "zone 1=G0; zone 5=B",
        ),
        (
            "a nonland card discarded this way does",
            &[GLACIAL_DRAGONHUNT],
            "any; 0H Glacial Dragonhunt; 0H Island; 0H Lightning Bolt; 0B Island; 0B Mountain; 1B Grizzly Bears; libs Island*6",
            "cast 0; pay 3,4; choice; opt y; choice; pickc 2; choice; t 5; recover; settle",
            "zone 2=G0; zone 5=G1",
        ),
        (
            "a target is measured against a count as the spell resolves",
            &[UNIFIED_STRIKE],
            "any; 0B Grizzly Bears; 0H Unified Strike; 0B Plains; libs Island*6",
            "atk 0->1; cast 1; t 0; pay 2; settle; to End",
            "zone 0=B; life 1=38",
        ),
        (
            "only the creature blocking it is a target",
            &[ARC_SPITTER],
            "any; 0B Grizzly Bears; 0B Arc Spitter; 0B Mountain*2; 1B Grizzly Bears; 1B Llanowar Elves; libs Island*6",
            "act 1; t 0; pay 2; settle; atk 0->1; pass 4; blk 5->0; act_grant 0; chk offer_objs=5; t 5; pay 3; settle",
            "zone 5=G1; life 1=40",
        ),
        (
            "CR 608.2b: the creature a sacrificed wall was blocking stays its target",
            &[TINDER_WALL],
            "any; 0B Grizzly Bears; 1B Tinder Wall; 1B Mountain; libs Island*6",
            "atk 0->1; blk 1->0; pass; act 1; t 0; pay 2; settle",
            "zone 0=G0; zone 1=G1; life 1=40",
        ),
        (
            "CR 608.2h: what was attached to a creature that died is still counted",
            &[WYLETH, SUN_CLASP, RUNED_STALACTITE],
            "any; 0B Wyleth, Soul of Steel; 0H Sun Clasp; 0B Runed Stalactite; 0B Plains*4; 1H Murder; 1B Swamp*3; libs Island*6",
            "play 1 t=0 pay=3,4; act 2; t 0; pay 5,6; settle; atk 0->1; req; chk stack=1; pass 1; cast 7; t 0; pay 8,9,10; settle",
            "zone 0=G0; zone 1=G0; attach 2=-; hand 0=2",
        ),
        (
            "CR 702.26b, 608.2h: what was attached to a creature that phased out is still counted",
            &[WYLETH, RUNED_STALACTITE, REALITY_RIPPLE],
            "any; 0B Wyleth, Soul of Steel; 0B Runed Stalactite; 0B Plains*2; 0H Reality Ripple; 0B Island*2; libs Island*6",
            "act 1; t 0; pay 2,3; settle; atk 0->1; req; chk stack=1; cast 4; t 0; pay 5,6; settle",
            "phased 0=y; hand 0=1",
        ),
        (
            "CR 608.2h: what blocked an enchanted creature that has left since",
            &[COILS],
            "any; 0B Grizzly Bears; 0H Coils of the Medusa; 0B Swamp*2; 1B Grizzly Bears; 1H Murder; 1B Swamp*3; libs Island*6",
            "play 1 t=0 pay=2,3; atk 0->1; blk 4->0; act 1; pass 1; cast 5; t 0; pay 6,7,8; settle",
            "zone 0=G0; zone 4=G1",
        ),
        (
            "CR 708.2, 201.2a: a face-down creature shares no name",
            &[PATTERN_MATCHER, THELONITE_HERMIT],
            "any; 0H Pattern Matcher; 0H Thelonite Hermit; 0B Grizzly Bears; 0B Forest*7; 0L Thelonite Hermit; 0L Grizzly Bears; 0L Pattern Matcher; libs Island*6",
            "cast_down 1; pay 3,4,5; settle; cast 0; pay 6,7,8,9; to_choice; opt y; choice; chk offer_objs=11; pickc 11; settle",
            "zone 11=H0; face_down 1=y",
        ),
        (
            "\"lesser\" is less than the creature that entered",
            &[CLEMENT],
            "any; 0B Clement, the Worrywort; 0B Llanowar Elves; 0B Grizzly Bears; 0H Grizzly Bears; 0B Forest*2; libs Island*6",
            "cast 3; pay 4,5; to_pending; chk offer_objs=1; t 1; settle",
            "zone 1=H0",
        ),
        (
            "a creature that died is compared by the name it had",
            &[REMEMBRANCE],
            "any; 0B Remembrance; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; 0L Llanowar Elves; 0L Grizzly Bears; libs Island*6",
            "cast 2; t 1; pay 3,4,5; to_choice; opt y; choice; chk offer_objs=7; pickc 7; settle",
            "zone 7=H0",
        ),
        (
            "each opponent sacrifices what shares a card type with it",
            &[MARTYRS_BOND],
            "any; 0B Martyr's Bond; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; 1B Grizzly Bears; 1B Forest; 2B Forest; libs Island*6",
            "cast 2; t 1; pay 3,4,5; settle; recover",
            "zone 6=G1; zone 7=B; zone 8=B",
        ),
        (
            "CR 608.2h: \"lesser\" is less than the toughness it last had",
            &[COLFENOR],
            "any; 0B Colfenor, the Last Yew; 0B Llanowar Elves; 0H Giant Growth; 0H Murder; 0B Swamp*3; 0B Forest; 0G Grizzly Bears; 0G Colossal Dreadmaw; libs Island*6",
            "play 2 t=1 pay=7; cast 3; t 1; pay 4,5,6; to_pending; chk offer_objs=8; t 8; settle",
            "zone 8=H0",
        ),
    ]);
}
