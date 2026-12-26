//! CR 118.12, 122.1c/h, 608.2b, 616.1, 701.6/19, 702.34a, 702.89a: counterspells, uncounterable,
//! regeneration shields, shield counters, umbra armor, and Delighted Halfling mana.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run_cases, setup};

const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const COMBUST: &str = record!(witness_only "f1ba56e3-3d09-4610-88e7-8681b5736105");
const DISSIPATE: &str = record!(witness_only "4b2e9aa9-6f91-41de-84b6-e9a89be06a53");
const HEALING_SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const MEMORY_LAPSE: &str = record!(witness_only "bbfb3e4a-b389-4391-8141-13b68c0ef2e0");
const YOKED_OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const RECOMMISSION: &str = record!(witness_only "e43e8c00-f1e7-49d2-bb27-f1c16d85cc22");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const THRUN_THE_LAST_TROLL: &str = record!("1149e5ac-554a-41b1-84ae-bac42579c1aa");
const MYSTIC_CONFLUENCE: &str = record!("cd11c27b-9368-4622-bc5a-2e0b993cc42b");
const DRUDGE_SKELETONS: &str = record!("c180ed02-07f4-4538-9bea-8c249234a8e2");
const STIFLE: &str = record!("b3b00911-ece7-4484-bc36-f211ce72b6cc");
const MENDING_TOUCH: &str = record!("e3172ac0-213c-4da4-8b7a-8f84bc237cde");
const TERROR: &str = record!("b81f041d-98db-4408-9472-c483e4a502bc");
const DECREE: &str = record!("932668fa-d6e3-41c0-ad0c-8e0a00e68d11");
const PROTECTION_MAGIC: &str = record!("1380f0cc-e875-46ec-a802-c6684bf3965c");
const DELIGHTED_HALFLING: &str = record!("f9d3b046-0b95-4103-a630-4b3fb88bb60b");
const HYENA_UMBRA: &str = record!("354affb3-1be7-4a9e-91da-2989eb54f62d");
const MOSSBRIDGE_TROLL: &str = record!("87aa466e-7985-40ff-bef6-dcae35fe0106");
const KAYAS_WRATH: &str = record!("bc8de6c7-c69d-4add-8f25-825d945874f9");
const INCINERATE: &str = record!("d8fd7a34-8418-4e98-b79b-119c4348c667");
const GOLGARI_CHARM: &str = record!("f0ab7166-9fcf-46e5-af2c-b7f628db4789");
const ENGULFING_SLAGWURM: &str = record!("0340cfcb-fc96-40d2-8175-31a0093615bb");
const LIM_DULS_COHORT: &str = record!("1e3b97d2-8fda-4510-9697-f36ca9ca2ab0");
const RECONNAISSANCE: &str = record!("32599d7c-243b-447b-9d5d-e8e29830ac61");

#[test]
fn counterspell_regeneration_shield_and_umbra_scenarios() {
    run_cases(&[
        (
            "counterspell moves normal spell to graveyard",
            &[COUNTERSPELL, THINK_TWICE],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Counterspell; 0B Island*3; 1B Island*2; libs Forest*4",
            "cast 0; pay 2,3; pass; cast 1; t s0; pay 5,6; pass 4; req",
            "stack=0; zone 0=G0; zone 1=G1; lib 0=4",
        ),
        (
            "counterspell moves flashback spell to exile",
            &[COUNTERSPELL, THINK_TWICE],
            "any; profile=r4-counter-regeneration; 0G Think Twice; 1H Counterspell; 0B Island*3; 1B Island*2; libs Forest*4",
            "cast 0; pay 2..=4; pass; cast 1; t s0; pay 5,6; pass 4; req",
            "stack=0; zone 0=E; zone 1=G1; lib 0=4",
        ),
        (
            "mystic confluence counters unless paid each time",
            &[THINK_TWICE, MYSTIC_CONFLUENCE],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Mystic Confluence; 0B Island*8; 1B Island*5; libs Forest*4",
            "cast 0; pay 2,3; pass; cast 1; mode 0,0,2; t s0,s0; pay 10..=14; pass 4; req; chk reason=0:OptionalEffect; recover; opt y; pay 4..=6; req; chk reason=0:OptionalEffect; opt n; req",
            "zone 0=G0; lib 0=4; lib 1=3",
        ),
        (
            "mystic confluence asks for no payment once its spell is gone",
            &[THINK_TWICE, MYSTIC_CONFLUENCE, COUNTERSPELL],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Mystic Confluence; 0H Counterspell; 0B Grizzly Bears; 0B Island*7; 1B Island*5; libs Forest*4",
            "cast 0; pay 4,5; pass; cast 1; mode 0,1,2; t s0 | 3; pay 11..=15; pass 3; cast 2; t s0; pay 6,7; settle",
            "zone 0=G0; zone 3=H0; lib 1=3",
        ),
        (
            "stifle counters activated ability",
            &[DRUDGE_SKELETONS, STIFLE],
            "any; profile=r4-counter-regeneration; 0B Drudge Skeletons; 1H Stifle; 0B Swamp; 1B Island; libs Forest*4",
            "act 0; pay 2; pass; cast 1; t s0; pay 3; pass 4; req",
            "stack=0; zone 0=B; tap 2=y",
        ),
        (
            "CR 614.6, 701.6a: Dissipate exiles the spell it counters; one that can't be countered resolves",
            &[DISSIPATE, THINK_TWICE, THRUN_THE_LAST_TROLL],
            "any; 0H Think Twice; 0H Thrun, the Last Troll; 1H Dissipate*2; 0B Island*2; 0B Forest*4; 1B Island*6",
            "cast 0; pay 4,5; pass; cast 2; t s0; pay 10..=12; pass 4; req; cast 1; pay 6..=9; pass; cast 3; t s0; pay 13..=15; settle",
            "zone 0=E; zone 1=B; zone 2=G1; zone 3=G1",
        ),
        (
            "CR 903.9b: a commander countered into its library can go to the command zone",
            &[MEMORY_LAPSE],
            "any; 0H! Isamaru, Hound of Konda; 1H Memory Lapse; 0B Plains; 1B Island*2; libs Forest*4",
            "cast 0; pay 2; pass; cast 1; t s0; pay 3,4; to_choice; recover; flag cmd; settle",
            "zone 0=C0; zone 1=G1; lib 0=4",
        ),
        (
            "CR 615.12: Healing Salve prevents nothing of Combust's damage",
            &[HEALING_SALVE, COMBUST, YOKED_OX],
            "any; 0B Yoked Ox; 0H Healing Salve; 1H Combust; 0B Plains; 1B Mountain*2",
            "cast 1; mode 1; t 0; pay 3; settle; pass; cast 2; t 0; pay 4,5; settle",
            "zone 0=G0",
        ),
        (
            "CR 614.12: Recommission gives its counter only to a creature",
            &[RECOMMISSION],
            "any; 0G Grizzly Bears; 0G Sol Ring; 0H Recommission*2; 0B Plains*4",
            "cast 2; t 0; pay 4,5; settle; cast 3; t 1; pay 6,7; settle",
            "ctr 0:+1/+1=1; zone 1=B; ctr 1:+1/+1=0",
        ),
        (
            "thrun cant be countered resolves past counterspell",
            &[THRUN_THE_LAST_TROLL, COUNTERSPELL],
            "any; profile=r4-counter-regeneration; 0H Thrun, the Last Troll; 1H Counterspell; 0B Forest*4; 1B Island*2; libs Forest*4",
            "cast 0; pay 2..=5; pass; cast 1; t s0; pay 6,7; pass 4; req; chk zone 0=S; pass 4; req",
            "zone 0=B; zone 1=G1",
        ),
        (
            "regeneration shield saves from murder, taps, and clears damage; terror bypasses it",
            &[MENDING_TOUCH, TERROR],
            "any; profile=r4-counter-regeneration; 1B Colossal Dreadmaw; 0H Lightning Bolt; 0H Mending Touch*2; 0H Murder; 0H Terror; 0B Mountain; 0B Forest*2; 0B Swamp*5; libs Forest*4",
            "play 1 t=0 pay=6; play 2 t=0 pay=7; play 4 t=0 pay=9..=11; chk zone 0=B; chk tap 0=y; chk dmg 0=0; play 3 t=0 pay=8; play 5 t=0 pay=12,13",
            "zone 0=G1",
        ),
        (
            "shield counter replaces Decree destruction and prevents both blockers' damage",
            &[PROTECTION_MAGIC, DECREE],
            "0H Protection Magic*2; 0H Decree of Pain; 0B Grizzly Bears; 1B Grizzly Bears*2; 0B Plains*4; 0B Swamp*8; libs Forest*4",
            "play 0 t=3 pay=6,7; play 1 t=3 pay=8,9; atk 3->1; blk 4->3,5->3; to_choice; dmg_dist 4=2,5=0; req; chk zone 3=B; chk dmg 3=0; chk ctr 3:shield=1; to Main2; play 2 pay=10..=17",
            "zone 3=B; ctr 3:shield=0; zone 5=G1",
        ),
        (
            "umbra armor replaces lethal damage and APNAP chooses Aura on Kaya's Wrath",
            &[HYENA_UMBRA, KAYAS_WRATH],
            "0B Grizzly Bears; 1B Grizzly Bears; 0B Llanowar Elves; 0H Hyena Umbra*4; 0H Kaya's Wrath; 0B Plains*6; 0B Swamp*2; libs Forest*4",
            "play 3 t=0 pay=8; play 4 t=0 pay=9; play 5 t=1 pay=10; play 6 t=1 pay=11; play 7 pay=12..=15 prio; to_choice; chk reason=0:Replacement; pick 1; restore; to_choice; chk reason=1:Replacement; pick 0; settle",
            "zone 0=B; zone 1=B; attach 3=0; zone 4=G0; zone 5=G0; attach 6=1; zone 2=G0; life 0=41; life 1=40",
        ),
        (
            "Mossbridge Troll static regeneration saves until cant-be-regenerated",
            &[MOSSBRIDGE_TROLL, TERROR],
            "0B Mossbridge Troll; 0H Murder; 0H Terror; 0B Swamp*5; libs Forest*4",
            "play 1 t=0 pay=3..=5; chk zone 0=B; chk tap 0=y; play 2 t=0 pay=6,7",
            "zone 0=G0",
        ),
        // CR 611.2c: each creature there as it resolves has its own shield.
        (
            "Golgari Charm shields the creatures you control, not one that comes later",
            &[GOLGARI_CHARM, KAYAS_WRATH],
            "any; 0B Grizzly Bears*2; 1B Grizzly Bears; 0H Llanowar Elves; 0H Golgari Charm; 0H Kaya's Wrath; 0B Plains*2; 0B Swamp*3; 0B Forest*2; libs Forest*4",
            "cast 4; mode 2; pay 8,11; settle; play 3 pay=12; play 5 pay=6,7,9,10",
            "zone 0=B; tap 0=y; zone 1=B; zone 2=G1; zone 3=G0",
        ),
        // CR 614.17, 701.19c: the shield is there and can't be used.
        (
            "Incinerate stops the creature it damaged from regenerating",
            &[DRUDGE_SKELETONS, INCINERATE],
            "any; 1B Drudge Skeletons; 0H Incinerate; 0B Mountain*2; 1B Swamp; libs Forest*4",
            "pass; act 0; pay 4; pass 4; to_main 0; play 1 t=0 pay=2,3",
            "zone 0=G1",
        ),
        (
            "CR 608.2c: Gore Vassal's regeneration waits for the toughness left after its counter",
            &[record!("e4f44a37-1e66-4f60-9af2-1e67ba58445b")],
            "any; 0B Gore Vassal; 0B Grizzly Bears; 0H Lightning Bolt; 0B Mountain",
            "use 0 t=1; settle; restore; play 2 t=1 pay=3; settle",
            "zone 0=G0; zone 1=B; tap 1=y; pt 1=1/1",
        ),
        (
            "Engulfing Slagwurm's trigger destroys a blocker, which regenerates",
            &[DRUDGE_SKELETONS, ENGULFING_SLAGWURM],
            "any; 0B Engulfing Slagwurm; 1B Drudge Skeletons; 1B Swamp; libs Forest*4",
            "atk 0->1; blk 1->0; pass; act 1; pay 2; settle; to Main2",
            "zone 1=B; tap 1=y; dmg 0=0; life 0=41; life 1=40",
        ),
        (
            "Lim-Dûl's Cohort's trigger stops its blocker from regenerating",
            &[DRUDGE_SKELETONS, LIM_DULS_COHORT],
            "any; 0B Lim-Dûl's Cohort; 1B Drudge Skeletons; 1B Swamp; libs Forest*4",
            "atk 0->1; blk 1->0; pass; act 1; pay 2; settle; to Main2",
            "zone 1=G1",
        ),
        // CR 506.4: it deals no combat damage and is dealt none.
        (
            "Reconnaissance takes an attacker out of combat and untaps it",
            &[RECONNAISSANCE],
            "0B Reconnaissance; 0B Grizzly Bears*2; libs Forest*4",
            "atk 1->1,2->1; act 0; t 1; settle; to Main2",
            "tap 1=n; tap 2=y; life 1=38",
        ),
    ]);

    // Delighted Halfling: restricted mana protects legendary Isamaru, cannot pay nonlegendary Elves.
    let mut g = setup(
        &[DELIGHTED_HALFLING, COUNTERSPELL],
        "any; profile=r4-counter-regeneration; 0B Delighted Halfling; 0H Isamaru, Hound of Konda; 0H Llanowar Elves; 0B Forest; 1H Counterspell; 1B Island*2; libs Forest*4",
    );
    exec(&mut g, "mana 0; pick 1; col W; mana 3; restore");
    let mut nonleg = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut nonleg, "cast 2");
    let Shape::Pay { pool, .. } = nonleg.req().shape else {
        panic!("pay")
    };
    assert!(!pool.has_rules());
    exec(&mut g, "cast 1");
    g.finish_with_ruled_mana();
    exec(
        &mut g,
        "req; pass; cast 4; t s0; pay 5,6; pass 4; req; chk stack=1; recover",
    );
}
