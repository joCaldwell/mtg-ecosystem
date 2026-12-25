//! CR 700.2: modes used up, at random, chosen by an opponent, or with a cost
//! of their own.
use mtg_witness::{record, run_cases};

const MONUMENT_TO_ENDURANCE: &str = record!(witness_only "e69e8de4-b521-4888-8074-17f1efe2f345");
const FAITHLESS_LOOTING: &str = record!(witness_only "3d6fa57a-aa53-4b5c-b8af-a7612c823117");
const THREE_BOWLS: &str = record!(witness_only "5369e40a-5fd6-4a9d-bdc9-4af510449649");
const CULT_OF_SKARO: &str = record!(witness_only "1cf40a30-5b42-4dce-ae4f-699bc879e180");
const LIBRARY_OF_LAT_NAM: &str = record!(witness_only "67f68a0f-bd3d-47ba-ad99-95c1a2acd170");
const REQUISITION_RAID: &str = record!(witness_only "09669283-eb14-46a2-b37a-51d7a52da891");

#[test]
fn modes_are_chosen_as_the_card_says() {
    run_cases(&[
        (
            "each mode once a turn: a waiting trigger counts, the fourth is removed, a new turn starts again",
            &[MONUMENT_TO_ENDURANCE, FAITHLESS_LOOTING],
            "any; 0B Monument to Endurance; 0H Faithless Looting*3; 0B Mountain*3; 0H Island*5; libs Island*12",
            "cast 1; pay 4; choice; pickc 7,8; choice; chk offer_modes=3; mode 0; choice; chk offer_modes=2; chk detail 0=Already chosen this turn: Draw a card; chk limited 0=used; recover; mode 1; \
             settle; cast 2; pay 5; choice; pickc 9,10; settle; chk life 1=37; chk tok 0:Treasure Token=1; chk hand 0=7; chk limited 0=used,used,used; \
             to_main 0; chk limited 0=-; cast 3; pay 4; choice; pick 0,1; choice; chk offer_modes=3; mode 2; choice; mode 1; settle",
            "life 1=34",
        ),
        (
            "each mode once: an activation keeps its mode when it is paid for",
            &[THREE_BOWLS],
            "any; 0B Three Bowls of Porridge; 0B Mountain*2; 1B Grizzly Bears; libs Island*8",
            "chk limited 0=ready,ready,ready; act 0; mode 1; t 3; pay 1,2; settle; to_main 0; act 0; req; chk offer_modes=2; chk limited 0=ready,used,ready; chk detail 0=Already chosen: Tap target creature; recover; mode 2; pay 1,2; settle",
            "life 0=43; tap 3=n",
        ),
        (
            "a mode at random asks nobody",
            &[CULT_OF_SKARO],
            "any; 0B Cult of Skaro; libs Island*8",
            "to Attackers; atk 0->1; req; chk stack=1; settle_stack",
            "stack=0",
        ),
        (
            "an opponent its controller picks chooses the mode",
            &[LIBRARY_OF_LAT_NAM],
            "any; 0H Library of Lat-Nam; 0B Island*5; libs Swamp*8",
            "cast 0; req; chk prompt 0=Choose an opponent, who chooses one; pickp 2; recover; chk reason=2:ChooseModes; chk cancel=n; mode 0; req; chk mode_chooser=2; pay 1..=5; settle; chk hand 0=0; to_turn 1",
            "hand 0=3",
        ),
        (
            "one who leaves before choosing chose nothing, and the spell says only the chosen mode",
            &[LIBRARY_OF_LAT_NAM],
            "any; 0H Library of Lat-Nam; 0B Island*5; libs Swamp*8",
            "cast 0; pickp 2; concede 2; choice; pickp 3; mode 1; req; chk mode_chooser=3; pay 1..=5; choice; chk instr 0=You search your library for a card, put that card into your hand, then shuffle.",
            "hand 0=0",
        ),
        (
            "every mode chosen costs its own mana",
            &[REQUISITION_RAID],
            "any; 0H Requisition Raid; 0B Plains*3; 1B Sol Ring; 1B Grizzly Bears; libs Island*8",
            "cast 0; mode 0,2; t 4,p1; pay 1..=3; chk paid=2+W; settle",
            "zone 4=G1; pt 5=3/3",
        ),
    ]);
}
