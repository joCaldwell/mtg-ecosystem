//! CR 608.2i, 109.2: descriptions, numbers and names the parser reads the
//! same way wherever they stand, played through.
use mtg_core::testkit::*;
use mtg_witness::{record, run, run_cases};

const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
const ELVES: &str = record!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");

#[test]
fn numbers_and_things_done_this_turn() {
    run_cases(&[
        (
            "Hoshi sees Human, Scientist and C'tan",
            &[
                record!(witness_only "39426cd1-8c0d-4ec6-8747-f0693080f8f2"),
                record!(witness_only "eedd5a17-d0fe-4a13-8f2c-f343bfa43f92"),
            ],
            "any; 0H Hoshi Sato, Exolinguist; 0B Island*5; 0B Shard of the Nightbringer; libs Forest*8",
            "play 0 pay=1..=5 prio; to_choice",
            "offer_count=3",
        ),
        (
            "CR 608.2i: a creature that neither attacked nor entered this turn grows",
            &[
                record!("992ddd9f-e0db-4383-909c-6dacca41d188"),
                BEARS,
                record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba"),
            ],
            "any; 0B The Fifth Doctor; 0B Grizzly Bears*2; 0H Ornithopter; 1B Grizzly Bears; libs Forest*8",
            "play 3; atk 1->1; blk -; to End; settle; recover",
            "pt 0=3/3; pt 1=2/2; pt 2=3/3; pt 3=0/2; pt 4=2/2; subtypes 0=Time Lord,Doctor",
        ),
        (
            "CR 120.4: X is the damage opponents were dealt, and a paid prowl cost gives another turn",
            &[
                record!(witness_only "b1461f2a-2f12-49ae-8821-d934dddcb567"),
                record!("76b003e0-15af-4f22-bdf2-1ade5430964a"),
                BOLT,
            ],
            "any; 0H Notorious Throng; 0H Lightning Bolt*2; 0B Zulaport Cutthroat; 0B Island*6; 0B Mountain*2; libs Forest*8",
            "atk 3->1; to PostcombatMain; play 1 t=p2 pay=10; play 2 t=p0 pay=11; settle; cast 0; add_cost prowl; pay 4..=9; settle; chk tok 0=4; next_turn; recover",
            "turn=2; tok 0=4",
        ),
        (
            "CR 208.1: the difference between two numbers, whichever is greater",
            &[
                record!(witness_only "46327e52-b04a-4155-bda6-9559e46fb9ed"),
                record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8"),
            ],
            "any; 0B Jaws of Defeat; 0H Yoked Ox; 0B Plains; libs Forest*8",
            "play 1 pay=2 prio; to_choice; t p1; settle; recover",
            "life 1=36",
        ),
        (
            "CR 700.11: each permanent card put into your graveyard this turn is one more creature",
            &[
                record!(witness_only "b69bbb8d-7f8c-45d6-983a-759b5fce6ebd"),
                ELVES,
                BOLT,
            ],
            "any; 0B The Mycotyrant; 0B Llanowar Elves*2; 1B Llanowar Elves; 0H Lightning Bolt*3; 0B Mountain*3; libs Forest*8",
            "chk pt 0=1/1; play 4 t=1 pay=7; play 5 t=2 pay=8; play 6 t=3 pay=9; settle; to End; settle; recover",
            "tok 0=2; pt 0=3/3",
        ),
    ]);
}

#[test]
fn names_and_joined_descriptions() {
    const MINE: &str = record!(witness_only "4de71245-9d9b-44ca-9c13-37dc3dfbbcd5");
    const PLANT: &str = record!(witness_only "054c6250-ac96-42f6-931d-925761ab7764");
    const TOWER: &str = record!(witness_only "2f995678-c315-4afe-845b-8c8ae863de6e");
    const GLORY: &str = record!(witness_only "e0523435-bf0b-4568-879c-cb5dce5e0bc1");
    run_cases(&[
        (
            "CR 201.2: both named creatures are needed for three life",
            &[MINE, PLANT, TOWER],
            "any; 0B Mine Worker*2; 0B Power Plant Worker; 0H Tower Worker; 0B Forest*3; libs Forest*8",
            "act 0; settle; chk life 0=41; play 3 pay=4..=6; settle; act 1; settle; recover",
            "life 0=44",
        ),
        (
            "CR 111.4: a token named Twin has the attacker's power and toughness",
            &[record!(witness_only "eab4241d-a0d8-4914-85a4-56bc4ff718f2")],
            "any; 0B Gemini Engine; libs Forest*8",
            "atk 0->1; to_choice; t p1; settle; chk tok 0:Twin=1; chk pt T0=3/4; to PostcombatMain; recover",
            "life 1=34; tok 0=0",
        ),
        (
            "CR 208.1: a 1/1 is a creature with power 1 and toughness 1",
            &[
                record!(witness_only "7182e6f4-6caf-474a-8759-13c56f391bef"),
                ELVES,
                BEARS,
            ],
            "any; 0B Sigil Captain; 0H Llanowar Elves; 0H Grizzly Bears; 0B Forest*3; libs Forest*8",
            "play 1 pay=3; settle; play 2 pay=4,5; settle; recover",
            "pt 1=3/3; pt 2=2/2",
        ),
        (
            "CR 603.2: another Shaman's trigger happens twice, the source's own only once",
            &[
                record!(witness_only "2e2ace5b-4018-43af-8e72-ebafec1a7739"),
                record!("c6a3a882-a127-4590-93d7-679ef4313efe"),
                BOLT,
            ],
            "any; 0B Harmonic Prodigy; 0H Elvish Visionary; 0H Lightning Bolt; 0B Forest*2; 0B Mountain; libs Forest*8",
            "play 1 pay=3,4; settle; chk hand 0=3; play 2 t=p1 pay=5; settle; recover",
            "pt 0=2/4",
        ),
        (
            "CR 303.4, 301.5: Auras and Equipment on one creature, and nothing on another",
            &[
                record!(witness_only "957e8ded-90e7-4bc6-98c1-eb6af1fd0ce5"),
                record!(witness_only "9aace0d3-89e6-4254-b96f-ee3a878f2f91"),
                record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330"),
                BEARS,
            ],
            "any; 0H Strip Bare; 0B Conqueror's Flail; 0H Pacifism*2; 0B Grizzly Bears*2; 0B Plains*7; libs Forest*8",
            "act 1; t 4; pay 6,7; settle; play 2 t=4 pay=8,9; play 3 t=5 pay=10,11; settle; play 0 t=4 pay=12; settle; recover",
            "zone 1=G0; zone 2=G0; attach 3=5",
        ),
        (
            "CR 104.2b: this enchantment and no other permanent, with no cards in hand, wins the game",
            &[GLORY, BEARS],
            "any; 0B Barren Glory; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*8",
            "to_turn 1; to_turn 0; recover",
            "live 1=y",
        ),
    ]);
    // Without the Bears it wins as its upkeep trigger resolves.
    let mut g = run(
        &[GLORY],
        "any; 0B Barren Glory; libs Forest*8",
        "to_turn 3; next_turn; chk stack=1; settle_stack",
        "turn=5",
    );
    let winner = PlayerId(0);
    assert_eq!(Driver::settle(&mut g, 4), Advance::Finished { winner });
}
