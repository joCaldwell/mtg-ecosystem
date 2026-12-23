//! Target groups that each have a number of their own, and conditions on a group as a whole.
//! CR 115.3, 115.6, 601.2c-d, 608.2b.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const LUNGE: &str = record!("5e642112-9592-475f-ba03-d71544270cfa");
const SINEW_AND_STEEL: &str = record!("ccab4509-f189-4610-9597-547e7f6b0775");
const RESCUE: &str = record!("54917578-9493-499e-b200-51d5cf7978ff");
const ROLLING_THUNDER: &str = record!("9c47888b-28a5-4c43-9ee4-a9059e3c367d");
const MARCH: &str = record!("9d2b9f3b-9ba1-4f28-8cd9-490803190e24");
const DECOMPOSE: &str = record!("12c2b6bb-05f8-4291-b9a5-c4ddb7a69b9e");
const TRYSTANS_COMMAND: &str = record!("ecc4e230-a546-4cb4-987c-87300060bbe2");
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
}
