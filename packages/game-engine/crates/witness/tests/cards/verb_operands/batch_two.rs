//! Color cardinality (exile & forced sacrifice), player antecedents (target player's permanents &
//! milled creatures), and completed-draw count with private discard choices.
//! CR 105.2, 121.2, 400.7, 601.2b, 608.2b/c/h, 701.17c.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const RAVNICA_AT_WAR: &str = record!("0012bc78-e69d-4a67-a302-e5fe0dfd4407");
const RENOUNCE_THE_GUILDS: &str = record!("c854f9e8-6a1c-4515-9912-3847978bf5d5");
const CHAOTIC_BACKLASH: &str = record!("be6cb3e6-7492-4e30-83a9-9bc413e50cdc");
const COERCED_CONFESSION: &str = record!("49b84c50-ca0a-4947-8225-ae41aa08e1f1");
const ANCIENT_EXCAVATION: &str = record!("46db3dc2-9eb1-4be3-96f9-0013119fcd97");

#[test]
fn color_cardinality_player_antecedents_and_private_draw_discard() {
    // Ravnica at War exiles multicolored Yargle; Renounce the Guilds forces sacrificing strictly Yargle.
    run(
        &[RAVNICA_AT_WAR],
        "any; empty; 0H Ravnica at War; 0B Yargle and Multani; 0B Grizzly Bears; 0B Darksteel Myr; \
         0B Plains*2; 0B Forest*2",
        "play 0 pay=4,5,6,7 check",
        "zone 1=E; zone 2=B; zone 3=B",
    );
    let mut g = setup(
        &[RENOUNCE_THE_GUILDS],
        "any; empty; 0H Renounce the Guilds; 0B Yargle and Multani; 0B Grizzly Bears; 0B Darksteel Myr; \
         0B Plains*2; 0B Forest*2",
    );
    exec(&mut g, "play 0 pay=4,5 prio; choice");
    let d = g.expect_decision(0, Reason::ForcedSacrifice { previous: vec![] });
    assert_eq!(d.objects_offered(), [g.obj(1)]);
    exec(&mut g, "recover; pickc 1; settle");
    check(&g, "zone 1=G0; zone 2=B; zone 3=B");

    // Chaotic Backlash: target player's W/U permanents (2) * 2 = 4 dmg (excludes green & caster's blue).
    run(
        &[CHAOTIC_BACKLASH],
        "any; empty; 0H Chaotic Backlash; 1B Soul's Attendant; 1B Storm Crow; 1B Grizzly Bears; \
         0B Storm Crow; 0B Mountain*5",
        "play 0 t=p1 pay=5,6,7,8,9 check",
        "life 0=40; life 1=36",
    );

    // Coerced Confession: hybrid before target; mills 4 of P1's library (2 creatures -> P0 draws 2).
    let mut g = setup(
        &[COERCED_CONFESSION],
        "any; empty; 0H Coerced Confession; 0B Island; 0B Forest*4; \
         1L Grizzly Bears; 1L Island; 1L Grizzly Bears; 1L Island*2; 0L Island*3",
    );
    exec(&mut g, "cast 0");
    assert_eq!(g.req().reason, Reason::ManaCostChoices);
    exec(&mut g, "hyb U; t p1; pay 1,2,3,4,5; settle");
    check(
        &g,
        "zone 6=G1; zone 7=G1; zone 8=G1; zone 9=G1; zone 10=L1; zone 11=H0; zone 12=H0; zone 13=L0",
    );

    // Ancient Excavation: draws 1 (library size), ResolveDiscard requires 1 (offers drawn card), private to P0.
    let mut g = setup(
        &[ANCIENT_EXCAVATION],
        "any; empty; 0H Ancient Excavation; 0B Swamp; 0B Island; 0B Forest*2; \
         0H Grizzly Bears; 0H Darksteel Myr; 0L Island",
    );
    exec(&mut g, "play 0 pay=1,2,3,4 prio; choice");
    let d = g.expect_decision(0, Reason::ResolveDiscard);
    assert!(d.required_count() == 1 && d.objects_offered().contains(&g.obj(7)));
    let opp = g.observe_seat(1);
    assert!(opp.decision.is_none());
    assert!(
        opp.view
            .objects
            .iter()
            .all(|o| o.zone != Zone::Hand { owner: PlayerId(0) })
    );
    exec(&mut g, "recover; pickc 7; settle");
    check(&g, "live 0=n");
}
