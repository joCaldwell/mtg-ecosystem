//! CR 309.4–7, 701.49, 704.5t. A room triggers from its own visit.
use mtg_witness::{record, run_cases};

const BONES: &str = record!("9e107382-f683-44ed-ada1-775d3ac79dd0");
const BOMBARDMENT: &str = record!("edad60c6-80de-4033-af1b-a703ac332983");

#[test]
fn bottom_room() {
    let cards = &[
        BONES,
        BOMBARDMENT,
        record!("b3b00911-ece7-4484-bc36-f211ce72b6cc"),
    ];
    let board = "any; 0B Goblin Bombardment; 0B Clattering Skeletons*5; 1H Stifle; 1B Island; libs Forest*6";
    let walk = "act 0; t p1; pickc 1; choice; recover; inst 0; choice; pickc -; settle; act 0; t p1; pickc 2; choice; recover; inst 0; settle; act 0; t p1; pickc 3; choice; inst 1; settle; act 0; t p1; pickc 4; pass 4; req; chk room 0=Temple of Dumathoin; recover";
    run_cases(&[
        (
            "walk through Goblin Lair and Dark Pool",
            cards,
            board,
            &format!("{walk}; settle"),
            "tok 0=1; life 0=41; life 1=35; hand 0=1; completed 0=1; room 0=-",
        ),
        (
            "CR 707.10 countering the last room completes its dungeon before a copy resolves",
            &[
                cards[0],
                cards[1],
                cards[2],
                record!("cf751552-156f-4f81-ac94-9814dce099f9"),
            ],
            &format!("{board}; 0B Strionic Resonator; 0B Island*2"),
            &format!(
                "{walk}; act 8; t s1; pay 9,10; pass 4; req; pass; cast 6; t s1; pay 7; pass 4; req; recover; chk stack=2; chk completed 0=1; chk hand 0=0; settle"
            ),
            "hand 0=1; completed 0=1; room 0=-",
        ),
        (
            "an earlier visit's final room still resolves",
            cards,
            board,
            &format!(
                "{walk}; act 0; t p1; pickc 5; choice; recover; inst 0; choice; pickc -; settle"
            ),
            "hand 0=1; completed 0=1; room 0=Cave Entrance",
        ),
    ]);
}

#[test]
fn taking_initiative() {
    let cards = &[record!("c1882cb4-f69e-441e-8871-743ed636cad0")];
    let board = "any; 0H Aarakocra Sneak*2; 0B Island*8; 1B Grizzly Bears*3; libs Forest*6";
    let enter = "play 0 pay=2..=5 prio; choice; pick 0; settle; chk room 0=Secret Entrance; chk marks 0=initiative";
    run_cases(&[
        (
            "CR 727.2 three creatures of one player, one transfer",
            &[cards[0], record!("7c885698-69f2-44b5-abfe-9a2833822794")],
            &format!("{board}; 1B Loot Dispute"),
            &format!(
                "{enter}; to_main 1; atk 10->0,11->0,12->0; recover; blk -; choice; pick 0; settle"
            ),
            "life 0=34; tok 1=1; room 1=Secret Entrance; marks 1=initiative; marks 0=-",
        ),
        (
            "CR 727.5 the holder ventures again and Forge changes target",
            &[cards[0], record!("ae120613-97d6-4393-b39d-c3e6c076f5d6")],
            &format!("{board}; 1H Deflecting Swat; 1B Mountain*3"),
            &format!(
                "{enter}; play 1 pay=6..=9 prio; choice; recover; inst 0; choice; t 1; pass; cast 13; t s0; pay 14..=16; choice; t 10; req; recover; settle; recover"
            ),
            "room 0=Forge; ctr 10:+1=2; marks 0=initiative",
        ),
        (
            "CR 727.4 the next player takes it and ventures",
            cards,
            board,
            &format!("{enter}; concede 0; choice; pick 0; settle"),
            "marks 1=initiative; room 1=Secret Entrance; room 0=-",
        ),
        (
            "CR 726.4, 727.4 the active player takes both designations and ventures once",
            &[cards[0], record!(witness_only "b39f228f-d146-49c6-bab4-5304e0f742d8")],
            &format!("{board}; players=6; 0H Azure Fleet Admiral"),
            &format!("concede 4; settle; concede 5; settle; {enter}; play 13 pay=6..=9; settle; to_main 1; pass 3; req; chk reason=0:Priority; chk stack=0; concede 0; choice; pick 0; settle"),
            "live 0=n; marks 1=monarch,initiative; room 1=Secret Entrance; stack=0",
        ),
    ])
}

#[test]
fn complete_dungeons() {
    let cards = &[
        BONES,
        BOMBARDMENT,
        record!("26b53524-9ec5-4ec9-a1e2-73e78959481b"),
        record!("e1e84b14-c521-4eb7-92ed-bde1131e8662"),
    ];
    run_cases(&[
        (
            "CR 309.7 the completed Tomb triggers in the graveyard and enables an ability",
            cards,
            "any; 0B Goblin Bombardment; 0B Clattering Skeletons*3; 0B Grizzly Bears; 0G Dungeon Crawler; 0B Cloister Gargoyle*2; libs Forest*6",
            "act 0; t p1; pickc 1; choice; inst 2; settle; act 0; t p1; pickc 2; choice; inst 1; choice; pickc 4; choice; pickc 7; settle; act 0; t p1; pickc 3; choice; opt y; settle; recover",
            "completed 0=1; zone 5=H0; has_kw 6=Flying; tok 0=1; zone 4=G0",
        ),
        (
            "CR 608.2g decline Runestone Caverns and cast a drawn card free in the Lair",
            &[BONES, BOMBARDMENT],
            "any; 0B Goblin Bombardment; 0B Clattering Skeletons*7; 0L Forest*2; 0L Grizzly Bears; 0L Forest*3; libs Forest*3",
            "act 0; t p1; pickc 1; choice; inst 1; settle; act 0; t p1; pickc 2; choice; pickc -; settle; act 0; t p1; pickc 3; choice; inst 0; settle; act 0; t p1; pickc 4; choice; pickc -; choice; order 0,1; settle; act 0; t p1; pickc 5; choice; inst 0; choice; recover; flag decline; settle; act 0; t p1; pickc 6; choice; pickc -; choice; order 0,1,2; settle; act 0; t p1; pickc 7; choice; recover; pick 1; settle",
            "completed 0=1; exile=2; hand 0=2; zone 10=B",
        ),
    ])
}
