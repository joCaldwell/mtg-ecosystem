//! CR 506.4, 508.1, 509.1h, 510.1a: leaving combat, assigning no combat damage, and counting attackers.
use mtg_witness::{record as r7, run_cases};

const RECONNAISSANCE: &str = r7!("32599d7c-243b-447b-9d5d-e8e29830ac61");
const HOLLOWHENGE_SPIRIT: &str = r7!("b34449d1-eab2-4be1-8351-568dc5ced7c3");
const GUSTCLOAK_SAVIOR: &str = r7!("3d5205ad-6fd0-4afc-b817-c86b6bddb325");
const LACCOLITH_WHELP: &str = r7!("b16b10ec-a6a3-4bda-a561-9b7bb8eee194");
const OPHIDIAN: &str = r7!("953bdefa-4639-4524-af5c-5055d1289f40");
const KURN: &str = r7!("2a078705-4afe-4887-94cc-f12f4690fb01");
const ROWDY_RESEARCH: &str = r7!("1a33a5c2-5aa1-48e5-95a8-d52cdce980de");
const MILITANT_ANGEL: &str = r7!("ad645324-204a-49d2-b128-f98eee7c9bb9");

#[test]
fn creatures_removed_from_combat() {
    run_cases(&[
        (
            "a removed attacker deals and is dealt no combat damage",
            &[RECONNAISSANCE],
            "any; 0B Reconnaissance; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Island*8",
            "atk 1->1,2->1; blk 3->1; use 0 t=1; chk tap 1=n; chk tap 2=y; recover; to Main2",
            "life 1=38; dmg 1=0; dmg 3=0; zone 3=B",
        ),
        (
            "an attacker whose blocker left combat stays blocked",
            &[HOLLOWHENGE_SPIRIT],
            "any; 0H Hollowhenge Spirit; 0B Plains*4; 0B Grizzly Bears; 1B Grizzly Bears; libs Island*8",
            "atk 5->1; blk 6->5; cast 0; pay 1,2,3,4; to_choice; t 6; settle; to Main2",
            "life 1=40; dmg 5=0; zone 5=B; zone 6=B",
        ),
        (
            "\"that creature\" is the one that became blocked",
            &[GUSTCLOAK_SAVIOR],
            "any; 0B Gustcloak Savior; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Island*8",
            "atk 0->1,1->1,2->1; blk 3->1; to_choice; opt y; settle; chk tap 0=y; chk tap 1=n; chk tap 2=y; to Main2",
            "life 1=35; dmg 1=0; dmg 3=0",
        ),
    ]);
}

#[test]
fn attackers_that_assign_no_combat_damage() {
    run_cases(&[
        (
            "a blocked creature deals its power elsewhere instead",
            &[LACCOLITH_WHELP],
            "any; 0B Laccolith Whelp; 1B Grizzly Bears*2; libs Island*8",
            "atk 0->1; blk 1->0; to_choice; t 2; to_choice; opt y; settle; chk dmg 2=1; to Main2",
            "zone 0=G0; dmg 1=0",
        ),
        (
            "an unblocked creature draws a card instead",
            &[OPHIDIAN],
            "any; 0B Ophidian; libs Island*8",
            "atk 0->1; to_choice; opt y; settle; to Main2",
            "life 1=40; hand 0=1",
        ),
        (
            "and deals its damage if its controller declines",
            &[OPHIDIAN],
            "any; 0B Ophidian; libs Island*8",
            "atk 0->1; to_choice; opt n; settle; to Main2",
            "life 1=39; hand 0=0",
        ),
    ]);
}

#[test]
fn counts_of_attackers_and_attacked_players() {
    run_cases(&[
        (
            "each opponent attacked counts once",
            &[KURN],
            "any; 0B Kurn, Son of Mogh; 0B Grizzly Bears*2; libs Island*8",
            "atk 0->1,1->1,2->3; settle",
            "life 0=38; hand 0=2",
        ),
        (
            "a defender eliminated in combat still counts once",
            &[MILITANT_ANGEL],
            "any; life 1=2; 0H Militant Angel; 0B Plains*6; 0B Grizzly Bears*3; libs Island*8",
            "atk 7->1,8->2,9->2; to Main2; play 0 pay=1..=6; settle",
            "tok 0=2",
        ),
        (
            "any player's attackers count, those that died included",
            &[ROWDY_RESEARCH],
            "any; 0H Rowdy Research; 0B Island*7; 0B Grizzly Bears; 1B Grizzly Bears*2; libs Island*8",
            "to_main 1; atk 9->0,10->0; blk 8->9; to Main2; chk zone 9=G1; pass 3; cast 0; req; chk cost=4+U; pay 1..=5; settle",
            "zone 0=G0; tap 6=n",
        ),
    ]);
}
