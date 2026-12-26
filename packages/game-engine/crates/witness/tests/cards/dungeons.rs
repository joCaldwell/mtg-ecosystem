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
