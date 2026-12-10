//! Disjoint trigger alternatives (attack/block, self/other dies, enters/leaves), per-blocker
//! blocking pairs, and cast-spell-targeting-filtered-creature triggers.
//! CR 115.1, 508.3a, 509.3a/d, 601.2c/i, 603.2c, 603.6a/c, 603.10a, 700.7.
use super::*;
use mtg_witness::{check, exec, record, setup};

const SAVVY_HUNTER: &str = record!("602132c2-8ee8-41f8-bfac-cb17d32203f5");
const BRANDYWINE_FARMER: &str = record!("0fea3406-e5c7-4d5c-9890-6f1bc04a7cb8");
const ZULAPORT_CUTTHROAT: &str = record!("76b003e0-15af-4f22-bdf2-1ade5430964a");
const CAVE_TIGER: &str = record!("d3bac8b8-0b2a-4c67-b087-7a0bf1359468");
const MOCKINGBIRD: &str = record!("1fd00656-83ba-4feb-b089-224007936b99");
const REHEARSED_DEBATER: &str = record!("e30ccf07-0969-4e81-ba43-c50a2ff9c040");

fn collected(g: &Game, source: ObjectId) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| matches!(e, Event::TriggerCollected { source: s, .. } if *s == Some(source)))
        .count()
}

#[test]
fn event_alternatives_and_blocking_or_targeting_pairs() {
    // Savvy Hunter: AnyOf(Attacks, Blocks) triggers once for attacker and once for blocker.
    let mut g = setup(
        &[SAVVY_HUNTER],
        "step=BeginCombat; 0B Savvy Hunter; 1B Savvy Hunter; libs Island*6",
    );
    let (atk, blk) = (g.obj(0), g.obj(1));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::AnyOf { first, second }
            if matches!(**first, EventPattern::Attacks { .. }) && matches!(**second, EventPattern::Blocks { .. })
    ));
    exec(&mut g, "atk 0->1; settle_stack");
    check(&g, "tok 0=1");
    exec(&mut g, "blk 1->0; restore; settle");
    check(&g, "tok 0=1; tok 1=1");
    assert_eq!((collected(&g, atk), collected(&g, blk)), (1, 1));

    // Zulaport Cutthroat: opponent's Bears doesn't trigger; own Bears & Cutthroat itself each do.
    let mut g = setup(
        &[ZULAPORT_CUTTHROAT],
        "any; 0B Zulaport Cutthroat; 0B Grizzly Bears; 1B Grizzly Bears; \
         1H Lightning Bolt*3; 1B Mountain*3; libs Island*6",
    );
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Dies { object } if matches!(object.0.as_slice(), [kir::Atom::AnyOf { .. }])
    ));
    let cutthroat = g.obj(0);
    for (cmd, life1) in [
        ("pass; play 3 t=2 pay=6 check", 40),
        ("pass; play 4 t=1 pay=7 check", 39),
        ("pass; play 5 t=0 pay=8 check", 38),
    ] {
        exec(&mut g, cmd);
        check(&g, &format!("life 1={life1}"));
    }
    assert_eq!(collected(&g, cutthroat), 2);
    check(&g, "zone 0=G0; zone 1=G0; zone 2=G1");

    // Brandywine Farmer: enters and Unsummon bounce each trigger the single enters-or-leaves ability.
    let mut g = setup(
        &[BRANDYWINE_FARMER],
        "0H Brandywine Farmer; 0B Forest*3; 1H Unsummon; 1B Island; libs Island*6",
    );
    exec(&mut g, "play 0 pay=1,2,3 check");
    check(&g, "tok 0=1");
    exec(&mut g, "pass; play 4 t=0 pay=5 check");
    check(&g, "zone 0=H0; hand 0=1; tok 0=2");

    // Cave Tiger: BlockingPair(Attacker) triggers once per blocking creature (2 blockers -> 2 triggers).
    let mut g = setup(
        &[CAVE_TIGER],
        "step=BeginCombat; 0B Cave Tiger; 1B Grizzly Bears*2; libs Island*6",
    );
    let tiger = g.obj(0);
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::BlockingPair {
            subject: mtg_contracts::kir::BlockingSubject::Attacker,
            ..
        }
    ));
    exec(&mut g, "atk 0->1; blk 1->0,2->0; order 0,1; restore");
    assert_eq!(collected(&g, tiger), 2);
    exec(&mut g, "settle");

    // Mockingbird (target creature you control) vs Rehearsed Debater (target creature).
    let mut g = setup(
        &[MOCKINGBIRD, REHEARSED_DEBATER],
        "0B Mockingbird, Ace Agent; 0B Rehearsed Debater; 0B Grizzly Bears; 1B Grizzly Bears; \
         0H Giant Growth; 0H Lightning Bolt; 0B Forest; 0B Mountain; libs Island*6",
    );
    let (mock, deb) = (g.obj(0), g.obj(1));
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0].condition.pattern(),
        EventPattern::Cast { target, .. } if target.reads_characteristics()
    ));
    exec(&mut g, "play 4 t=2 pay=6 prio; settle_order");
    assert_eq!((collected(&g, mock), collected(&g, deb)), (1, 1));
    exec(&mut g, "play 5 t=3 pay=7 check");
    assert_eq!((collected(&g, mock), collected(&g, deb)), (1, 2));
    check(&g, "ctr 0:+1=1; zone 3=G1");
}
