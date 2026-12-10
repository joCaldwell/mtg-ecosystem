//! Player bindings in the shared condition/amount reader across zones and turns.
//! CR 102, 305.1, 402.3, 404.1, 601.2, 603.4, 608.2b/h.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const GIFT: &str = record!("1bd70be6-752c-4ecb-a3e8-2bacec4b94fc");
const GLADEMUSE: &str = record!("028f2c1d-9c1d-4ac3-adf4-644b5166502b");
const IMPACT: &str = record!("2bf65e7d-6d31-4ad6-93cd-623612d3175d");
const STONE: &str = record!("d0f06250-25a5-4003-8f3a-6d85ef32ea10");

/// CR 305.1, 402.3, 404.1, 603.4, 608.2b/h: Gift of Estates checks one opponent's lands (not
/// sum), Glademuse checks caster's turn, Sudden Impact reads target's hand (fizzling on departure),
/// and Keening Stone counts target's graveyard at resolution.
#[test]
fn player_condition_and_amount_bindings() {
    run_cases(&[
        (
            "Gift of Estates does not search when no single opponent has more lands",
            &[GIFT],
            "any; seed=18; empty; 0H Gift of Estates; 0B Plains*2; 1B Island; 3B Island; 2B Island; 0L Plains",
            "play 0 pay=1,2 check",
            "hand 0=0",
        ),
        (
            "Glademuse does not draw for active player casting on own turn",
            &[GLADEMUSE],
            "any; seed=18; 0B Glademuse; 0H Lightning Bolt; 0B Mountain; libs Island*3",
            "play 1 t=p3 pay=2 check",
            "hand 0=0",
        ),
        (
            "Glademuse draws for opponent casting on seat 0's turn",
            &[GLADEMUSE],
            "any; seed=18; 0B Glademuse; 1H Lightning Bolt; 1B Mountain; libs Island*3",
            "pass; play 1 t=p3 pay=2 check",
            "hand 1=1",
        ),
        (
            "Glademuse draws for seat 2 casting on seat 0's turn",
            &[GLADEMUSE],
            "any; seed=18; 0B Glademuse; 2H Lightning Bolt; 2B Mountain; libs Island*3",
            "pass 2; play 1 t=p3 pay=2 check",
            "hand 2=1",
        ),
        (
            "Sudden Impact deals target's hand size",
            &[IMPACT],
            "any; seed=18; empty; life 2=20; 0H Sudden Impact; 0B Mountain*4; 2H Island*2; 3H Forest",
            "play 0 t=p2 pay=1,2,3,4 check",
            "life 2=18",
        ),
        (
            "Sudden Impact fizzles when target player departs",
            &[IMPACT],
            "any; seed=18; empty; life 2=20; 0H Sudden Impact; 0B Mountain*4; 2H Island*2; 3H Forest",
            "play 0 t=p2 pay=1,2,3,4 prio; concede 2; settle",
            "life 2=20",
        ),
        (
            "Keening Stone counts response Bolt in target graveyard at resolution",
            &[STONE],
            "any; seed=18; 0B Keening Stone; 0B Island*5; 2H Lightning Bolt; 2B Mountain; 2G Forest; libs Plains*3",
            "use 0 t=p2 pay=1,2,3,4,5 prio; pass 2; play 6 t=p3 pay=7 prio; settle",
            "gy 2=4",
        ),
    ]);

    // Gift of Estates searches when one opponent controls 3 lands (> 2).
    let mut g = setup(
        &[GIFT],
        "any; seed=18; empty; 0H Gift of Estates; 0B Plains*2; 1B Island; 3B Island; 2B Island*3; 0L Plains",
    );
    exec(&mut g, "play 0 pay=1,2 prio; choice");
    assert_eq!(g.req().reason, Reason::SearchLibrary);
    exec(&mut g, "pickc 8; settle");
    check(&g, "hand 0=1");
}
