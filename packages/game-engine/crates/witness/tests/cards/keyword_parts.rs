//! Keywords as a name with an amount, a cost or a quality, printed or given.
//! CR 113.10, 301.5a, 702.90, 702.93a, 702.164.
use mtg_witness::{record, run_cases};

const SYPHONER: &str = record!(witness_only "1b27303b-756e-45b9-956f-6bbbd83d31ab");
const COMMUNION: &str = record!(witness_only "ff58459a-0015-4012-86c0-580da4e02676");
const ASCENT: &str = record!(witness_only "ed9c488a-9d44-4d2d-bcf8-81352193b8c2");
const TAINTED: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const SINGER: &str = record!(witness_only "1c832491-6b78-49c6-baf2-63f17847f5f5");
const UNDYING_EVIL: &str = record!(witness_only "3ceaeb1b-8b25-453d-ac09-e466cfdd9c77");
const MABEL: &str = record!(witness_only "4b11e435-5888-4e3b-a255-db817392163f");
const WRAITH: &str = record!(witness_only "bd7867f4-4f58-49c2-9c24-a124dfdb506d");
const MINOTAUR: &str = record!(witness_only "3992369a-2158-4cf8-b7e5-be517b91c1f5");
const HEADLINER: &str = record!(witness_only "a8828c17-190b-4e64-a0f2-8d14c013d692");
const WEAVER: &str = record!(witness_only "2e7c3881-6fa6-4fd2-ae86-9e3a0fcecdbd");
const STRIKER: &str = record!(witness_only "b4ed24b2-ba4f-492d-8b8d-44a5b21e4b33");
const LEGIONS: &str = record!(witness_only "70b69803-1870-4441-954b-dba5b433fcb2");
const SLAUGHTER: &str = record!(witness_only "37de575d-15d4-42a2-a3d2-3855fb6ab110");
const SNOW_SWAMP: &str = record!(witness_only "d8239a86-7184-4005-ba1e-2dddcd756c47");
const RHYTHM: &str = record!(witness_only "acfa77fd-3610-4f12-9c3c-bd860ce91700");
const GOBLIN: &str = record!(witness_only "1003304f-af01-4235-af82-6ef901bd00bf");
const CARNAGE: &str = record!(witness_only "007161cb-a44b-4443-a53a-dfaacc6cfb86");
const WOOD_KIN: &str = record!(witness_only "3bc9649c-4350-4c6a-8441-dc76a5f833af");
const CACKLER: &str = record!(witness_only "763a2d27-52a8-43d9-b649-0f6c0cf87a07");
const MYCOLOTH: &str = record!(witness_only "d7fd16ce-282d-49cd-b2b4-0d25935e7a72");
const GORGER: &str = record!(witness_only "f2126eb9-892c-4788-95cc-6f3e59f0375d");
const BROODMOTHER: &str = record!(witness_only "a9a6c2ba-30ba-4e45-9ea0-ea9833342069");
const TWILIGHT: &str = record!(witness_only "ae0a1d9c-19cb-42ee-97c3-464e38e84615");
const EARTHCARVER: &str = record!(witness_only "387b12b1-d8f5-487b-972f-5303b23eed5a");
const GET_LOST: &str = record!(witness_only "522dd417-364b-44ab-8ca9-fb55db5f26a6");
const GARRISON: &str = record!(witness_only "84597236-2cfc-4654-b126-a8ee252f4d14");
const MORCANT: &str = record!(witness_only "dd27c5fa-4355-4e5c-8219-b74cfe209da0");
const MYR: &str = record!(witness_only "dfee20a6-7737-49a8-b1cb-0a4914ac0ad3");
const AIRBENDING: &str = record!(witness_only "e101b744-9175-4aa5-bf80-d6944359e538");

const ENGINEER: &str = record!(witness_only "2f920bf2-6a49-47c2-be3c-9787c377673b");
const TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");
const LOOT: &str = record!(witness_only "68c7e459-0932-4644-a3c0-9a1eae1db7a3");
const DOOMBOT: &str = record!(witness_only "f24efc60-fdac-4a5d-bcbc-784ec5ae6d96");
const USHER: &str = record!(witness_only "a6eb06dc-a62d-4fdb-b336-e304d8d68c92");

const NISHOBA: &str = record!(witness_only "66ae3349-ad37-47da-8ccc-3e1cdddb32a9");
const GALLOWBRAID: &str = record!(witness_only "4a4418fa-7574-4027-aa09-4ca789be15ba");
const RIDGEBACK: &str = record!(witness_only "34a160bc-5d7e-483c-b24c-ab30b7d313b0");
const PACKBEASTS: &str = record!(witness_only "cdd1a043-bd47-4197-be26-e2f7d3f1d209");
const OFFERING: &str = record!(witness_only "f5d32e5f-066b-42cf-8dd1-072a96275313");
const CRAGHORN: &str = record!(witness_only "597c390e-deeb-4452-aeda-7cf9312a8b01");
const COLONY: &str = record!(witness_only "20f3388f-0931-4a09-bcda-96deb01e1787");
const INFILTRATOR: &str = record!(witness_only "b2977807-5f46-424a-a6e9-14262f8a723a");
const VIRULENT: &str = record!(witness_only "767c896d-4ff6-4cd4-b3a4-80179e84e1cd");
const FRENZY: &str = record!(witness_only "d512d4ae-5db3-4fe5-8017-6a942004712d");

const VISAGE: &str = record!(witness_only "7cad43df-31c9-47b5-bc05-4a0f6544b396");
const BLADE: &str = record!(witness_only "883a4180-9ede-4249-a4b8-3a29c998fb63");
const BRICKS: &str = record!(witness_only "90e1bcef-53af-4c08-b713-bf10dfcbd577");

const TOXIC: &str = "any; unstarted; 0B Pestilent Syphoner; 0H Necrogen Communion; 0H Aspirant's Ascent; 0H Tainted Strike; 0B Swamp*3; 0B Island; libs Forest*3";

#[test]
fn given_amounts_and_names() {
    run_cases(&[
        (
            "CR 702.164b: printed, Aura and spell toxic add up beside the damage",
            &[SYPHONER, COMMUNION, ASCENT, TAINTED],
            TOXIC,
            "play 1 t=0 pay=4,5; play 2 t=0 pay=7; restore; atk 0->1; blk -; to Main2",
            "life 1=38; poison 1=4",
        ),
        (
            "CR 702.90b, 702.164c: infect's poison is the damage, toxic's its own",
            &[SYPHONER, COMMUNION, ASCENT, TAINTED],
            TOXIC,
            "play 1 t=0 pay=4,5; play 2 t=0 pay=7; play 3 t=0 pay=6; atk 0->1; blk -; to Main2",
            "life 1=40; poison 1=7",
        ),
        (
            "another creature with toxic, printed or given",
            &[SINGER, SYPHONER, ASCENT],
            "any; unstarted; 0B Slaughter Singer; 0B Pestilent Syphoner; 0B Grizzly Bears; 0B Colossal Dreadmaw; 0H Aspirant's Ascent; 0B Island; libs Forest*3",
            "play 4 t=2 pay=5; atk 0->1,1->1,2->1,3->1; settle_order; settle_stack",
            "pt 0=2/2; pt 1=2/2; pt 2=4/6; pt 3=6/6",
        ),
        (
            "CR 702.93a: a given undying returns the card once",
            &[UNDYING_EVIL],
            "any; 0B Grizzly Bears; 0H Undying Evil; 0H Murder*2; 0B Swamp*7; libs Forest*3",
            "play 1 t=0 pay=4; play 2 t=0 pay=5..=7; chk zone 0=B; chk ctr 0:+1=1; play 3 t=0 pay=8..=10",
            "zone 0=G0",
        ),
        (
            "a token's own equip and what it gives",
            &[MABEL],
            "any; 0H Mabel, Heir to Cragflame; 0B Grizzly Bears; 0B Mountain*3; 0B Plains*2; libs Forest*3",
            "play 0 pay=2,3,5; settle; use T0 t=1 pay=4,6; recover",
            "attach T0=1; pt 1=3/3; kw 1=haste,trample,vigilance",
        ),
    ]);
}

#[test]
fn any_cost_and_any_quality() {
    run_cases(&[
        (
            "CR 702.29a: cycling for life, then for hybrid mana",
            &[WRAITH, MINOTAUR],
            "any; 0H Street Wraith; 0H Deadshot Minotaur; 0B Forest; libs Island*9",
            "act 0; settle; chk life 0=38; chk hand 0=2; act 1; hyb G; pay 2; settle",
            "zone 0=G0; zone 1=G0; hand 0=2; life 0=38; tap 2=y",
        ),
        (
            "CR 702.30a: echo paid by discarding",
            &[HEADLINER],
            "0B Rakdos Headliner; 0H Island*2; libs Island*9",
            "atk -; to_choice; restore; pickc 1; settle",
            "zone 0=B; zone 1=G0; zone 2=H0",
        ),
        (
            "CR 702.11g: hexproof from blue stops an opponent's blue spell only",
            &[WEAVER],
            "any; 1B Sporeweb Weaver; 0B Grizzly Bears; 0H Unsummon; 0H Lightning Bolt; 0B Island; 0B Mountain; libs Island*9",
            "cast 2; chk no_offer=0; t 1; pay 4; settle; play 3 t=0 pay=5; settle",
            "zone 1=H0; dmg 0=3; life 1=41; tok 1=1",
        ),
        (
            "CR 702.129a: eternalize with a discard beside the mana",
            &[STRIKER],
            "any; 0G Sinuous Striker; 0H Forest*2; 0B Island*5; libs Island*9",
            "act 0.1; pay 3..=7; pickc 1; settle; restore",
            "zone 0=E; zone 1=G0; pt T0=4/4; col T0=B",
        ),
        (
            "CR 702.14c: snow swampwalk needs one land that is both",
            &[LEGIONS, SNOW_SWAMP],
            "any; 0B Legions of Lim-Dûl; 1B Swamp; 1B Grizzly Bears; libs Island*9",
            "atk 0->1; blk 2->0",
            "blocks 2=0",
        ),
        (
            "CR 702.14c: and then can't be blocked",
            &[LEGIONS, SNOW_SWAMP],
            "any; 0B Legions of Lim-Dûl; 1B Snow-Covered Swamp; 1B Grizzly Bears; libs Island*9",
            "atk 0->1; refuse 2->0; to Main2",
            "life 1=38",
        ),
        (
            "CR 702.27a: buyback for life",
            &[SLAUGHTER],
            "any; 0H Slaughter; 0B Swamp*4; 1B Grizzly Bears; libs Island*9",
            "cast 0; add_cost buyback; t 5; pay 1..=4; settle",
            "zone 0=H0; zone 5=G1; life 0=36",
        ),
    ]);
}

#[test]
fn entering_with_a_choice() {
    run_cases(&[
        (
            "CR 702.136a-b, 614.12: riot printed and given is two choices",
            &[RHYTHM, GOBLIN],
            "any; 0B Rhythm of the Wild; 0H Zhur-Taa Goblin; 0B Mountain; 0B Forest; libs Forest*3",
            "play 1 pay=2,3 prio; to_choice; restore; opt y; opt n; settle",
            "pt 1=3/3; kw 1=haste,riot",
        ),
        (
            "CR 702.136a: haste with no end, and a creature already here gets nothing",
            &[RHYTHM],
            "any; 0B Rhythm of the Wild; 0B Llanowar Elves; 0H Grizzly Bears; 0B Forest*2; libs Forest*9",
            "play 2 pay=3,4 prio; to_choice; opt n; settle; restore; atk 2->1; to_turn 0",
            "pt 2=2/2; has_kw 2=haste; no_kw 1=haste; life 1=38",
        ),
        (
            "CR 702.54a-b: bloodthirst after three damage",
            &[CARNAGE, WOOD_KIN],
            "any; 0H Lightning Bolt; 0H Carnage Wurm; 0H Petrified Wood-Kin; 0B Mountain; 0B Forest*14; libs Forest*3",
            "play 0 t=p1 pay=3; play 1 pay=4..=10; play 2 pay=11..=17; settle",
            "ctr 1:+1=3; ctr 2:+1=3; pt 1=9/9",
        ),
        (
            "CR 702.98a: unleash with its counter can't block, without it can",
            &[CACKLER],
            "any; 0H Rakdos Cackler*2; 1B Grizzly Bears; 0B Swamp*2; libs Forest*9",
            "cast 0; hyb B; pay 3; to_choice; opt y; settle; cast 1; hyb B; pay 4; to_choice; opt n; settle; to_turn 1; atk 2->0; refuse 0->2; blk 1->2; to Main2",
            "pt 0=2/2; zone 1=G0",
        ),
        (
            "CR 614.13a, 702.82a: two devourers at once can't share a creature",
            &[MYCOLOTH, GORGER, TWILIGHT],
            "any; 0G Mycoloth; 0G Gorger Wurm; 0B Grizzly Bears*2; 0H Twilight's Call; 0B Swamp*6; libs Forest*3",
            "play 4 pay=5..=10 prio; to_choice; chk offer_objs=2,3; restore; pickc 2; to_choice; chk offer_objs=3; pickc 3; settle",
            "ctr 0:+1=2; ctr 1:+1=1; zone 2=G0; zone 3=G0",
        ),
        (
            "CR 111.3, 702.82a: a token's own devour, and giving nothing",
            &[BROODMOTHER],
            "0B Dragon Broodmother; 0B Grizzly Bears; libs Forest*9",
            "to_choice; pickc 1; settle_stack; to_choice; chk offer_objs=T0,0; pickc -; settle_stack",
            "zone 1=G0; ctr T0:+1=2; pt T1=1/1; kw T1=devour,flying",
        ),
    ]);
}

#[test]
fn keyword_actions() {
    run_cases(&[
        (
            "CR 701.46a: adapt in response to adapt, the first to resolve is the only one",
            &[MYR],
            "any; 0B Knighted Myr; 0B Plains*6; libs Forest*3",
            "use 0 pay=1..=3 prio; use 0 pay=4..=6 prio; settle",
            "ctr 0:+1=1; pt 0=3/3",
        ),
        (
            "CR 701.65a: the owner may cast the airbent card for {2}, nobody else",
            &[AIRBENDING],
            "any; 0H Airbending Lesson; 0B Plains*5; 1B Colossal Dreadmaw; 1B Island*2; libs Forest*9",
            "play 0 t=6 pay=1..=3; chk zone 6=E; chk can_cast 6=0; to_main 1; play 6 pay=7,8",
            "zone 6=B; hand 0=1",
        ),
        (
            "CR 701.68a: each opponent blights a creature they control",
            &[MORCANT],
            "any; 0H High Perfect Morcant; 0B Swamp*2; 0B Forest*2; 1B Colossal Dreadmaw; 1B Grizzly Bears; libs Forest*3",
            "play 0 pay=1..=4 prio; to_choice; chk offer_objs=5,6; pickc 5; settle",
            "pt 5=5/5; pt 6=2/2",
        ),
        (
            "CR 701.63a: endure without counters is a Spirit that big",
            &[EARTHCARVER],
            "any; 0H Dusyut Earthcarver; 0B Forest*6; libs Forest*3",
            "play 0 pay=1..=6 prio; to_choice; opt n; settle",
            "pt 0=4/4; pt T0=3/3; col T0=W",
        ),
        (
            "CR 701.70a: recruit makes a Soldier only for a nonland card",
            &[GARRISON],
            "any; 0H Esgaroth Garrison*2; 0H Murder; 0H Forest; 0B Plains*10; libs Forest*3",
            "play 0 pay=4..=8 prio; to_choice; pickc 2; settle; chk pt T0=1/1; play 1 pay=9..=13 prio; to_choice; pickc 3; settle",
            "pt 0=3/5; pt 1=3/5",
        ),
        (
            "CR 111.10s: a Map token's explore",
            &[GET_LOST],
            "any; 0H Get Lost; 0B Grizzly Bears*2; 0B Forest*2; 0B Plains*2; libs Colossal Dreadmaw*3",
            "play 0 t=1 pay=3,5; act T0; t 2; pay 4; to_choice; opt y; settle",
            "zone 1=G0; ctr 2:+1=1; hand 0=0",
        ),
    ]);
}

#[test]
fn labelled_abilities() {
    run_cases(&[
        (
            "CR 702.177a, 602.5b: exhaust stays used after a turn and a new controller",
            &[ENGINEER, TREASON],
            "any; 0B Skystreak Engineer; 0B Island*5; 1H Act of Treason; 1B Mountain*3; 1B Island*5; libs Forest*3",
            "use 0 pay=1..=5 prio; settle; chk can_act 0=0; restore; to_main 1; play 6 t=0 pay=7..=9; settle; restore",
            "ctrl 0=1; ctr 0:+1=2; can_act 0=0",
        ),
        (
            "CR 605.1a: an exhaust mana ability is used up alone",
            &[LOOT],
            "any; 0B Loot, the Pathfinder; 0B Forest; 0B Island; 0B Mountain; libs Forest*9",
            "mana 0; pay 1; col U; req; chk mana 0=U:3; chk limited 0=ready,ready,used; to_turn 1; to_main 0; restore; chk can_mana 0=0; use 0.0 pay=2 prio; settle",
            "hand 0=4",
        ),
        (
            "CR 702.193b: power-up costs the mana cost less on the turn it entered",
            &[DOOMBOT],
            "any; 0B Aerial Doombot; 0H Aerial Doombot; 0B Island*6; libs Forest*3",
            "play 1 pay=2 prio; settle; act 0; req; chk cost=5+U; cancel; act 1; req; chk cost=5; pay 3..=7; settle",
            "ctr 1:+1=3; can_act 1=0",
        ),
        (
            "CR 702.142a: boast only after attacking, once a turn",
            &[USHER],
            "any; unstarted; 0B Usher of the Fallen; 0B Plains*4; libs Forest*9",
            "chk can_act 0=0; atk 0->1; to Main2; use 0 pay=1,2 prio; settle; chk can_act 0=0; to_turn 1; to_main 0",
            "tok 0=1; can_act 0=0; limited 0=-",
        ),
    ]);
}

#[test]
fn upkeep_and_combat_keywords() {
    run_cases(&[
        (
            "CR 702.24a: each age counter's cost is its own choice, all or none",
            &[NISHOBA],
            "any; 0B Arctic Nishoba; 0B Forest*2; 0B Plains; libs Forest*9",
            "to_turn 1; to_choice; hyb G; pay 1; settle; to_turn 1; to_choice; hyb G; restore; hyb W; pay 2,3; settle; chk ctr 0:age=2; to_turn 1; to_choice; hyb G; hyb W; opt n; settle",
            "zone 0=G0; life 0=46",
        ),
        (
            "CR 702.24a, 702.32a: life twice for two counters; no counter left to remove",
            &[GALLOWBRAID, RIDGEBACK],
            "any; 0B Gallowbraid; 0H Skyshroud Ridgeback; 0B Forest; libs Forest*9",
            "play 1 pay=2 prio; settle; to_turn 1; to_choice; opt y; settle; chk life 0=39; to_turn 1; to_choice; opt y; settle; chk life 0=37; chk zone 1=B; chk ctr 1:fade=0; to_turn 1; to_choice; opt n; settle",
            "zone 0=G0; zone 1=G0",
        ),
        (
            "CR 702.181a, 701.21a: only the Warriors you still control are sacrificed",
            &[PACKBEASTS, OFFERING],
            "any; unstarted; 0B Dalkovan Packbeasts; 0H Harmless Offering; 0B Mountain*3; libs Forest*9",
            "atk 0->1; to_choice; pickp 1; to_choice; pickp 1; to_choice; pickp 2; to Main2; chk life 1=38; chk life 2=39; chk tok 0=3; play 1 t=p1,T0 pay=2,3,4 prio; settle; to_turn 1",
            "tok 0=0; tok 1=1",
        ),
        (
            "CR 702.39a: the provoked creature untaps and has to block",
            &[CRAGHORN],
            "any; unstarted; 0B Crested Craghorn; 1B Grizzly Bears; libs Forest*9",
            "atk 0->1; to_choice; t 1; to_choice; opt y; refuse -; blk 1->0; to Main2",
            "life 1=40; zone 1=G1",
        ),
        (
            "CR 702.191a: more mana than its power or toughness, both times",
            &[COLONY],
            "any; 0B Cuboid Colony; 0H Grizzly Bears*2; 0B Forest*4; libs Forest*9",
            "play 1 pay=3,4 prio; settle; chk pt 0=2/2; play 2 pay=5,6 prio; settle",
            "ctr 0:+1=1",
        ),
        (
            "CR 702.68a, 702.70a, 702.115a: unblocked bonus, poison and exile",
            &[INFILTRATOR, VIRULENT, FRENZY],
            "any; unstarted; 0B Benthic Infiltrator; 0B Virulent Sliver; 0B Frenzy Sliver; libs Forest*9",
            "atk 0->1,1->1,2->1; blk -; to Main2",
            "life 1=35; poison 1=2; exile=1",
        ),
    ]);
}

#[test]
fn craft() {
    run_cases(&[
        (
            "CR 702.167a-b: one creature you control and one creature card in your graveyard",
            &[VISAGE],
            "any; 0B Visage of Dread; 0B Grizzly Bears; 0G Grizzly Bears; 1B Grizzly Bears; 0G Swamp; 0B Swamp*6; libs Forest*9",
            "act 0.0; pay 5,6,7,8,9,10; pickc 1,2; restore; to_choice; opt n; settle",
            "zone 0=B; zone 1=E; zone 2=E; zone 3=B; pt 0=5/4",
        ),
        (
            "CR 111.7, 702.167a: a token is exiled for it as well, but never the permanent itself",
            &[BRICKS],
            "any; 0B Clay-Fired Bricks*2; 0G Clay-Fired Bricks; 0B Plains*14; libs Forest*9",
            "act 0.0; pay 3,4,5,6,7,8,9; pickc 2; settle; chk tok 0=2; act 1.0; pay 10,11,12,13,14,15,16; pick 1; restore; settle",
            "zone 0=B; zone 1=B; zone 2=E; tok 0=3",
        ),
        (
            "CR 110.2a: it returns under its owner's control",
            &[BLADE, OFFERING],
            "any; 0B Tithing Blade; 0H Harmless Offering; 0B Mountain*3; 1B Grizzly Bears; 1B Swamp*5; libs Forest*9",
            "play 1 t=p1,0 pay=2,3,4 prio; settle; to_main 1; act 0.0; pay 6,7,8,9,10; pickc 5; settle; chk zone 0=B; to_turn 0; to Draw",
            "life 0=41; life 1=39",
        ),
    ]);
}

#[test]
fn champion_backup_recover_and_earthbend() {
    const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
    const ELVES: &str = record!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
    const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
    const PACKMASTER: &str = record!(witness_only "d4d27fef-e86b-4dd3-a15e-a0db8d0725ee");
    const HARVEST: &str = record!(witness_only "231ca538-b277-4c12-979f-57640a0e87f0");
    const SKIFF: &str = record!(witness_only "112aaaf0-3301-4f79-9640-d36c75a0fb30");
    const GROWTH: &str = record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24");
    const GROUND: &str = record!(witness_only "8609ed1a-f202-483e-9299-408ef6e84ad6");
    run_cases(&[
        (
            "CR 603.7e: the controller of the delayed trigger cannot sacrifice a stolen attacker",
            &[
                record!(witness_only "f1354b1b-896c-4492-b0c0-3dd07c6d3917"),
                record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c"),
            ],
            "any; 0B Gisa, Glorious Resurrector; 1B Grizzly Bears; 0H Murder; 0B Swamp*3; 1H Act of Aggression; 1B Mountain*5; libs Forest*12",
            "play 2 t=1 pay=3..=5; to_turn 1; to_main 0; to_turn 1; to_main 0; atk 1->1; settle; pass; cast 6; hyb R,R; t 1; pay 7..=11; settle; to Main2",
            "zone 1=B; ctrl 1=1",
        ),
        (
            "CR 607.2q: only the instant delved for this spell can return",
            &[
                record!(witness_only "a3f3a5b5-b931-4961-828c-501a33e5a0a0"),
                MURDER,
            ],
            "any; 0H Ethereal Forager; 0B Island*2; 0G Murder; 0G Forest*3; libs Island*8",
            "cast 0; reserve 3,4,5,6; mana 1; mana 2; finish; restore; settle; to_turn 1; to_main 0; atk 0->1; to_choice; pickc 3; settle",
            "zone 3=H0; exile=3",
        ),
        (
            "CR 607.2b: the creature exiled instead of dying returns with decayed",
            &[
                record!(witness_only "f1354b1b-896c-4492-b0c0-3dd07c6d3917"),
                BEARS,
                MURDER,
            ],
            "any; 0B Gisa, Glorious Resurrector; 1B Grizzly Bears; 0H Murder; 0B Swamp*3; libs Island*8",
            "play 2 t=1 pay=3..=5; chk zone 1=E; restore; to_turn 1; to_main 0; chk ctrl 1=0; to_turn 1; to_main 0; atk 1->1; blk -; to Main2",
            "zone 1=G1",
        ),
        (
            "CR 607.1: the player affected on entry gains the life on departure",
            &[
                record!(witness_only "693ddb18-00d2-4784-90a0-701a64195034"),
                MURDER,
            ],
            "any; 0H Laquatus's Champion; 0H Murder; 0B Swamp*9; libs Island*8",
            "play 0 pay=2..=7 prio; to_choice; t p1; settle; chk life 1=34; restore; play 1 t=0 pay=8..=10; settle",
            "life 1=40; life 0=40",
        ),
        (
            "CR 701.66a: the artifact stays a land when the original effect ends",
            &[
                record!(witness_only "fbfef028-b10c-4ade-9503-d9af5b0c211b"),
                record!("6ad8011d-3471-4369-9d68-b264cc027487"),
                MURDER,
            ],
            "any; 0B Toph, the First Metalbender; 0B Sol Ring; 0H Murder; 0B Swamp*3; libs Forest*8",
            "to_choice; t 1; settle; chk pt 1=2/2; play 2 t=0 pay=3..=5; settle",
            "zone 0=G0; has_type 1=Land",
        ),
        (
            "CR 702.184a: station measures power on resolution",
            &[SKIFF, BEARS, GROWTH],
            "any; 0B Rescue Skiff; 0B Grizzly Bears; 0H Giant Growth; 0B Forest; libs Forest*8",
            "act 0; pickc 1; play 2 t=1 pay=3; settle",
            "ctr 0:charge=5",
        ),
        (
            "CR 608.2h: station remembers the pumped creature as it left",
            &[SKIFF, BEARS, GROWTH, MURDER],
            "any; 0B Rescue Skiff; 0B Grizzly Bears; 0H Giant Growth; 0B Forest; 0H Murder; 0B Swamp*3; libs Forest*8",
            "act 0; pickc 1; play 2 t=1 pay=3 prio; pass 4; req; chk pt 1=5/5; play 4 t=1 pay=5..=7 prio; pass 4; req; chk zone 1=G0; restore; settle",
            "ctr 0:charge=5",
        ),
        (
            "CR 702.26b,k: when the owner leaves, station still reads the creature as it phased out",
            &[
                SKIFF,
                BEARS,
                record!("e3886fe8-9b76-4613-8891-4ec74657c087"),
                record!("504d5c29-7c37-4c31-8549-2a49eeef74c8"),
                record!("9d08af23-9f4a-4097-9abc-3b17475ab744"),
            ],
            "any; 0B Rescue Skiff; 1B Grizzly Bears; 0B Glorious Anthem; 0H Reality Ripple; 0B Island*2; 0H Act of Treason; 0B Mountain*3; libs Forest*8",
            "play 6 t=1 pay=7..=9; chk pt 1=3/3; act 0; pickc 1; play 3 t=1 pay=4,5 prio; pass 4; req; chk phased 1=y; concede 1; recover; settle",
            "ctr 0:charge=3",
        ),
        (
            "CR 702.72a: another Elf is exiled until the champion leaves",
            &[PACKMASTER, ELVES, BEARS, MURDER],
            "any; 0H Wren's Run Packmaster; 0B Llanowar Elves; 0B Grizzly Bears; 0H Murder; 0B Swamp*3; 0B Forest*4; libs Forest*9",
            "play 0 pay=7,8,9,10 prio; choice; chk offer_objs=1; restore; pickc 1; settle; chk zone 1=E; chk zone 0=B; play 3 t=0 pay=4,5,6; settle; recover",
            "zone 0=G0; zone 1=B; ctrl 1=0",
        ),
        (
            "CR 702.72a: the champion is sacrificed if no Elf is exiled",
            &[PACKMASTER, ELVES],
            "any; 0H Wren's Run Packmaster*2; 0B Llanowar Elves; 0B Forest*8; libs Forest*9",
            "play 0 pay=3..=6 prio; choice; pickc -; settle",
            "zone 0=G0; zone 2=B",
        ),
        (
            "CR 702.165a: another creature also gains what is printed below, until end of turn",
            &[
                record!(witness_only "93107139-b743-4d62-b0ac-9997202e0562"),
                BEARS,
            ],
            "any; 0H Scorn-Blade Berserker; 0B Grizzly Bears; 0B Swamp*2; 0B Mountain; libs Forest*9",
            "play 0 pay=2 prio; choice; t 1; settle; restore; chk pt 1=3/3; act_grant 1; pay 3; settle",
            "zone 1=G0; zone 0=B; hand 0=1",
        ),
        (
            "CR 702.59a: a creature's death returns the card if the cost is paid",
            &[HARVEST, BEARS, MURDER],
            "any; 0G Grim Harvest; 0B Grizzly Bears; 0H Murder; 0B Swamp*6; libs Forest*9",
            "play 2 t=1 pay=3,4,5 prio; choice; restore; opt y; pay 6,7,8; settle; recover",
            "zone 0=H0; zone 1=G0",
        ),
        (
            "CR 702.59a: otherwise the card is exiled",
            &[HARVEST, BEARS, MURDER],
            "any; 0G Grim Harvest; 0B Grizzly Bears; 0H Murder; 0B Swamp*6; libs Forest*9",
            "play 2 t=1 pay=3,4,5 prio; choice; opt n; settle",
            "zone 0=E",
        ),
        (
            "CR 701.66a: the land stays one, and comes back tapped when it dies",
            &[GROUND, MURDER],
            "any; 0H Solid Ground; 0H Murder; 0B Swamp*3; 0B Forest*4; libs Forest*9",
            "play 0 pay=5..=8 prio; choice; t 6; settle; chk pt 6=4/4; chk has_kw 6=haste; chk has_type 6=Land; restore; play 1 t=6 pay=2,3,4; settle; recover",
            "zone 6=B; tap 6=y; no_pt 6=y; ctr 6:+1=0",
        ),
    ]);
}

/// CR 111.10j-r, 303.7a: Role tokens.
#[test]
fn roles_are_created_attached_and_the_newest_stays() {
    const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
    const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
    const CUT_IN: &str = record!(witness_only "9b205900-ec39-455e-900b-615ece08a07f");
    run_cases(&[
        (
            "CR 603.12, 701.14a: the enchanted creature fights",
            &[
                record!(witness_only "64b41b54-ca22-41df-8bd3-dc4f7832fbb7"),
                BEARS,
            ],
            "any; 0H Curse of the Werefox; 0B Grizzly Bears; 1B Grizzly Bears; 0B Forest*3; libs Forest*8",
            "play 0 t=1 pay=3..=5 prio; to_choice; t 2; settle",
            "pt 1=3/3; zone 2=G1; dmg 1=2",
        ),
        (
            "CR 303.7a, 704.5z: your next Role on a creature puts the last one into the graveyard",
            &[
                record!(witness_only "00807825-88e5-4b88-8527-a49f553a91be"),
                CUT_IN,
                BEARS,
            ],
            "any; 0H Witch's Mark; 0H Cut In; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*6; libs Forest*9",
            "play 0 t=2 pay=4,5 prio; choice; opt n; settle; chk pt 2=3/3; chk attach T0=2; play 1 t=3,2 pay=6,7,8,9; settle; recover; chk zone 3=G1; chk life 1=39; chk pt 2=2/2; to DeclareAttackers; atk 2->1; settle",
            "pt 2=3/3; tok 0=1; life 0=40",
        ),
        (
            "CR 303.4i: no Role is created for a creature that is gone",
            &[CUT_IN, BEARS, MURDER],
            "any; 0H Cut In; 0H Murder; 0B Grizzly Bears; 1B Grizzly Bears; 0B Mountain*4; 0B Swamp*3; libs Forest*9",
            "play 0 t=3,2 pay=4..=7 prio; play 1 t=2 pay=8,9,10; settle",
            "zone 2=G0; zone 3=G1; tok 0=0",
        ),
        (
            "CR 608.2f: one Role for each creature",
            &[
                record!(witness_only "0a0a051c-59ed-4286-b842-a34da7ef15d5"),
                BEARS,
            ],
            "any; 0H Asinine Antics; 0B Grizzly Bears; 1B Grizzly Bears; 2B Grizzly Bears; 0B Island*4; libs Forest*9",
            "play 0 pay=4..=7; settle; recover",
            "pt 1=2/2; pt 2=1/1; pt 3=1/1; tok 0:Cursed=2; ctrl T0=0",
        ),
    ]);
}

/// CR 122.6, 122.8, 603.2c: counters handed on, and changes a trigger watches.
#[test]
fn counters_are_handed_on_and_their_changes_are_watched() {
    run_cases(&[
        (
            "CR 122.8: a dead creature's counters of every kind go on another",
            &[
                record!(witness_only "37fd3a9d-74fe-4180-805a-b865e7228a77"),
                record!("04da8c46-9703-47f2-974b-c144464ec380"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
                record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
            ],
            "any; 0H Star Pupil; 0H Spontaneous Flight; 0H Murder; 0B Grizzly Bears; 0B Plains*4; 0B Swamp*3; libs Forest*9",
            "play 0 pay=4; settle; play 1 t=0 pay=5,6,7; settle; play 2 t=0 pay=8,9,10 prio; choice; t 3; settle; recover",
            "zone 0=G0; ctr 3:+1=1; ctr 3:kw:flying=1; pt 3=3/3; has_kw 3=flying",
        ),
        (
            "CR 603.2c: one or more Heroes at once make one Wall, and only your own placing counts",
            &[
                record!(witness_only "e9d20b6d-fa4f-473b-9866-230fd92a1319"),
                record!(witness_only "b0ed9fbe-324d-467a-a326-c6f85a4c688a"),
                record!("f334087a-deda-4e9e-ab58-68f7e226d7ce"),
                record!("0bf4c01d-3cb0-47be-b84a-6a399bc2d3fc"),
                record!("650bf82e-7f83-470c-bf4a-34281bfe9341"),
            ],
            "any; 0B Invisible Woman, Sue Storm; 0B Ant-Man, Colony Commander; 0B Ant-Man, Elusive Avenger; 0H Titania's Boon; 1H Battlegrowth; 0B Forest*4; 1B Forest; libs Forest*9",
            "pass; play 4 t=2 pay=9; settle; chk ctr 2:+1=1; chk tok 0=0; play 3 pay=5..=8 prio; choice; order 0,1; choice; restore; opt y; settle; recover",
            "ctr 1:+1=1; ctr 2:+1=2; tok 0:Wall Token=1; tok 0:Insect Token=1",
        ),
        (
            "CR 120.3c, 603.2c: damage removes that many loyalty counters",
            &[
                record!(witness_only "2867d539-6a63-4fae-aae2-a7fdd4dd9f28"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 0B Chandra, Fire Artisan; 1H Lightning Bolt; 1B Mountain; libs Forest*9",
            "pass; play 1 t=0 pay=2 prio; choice; restore; t p2; settle; recover",
            "ctr 0:loyalty=1; life 2=37",
        ),
        (
            "CR 608.2d: only creatures with such a counter are picked, and one alone is no offer",
            &[
                record!(witness_only "618a2272-62e0-4d0e-834d-7b81719eba12"),
                record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
                record!("650bf82e-7f83-470c-bf4a-34281bfe9341"),
            ],
            "any; 0B Dyadrine, Synthesis Amalgam; 0B Grizzly Bears*3; 0H Battlegrowth*3; 0B Forest*3; libs Forest*9",
            "play 4 t=1 pay=7; settle; play 5 t=2 pay=8; settle; to DeclareAttackers; atk 3->1; choice; opt y; settle; chk ctr 1:+1=0; chk ctr 2:+1=0; chk tok 0:Robot Token=1; to_main 0; play 6 t=1 pay=9; settle; to DeclareAttackers; atk 3->1; settle; recover",
            "ctr 1:+1=1; ctr 2:+1=0; tok 0:Robot Token=1",
        ),
    ]);
}
