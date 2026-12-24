//! Planeswalker loyalty timing/limits, combat damage death, legend rule, trample excess, and proliferate.
//! CR 120.3c, 306.5b, 506.4c, 508.1b, 606.3-4, 701.34a, 702.19b, 704.5i-j.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

pub(super) const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
pub(crate) const FREYALISE: &str = record!("659dfdbf-5e9d-4828-a967-348cb3bcf05a");
const CONTENTIOUS_PLAN: &str = record!("2fc6de19-9d04-422b-90bc-eee2f9f8c84c");

fn jace_loyalty(g: &Game, seat: u8) -> Quantity {
    g.observe_seat(seat)
        .view
        .objects
        .iter()
        .find(|o| {
            o.oracle_id == "cc2b6e58-2d6f-495e-95f3-9496105c4cba" && o.zone == Zone::Battlefield
        })
        .unwrap()
        .loyalty_counters
        .clone()
}

/// CR 306.5b, 606.3-4, 701.34a, 704.5j: Jace enters with 3 loyalty, offers affordable abilities
/// once per turn, enforces legend rule on a second copy, and proliferates loyalty cleanly.
#[test]
fn planeswalker_loyalty_limits_legend_rule_and_proliferate() {
    let mut g = setup(&[JACE], "0H Jace Beleren; 0B Island*3; libs Island*4");
    exec(&mut g, "play 0 pay=1,2,3 check");
    assert_eq!(jace_loyalty(&g, 0), 3.into());
    check(&g, "can_act 0.0=y; can_act 0.1=y; can_act 0.2=n");
    exec(&mut g, "use 0.1 t=p0 check");
    assert_eq!(jace_loyalty(&g, 0), 2.into());
    check(&g, "can_act 0.0=n; can_act 0.1=n");

    // Legend rule keeps the chosen copy at 3 loyalty.
    let mut g = setup(
        &[JACE],
        "0B Jace Beleren; 0H Jace Beleren; 0B Island*3; libs Island*4",
    );
    exec(&mut g, "play 1 pay=2,3,4 prio; choice");
    assert!(matches!(g.req().reason, Reason::LegendRule { .. }));
    exec(&mut g, "pickc 1; req; recover");
    assert_eq!(jace_loyalty(&g, 0), 3.into());
    check(&g, "zone 0=G0; zone 1=B");

    // Proliferate increments loyalty 3 -> 4 without duplicating Loyalty in generic counters.
    let mut g = setup(
        &[JACE, CONTENTIOUS_PLAN],
        "0B Jace Beleren; 0H Contentious Plan; 0B Island*2; libs Island*4",
    );
    let jace = g.obj(0);
    exec(&mut g, "play 1 pay=2,3 prio");
    crate::proliferate(&mut g, 0, &[(jace, true)], None);
    exec(&mut g, "settle");
    assert_eq!(jace_loyalty(&g, 0), 4.into());
    assert!(
        g.observe_seat(0)
            .view
            .objects
            .iter()
            .all(|o| { o.counters.iter().all(|c| c.kind != "loyalty") })
    );
}

/// CR 120.3c, 506.4c, 508.1b, 702.19b, 704.5i: unblocked combat damage removes loyalty and kills
/// Jace without hurting defender's life; trample excess goes to Jace (requiring lethal on blocker)
/// and never spills to the defending player if Jace leaves before damage.
#[test]
fn planeswalker_combat_damage_death_and_trample_excess() {
    let mut g = setup(
        &[JACE],
        "0B Grizzly Bears*2; 1B Jace Beleren; libs Island*4",
    );
    let jace = g.obj(2);
    exec(&mut g, "to Attackers");
    let d = g.req();
    let idx = d.index(&Candidate::Object { object: jace }).unwrap();
    g.reply(
        &d,
        Answer::Pick {
            picks: vec![vec![idx], vec![idx]],
        },
    );
    exec(&mut g, "blk -; to CombatDamage; req; recover");
    check(&g, "zone 2=G1; life 1=40");
    let cause = g
        .trace()
        .records
        .iter()
        .find_map(|r| match &r.record {
            EvidenceRecord::Batch { batch } => batch.occurrences.iter().find_map(|occ| {
                matches!(
                    occ.actual,
                    EventFacts {
                        damage: Some(DamageSettlement { .. }),
                        ..
                    }
                )
                .then(|| {
                    occ.counter_changes.iter().find(|c| {
                        c.holder
                            == CounterHolder::Object {
                                object: jace,
                                controller: PlayerId(1),
                            }
                    })
                })
                .flatten()
            }),
            _ => None,
        })
        .expect("combat damage loyalty removal");
    assert_eq!(
        (
            cause.counter.clone(),
            cause.previous.clone(),
            cause.current.clone()
        ),
        (mtg_contracts::kir::CounterKind::Loyalty, 3.into(), 0.into())
    );

    for removed in [false, true] {
        let mut g = setup(
            &[JACE],
            "0B Colossal Dreadmaw; 1B Jace Beleren; 1B Grizzly Bears; 1H Regress; 1B Island*3; libs Island*4",
        );
        let (atk, def, blk) = (g.obj(0), g.obj(1), g.obj(2));
        exec(&mut g, "to Attackers");
        let d = g.req();
        let idx = d.index(&Candidate::Object { object: def }).unwrap();
        g.reply(
            &d,
            Answer::Pick {
                picks: vec![vec![idx]],
            },
        );
        exec(&mut g, "blk 2->0");
        if removed {
            exec(&mut g, "pass; play 3 t=1 pay=4,5,6 check");
        } else {
            let d = g.pass_until(|_, d| {
                d.reason
                    == Reason::CombatDamage {
                        source: atk,
                        power: 6.into(),
                    }
            });
            assert!(
                d.candidates
                    .iter()
                    .all(|c| matches!(c, Candidate::Object { .. }))
            );
            assert!(
                g.respond(
                    d.player,
                    d.id,
                    d.damage_to(vec![(blk, 1.into()), (def, 5.into())])
                )
                .is_err()
            );
            let Shape::Distribute {
                default_amounts, ..
            } = &d.shape
            else {
                panic!()
            };
            assert_eq!(
                Answer::Distribute {
                    amounts: default_amounts.clone()
                },
                d.damage_to(vec![(blk, 2.into()), (def, 4.into())])
            );
            g.reply(&d, d.damage_to(vec![(blk, 4.into()), (def, 2.into())]));
        }
        exec(&mut g, "to CombatDamage; req; recover");
        check(&g, "life 1=40; zone 2=G1");
        if !removed {
            assert_eq!(jace_loyalty(&g, 1), 1.into());
        }
    }
}

/// CR 114.2–5, 800.4a: each emblem functions after its creator leaves, until its owner leaves.
#[test]
fn command_zone_emblems() {
    const OB: &str = record!("65481ae1-54b2-44d2-91e1-20cd486386da");
    const ELSPETH: &str = record!("05e6b243-48a6-4a42-bc5f-413441de9c33");
    let mut g = setup(
        &[OB],
        "0B Ob Nixilis Reignited; 1B Ob Nixilis Reignited; libs Island*12",
    );
    exec(&mut g, "concede 3; req");
    for _ in 0..3 {
        exec(&mut g, "use 0.0; to_main 1; use 1.0; to_main 0");
    }
    exec(
        &mut g,
        "use 0.2 t=p2; to_main 1; use 1.2 t=p2; to Upkeep; choice",
    );
    check(&g, "zone 0=G0; zone 1=G1; life 2=38; triggers=2");
    let emblems = g.observe_seat(0).view.emblems;
    assert_eq!(emblems.len(), 2);
    assert!(emblems.iter().all(|row| {
        row.owner == PlayerId(2)
            && row.creator.as_deref() == Some("65481ae1-54b2-44d2-91e1-20cd486386da")
            && row
                .abilities
                .iter()
                .any(|line| line.contains("Whenever a player draws a card, you lose 2 life."))
    }));
    exec(&mut g, "restore; order 0,1; req; recover; settle_stack");
    check(&g, "life 0=37; life 1=37; life 2=34");
    exec(&mut g, "concede 2; to_main 0");
    check(&g, "life 0=37; life 1=37; triggers=0");
    assert!(g.observe_seat(1).view.emblems.is_empty());

    mtg_witness::run(
        &[ELSPETH],
        "0B Elspeth, Sun's Champion; 0B Grizzly Bears",
        "use 0.0; to_main 0; use 0.0; to_main 0; use 0.0; to_main 0; use 0.2",
        "zone 0=G0; pt 1=4/4; has_kw 1=Flying",
    );
    // CR 903.3a, 113.6n: "can be your commander" works only in deck
    // construction, so the rest of Freyalise plays as printed.
    mtg_witness::run(
        &[FREYALISE],
        "0B Freyalise, Llanowar's Fury",
        "use 0.0; settle",
        "tok 0:Elf Druid Token=1; ctr 0:loyalty=5",
    );
}

/// CR 114.3, 114.4: an emblem's triggered ability targets as a colorless
/// source without types, searches, and makes a player sacrifice.
#[test]
fn an_emblem_targets_searches_and_makes_players_sacrifice() {
    const TEFERI: &str = record!("f2f165b6-ef0a-42ad-9352-ba68be8248b0");
    const SORIN: &str = record!("1f1f1ae7-dd00-4825-832e-3a049cf8ce73");
    const TEZZERET: &str = record!("e22824cf-07a1-4c83-b6c4-9d8fcff3892f");
    mtg_witness::run_cases(&[
        (
            "a target",
            &[TEFERI],
            "any; 0B Teferi, Hero of Dominaria; 1B Grizzly Bears; 2B Grizzly Bears; libs Island*12",
            "use 0.0; to_main 0; use 0.0; to_main 0; use 0.0; to_main 0; use 0.0; to_main 0; \
             use 0.2; to_turn 1; to_choice; restore; t 1; settle_stack",
            "zone 0=G0; zone 1=E; zone 2=B",
        ),
        (
            "a sacrifice",
            &[SORIN],
            "0B Sorin, Solemn Visitor; 1B Grizzly Bears*2; libs Island*20",
            "use 0.0; to_main 0; use 0.0; to_main 0; use 0.2; to_choice; restore; pickc 1; \
             settle_stack",
            "zone 0=G0; zone 1=G1; zone 2=B",
        ),
        (
            "a search",
            &[TEZZERET],
            "0B Tezzeret, Artifice Master; libs Island*20",
            "use 0.0; to_main 0; use 0.0; to_main 0; use 0.0; to_main 0; use 0.0; to_main 0; \
             use 0.2; to_choice; restore; pickc 10; settle_stack",
            "zone 0=G0; zone 10=B; zone 11=L0",
        ),
    ]);
}
