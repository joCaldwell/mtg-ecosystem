//! CR 702.131, 702.195, 726: what a player has become, and who has it next.
//! CR 702.169, 702.178, 722.2: abilities a mark or counters give.
use mtg_witness::{record, run_cases};

#[test]
fn players_gain_and_pass_on_marks() {
    const ADMIRAL: &str = record!(witness_only "b39f228f-d146-49c6-bab4-5304e0f742d8");
    run_cases(&[
        (
            "CR 726.4: a departing monarch's crown goes to the active player, who becomes the monarch",
            &[
                ADMIRAL,
                record!(witness_only "0d95ee14-9ff0-4d7f-be56-361a500ce36f"),
            ],
            "any; 0H Azure Fleet Admiral; 2B Custodi Lich; 3B Grizzly Bears; 0B Island*4; libs Forest*8",
            "play 0 pay=3..=6; settle; chk monarch=0; to_turn 2; concede 0; to_choice; t p3; settle; recover",
            "monarch=2; zone 2=G3; zone 1=B",
        ),
        (
            "CR 603.4: the opponent attacked is the monarch, so only that attacker grows",
            &[record!(witness_only "9e4656ba-c375-4ef8-ba1d-5a7b0833242f")],
            "any; 0B M'Baku, Jabari Chieftain; 2B Grizzly Bears*2; libs Forest*8",
            "to_choice; t p1; settle; chk monarch=1; to_turn 2; to BeginCombat; atk 1->1,2->3; settle; chk has_kw 1=Trample; to PostcombatMain",
            "life 1=37; life 3=38; monarch=2",
        ),
        (
            "CR 702.195b: a permanent that is two of the three counts once, and any turn can add the third",
            &[
                record!(witness_only "c91c7d6b-a502-4b66-9509-3c1eda00e763"),
                record!("de2440de-e948-4811-903c-0bbe376ff64d"),
                record!("1b9ec782-0ba1-41f1-bc39-d3302494ecb3"),
            ],
            "any; 0B Fíli the Pathfinder; 0B Mox Opal; 1B Grizzly Bears; 0H Bake into a Pie; 0B Swamp*4; libs Forest*8",
            "chk marks 0=-; chk pt 0=2/2; to_turn 1; pass 3; play 3 t=2 pay=4..=7; settle; recover",
            "marks 0=enduring_story; pt 0=3/3",
        ),
        (
            "CR 702.131a: a spell's ascend is its first step, checked once",
            &[record!(witness_only "c0dda0d0-1fae-4777-ba86-9fe7990bf3a8")],
            "any; 0H Secrets of the Golden City*2; 0H Island; 0B Island*9; libs Forest*8",
            "play 0 pay=3..=5; settle; chk marks 0=-; chk hand 0=4; land 2; play 1 pay=6..=8; settle",
            "marks 0=citys_blessing; hand 0=5",
        ),
    ]);
}

#[test]
fn gated_abilities_come_and_go() {
    run_cases(&[
        (
            "CR 702.184a, 722.2: station adds the tapped creature's power; the second symbol keeps the first",
            &[
                record!(witness_only "e1c9783a-1d1b-40d7-872e-0ca11b229ce6"),
                record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2"),
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; 0B Uthros Research Craft; 0B Colossal Dreadmaw*2; 0H Ornithopter; libs Forest*8",
            "chk no_pt 0=y; act 0; t 1; settle; chk ctr 0:charge=6; chk no_pt 0=y; play 3; settle; chk ctr 0:charge=7; act 0; t 2; settle; recover",
            "ctr 0:charge=13; pt 0=2/8; has_kw 0=Flying; has_type 0=Creature; hand 0=1",
        ),
        (
            "CR 702.178, 702.179: speed starts at 1, rises once each of your turns, and at 4 a card in the graveyard has its ability",
            &[
                record!(witness_only "237758f3-84b2-4e5b-a2c7-b28c893e2790"),
                record!(witness_only "b4d970ed-f332-440c-8c2f-8a8a0191410b"),
                record!("4457ed35-7c10-48c8-9776-456485fdf070"),
            ],
            "any; 0B Endrider Catalyzer; 0G Goblin Surveyor; 0H Lightning Bolt*2; 0B Mountain*2; 0B Goblin Surveyor; libs Forest*8",
            "play 2 t=p1 pay=4; settle; chk marks 0=speed:2; play 3 t=p1 pay=5; settle; chk marks 0=speed:2; to_turn 1; to_turn 0; atk 6->1; to PostcombatMain; chk marks 0=speed:3; chk can_act_grant 1=n; chk can_mana 0=n; to_turn 1; to_turn 0; atk 6->1; to PostcombatMain; chk marks 0=speed:4; act_grant 1; pay 0,4; settle; recover",
            "zone 1=E; hand 0=3; marks 1=-",
        ),
        (
            "CR 720.3a, 702.169b: a Case asks again as it would be solved, and only then has its ability",
            &[
                record!(witness_only "409697d5-ce3c-46aa-a97d-969d143a2a65"),
                record!("6a9c3401-570c-41cb-a605-75dfa57d6ab7"),
                record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0"),
            ],
            "any; 0B Case of the Shifting Visage; 1B Relic of Progenitus; 0H Grizzly Bears*2; 0G Grizzly Bears*15; 0B Forest*2; libs Forest*8",
            "play 2 pay=19,20; settle; chk tok 0=0; to End; pass 1; act 1; t p0; choice; pickc 4; settle; chk gy 0=14; to_turn 1; to_choice; pickc 21; to End; settle; to_turn 1; to_choice; pickc -; to PrecombatMain; play 3 pay=19,20; settle; recover",
            "tok 0:Grizzly Bears=1; zone 3=B",
        ),
    ]);
}

#[test]
fn creatures_and_rooms_change_marks() {
    const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
    const JUGGLER: &str = record!(witness_only "8c105948-4b8f-4615-b66a-2bbdb3f3d6dd");
    run_cases(&[
        (
            "CR 702.171b: a Mount is saddled until end of turn, and attacks unsaddled after that",
            &[
                record!(witness_only "1b05e355-38a5-4307-9d8b-e99ec30f8ed3"),
                BEARS,
            ],
            "any; 0B Brightfield Mustang; 0B Grizzly Bears; libs Forest*8",
            "act 0; pickc 1; settle; chk bears 0=saddled; atk 0->1; to PostcombatMain; chk tap 0=n; chk pt 0=4/4; to_turn 1; chk bears 0=-; to_turn 0; atk 0->1; to PostcombatMain; recover",
            "tap 0=y; pt 0=4/4; life 1=32",
        ),
        (
            "CR 702.112a: renown puts its counters on once",
            &[record!(witness_only "019461d9-63ae-43d3-a9d4-bd745d0cf46c")],
            "any; 0B Rhox Maulers; libs Forest*8",
            "atk 0->1; to PostcombatMain; chk bears 0=renowned; chk pt 0=6/6; to_turn 1; to_turn 0; atk 0->1; to PostcombatMain; recover",
            "bears 0=renowned; pt 0=6/6; life 1=30",
        ),
        (
            "CR 701.60: suspected gives menace and no blocking, which losing all abilities takes until it ends",
            &[
                JUGGLER,
                BEARS,
                record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67"),
                record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
                record!(witness_only "dbedd45e-f76c-4be7-ad89-ff57bed6626f"),
            ],
            "any; 0H Rune-Brand Juggler; 0B Grizzly Bears; 1B Grizzly Bears; 2B Yoked Ox; 0H Turn to Frog; 0H Absolving Lammasu; 0B Swamp; 0B Mountain; 0B Island*2; 0B Plains*5; libs Forest*8",
            "play 0 pay=6,7 prio; to_choice; t 1; settle; chk bears 1=suspected; chk has_kw 1=Menace; to_turn 1; atk 2->0; refuse 1->2; blk 0->2; to_turn 2; pass 2; play 4 t=1 pay=8,9; settle; chk bears 1=suspected; chk no_kw 1=Menace; atk 3->0; blk 1->3; to_turn 3; chk has_kw 1=Menace; to_main 0; play 5 pay=10..=14; settle; recover",
            "bears 1=-; no_kw 1=Menace",
        ),
        (
            "CR 701.60: only a suspected creature pays the Juggler's cost",
            &[JUGGLER, BEARS],
            "any; 0H Rune-Brand Juggler; 0B Grizzly Bears*2; 1B Grizzly Bears; 0B Swamp*4; 0B Mountain*3; libs Forest*8",
            "play 0 pay=4,8 prio; to_choice; t 1; settle; chk can_act 0=y; act 0; t 3; pay 5,6,7,9,10; pickc 1; settle; recover",
            "zone 1=G0; zone 2=B; zone 3=G1",
        ),
        (
            "CR 709.5f-i: an effect unlocks a door, and the second door unlocked is the Room fully unlocked",
            &[
                record!(witness_only "c53d958a-f660-4d2e-87cd-87702f973b3a"),
                record!("4122720b-cad9-4ebb-b458-be71411c21e3"),
                BEARS,
            ],
            "any; 0H Ghostly Dancers; 0B Glassworks; 1B Grizzly Bears; 0B Plains*5; 0B Mountain*5; libs Forest*8",
            "play 0 pay=3..=7 prio; to_choice; inst 1; choice; inst 0; to_choice; t 2; settle; chk zone 2=G1; chk tok 0=0; unlock_right 1; pay 8..=12; settle; recover",
            "tok 0=1; pt T0=3/1; has_kw T0=Flying",
        ),
    ]);
}
