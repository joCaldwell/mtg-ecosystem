//! CR 113.10a, 114.4, 602.5b, 611.3a, 613.6-8, 614.1c: abilities of every
//! kind that something else gives.
use mtg_witness::{record, run_cases};

const FULL_STEAM_AHEAD: &str = record!(witness_only "65e64c50-4757-4e8e-8043-bc61a5f21750");
const KAVU_TITAN: &str = record!(witness_only "df166d0e-f944-404d-83b9-8cf53e220774");
const KOTH: &str = record!(witness_only "589186e0-3ebe-46a3-a9e7-798b1712fa93");
const LIGHTNING_GREAVES: &str = record!("ca204b66-8d0c-431a-8d34-282f7c2d17da");
const RUNE_OF_MIGHT: &str = record!(witness_only "7826ce52-2fcc-422e-817e-6040de70f5f1");
const STONE_RAIN: &str = record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6");
const TOUCH_OF_VITAE: &str = record!(witness_only "84f1e596-f56f-48c9-9bff-2c0bb2cea2d3");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const WORLD_TREE: &str = record!(witness_only "3437d504-bf62-4c27-b15f-f6330182ff7e");

#[test]
fn what_is_given_works_like_what_is_printed() {
    run_cases(&[
        (
            "a Vehicle has flying before and after being crewed",
            &[
                record!(witness_only "dcde1a62-33a5-4454-a389-9bf7a3521a4c"),
                record!("c1eb530c-dd36-40ae-8617-6bb6969565e1"),
            ],
            "any; 0B Cultivator's Caravan; 0B Aeronaut Admiral; libs Forest*8",
            "chk has_kw 0=Flying; act 0; pickc 1; settle; recover",
            "pt 0=5/5; has_kw 0=Flying",
        ),
        (
            "a negative modifier follows the controller's life",
            &[record!(witness_only "e08722b3-0f79-4c82-b298-603e04a37857")],
            "life 0=10; 0B Death's Shadow; 1B Grizzly Bears; libs Forest*8",
            "chk pt 0=3/3; to_main 1; atk 1->0; to Main2",
            "life 0=8; pt 0=5/5",
        ),
        (
            "the returned card enters as a Spirit and still receives its counter",
            &[record!(witness_only "9038a457-ce01-4f6d-9e2b-5220f08b4290")],
            "0H Call a Surprise Witness; 0G Grizzly Bears; 0B Plains*2; libs Forest*8",
            "play 0 t=1 pay=2,3; recover; next_turn",
            "subtypes 1=Bear,Spirit; has_kw 1=Flying",
        ),
        (
            "a spell gives a blocking rule, which a later removal takes away",
            &[FULL_STEAM_AHEAD, TURN_TO_FROG],
            "0H Full Steam Ahead; 0H Turn to Frog; 0B Grizzly Bears*2; 0B Forest*5; 0B Island*2; 1B Grizzly Bears*2; libs Forest*8",
            "play 0 pay=4,5,6,7,8; atk 2->1,3->1; play 1 t=2 pay=9,10; restore; refuse 11->3,12->3; blk 11->2,12->2; to Main2",
            "zone 2=G0; life 1=36",
        ),
        (
            "an Equipment given a static gives it to whatever it moves to",
            &[RUNE_OF_MIGHT, LIGHTNING_GREAVES],
            "0H Rune of Might; 0B Lightning Greaves; 0B Grizzly Bears*2; 0B Forest*2; libs Forest*8",
            "play 0 t=1 pay=4,5; use 1 t=2; chk pt 2=3/3; chk has_kw 2=Trample; use 1 t=3; restore; recover",
            "pt 2=2/2; no_kw 2=Trample; pt 3=3/3; has_kw 3=Trample",
        ),
        (
            "an emblem gives an activated ability after its creator left",
            &[KOTH],
            "0B Koth of the Hammer; 0B Mountain; 0B Forest; libs Forest*8",
            "use 0.0 t=1; to_main 0; use 0.0 t=1; to_main 0; use 0.2; chk zone 0=G0; chk can_act_grant 2=n; act_grant 1; t p1; restore; recover; settle_stack",
            "life 1=39; tap 1=y",
        ),
        (
            "a mana ability is there while its giver's condition holds",
            &[WORLD_TREE, STONE_RAIN],
            "0B The World Tree; 0B Forest*5; 0H Stone Rain; libs Forest*8",
            "cast 6; t 1; mana 2.1=3; restore; mana 3.0; mana 4.0; finish; settle; recover",
            "zone 1=G0; mana_abils 5=G",
        ),
        (
            "a limit in a quote counts the ability given",
            &[TOUCH_OF_VITAE],
            "0H Touch of Vitae; 0B Grizzly Bears; 0B Forest*3; libs Forest*8",
            "play 0 t=1 pay=2,3,4; atk 1->1; act_grant 1; settle_stack; restore; recover",
            "tap 1=n; can_act_grant 1=n",
        ),
        (
            "a creature keeps the keyword it entered with until something newer takes it",
            &[KAVU_TITAN, TURN_TO_FROG],
            "0H Kavu Titan*2; 0H Turn to Frog; 0B Forest*7; 0B Island*2; libs Forest*8",
            "cast 0; add_cost kicker; pay 3..=7; settle; cast 1; add_cost -; pay 8,9; settle; chk pt 0=5/5; chk has_kw 0=Trample; chk no_kw 1=Trample; restore; play 2 t=0 pay=10,11; chk no_kw 0=Trample; next_turn",
            "pt 0=5/5; has_kw 0=Trample",
        ),
    ]);
}
