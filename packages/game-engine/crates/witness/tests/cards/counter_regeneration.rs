//! CR 608.2b, 701.6, 701.19, 702.34a, 704.5f-h, 122.1c, 122.1h: counterspells, uncounterable, regeneration shields, shield and finality counters, Halfling mana.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};
use std::collections::BTreeMap;

const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const THRUN_THE_LAST_TROLL: &str = record!("1149e5ac-554a-41b1-84ae-bac42579c1aa");
const MANA_LEAK: &str = record!("c61fe162-2202-4e56-9ba0-393547f9875f");
const DRUDGE_SKELETONS: &str = record!("c180ed02-07f4-4538-9bea-8c249234a8e2");
const STIFLE: &str = record!("b3b00911-ece7-4484-bc36-f211ce72b6cc");
const MENDING_TOUCH: &str = record!("e3172ac0-213c-4da4-8b7a-8f84bc237cde");
const TERROR: &str = record!("b81f041d-98db-4408-9472-c483e4a502bc");
const DECREE: &str = record!("932668fa-d6e3-41c0-ad0c-8e0a00e68d11");
const REIVER: &str = record!("7dcb95a9-c114-4333-8b45-4380f92d9695");
const PROTECTION_MAGIC: &str = record!("1380f0cc-e875-46ec-a802-c6684bf3965c");
const SOULCOIL_VIPER: &str = record!("24c3c505-ddaa-4adb-983e-7c78d9933cc7");
const SHIELDMATES_BLESSING: &str = record!("4ed55e9c-84ea-42a3-a32f-469da56b3eb5");
const DELIGHTED_HALFLING: &str = record!("f9d3b046-0b95-4103-a630-4b3fb88bb60b");

/// CR 122.1c, 122.1h, 616.1: a shield counter chosen over another replacement
/// publishes its removal, and a finality counter names itself on the move.
#[test]
fn shield_and_finality_counters_publish_what_they_replaced() {
    use VisibleTableEvent::*;
    let advance = |g: &mut Game| g.advance_with_table_events(Budget::unlimited()).1[0].clone();
    let shield_spent = |events: &[VisibleTableEvent]| {
        events.iter().any(|e| matches!(e, CountersChanged { counter: mtg_contracts::kir::CounterKind::Shield, previous, current, .. }
            if *previous == 1.into() && *current == Quantity::zero()))
    };
    // Murder: the replacement order replays the instruction's settling batch.
    let mut g = setup(
        &[PROTECTION_MAGIC, MENDING_TOUCH],
        "any; 0H Protection Magic; 0H Mending Touch; 0H Murder; 0B Grizzly Bears; 0B Plains*2; 0B Forest; 0B Swamp*3; libs Forest*4",
    );
    exec(
        &mut g,
        "play 0 t=3 pay=4,5; play 1 t=3 pay=6; play 2 t=3 pay=7..=9 prio; to_choice; pick 1",
    );
    assert!(shield_spent(&advance(&mut g)));
    check(&g, "zone 3=B; ctr 3:shield=0");
    // Lightning Bolt: the shield counter is chosen over Shieldmate's Blessing.
    let mut g = setup(
        &[PROTECTION_MAGIC, SHIELDMATES_BLESSING],
        "any; 0H Protection Magic; 0H Shieldmate's Blessing; 0H Lightning Bolt; 0B Grizzly Bears; 0B Plains*3; 0B Mountain; libs Forest*4",
    );
    exec(
        &mut g,
        "play 0 t=3 pay=4,5; play 1 t=3 pay=6; play 2 t=3 pay=7 prio; to_choice",
    );
    let d = g.req();
    let context = crate::checked_decision_labels(&g, &d)
        .decision_context
        .unwrap();
    let shield = context.candidates.iter().position(|c| {
        c.hit.as_ref().is_some_and(|h| {
            h.kind == DamageEffectKind::ShieldCounter
                && h.label.as_deref() == Some("Shield counter")
        })
    });
    exec(&mut g, &format!("pick {}", shield.unwrap()));
    assert!(shield_spent(&advance(&mut g)));
    check(&g, "zone 3=B; dmg 3=0; ctr 3:shield=0");
    // Soulcoil Viper returns Bears with a finality counter; Disfigure kills it.
    let mut g = setup(
        &[SOULCOIL_VIPER],
        "0B Soulcoil Viper; 0G Grizzly Bears; 0H Disfigure; 0B Swamp*2; libs Forest*4",
    );
    exec(
        &mut g,
        "use 0 t=1 pay=3; play 2 t=1 pay=4 prio; pass 3; req; pass",
    );
    let events = advance(&mut g);
    assert!(
        events.iter().any(
            |e| matches!(e, Moved { to: Zone::Exile, replaced: Some(r), .. }
        if matches!(r.proposed, Zone::Graveyard { .. }) && r.by == [VisibleMoveReason::Finality])
        ),
        "{events:?}"
    );
    check(&g, "zone 1=E");
}

#[test]
fn counterspell_mana_leak_stifle_and_shield_bypass_scenarios() {
    run_cases(&[
        (
            "counterspell moves normal spell to graveyard",
            &[COUNTERSPELL, THINK_TWICE],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Counterspell; 0B Island*3; 1B Island*2; libs Forest*4",
            "cast 0; pay 2,3; pass; cast 1; chk offer_count=1; t s0; pay 5,6; pass 4; req",
            "stack=0; zone 0=G0; zone 1=G1; lib 0=4",
        ),
        (
            "counterspell moves flashback spell to exile",
            &[COUNTERSPELL, THINK_TWICE],
            "any; profile=r4-counter-regeneration; 0G Think Twice; 1H Counterspell; 0B Island*3; 1B Island*2; libs Forest*4",
            "cast 0; pay 2..=4; pass; cast 1; t s0; pay 5,6; pass 4; req",
            "stack=0; zone 0=E; zone 1=G1; lib 0=4",
        ),
        (
            "mana leak declined counters spell",
            &[THINK_TWICE, MANA_LEAK],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Mana Leak; 0B Island*5; 1B Island*2; libs Forest*4",
            "cast 0; pay 2,3; pass; cast 1; t s0; pay 7,8; pass 4; req; chk reason=0:OptionalEffect; recover; opt n; req",
            "zone 0=G0; lib 0=4",
        ),
        (
            "mana leak paid lets spell resolve",
            &[THINK_TWICE, MANA_LEAK],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Mana Leak; 0B Island*5; 1B Island*2; libs Forest*4",
            "cast 0; pay 2,3; pass; cast 1; t s0; pay 7,8; pass 4; req; chk reason=0:OptionalEffect; recover; opt y; pay 4..=6; req; chk zone 0=S; pass 4; req",
            "zone 0=G0; lib 0=3",
        ),
        (
            "stifle counters activated ability",
            &[DRUDGE_SKELETONS, STIFLE],
            "any; profile=r4-counter-regeneration; 0B Drudge Skeletons; 1H Stifle; 0B Swamp; 1B Island; libs Forest*4",
            "act 0; pay 2; pass; cast 1; t s0; pay 3; pass 4; req",
            "stack=0; zone 0=B; tap 2=y",
        ),
        (
            "terror cant be regenerated bypasses shield",
            &[MENDING_TOUCH, TERROR],
            "any; profile=r4-counter-regeneration; 0B Grizzly Bears; 0H Mending Touch; 0H Terror; 0B Forest; 0B Swamp*2; libs Forest*4",
            "play 1 t=0 pay=3; play 2 t=0 pay=4,5",
            "zone 0=G0",
        ),
        (
            "Decree bypasses the shield and draws only for creatures actually destroyed",
            &[MENDING_TOUCH, DECREE, REIVER],
            "0B Grizzly Bears; 0H Mending Touch; 0H Decree of Pain; 0B Forest; 0B Swamp*8; 1B Reiver Demon; 1B Darksteel Myr; libs Forest*4",
            "play 1 t=0 pay=3; play 2 pay=4..=11",
            "zone 0=G0; zone 12=G1; zone 13=B; hand 0=2",
        ),
        (
            "zero toughness bypasses regeneration shield",
            &[MENDING_TOUCH],
            "any; profile=r4-counter-regeneration; 0B Grizzly Bears; 0H Mending Touch; 0H Disfigure; 0B Forest; 0B Swamp*2; libs Forest*4",
            "play 1 t=0 pay=3; play 2 t=0 pay=4",
            "zone 0=G0",
        ),
        (
            "a shield counter replaces Decree's destruction though it can't be regenerated",
            &[PROTECTION_MAGIC, DECREE],
            "0H Protection Magic; 0H Decree of Pain; 0B Grizzly Bears; 1B Grizzly Bears; 0B Plains*2; 0B Swamp*8; libs Forest*4",
            "play 0 t=2 pay=4,5; play 1 pay=6..=13",
            "zone 2=B; ctr 2:shield=0; zone 3=G1",
        ),
        (
            "one shield counter prevents both blockers' damage",
            &[PROTECTION_MAGIC],
            "0H Protection Magic*2; 0B Grizzly Bears; 0B Plains*4; 1B Grizzly Bears*2; libs Forest*4",
            "play 0 t=2 pay=3,4; play 1 t=2 pay=5,6; atk 2->1; blk 7->2,8->2; to_choice; dmg_dist 7=2,8=0; req",
            "zone 2=B; dmg 2=0; ctr 2:shield=1; zone 7=G1",
        ),
        (
            "a finality counter exiles the returned creature as it dies",
            &[SOULCOIL_VIPER],
            "0B Soulcoil Viper; 0G Grizzly Bears; 0H Disfigure; 0B Swamp*2; libs Forest*4",
            "use 0 t=1 pay=3; play 2 t=1 pay=4",
            "zone 0=G0; zone 1=E",
        ),
    ]);
}

#[test]
fn uncounterable_outcome_regeneration_forgeries_and_halfling_mana() {
    // Thrun uncounterable: CounterPrevented outcome, viewer Candidate::Stack check, forged "countered" rejected.
    let mut g = setup(
        &[THRUN_THE_LAST_TROLL, COUNTERSPELL],
        "any; profile=r4-counter-regeneration; 0H Thrun, the Last Troll; 1H Counterspell; 0B Forest*4; 1B Island*2; libs Forest*4",
    );
    exec(&mut g, "cast 0; pay 2..=5");
    let target = g.state.rules.stack[0].id;
    exec(&mut g, "pass; cast 1; req");
    assert!(matches!(
        g.next_test_viewer_decision().candidates.as_slice(),
        [Candidate::Stack { .. }]
    ));
    exec(&mut g, "t s0; pay 6,7; pass 4");
    for _ in 0..50 {
        if matches!(&g.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
        g.advance(Budget::new(1));
    }
    let Frame::Resolve { frame } = &g.state.rules.frame else {
        panic!("resolve")
    };
    assert!(
        matches!(frame.outcomes.as_slice(), [InstructionOutcome::CounterPrevented { target: id }] if *id == target)
    );
    check(&g, "zone 0=S");
    reject_forged(
        &g,
        |s| {
            s["frame"]["frame"]["outcomes"][0]["outcome"] = "countered".into();
            s["frame"]["frame"]["outcomes"][0]["movement"] = serde_json::Value::Null;
        },
        "snapshot counter outcome invariant",
    );
    exec(&mut g, "req; pass 4; req; chk zone 0=B");

    // Regeneration shield clears damage, taps recipient, consumes 1 of 2 shields, rejects 4 forged states & handles concede mid-batch.
    let mut g = setup(
        &[MENDING_TOUCH],
        "any; profile=r4-counter-regeneration; 1B Colossal Dreadmaw; 0H Lightning Bolt; 0H Mending Touch; 0H Murder; 0B Mountain; 0B Forest; 0B Swamp*3; 0B Grizzly Bears; 0H Mending Touch; 0B Forest; libs Forest*4",
    );
    let (target, other) = (g.obj(0), g.obj(9));
    exec(
        &mut g,
        "play 1 t=0 pay=4; chk dmg 0=3; play 2 t=0 pay=5; restore",
    );
    reject_forged(
        &g,
        |s| s["effects"][0]["kind"]["target"]["incarnation"] = 999.into(),
        "effect definition/provenance invariant",
    );
    reject_forged(
        &g,
        |s| s["effects"][0]["duration"]["turn"] = 0.into(),
        "effect state identity invariant",
    );
    let handles: Vec<_> = (0..4)
        .map(|v| g.handle_for(PlayerId(v), other).unwrap())
        .collect();
    reject_forged(
        &g,
        |s| {
            s["effects"][0]["kind"]["target"] = serde_json::to_value(other).unwrap();
            s["effects"][0]["target_handles"] = serde_json::to_value(&handles).unwrap();
        },
        "snapshot is not reachable from this scenario's accepted inputs",
    );
    let shield = g.state.rules.effects[0].id;
    exec(&mut g, "play 10 t=0 pay=11");
    let next_shield = g.state.rules.effects[1].id;
    g.actual_journal = Some(Box::default());
    exec(&mut g, "play 3 t=0 pay=6..=8 prio; pass 4");
    for _ in 0..32 {
        if matches!(g.state.rules.frame, Frame::SettleBatch { .. }) {
            break;
        }
        g.advance(Budget::new(1));
    }
    assert!(matches!(g.state.rules.frame, Frame::SettleBatch { .. }));
    assert_recoverable((&g).into());
    reject_forged(
        &g,
        |s| s["frame"]["batch"]["occurrences"][0]["object"] = serde_json::to_value(other).unwrap(),
        "event batch producer mismatch",
    );
    let mut dep = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(
        &mut dep,
        "concede 1; recover; req; chk reason=Priority; chk live 1=n; recover",
    );
    assert!(dep.zone(target).is_none() && dep.state.rules.effects.is_empty());
    exec(
        &mut g,
        "req; chk reason=Priority; chk zone 0=B; chk tap 0=y; chk dmg 0=0; recover",
    );
    assert!(matches!(&g.state.rules.effects[..], [e] if e.id == next_shield));
    let tap = g.actual_journal.take().unwrap().actuals.into_iter().find(|m| matches!(m.facet(FacetKind::TapStatus), Some(Facet::TapStatus { object, tapped: true, .. }) if *object == target)).unwrap();
    assert!(
        tap.lineage.as_ref().unwrap().resolved_effect == Some(shield) && tap.produced_by_effect()
    );

    // Delighted Halfling: restricted mana protects legendary Isamaru, cannot pay nonlegendary Elves.
    let mut g = setup(
        &[DELIGHTED_HALFLING, COUNTERSPELL],
        "any; profile=r4-counter-regeneration; 0B Delighted Halfling; 0H Isamaru, Hound of Konda; 0H Llanowar Elves; 0B Forest; 1H Counterspell; 1B Island*2; libs Forest*4",
    );
    exec(&mut g, "mana 0; pick 1; col W; mana 3; restore");
    let bucket = g.state.rules.players[0].restricted_mana.clone();
    assert_eq!(bucket.len(), 1);
    let mut nonleg = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut nonleg, "cast 2");
    let Shape::Pay { pool, .. } = nonleg.req().shape else {
        panic!("pay")
    };
    assert!(pool.restricted.is_empty());
    Driver::answer(
        &mut nonleg,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::answer(
        &mut nonleg,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::from([(Color::G, 1.into())]),
            },
        },
    );
    exec(&mut nonleg, "req; recover");
    assert!(
        !nonleg.state.rules.stack[0].mana_uncounterable
            && nonleg.state.rules.players[0].restricted_mana == bucket
    );
    exec(&mut g, "cast 1");
    let Shape::Pay { pool, .. } = g.req().shape else {
        panic!("pay")
    };
    assert_eq!(pool.restricted, bucket);
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: true,
            },
        },
    );
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::SpendRestricted {
                unrestricted: BTreeMap::new(),
                restricted: bucket,
            },
        },
    );
    exec(&mut g, "req");
    assert!(g.state.rules.stack[0].mana_uncounterable);
    exec(
        &mut g,
        "pass; cast 4; t s0; pay 5,6; pass 4; req; chk stack=1; recover",
    );
}
