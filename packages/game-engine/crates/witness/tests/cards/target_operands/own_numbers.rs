//! Target groups that each have a number of their own, and conditions on a group as a whole.
//! CR 115.3, 115.6, 601.2c-d, 608.2b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

const LUNGE: &str = record!("5e642112-9592-475f-ba03-d71544270cfa");
const SINEW_AND_STEEL: &str = record!("ccab4509-f189-4610-9597-547e7f6b0775");
const RESCUE: &str = record!("54917578-9493-499e-b200-51d5cf7978ff");
const ROLLING_THUNDER: &str = record!("9c47888b-28a5-4c43-9ee4-a9059e3c367d");
const MARCH: &str = record!("9d2b9f3b-9ba1-4f28-8cd9-490803190e24");
const DECOMPOSE: &str = record!("12c2b6bb-05f8-4291-b9a5-c4ddb7a69b9e");
const MISINFORMATION: &str = record!(witness_only "03dc8820-ec10-42c1-8200-d323cfcbf2b0");
const SERPENT: &str = record!(witness_only "99422efb-3b44-4025-ad1b-388fc48a669a");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const TRYSTANS_COMMAND: &str = record!("ecc4e230-a546-4cb4-987c-87300060bbe2");
const LOAMING_SHAMAN: &str = record!("cf7352bf-3971-4bb7-88b9-65ab9a219289");
const BLOSSOMING_CALM: &str = record!("489a60f1-83f8-465b-918f-7d63d4f76d14");
const DRAFNAS_RESTORATION: &str = record!("24a78116-d5e0-4e30-b192-d8bffe347a0c");
const YUE: &str = record!("961f1883-2f97-4249-90f9-416279d7a9dd");
const WATERBENDER: &str = record!("8cf88fa8-2f47-4125-a59d-9c2b2d4765a7");
const CUTTHROAT: &str = record!("76b003e0-15af-4f22-bdf2-1ade5430964a");

/// Whether the pending question takes exactly these cards for its one group.
fn takes(g: &mut Game, cards: &[u32]) -> bool {
    let d = g.req();
    let picks = (cards.iter())
        .map(|card| {
            d.index(&Candidate::Object {
                object: g.obj(*card),
            })
            .unwrap()
        })
        .collect();
    d.check(&Answer::Pick { picks: vec![picks] }).is_ok()
}

#[test]
fn unlike_targets_stand_alone() {
    // CR 608.2b: the creature is gone, the player is still dealt damage.
    run(
        &[LUNGE],
        "empty; 0H Lunge; 0H Unsummon; 0B Mountain*3; 0B Island; 1B Grizzly Bears",
        "cast 0; t 6,p1; pay 2,3,4; restore; cast 1; t 6; pay 5; settle",
        "zone 6=H1; life 1=38",
    );
    // CR 115.6: no planeswalker is chosen, the artifact is still destroyed.
    run(
        &[SINEW_AND_STEEL],
        "empty; 0B Grizzly Bears; 0B Sword of Sinew and Steel; 0B Forest*2; 1B Sol Ring",
        "use 1 t=0 pay=2,3; settle; atk 0->1; blk -; choice; t -|4; restore; settle",
        "zone 4=G1",
    );
    // CR 608.2h: "if it was an artifact" says nothing of a target not chosen.
    for (pick, counters) in [("5", 1), ("-", 0)] {
        run(
            &[RESCUE],
            "empty; 0H Rescue, Pepper Potts; 0B Island*4; 0B Sol Ring",
            &format!("cast 0; pay 1..=4; choice; t {pick}; settle"),
            &format!("ctr 0:+1={counters}"),
        );
    }
    // CR 700.2d: a mode with one or two targets beside a mode with one.
    run(
        &[TRYSTANS_COMMAND],
        "empty; 0H Trystan's Command; 0B Swamp*3; 0B Forest*3; 0G Grizzly Bears; 0G Sol Ring; 1B Llanowar Elves",
        "cast 0; mode 1,2; t 7,8|9; pay 1..=6; restore; settle",
        "zone 7=H0; zone 8=H0; zone 9=G1",
    );
}

#[test]
fn an_announced_x_is_divided_and_a_lost_share_stays_lost() {
    run(
        &[
            record!(witness_only "af6a8149-a849-4e6a-bf9d-e6b4bb9b1a04"),
            record!("77637eff-2963-4402-88f3-ca346f762fc8"),
        ],
        "any; empty; 0H Jaws of Stone; 0H Capsize; 0B Mountain*4; 0B Island*5",
        "cast 0; t p1,p2; recover; div p1,p1,p1,p2; pay 2..=7; cast 1; add_cost -; t 2; pay 8..=10; settle",
        "zone 2=H0; life 1=37; life 2=39",
    );
    run(
        &[ROLLING_THUNDER],
        "empty; 0H Rolling Thunder; 0H Unsummon; 0B Mountain*5; 0B Island; 1B Grizzly Bears",
        "cast 0; x 3; t 8,p1; div 8,8,p1; pay 2..=6; restore; cast 1; t 8; pay 7; settle",
        "zone 8=H1; life 1=39",
    );
}

#[test]
fn a_group_satisfies_its_own_condition() {
    // March from the Tomb: 4 + 4 fits a total of 8, one more doesn't.
    let mut g = setup(
        &[MARCH, YUE, WATERBENDER, CUTTHROAT],
        "any; empty; 0H March from the Tomb; 0B Plains; 0B Swamp*4; 0G Yue, the Moon Spirit; \
         0G Flexible Waterbender; 0G Zulaport Cutthroat",
    );
    exec(&mut g, "cast 0");
    assert!(takes(&mut g, &[]) && takes(&mut g, &[6, 7]) && !takes(&mut g, &[6, 7, 8]));
    exec(&mut g, "t 6,7; pay 1..=5; restore; settle");
    check(&g, "zone 6=B; zone 7=B; zone 8=G0");

    // Decompose: all from one graveyard, whoever's it is.
    let mut g = setup(
        &[DECOMPOSE],
        "empty; 0H Decompose; 0B Swamp*2; 0G Sol Ring; 1G Grizzly Bears; 1G Llanowar Elves",
    );
    exec(&mut g, "cast 0");
    assert!(takes(&mut g, &[3]) && takes(&mut g, &[4, 5]) && !takes(&mut g, &[3, 4]));
    exec(&mut g, "t 4,5; pay 1,2; restore; settle");
    check(&g, "zone 3=G0; zone 4=E; zone 5=E");

    // CR 400.1, 404.1: "an opponent's graveyard" is one opponent's.
    let mut g = setup(
        &[MISINFORMATION],
        "any; empty; 0H Misinformation; 0B Swamp; 1G Grizzly Bears*2; 2G Llanowar Elves",
    );
    exec(&mut g, "cast 0");
    assert!(takes(&mut g, &[2, 3]) && !takes(&mut g, &[2, 4]));
    // Seven cards, but five in no one graveyard: nothing to announce.
    let serpent = "any; empty; 0G Lochmere Serpent; 0B Swamp; 0B Island; 1G Grizzly Bears*3; 2G Llanowar Elves";
    let g = setup(&[SERPENT], &format!("{serpent}*4"));
    check(&g, "can_act 0.2=n");
    let mut g = setup(&[SERPENT], &format!("{serpent}*5"));
    exec(&mut g, "act 0.2");
    assert!(takes(&mut g, &[6, 7, 8, 9, 10]) && !takes(&mut g, &[3, 4, 5, 6, 7]));
    exec(&mut g, "t 6,7,8,9,10; pay 1,2; recover; settle");
    check(&g, "exile=5; zone 0=H0");

    // CR 707.10c: a target that has left is compared with nothing.
    mtg_witness::run(
        &[DECOMPOSE, CREMATE, TWINCAST],
        "any; 0H Decompose; 0H Twincast; 1H Cremate; 1G Grizzly Bears*3; 0B Swamp*2; 0B Island*2; 1B Swamp; \
         libs Island*6",
        "cast 0; t 3,4; pay 6,7; cast 1; t s0; pay 8,9; pass; cast 2; t 3; pay 10; to_choice; recover; t 5|4; \
         settle",
        "zone 3=E; zone 4=E; zone 5=E",
    );
}

/// CR 601.2c, 608.2b, 701.24d: "target player ... target cards from their
/// graveyard" and "target cards from target player's graveyard".
#[test]
fn a_target_player_owns_the_target_cards() {
    let shaman = "any; 0H Loaming Shaman; 1H Blossoming Calm; 0B Forest*3; 1B Plains; 1G Grizzly Bears; \
                  0G Llanowar Elves; libs Island*6";
    let mut g = setup(&[LOAMING_SHAMAN, BLOSSOMING_CALM], shaman);
    exec(&mut g, "cast 0; pay 2..=4; to_pending");
    let d = g.req();
    let [player, theirs, yours] = [
        Candidate::Player {
            player: PlayerId(1),
        },
        Candidate::Object { object: g.obj(6) },
        Candidate::Object { object: g.obj(7) },
    ]
    .map(|candidate| d.index(&candidate).unwrap());
    let takes = |card| {
        d.check(&Answer::Pick {
            picks: vec![vec![player], vec![card]],
        })
        .is_ok()
    };
    assert!(takes(theirs) && !takes(yours));
    run_cases(&[
        (
            "the player shuffles the cards in",
            &[LOAMING_SHAMAN, BLOSSOMING_CALM],
            shaman,
            "cast 0; pay 2..=4; to_pending; t p1 | 6; recover; settle",
            "zone 6=L1; shuffles 0=0; shuffles 1=1",
        ),
        (
            "CR 701.24d: no card was targeted",
            &[LOAMING_SHAMAN, BLOSSOMING_CALM],
            shaman,
            "cast 0; pay 2..=4; to_pending; t p1 | -; settle",
            "zone 6=G1; shuffles 1=1",
        ),
        (
            "an illegal player shuffles nothing, though the card is still legal",
            &[LOAMING_SHAMAN, BLOSSOMING_CALM],
            shaman,
            "cast 0; pay 2..=4; to_pending; t p1 | 6; pass; cast 1; pay 5; settle",
            "zone 6=G1; shuffles 1=0",
        ),
        (
            "Yosei's copy keeps a mismatched target and changes another for the same player",
            &[
                record!("5c2d0ead-8bfc-4ca7-9b38-2fc07af1c1d5"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
                record!("97913c3c-eec0-4510-921a-d70c022f7961"),
                record!("cf751552-156f-4f81-ac94-9814dce099f9"),
            ],
            "any; 0B Yosei, the Morning Star; 0H Murder; 0B Swamp*3; 1B Grizzly Bears*3; 0H Blind with Anger; 0B Mountain*4; 0B Strionic Resonator; 0B Island*2; libs Forest*4",
            "cast 1; t 0; pay 2..=4; to_pending; t p1 | 5,6; play 8 t=5 pay=9..=12 prio; pass 4; act 13; t s0; pay 14,15; choice; restore; t p1|5|7; settle",
            "tap 5=n; tap 6=y; tap 7=y",
        ),
        (
            "an illegal player's permanents are still tapped",
            &[
                record!("5c2d0ead-8bfc-4ca7-9b38-2fc07af1c1d5"),
                record!("938b4e2c-88d9-4637-bc00-e228920c9a78"),
                BLOSSOMING_CALM,
            ],
            "any; 0B Yosei, the Morning Star; 0H Murder; 0B Swamp*3; 1H Blossoming Calm; 1B Plains; 1B Grizzly Bears*2; libs Island*6",
            "cast 1; t 0; pay 2..=4; to_pending; t p1 | 7,8; pass; cast 5; pay 6; settle",
            "tap 7=y; tap 8=y",
        ),
        (
            "you order the cards, and their owner isn't shown it",
            &[DRAFNAS_RESTORATION],
            "any; 0H Drafna's Restoration; 0B Island; 1G Sol Ring*2; libs Island*6",
            "cast 0; t 2,3 | p1; pay 1; choice; chk reason=0:OrderLibraryTop; recover; orderc 3,2; settle; chk known 1=0/",
            "zone 2=L1; zone 3=L1; known 0=0/1:1,1:2",
        ),
    ]);
}
