//! CAP-54 / CAP-61: chosen color(s), Shifting Sky, Painter's Servant, and chosen protection.
//! CR 105.1-4, 115.1, 514.2, 601.2c, 601.3, 607.2d, 608.2d/h, 611.2a, 611.3a, 613.1e, 613.7, 614.12.
use mtg_witness::{exec, record, run_cases, setup};

const TIDAL_VISIONARY: &str = record!("8fc72080-8d4d-427d-ae30-065bc8ee9a28");
const YARGLE_AND_MULTANI: &str = record!("980e1721-3717-4425-95a4-938dbf2ac661");
const ALCHORS_TOMB: &str = record!("61473d8e-45f1-4753-918d-04918a466031");
const SHIFTING_SKY: &str = record!("4634fd4e-5b38-4cfb-ab73-bf3b14b3bdee");
const OUTPOST_SIEGE: &str = record!("ebb24fc7-dc71-4712-8c2a-b5920f78e55d");
const PAINTERS_SERVANT: &str = record!("baf93873-35e6-4bf2-bdcc-78a5206422fb");
const LLAWAN: &str = record!("55f9a9a2-2842-4555-8b54-03aebc8d6fb8");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const QUICKCHANGE: &str = record!("77f34281-6f93-4043-a13d-8d83014e7620");
const PRISMATIC_LACE: &str = record!("d4a3c9a5-3c91-4135-a19d-98eb5bcf5e00");
const TERROR: &str = record!("b81f041d-98db-4408-9472-c483e4a502bc");
const MOTHER_OF_RUNES: &str = record!("60433b48-d27f-413c-905c-43839b1943f1");
const BRAVE_THE_ELEMENTS: &str = record!("9d73a51a-1c8e-40cd-8124-aeff406a0884");

#[test]
fn chosen_colours_anchors_and_protection() {
    run_cases(&[
        (
            "a player chooses protection in combat, then loses it at cleanup",
            &[record!(witness_only "7d71a78d-fda8-424d-b343-b901a0df3acf")],
            "any; 0H Seht's Tiger; 0B Plains*4; 1B Grizzly Bears; libs Island*8",
            "to_main 1; atk 5->0; pass 3; cast 0; pay 1..=4; choice; col G; settle; restore; to Main2; next_turn",
            "life 0=40",
        ),
        (
            "a Ward spares itself until a second protection removes it",
            &[
                MOTHER_OF_RUNES,
                BRAVE_THE_ELEMENTS,
                record!(witness_only "860468b3-625a-4663-a5ae-336ae10fc7d0"),
            ],
            "any; 0B Mother of Runes; 0H Brave the Elements; 0H White Ward; 0B Plains*2; libs Island*8",
            "play 2 t=0 pay=3; chk attach 2=0; chk kw 0=protection_from_white; cast 1; pay 4; choice; col W; settle; recover",
            "zone 2=G0; kw 0=protection_from_white",
        ),
        (
            "single chosen color expires at cleanup and unlocks Terror's nonblack filter",
            &[TIDAL_VISIONARY, YARGLE_AND_MULTANI, TERROR],
            "any; seed=54; 0B Tidal Visionary; 1B Yargle and Multani; 0H Terror; 0B Swamp*2; libs Island*8",
            "cast 2; req; chk no_offer=1; cancel; act 0; t 1; choice; col U; settle; chk col 1=U; next_turn; chk col 1=B,G; to_main 0; act 0; t 1; choice; col U; settle; play 2 t=1 pay=3,4 check",
            "zone 1=G1",
        ),
        (
            "alchor's tomb chosen color lasts indefinitely across turns",
            &[ALCHORS_TOMB],
            "any; seed=54; 0B Alchor's Tomb; 0B Grizzly Bears; 0B Swamp*2; libs Island*8",
            "act 0; t 1; pay 2,3; choice; col W; settle; next_turn; next_turn; restore",
            "col 1=W",
        ),
        (
            "shifting sky colors all nonlands, obeys timestamps, and restores on departure",
            &[
                SHIFTING_SKY,
                TIDAL_VISIONARY,
                YARGLE_AND_MULTANI,
                NATURALIZE,
            ],
            "any; seed=54; 0H Shifting Sky; 1B Yargle and Multani; 0B Grizzly Bears; 0B Sol Ring; 0B Tidal Visionary; 0B Island*3; 0B Forest*2; 0H Naturalize; libs Island*8",
            "cast 0; pay 5..=7; choice; col U; settle; chk col 0=U; chk col 1=U; chk col 2=U; chk col 3=U; chk col 5=-; act 4; t 1; choice; col R; settle; chk col 1=R; play 10 t=0 pay=8,9 check",
            "zone 0=G0; col 2=G; col 3=-",
        ),
        (
            "multi-color choice sets chosen colors until EOT or indefinitely",
            &[QUICKCHANGE, PRISMATIC_LACE, YARGLE_AND_MULTANI],
            "any; seed=54; 1B Yargle and Multani; 0B Sol Ring; 0H Quickchange; 0H Prismatic Lace; 0B Island*3; libs Island*8",
            "cast 2; t 0; pay 4,5; choice; cols U,R; settle; chk col 0=U,R; cast 3; t 1; pay 6; choice; cols W,G; settle; chk col 1=W,G; next_turn",
            "col 0=B,G; col 1=W,G",
        ),
        (
            "painter's servant adds chosen color in every zone and triggers Llawan's cast ban",
            &[
                PAINTERS_SERVANT,
                LLAWAN,
                TIDAL_VISIONARY,
                YARGLE_AND_MULTANI,
            ],
            "any; seed=61; 0H Painter's Servant; 1B Yargle and Multani; 0B Tidal Visionary; 0H Grizzly Bears; 0G Grizzly Bears; 0B Island*2; 0B Forest*2; 1B Llawan, Cephalid Empress; 0H Lightning Bolt; 0B Mountain; libs Island*8",
            "cast 0; pay 5,6; choice; col U; settle; chk col 1=U,B,G; chk col 3=U,G; chk col 4=U,G; chk can_cast 3=n; chk can_cast 10=y; act 2; t 1; choice; col R; settle",
            "col 1=R; col 3=U,G",
        ),
        (
            "protection from the color of your choice expires at cleanup",
            &[MOTHER_OF_RUNES, BRAVE_THE_ELEMENTS],
            "any; seed=54; 0B Mother of Runes; 0B Grizzly Bears; 0H Brave the Elements; 0B Plains; 0B Soul's Attendant; libs Island*8",
            "act 0; t 1; choice; col R; settle; chk kw 1=protection_from_red; cast 2; pay 3; choice; col U; settle; chk kw 4=protection_from_blue; next_turn",
            "kw 1=-; kw 4=-",
        ),
    ]);
}

/// CR 614.12c: each anchor word is offered with the ability it turns on.
#[test]
fn an_anchor_word_says_what_it_does_and_keeps_its_trigger() {
    let board = "any; seed=7; 0H Outpost Siege; 0B Mountain*4; libs Island*8";
    let mut g = setup(&[OUTPOST_SIEGE], board);
    exec(&mut g, "cast 0; pay 1..=4; choice");
    let mut offered = g.observe_seat(0).decision_context.unwrap().candidates;
    offered.truncate(2);
    for option in offered {
        let source = option.source.unwrap();
        assert_eq!(source.object, None);
        assert!(source.text.starts_with(&option.text));
    }
    exec(&mut g, "inst 0; settle; to_turn 0; chk exile=1");
}
