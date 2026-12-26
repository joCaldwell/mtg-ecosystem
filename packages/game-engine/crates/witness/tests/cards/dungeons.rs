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
    let walk = "act 0; t p1; pickc 1; choice; pickc -; settle; act 0; t p1; pickc 2; choice; recover; inst 0; settle; act 0; t p1; pickc 3; choice; inst 1; settle; act 0; t p1; pickc 4; pass 4; req; chk room 0=Temple of Dumathoin; recover";
    run_cases(&[
        (
            "walk through Goblin Lair and Dark Pool",
            cards,
            board,
            &format!("{walk}; settle"),
            "tok 0=1; life 0=41; life 1=35; hand 0=1; completed 0=1; room 0=-",
        ),
        (
            "countering the last room completes its dungeon",
            cards,
            board,
            &format!("{walk}; pass; cast 6; t s1; pay 7; settle"),
            "hand 0=0; completed 0=1; room 0=-",
        ),
        (
            "an earlier visit's final room still resolves",
            cards,
            board,
            &format!("{walk}; act 0; t p1; pickc 5; choice; recover; pickc -; settle"),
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
            cards,
            board,
            &format!("{enter}; to_main 1; atk 10->0,11->0,12->0; blk -; choice; pick 0; settle"),
            "life 0=34; room 1=Secret Entrance; marks 1=initiative; marks 0=-",
        ),
        (
            "CR 727.5 the holder ventures again",
            cards,
            board,
            &format!("{enter}; play 1 pay=6..=9 prio; choice; recover; inst 0; choice; t 1; settle"),
            "room 0=Forge; ctr 1:+1=2; marks 0=initiative",
        ),
        (
            "CR 727.4 the next player takes it and ventures",
            cards,
            board,
            &format!("{enter}; concede 0; choice; pick 0; settle"),
            "marks 1=initiative; room 1=Secret Entrance; room 0=-",
        ),
    ])
}
