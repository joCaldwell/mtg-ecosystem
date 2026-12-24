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

#[test]
fn qualities_and_relations_are_read_where_things_are_described() {
    run_cases(&[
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
    ]);
}
