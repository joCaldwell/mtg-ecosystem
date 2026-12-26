//! CR 601.2c, 608.2b, 608.2h: several targets of one word that must share a
//! quality, or differ in it.
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run_cases, setup};

const ROLE_REVERSAL: &str = record!("8be783b2-7394-411a-8ab5-a8fffe8d714c");
const RUN_AWAY_TOGETHER: &str = record!("290faa28-450e-4797-9a8f-642d8af3f82a");
const RAISE_THE_DRAUGR: &str = record!("8727284f-e9a6-49ea-9fb8-1076883ceecf");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const RATS_FEAST: &str = record!("327c5ca2-4eeb-49cb-84fb-f6a4b06b24bc");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const LIQUIMETAL_COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");

#[test]
fn a_thing_of_two_types_shares_one_with_things_that_share_none() {
    let mut g = setup(
        &[ROLE_REVERSAL, ORNITHOPTER, LIQUIMETAL_COATING],
        "any; 0H Role Reversal; 0B Ornithopter; 1B Grizzly Bears; 1B Liquimetal Coating; 0B Island*2; 0B Mountain; libs Forest*4",
    );
    exec(&mut g, "cast 0");
    let d = g.req();
    let pick = |card| {
        d.index(&Candidate::Object {
            object: g.obj(card),
        })
        .unwrap()
    };
    let apart = Answer::Pick {
        picks: vec![vec![pick(2), pick(3)]],
    };
    assert!(g.respond(d.player, d.id, apart).is_err());
    exec(
        &mut g,
        "t 1,3; pay 4,5,6; settle; chk ctrl 1=1; chk ctrl 3=0; chk ctrl 2=1",
    );
}

#[test]
fn targets_compared_when_chosen_and_again_on_resolution() {
    // CR 115.7d–e: a broken pair may stay as it is or be repaired.
    let mut g = setup(
        &[
            RUN_AWAY_TOGETHER,
            BLIND_WITH_ANGER,
            record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb"),
        ],
        "any; 0H Run Away Together; 0B Grizzly Bears; 0B Island*4; 1B Grizzly Bears*2; 1H Blind with Anger; 1B Mountain*4; 0H Twincast; 0B Grizzly Bears",
    );
    exec(
        &mut g,
        "cast 0; t 1,6; pay 2,3; pass; play 8 t=1 pay=9..=12 prio; pass 4; cast 13; t s0; pay 4,5; choice; restore",
    );
    let d = g.req();
    let third = d.index(&Candidate::Object { object: g.obj(7) }).unwrap();
    let bad = Answer::Pick {
        picks: vec![vec![], vec![third], vec![]],
    };
    assert!(g.respond(d.player, d.id, bad).is_err());
    let keep = d.index(&Candidate::Flag { flag: Flag::Keep }).unwrap();
    let all = Answer::Pick {
        picks: vec![vec![], vec![], vec![keep]],
    };
    g.check_response(d.player, d.id, all).unwrap();
    exec(
        &mut g,
        "t 1|14|-; settle; recover; chk zone 1=H0; chk zone 14=H0; chk zone 6=B",
    );

    let own = "any; 0H Run Away Together; 0B Grizzly Bears; 0B Island*2; 1B Grizzly Bears; 1H Unsummon; 1H Blind with Anger; 1B Island; 1B Mountain*4; libs Forest*4";
    run_cases(&[
        (
            "a target that left counts as its last controller's",
            &[RUN_AWAY_TOGETHER, BLIND_WITH_ANGER],
            own,
            "cast 0; t 1,4; pay 2,3; pass; play 5 t=1 pay=7 prio; settle",
            "zone 1=H0; zone 4=H1",
        ),
        (
            "with one controller for both, neither is legal, even once one has left",
            &[RUN_AWAY_TOGETHER, BLIND_WITH_ANGER],
            own,
            "cast 0; t 1,4; pay 2,3; pass; play 6 t=1 pay=8..=11 prio; pass 5; chk ctrl 1=1; play 5 t=1 pay=7 prio; settle",
            "zone 1=H0; zone 4=B",
        ),
        (
            "a card that left the graveyard still shares its type with the other",
            &[RAISE_THE_DRAUGR, CREMATE],
            "any; 0H Raise the Draugr; 0G Grizzly Bears*2; 0B Swamp*2; 1H Cremate; 1B Swamp; libs Forest*4",
            "cast 0; mode 1; t 1,2; pay 3,4; pass; play 5 t=1 pay=6 prio; settle",
            "zone 1=E; zone 2=H0",
        ),
        (
            "no two creatures of different players, so no cast",
            &[RUN_AWAY_TOGETHER],
            "any; 0H Run Away Together; 0B Grizzly Bears*2; 0B Island*2; libs Forest*4",
            "chk can_cast 0=n",
            "zone 0=H0",
        ),
        (
            "X cards of one graveyard",
            &[RATS_FEAST],
            "any; 0H Rats' Feast; 0B Swamp*4; 0G Grizzly Bears*2; 1G Grizzly Bears*2; libs Forest*4",
            "cast 0; x 2; t 7,8; pay 1,2,3; settle",
            "zone 7=E; zone 8=E; zone 5=G0",
        ),
        (
            "no graveyard holds X cards, so the cast is undone",
            &[RATS_FEAST],
            "any; 0H Rats' Feast; 0B Swamp*4; 0G Grizzly Bears*2; 1G Grizzly Bears*2; libs Forest*4",
            "cast 0; x 3; req",
            "zone 0=H0; tap 1=n; stack=0",
        ),
    ]);
}
