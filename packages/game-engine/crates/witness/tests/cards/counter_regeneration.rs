//! CR 608.2b, 118.12, 700.2d, 701.6, 701.19, 702.34a, 702.89a, 704.5f-h, 122.1c, 122.1h: counterspells, uncounterable, regeneration shields, shield and finality counters, Halfling mana.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, reject_forged, run_cases, setup};
use std::collections::BTreeMap;

const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const THRUN_THE_LAST_TROLL: &str = record!("1149e5ac-554a-41b1-84ae-bac42579c1aa");
const MYSTIC_CONFLUENCE: &str = record!("cd11c27b-9368-4622-bc5a-2e0b993cc42b");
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

/// CR 122.1c, 122.1h, 616.1: spent shield counters and finality redirects are published.
#[test]
fn shield_and_finality_counters_publish_what_they_replaced() {
    use {VisibleTableEvent::*, mtg_contracts::kir::CounterKind::Shield};
    let rows: [(&[&str], &str, &str, &str); 3] = [
        // Murder: the replacement order replays the instruction's settling batch.
        (
            &[PROTECTION_MAGIC, MENDING_TOUCH],
            "any; 0H Protection Magic; 0H Mending Touch; 0H Murder; 0B Grizzly Bears; 0B Plains*2; 0B Forest; 0B Swamp*3; libs Forest*4",
            "play 0 t=3 pay=4,5; play 1 t=3 pay=6; play 2 t=3 pay=7..=9 prio; to_choice; pick 1",
            "zone 3=B; ctr 3:shield=0",
        ),
        (
            &[PROTECTION_MAGIC, SHIELDMATES_BLESSING],
            "any; 0H Protection Magic; 0H Shieldmate's Blessing; 0H Lightning Bolt; 0B Grizzly Bears; 0B Plains*3; 0B Mountain; libs Forest*4",
            "play 0 t=3 pay=4,5; play 1 t=3 pay=6; play 2 t=3 pay=7 prio; to_choice",
            "zone 3=B; dmg 3=0; ctr 3:shield=0",
        ),
        (
            &[SOULCOIL_VIPER],
            "0B Soulcoil Viper; 0G Grizzly Bears; 0H Disfigure; 0B Swamp*2; libs Forest*4",
            "use 0 t=1 pay=3; play 2 t=1 pay=4 prio; pass 3; req; pass",
            "zone 0=G0; zone 1=E",
        ),
    ];
    for (cards, board, script, after) in rows {
        let mut g = setup(cards, board);
        exec(&mut g, script);
        if script.ends_with("to_choice") {
            let d = g.req();
            let labels = crate::checked_decision_labels(&g, &d).decision_context;
            let shield = labels.unwrap().candidates.iter().position(|c| {
                let h = c.hit.as_ref().unwrap();
                h.kind == DamageEffectKind::ShieldCounter
                    && h.label.as_deref() == Some("Shield counter")
            });
            exec(&mut g, &format!("pick {}", shield.unwrap()));
        }
        let events = g.advance_with_table_events(Budget::unlimited()).1[0].clone();
        let published = |e: &_| match e {
            CountersChanged {
                counter: Shield,
                current,
                ..
            } => *current == Quantity::zero(),
            Moved {
                replaced: Some(r), ..
            } => r.by == [VisibleMoveReason::Finality],
            _ => false,
        };
        assert!(events.iter().any(published), "{events:?}");
        // CR 704.3: the weakened creature dies after the spell has left the stack.
        assert!(
            cards != [SOULCOIL_VIPER]
                || matches!(&events[..], [.., Batch { cause: VisibleBatchCause::Resolution { stack } }, Departed { handle, .. }, Batch { cause: VisibleBatchCause::StateBased }, died] if stack == handle && published(died)),
            "{events:?}"
        );
        check(&g, after);
    }
}

#[test]
fn counterspell_confluence_stifle_and_shield_bypass_scenarios() {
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
            "mystic confluence counters unless paid each time",
            &[THINK_TWICE, MYSTIC_CONFLUENCE],
            "any; profile=r4-counter-regeneration; 0H Think Twice; 1H Mystic Confluence; 0B Island*8; 1B Island*5; libs Forest*4",
            "cast 0; pay 2,3; pass; cast 1; mode 0,0,2; t s0,s0; pay 10..=14; pass 4; req; chk reason=0:OptionalEffect; recover; opt y; pay 4..=6; req; chk reason=0:OptionalEffect; opt n; req",
            "zone 0=G0; lib 0=4; lib 1=3",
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
    exec(&mut nonleg, "finish_undo; req; recover");
    assert_eq!(nonleg.state.rules.players[0].restricted_mana, bucket);
    exec(
        &mut nonleg,
        "pass; cast 4; t s0; pay 5,6; pass 4; req; chk stack=0; chk zone 2=G0",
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
    exec(
        &mut g,
        "req; pass; cast 4; t s0; pay 5,6; pass 4; req; chk stack=1; recover",
    );
}

const HYENA_UMBRA: &str = record!("354affb3-1be7-4a9e-91da-2989eb54f62d");
const MOSSBRIDGE_TROLL: &str = record!("87aa466e-7985-40ff-bef6-dcae35fe0106");
const KAYAS_WRATH: &str = record!("bc8de6c7-c69d-4add-8f25-825d945874f9");
const GAZE_OF_GRANITE: &str = record!("103d9ad0-d655-4bd5-a899-e9f8869e333d");
const GIANT_OX: &str = record!("b42bdf54-9055-405c-87e6-0912dbe2bd68");

/// CR 616.1, 701.19b-c, 702.89a, 704.7: static abilities that replace a destruction.
#[test]
fn umbra_armor_and_static_regeneration_replace_destruction() {
    let wave = "0B Grizzly Bears; 1B Grizzly Bears; 0B Llanowar Elves; 0H Hyena Umbra*4; 0H Kaya's Wrath; 0B Plains*6; 0B Swamp*2; libs Forest*4";
    run_cases(&[
        (
            "lethal damage destroys the Aura instead",
            &[HYENA_UMBRA],
            "0B Grizzly Bears; 0H Hyena Umbra; 0H Lightning Bolt; 0B Plains; 0B Mountain; libs Forest*4",
            "play 1 t=0 pay=3; chk pt 0=3/3; play 2 t=0 pay=4",
            "zone 0=B; tap 0=n; dmg 0=0; pt 0=2/2; zone 1=G0; inc 1=3",
        ),
        (
            "Terror withholds the regeneration shield, not the Aura",
            &[HYENA_UMBRA, MENDING_TOUCH, TERROR],
            "0B Grizzly Bears; 0H Hyena Umbra; 0H Mending Touch; 0H Terror; 0B Plains; 0B Forest; 0B Swamp*2; libs Forest*4",
            "play 1 t=0 pay=4; play 2 t=0 pay=5; play 3 t=0 pay=6,7",
            "zone 0=B; tap 0=n; zone 1=G0",
        ),
        (
            "each creature's controller chooses its Aura, and Kaya's Wrath counts neither",
            &[HYENA_UMBRA, KAYAS_WRATH],
            wave,
            "play 3 t=0 pay=8; play 4 t=0 pay=9; play 5 t=1 pay=10; play 6 t=1 pay=11; play 7 pay=12..=15 prio; to_choice; chk reason=0:Replacement; pick 1; restore; to_choice; chk reason=1:Replacement; recover; pick 0; settle",
            "zone 0=B; zone 1=B; attach 3=0; zone 4=G0; zone 5=G0; attach 6=1; zone 2=G0; life 0=41; life 1=40",
        ),
        (
            "a wipe that also destroys the Aura destroys it once",
            &[HYENA_UMBRA, GAZE_OF_GRANITE],
            "0B Grizzly Bears; 0H Hyena Umbra; 0H Gaze of Granite; 0B Plains; 0B Swamp*4; 0B Forest; libs Forest*4",
            "play 1 t=0 pay=3; play 2 x=2 pay=4..=8",
            "zone 0=B; inc 1=3; zone 1=G0",
        ),
        (
            "a departing player's Aura and creature leave the open choice",
            &[HYENA_UMBRA, KAYAS_WRATH],
            "1B Grizzly Bears; 0B Grizzly Bears; 0H Hyena Umbra; 1H Hyena Umbra; 1H Kaya's Wrath; 0B Plains; 1B Plains*3; 1B Swamp*2; libs Forest*4",
            "play 2 t=0 pay=5; to_turn 1; to PrecombatMain; play 3 t=0 pay=6; play 4 pay=7..=10 prio; to_choice; chk reason=1:Replacement; concede 0; recover; settle",
            "zone 0=B; zone 3=G1; live 0=n; life 1=40",
        ),
        (
            "Mossbridge Troll regenerates each time until it can't be regenerated",
            &[MOSSBRIDGE_TROLL, TERROR],
            "0B Mossbridge Troll; 0H Murder*2; 0H Terror; 0B Swamp*8; libs Forest*4",
            "play 1 t=0 pay=4..=6; chk zone 0=B; chk tap 0=y; play 2 t=0 pay=7..=9; chk zone 0=B; recover; play 3 t=0 pay=10,11",
            "zone 0=G0",
        ),
        (
            "total power 9 is refused though Giant Ox would crew with its toughness",
            &[MOSSBRIDGE_TROLL, GIANT_OX],
            "0B Mossbridge Troll; 0B Giant Ox; 0B Colossal Dreadmaw; 0B Grizzly Bears; 0B Llanowar Elves; libs Forest*4",
            "req",
            "can_act 0=n",
        ),
        (
            "total power 10 is paid",
            &[MOSSBRIDGE_TROLL, GIANT_OX],
            "0B Mossbridge Troll; 0B Giant Ox; 0B Colossal Dreadmaw; 0B Grizzly Bears*2; libs Forest*4",
            "chk can_act 0=Tap other creatures with total power 10 or greater: Give +20/+20=-; act 0; req; chk detail 0=Tap other creatures with total power 10 or greater; recover; pickc 4,2,3; req; recover; settle",
            "pt 0=25/25; tap 0=n; tap 1=n; tap 2=y; tap 3=y; tap 4=y",
        ),
    ]);

    // Static regeneration records its tap, and the choice names each result.
    let mut g = setup(
        &[HYENA_UMBRA, MOSSBRIDGE_TROLL],
        "0B Mossbridge Troll; 0H Hyena Umbra; 0H Murder; 0B Plains; 0B Swamp*3; libs Forest*4",
    );
    exec(
        &mut g,
        "play 1 t=0 pay=3; play 2 t=0 pay=4..=6 prio; to_choice",
    );
    let d = g.req();
    let context = crate::checked_decision_labels(&g, &d).decision_context;
    let labels: Vec<_> = (context.unwrap().candidates.into_iter().map(|c| c.text)).collect();
    assert_eq!(labels[..2], ["Regenerate", "Destroy Hyena Umbra instead"]);
    g.actual_journal = Some(Box::default());
    exec(
        &mut g,
        "pick 0; settle; chk zone 0=B; chk attach 1=0; chk tap 0=y",
    );
    let troll = g.obj(0);
    assert!(g.actual_journal.take().unwrap().actuals.iter().any(|m| {
        matches!(m.facet(FacetKind::TapStatus), Some(Facet::TapStatus { object, tapped: true, .. }) if *object == troll)
    }));
}
