//! CR 608.2c, 702.1c, 707.2: a sentence's parts each keep their own test, and
//! a copy keeps every printed exception, played through.
use mtg_witness::{record, run_cases};

const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");

const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");

#[test]
fn each_part_keeps_its_own_test() {
    run_cases(&[
        (
            "CR 608.2c: the denied test puts a counter once and draws the next time",
            &[
                record!(witness_only "c9db8f36-2c72-403e-b2b7-7cdfba5feaa4"),
                BEARS,
            ],
            "any; 0B Marcus, Mutant Mayor; 0B Grizzly Bears; libs Forest*8",
            "atk 1->1; blk -; to PostcombatMain; settle; chk ctr 1:+1=1; chk hand 0=0; to_turn 1; to_turn 0; atk 1->1; blk -; to PostcombatMain; settle; recover",
            "ctr 1:+1=1; hand 0=2",
        ),
        (
            "CR 702.1c, 702.11d: the same is true for each keyword, hexproof with its own quality",
            &[
                record!(witness_only "bad76170-c773-4be5-9457-20dc9f745cb4"),
                record!(witness_only "2e7c3881-6fa6-4fd2-ae86-9e3a0fcecdbd"),
                BEARS,
            ],
            "any; 0B Odric, Lunarch Marshal; 0B Sporeweb Weaver; 0B Grizzly Bears; libs Forest*8",
            "to BeginCombat; settle; recover",
            "kw 2=reach,hexproof from",
        ),
        (
            "CR 611.3a: one stated time governs both halves of a static",
            &[
                record!(witness_only "a0292e0b-7bb3-46d3-a29f-b54bce5b20f0"),
                BEARS,
            ],
            "any; 0B Hunter's Blowgun; 0B Grizzly Bears; 0B Forest*2; libs Forest*8",
            "act 0; t 1; pay 2,3; settle; chk kw 1=deathtouch; next_turn; recover",
            "kw 1=reach",
        ),
        (
            "CR 605.1a: an artifact with a mana ability is no legal target",
            &[
                record!(witness_only "d9ee7916-2c9d-4489-8dd8-86929b09c6ea"),
                record!("6ad8011d-3471-4369-9d68-b264cc027487"),
                ORNITHOPTER,
            ],
            "any; 0H Midnight Arsonist; 1B Sol Ring; 1B Ornithopter; 0B Mountain*4; libs Forest*8",
            "cast 0; pay 3..=6; to_choice; chk offer_count=1; t 2; settle; recover",
            "zone 1=B; zone 2=G1",
        ),
    ]);
}

#[test]
fn a_copy_keeps_its_exceptions() {
    run_cases(&[
        (
            "CR 707.9a, 707.9b: a renamed copy keeps its name, its keyword and the ability that made it",
            &[
                record!(witness_only "8027a610-613e-4640-9840-c8778694f312"),
                BOLT,
                BEARS,
                ORNITHOPTER,
            ],
            "any; 0B Lazav, Dimir Mastermind; 0H Lightning Bolt*2; 1B Grizzly Bears; 1B Ornithopter; 0B Mountain*2; libs Forest*8",
            "cast 1; t 3; pay 5; to_choice; opt y; settle; chk pt 0=2/2; chk kw 0=hexproof; restore; cast 2; t 4; pay 6; to_choice; opt y; settle; recover",
            "pt 0=0/2; kw 0=flying,hexproof",
        ),
        (
            "CR 400.7e, 707.2: a copy of a card that has left the graveyard has the values it had there",
            &[
                record!(witness_only "8027a610-613e-4640-9840-c8778694f312"),
                record!(witness_only "d9dfdbbb-75b3-43d3-8ed6-371cb98a0124"),
                record!("42226b87-0746-4ebf-9fd0-108d508462af"),
                BEARS,
            ],
            "any; 0B Lazav, Dimir Mastermind; 1H Makeshift Mannequin; 1B Clone; 0B Grizzly Bears; 1B Swamp*4; libs Forest*8",
            "pass 1; cast 1; t 2; pay 4..=7; to_choice; pickc 3; restore; to_choice; opt y; settle; recover",
            "zone 0=G0; zone 2=B; pt 2=2/2",
        ),
        (
            "CR 707.9a: a token copy's quoted trigger works from the token",
            &[
                record!(witness_only "112f2b3f-32e7-40b1-b80e-0b99184a840c"),
                BEARS,
            ],
            "any; 0H Electroduplicate; 0B Grizzly Bears; 0B Mountain*3; libs Forest*8",
            "cast 0; t 1; pay 2..=4; settle; chk tok 0:Grizzly Bears=1; restore; to End; settle; recover",
            "tok 0:Grizzly Bears=0; zone 1=B",
        ),
        (
            "CR 701.40a, 707.9a: the trigger a copy of a face-down creature gains is its own",
            &[
                record!(witness_only "112f2b3f-32e7-40b1-b80e-0b99184a840c"),
                record!("c15c13d2-8db9-4801-a1f0-f087f2551c92"),
                BEARS,
            ],
            "any; 0B Scroll of Fate; 0H Grizzly Bears; 0H Electroduplicate; 0B Mountain*3; libs Forest*8",
            "act 0; to_choice; pickc 1; settle; cast 2; t 1; pay 3..=5; settle; chk pt T0=2/2; chk written T0=At the beginning of the end step, sacrifice this token.; restore; to End; settle; recover",
            "tok 0=0; face_down 1=y",
        ),
        (
            "CR 707.3, 707.9a: a copy of that copy has the exceptions too, and shows them",
            &[
                record!(witness_only "112f2b3f-32e7-40b1-b80e-0b99184a840c"),
                record!("211868ca-662b-4054-bf50-c9e16bb58c49"),
                record!("42226b87-0746-4ebf-9fd0-108d508462af"),
                BEARS,
            ],
            "any; 0H Electroduplicate; 0B Grizzly Bears; 0B Mountain*3; 0H Wake the Reflections; 0B Plains; 0H Clone; 0B Island*4; libs Forest*8",
            "cast 0; t 1; pay 2..=4; settle; cast 5; pay 6; settle; chk tok 0:Grizzly Bears=2; chk written T-1=At the beginning of the end step, sacrifice this token.; cast 7; pay 8..=11; to_choice; pickc T-1; settle; chk written 7=At the beginning of the end step, sacrifice this token.; to End; settle; recover",
            "tok 0:Grizzly Bears=0; zone 1=B",
        ),
        (
            "CR 707.10f: a copied permanent spell resolves as a token with the copy's exceptions",
            &[
                record!(witness_only "1c9f2b6e-a0eb-493e-8c43-3a14f6d95a53"),
                ORNITHOPTER,
            ],
            "any; 0B Donal, Herald of Wings; 0H Ornithopter; libs Forest*8",
            "cast 1; to_choice; opt y; settle; recover",
            "tok 0:Ornithopter=1; pt 1=0/2; pt T-1=1/1",
        ),
        (
            "CR 107.3m, 707.9e: the announced X counts the counters a copy enters with",
            &[
                record!(witness_only "7c35f3fd-c64e-4944-a4d5-37ce916d23c3"),
                BEARS,
            ],
            "any; 0H Altered Ego; 1B Grizzly Bears; 0B Forest*4; 0B Island*3; libs Forest*8",
            "cast 0; x 3; pay 2..=8; to_choice; pickc 1; settle; recover",
            "ctr 0:+1=3; pt 0=5/5",
        ),
    ]);
}

#[test]
fn an_instead_replaces_only_what_it_names() {
    run_cases(&[
        (
            "CR 614.15: the replaced step stays inside the payment that allows it",
            &[
                record!(witness_only "b11c250c-f191-4c52-ba02-a9176f163447"),
                record!(witness_only "c071be90-0531-40cc-af46-0cbe80c4ddd4"),
                BEARS,
            ],
            "any; 0B Emiel the Blessed; 0H Pearled Unicorn*2; 0H Grizzly Bears; 0B Plains*8; 0B Forest*3; libs Forest*8",
            "cast 1; pay 4..=6; to_choice; hyb W; pay 7; settle; chk ctr 1:+1=2; cast 2; pay 8..=10; to_choice; opt n; settle; chk ctr 2:+1=0; cast 3; pay 12,13; to_choice; hyb W; pay 11; settle; recover",
            "ctr 1:+1=2; ctr 3:+1=1",
        ),
        (
            "CR 608.2c, 608.2e: what every opponent does is one action inside either half",
            &[
                record!(witness_only "96480e86-70a8-401d-abf8-a7d509311b73"),
                BEARS,
                ORNITHOPTER,
            ],
            "any; 0H Extract a Confession; 1B Grizzly Bears; 1B Ornithopter; 0B Swamp*2; libs Forest*8",
            "cast 0; pay 3,4; to_choice; pickc 2; settle; recover",
            "zone 1=B; zone 2=G1",
        ),
    ]);
}

#[test]
fn a_declined_instead_still_offers_the_first() {
    run_cases(&[(
        "CR 608.2c-d, 614.15",
        &[
            record!(witness_only "473da1b6-232b-4428-a66d-30262246b47a"),
            BEARS,
        ],
        "any; 0B Emeria Shepherd; 0H Plains; 0G Grizzly Bears; libs Forest*8",
        "land 1; to_choice; t 2; to_choice; opt n; to_choice; opt y; settle; recover",
        "zone 2=H0",
    )]);
}

#[test]
fn a_list_reads_its_verb_once() {
    run_cases(&[
        (
            "CR 115.3: a third target is neither of the other two",
            &[
                record!(witness_only "802ff367-e52e-4f79-aa0f-96c45fe477a0"),
                BEARS,
                ORNITHOPTER,
            ],
            "any; 0H Incremental Growth; 0B Grizzly Bears; 0B Ornithopter*2; 0B Forest*5; libs Forest*8",
            "cast 0; t 1,2,3; pay 4..=8; settle; recover",
            "ctr 1:+1=1; ctr 2:+1=2; ctr 3:+1=3",
        ),
        (
            "CR 701.20e: each card looked at goes to a place of its own",
            &[
                record!(witness_only "192f3c8a-1120-4f7f-ae0f-fe9bde59cd08"),
                BEARS,
                ORNITHOPTER,
                BOLT,
            ],
            "any; 0H Telling Time; 0B Island*2; 0L Grizzly Bears; 0L Ornithopter; 0L Lightning Bolt; libs Forest*8",
            "cast 0; pay 1,2; to_choice; pickc 4; restore; pickc 5; pickc 3; settle; recover",
            "zone 4=H0; lib_order 0=5,6,7,8,9,10,11,12,13,3",
        ),
    ]);
}

#[test]
fn when_you_do_follows_what_was_done() {
    run_cases(&[(
        "CR 603.4, 603.12, 701.25d: a surveil that moves no card was still done, and an if is tested before the trigger and as it resolves",
        &[
            record!(witness_only "4ec84bb3-796a-4074-ac9a-1bd277158896"),
            record!(witness_only "ae7e14cf-a275-4260-8d78-324429a042b7"),
            BEARS,
            ORNITHOPTER,
        ],
        "any; 0H Dream Eater; 0B Sigil of Myrkul; 1B Ornithopter; 0B Island*6; 0G Grizzly Bears*2; 0L Grizzly Bears; 0L Forest; 0L Ornithopter; libs Forest*8",
        "cast 0; pay 3..=8; to_choice; pickc -; to_choice; orderc 11,12,13,14; to_choice; t 2; restore; to_choice; opt y; settle; to BeginCombat; settle; chk zone 11=G0; to_turn 1; to_turn 0; to BeginCombat; to_choice; t 0; settle; recover",
        "zone 2=H1; zone 13=G0; ctr 0:+1=1; pt 0=5/4",
    )]);
}

#[test]
fn damage_can_become_something_else() {
    run_cases(&[(
        "CR 614.6, 616.1e, 700.1: one replacement is picked, the damage is never dealt, and what happens instead reads the amount of the whole event",
        &[
            record!(witness_only "009240f3-b7f8-4cbe-a3e9-974da66fb62c"),
            record!(witness_only "4f5a7b65-b7f4-4bad-acfd-35edfb8f86a7"),
            record!(witness_only "f9269fda-e1e6-4e10-9a64-26e8c0f38b0c"),
            record!("a1f3da21-af6d-450e-bf0b-985d158418e6"),
            BOLT,
            BEARS,
        ],
        "any; 0H Lightning Bolt*3; 0B Soul-Scar Mage; 1B Phytohydra; 0B Crumbling Sanctuary; 0B Mountain*3; 1B Hardened Scales; 0B Grizzly Bears*2; libs Forest*8",
        "cast 0; t 4; pay 6; to_choice; pickc 4; restore; settle; chk ctr 4:+1=4; cast 1; t p1; pay 7; settle; chk life 1=40; cast 2; t 4; pay 8; to_choice; pickc 3; settle; chk pt 4=2/2; to_turn 1; atk 4->0; blk 10->4,11->4; to PostcombatMain; settle; recover",
        "ctr 4:+1=6; life 1=40",
    )]);
}

#[test]
fn one_effect_applies_to_the_whole_damage_event() {
    let hydra = [
        record!(witness_only "4f5a7b65-b7f4-4bad-acfd-35edfb8f86a7"),
        record!("1380f0cc-e875-46ec-a802-c6684bf3965c"),
        BEARS,
    ];
    let board =
        "any; 0B Phytohydra; 0H Protection Magic; 0B Plains*2; 1B Grizzly Bears*2; libs Forest*8";
    let blocked = "play 1 t=0 pay=2,3; chk ctr 0:shield=1; atk 0->1; blk 4->0,5->0; to_choice; dmg_dist 4=1,5=0; to_choice; chk offer_count=2; restore";
    run_cases(&[
        (
            "CR 122.1c, 510.2, 616.1: replacing the damage of two blockers leaves the shield counter none to prevent",
            &hydra,
            board,
            &format!("{blocked}; pickc 0; settle; recover"),
            "ctr 0:+1=4; ctr 0:shield=1",
        ),
        (
            "or the counter prevents all of it and is removed",
            &hydra,
            board,
            &format!("{blocked}; pick 1; settle; recover"),
            "ctr 0:+1=0; ctr 0:shield=0; zone 0=B",
        ),
        (
            "CR 616.1, 702.16g: protections from two qualities are two effects, so one hit can still be redirected",
            &[
                record!("2c5c8250-1860-42a1-a335-071f54830d37"),
                record!("50ddbea3-7ef4-4f6a-83c9-0c3ea1dfa3c9"),
                record!("0e11792b-7fe5-4208-aa0b-e5d09b2b65fe"),
                record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6"),
                record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe"),
                BEARS,
            ],
            "any; 0H Pariah; 0H Saving Grace; 0B Baneslayer Angel; 0B Grizzly Bears; 0B Plains*5; 1B Pestilence Demon; 1B Rapacious Dragon; libs Forest*8",
            "play 0 t=2 pay=4,5,6; to_main 1; pass 3; play 1 t=3 pay=7,8; settle; atk 9->0,10->0; to_choice; pick 1; chk offer_count=3; pick 1; chk offer_count=2; pick 0; settle; recover",
            "life 0=40; dmg 2=0; dmg 3=3",
        ),
    ]);
}

#[test]
fn redirects_before_spending_a_shield() {
    run_cases(&[(
        "CR 615.7, 616.1: redirect the deathtouch damage before allocating the shield",
        &[
            BEARS,
            record!("f38fe1e9-8997-4b63-9109-7513034bac88"),
            record!("2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e"),
            record!("d6ee6cc1-902d-4f56-afa5-6fa4813bfbbc"),
            record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5"),
        ],
        "any; 1B Palisade Giant; 1B Grizzly Bears; 0B Centaur Courser; 0B Typhoid Rats; 0H Shieldmate's Blessing; 0B Plains; libs Forest*8",
        "play 4 t=0 pay=5 check; atk 2->1,3->1; blk 0->2,1->3; to_choice; chk reason=1:Replacement; restore; pick 1; to Main2; recover",
        "zone 0=B; dmg 0=1; zone 1=B",
    )]);
}

#[test]
fn redirected_damage_from_one_source() {
    const CONE: &str = record!("62879f3d-ed6d-4004-8196-f3fd7f614695");
    const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
    const FURNACE: &str = record!("68715465-6cf9-4006-87e9-31f227fe9ed3");
    let doublers = [
        CONE,
        PARIAH,
        FURNACE,
        record!("3d960d33-623a-4415-ae00-f8cffbc15f5a"),
        record!("1b09d0cf-403c-4a15-aeee-602a1bdaf0c1"),
    ];
    let board = "any; 0B Darksteel Colossus; 0H Pariah; 0B Plains*3; 0H Cone of Flame; 0B Mountain*5; 0B Furnace of Rath; 0B Dictate of the Twin Gods; libs Forest*8";
    let cast = "play 1 t=0 pay=2..=4 check; cast 5; t p0,0,p1; pay 6..=10; to_choice";
    let joined = format!("{cast}; pickc 11; to_choice; pickc 1; to_choice; restore");
    run_cases(&[
        (
            "CR 615.10: four simultaneous damage from one source loses one point",
            &[
                record!("618f29e1-0ea0-4457-91a6-7210f7619c9a"),
                CONE,
                PARIAH,
            ],
            "any; 0B Daunting Defender; 0H Pariah; 0B Plains*3; 0H Cone of Flame; 0B Mountain*5; libs Forest*8",
            "play 1 t=0 pay=2..=4 check; play 5 t=p0,p1,0 pay=6..=10 check; recover",
            "zone 0=G0; life 0=40; life 1=38",
        ),
        (
            "CR 614.5: double the player's share, redirect it, then double only the Dragon's original share",
            &[
                CONE,
                PARIAH,
                record!("711eea87-0fa3-46e0-a42b-fa5a86455f04"),
                FURNACE,
            ],
            "any; 0B Shivan Dragon; 0H Pariah; 0B Plains*3; 0H Cone of Flame; 0B Mountain*5; 0B Furnace of Rath; libs Forest*8",
            &format!("{cast}; restore; pick 1; settle; recover"),
            "zone 0=G0; life 0=40; life 1=34",
        ),
        (
            "CR 614.5, 616.1: Dictate doubles both shares before Furnace doubles the Colossus's share",
            &doublers,
            board,
            &format!("{joined}; pickc 12; to_choice; restore; pickc 11; settle; recover"),
            "life 1=28; dmg 0=12",
        ),
        (
            "or Furnace doubles the Colossus's share before Dictate doubles both",
            &doublers,
            board,
            &format!("{joined}; pickc 11; to_choice; restore; pickc 11; settle; recover"),
            "life 1=28; dmg 0=12",
        ),
    ]);
}

#[test]
fn live_damage_reads() {
    const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
    run_cases(&[
        (
            "CR 616.1: set five damage to three, then subtract one",
            &[
                record!("ff9a5529-83bd-46a8-b20b-235a5fd26d93"),
                record!("7e529372-cec7-40d7-a1ac-1dce1764f8b2"),
                record!("711eea87-0fa3-46e0-a42b-fa5a86455f04"),
            ],
            "any; 0B Divine Presence; 1B Lashknife Barrier; 0B Shivan Dragon; 1B Shivan Dragon; libs Forest*8",
            "atk 2->1; blk 3->2; to_choice; chk reason=1:Replacement; restore; pickc 0; to Main2; recover",
            "dmg 3=2; dmg 2=3",
        ),
        (
            "CR 615.7: the budget survives its maker",
            &[record!("a600af0b-ea04-4813-b700-f51820868c86"), BOLT, OX],
            "any; 0B Battlefield Medic; 0B Yoked Ox; 0H Lightning Bolt*2; 0B Mountain*2; libs Forest*8",
            "use 0 t=1 check; play 2 t=0 pay=4 check; restore; play 3 t=1 pay=5 check",
            "zone 0=G0; dmg 1=2",
        ),
        (
            "CR 614.9: the recipient supplies the controller",
            &[record!("b7902113-9ddf-4d81-a76a-b54b8a36c154"), BOLT, BEARS],
            "any; 0H Treacherous Link; 1B Grizzly Bears; 0B Swamp*2; 0H Lightning Bolt; 0B Mountain; libs Forest*8",
            "play 0 t=1 pay=2,3 check; play 4 t=1 pay=5 check",
            "zone 1=B; life 1=37",
        ),
        (
            "CR 614.9: the spell supplies the controller",
            &[record!("ea93acc8-0c1f-42a2-bed3-f385d210d58f"), BOLT],
            "any; 0B Aegis of Honor; 0B Plains; 1H Lightning Bolt; 1B Mountain; libs Forest*8",
            "use 0 pay=1 check; pass; play 2 t=p0 pay=3 check",
            "life 0=40; life 1=37",
        ),
    ]);
}
