//! CR 506.4, 508.1b-d, 509.1b-c, 611.2c, 613.11, 702.111b, 802.3a/4b: combat rules & declaration limits.
use super::evasion::{accepts, attack, checked, game, offered, refuses, until};
use mtg_core::{requirement_reason, testkit::*};
use mtg_witness::{check, exec, record, setup};
use std::collections::BTreeMap;

const NORWOOD_RIDERS: &str = record!("1816b87c-73ba-4bfc-a51e-c982381c067d");
const FAMILIAR_GROUND: &str = record!("3b92c4dc-2605-42f4-a374-c3be4de3279e");
const JUGGERNAUT: &str = record!("4ac9116f-36bc-4d71-b696-d6ee064e1d58");
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");
const REVERENCE: &str = record!("60963292-2dee-4b1c-9c1c-c35cf8ea3496");
const STEEL_LEAF_CHAMPION: &str = record!("666af637-9282-4121-962a-048e528f9221");
const BLAZING_ARCHON: &str = record!("82a70e4c-01ed-4280-80e4-86cb2bf6e63d");
const CLOUD_ELEMENTAL: &str = record!("0b751cc7-3a19-4207-9e64-83e18d279588");
const RAMPAGING_CERATOPS: &str = record!("91d01119-9b3e-4629-8cf0-bbca2c19a7cc");
const SPIRE_TRACER: &str = record!("9b38ab81-7ee7-4d89-878b-3507e44836ca");
const SACRED_KNIGHT: &str = record!("fe8f5cc0-5849-437f-8d1f-cb191f2fc638");
const HECKLING_FIENDS: &str = record!("4b8fb8dc-f1c5-4994-8a58-4849e7e85539");
const DORAN: &str = record!("a46d96d9-8e59-4777-8208-7730b9e33240");
const TORNADO_ELEMENTAL: &str = record!("822cecd9-f93e-4fd4-a496-9bec653b4099");
const INDOMITABLE_MIGHT: &str = record!("069c3c87-81a8-4d2a-ad2f-8d3243d0e3db");
const SIEGE_BEHEMOTH: &str = record!("cadf7be1-4a74-4163-bb2f-6bfbbb557973");
const PALACE_GUARD: &str = record!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b");
const MOAT: &str = record!("42208fea-8c24-451f-861d-6d70c0a7a502");
const TETSUKO_UMEZAWA: &str = record!("ceeeacbc-01b0-4421-aaca-2ce6cdbe45d7");
const KULRATH_KNIGHT: &str = record!("f3d1b2e9-6ede-416d-937b-2063ea278d2f");
const SILENT_ARBITER: &str = record!("1cdf30de-d88c-421a-80df-4917bbd2f09e");
const CRAWLSPACE: &str = record!("2296370c-fe34-4df6-92a5-260f1634bede");
const GHOSTLY_PRISON: &str = record!("e828b189-0e8f-43b8-b909-4c23e742e028");
const BIDENT: &str = record!("e1afaef7-9fa3-4662-a95f-adfb0da9fd11");

const SOURCES: &[&str] = &[
    NORWOOD_RIDERS,
    FAMILIAR_GROUND,
    JUGGERNAUT,
    SILHANA_LEDGEWALKER,
    REVERENCE,
    STEEL_LEAF_CHAMPION,
    BLAZING_ARCHON,
    CLOUD_ELEMENTAL,
    RAMPAGING_CERATOPS,
    SPIRE_TRACER,
    SACRED_KNIGHT,
];

fn attack_offer(g: &Game, d: &Decision<Rules>) -> BTreeMap<u32, (Vec<u8>, u32)> {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("pick")
    };
    slots
        .iter()
        .map(|s| {
            let Candidate::Object { object } = &d.candidates[s.subject.unwrap() as usize] else {
                panic!("obj")
            };
            let id = (0..16).find(|i| g.obj(*i) == *object).unwrap();
            let mut p: Vec<_> = s
                .allowed
                .iter()
                .map(|a| match &d.candidates[*a as usize] {
                    Candidate::Player { player } => player.0,
                    o => panic!("{o:?}"),
                })
                .collect();
            p.sort_unstable();
            (id, (p, s.min))
        })
        .collect()
}

#[test]
fn blocker_filters_counts_and_combat_damage_assignment() {
    // Blocker filters read current keywords, power, colors, and attacker's flying.
    let mut g = setup(
        SOURCES,
        "any; unstarted; 0B Silhana Ledgewalker; 0B Steel Leaf Champion; 0B Sacred Knight; 0B Spire Tracer; 1B Storm Crow; 1B Grizzly Bears; 1B Royal Assassin; 1B Colossal Dreadmaw; 1B Cloud Elemental; 0B Storm Crow; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1, 2, 3, 9]);
    let off = offered(&g, &d);
    assert_eq!(
        (&off[&4], &off[&5], &off[&6], &off[&7], &off[&8]),
        (&vec![0, 2, 3, 9], &vec![2], &vec![], &vec![1, 2], &vec![9])
    );
    for pair in [(5, 0), (5, 1), (6, 2), (8, 2)] {
        refuses(&mut g, &d, &[pair]);
    }
    accepts(&mut g, &d, &[(4, 0), (5, 2), (7, 1), (8, 9)]);

    // CR 509.1b, 611.3a: after attackers are declared, only the Gnarlid
    // grows to five power. Equality permits a block against either attacker.
    let mut g = setup(
        &[
            record!("586aebf2-4653-49fa-8425-13bd1f511bf0"),
            record!("59324efc-65b7-4b31-89c5-17aed5c7eeb1"),
            STEEL_LEAF_CHAMPION,
        ],
        "0B Aura Gnarlid; 0B Den Protector; 1B Grizzly Bears; 1B Steel Leaf Champion; 0H Giant Growth; 0B Forest",
    );
    exec(&mut g, "atk 0->1,1->1; play 4 t=0 pay=5; to Blockers");
    let d = g.req();
    refuses(&mut g, &d, &[(2, 0)]);
    accepts(&mut g, &d, &[(2, 1), (3, 0)]);

    // Blocker count joint rules (Norwood Riders, Rampaging Ceratops, Familiar Ground).
    let mut g = setup(
        SOURCES,
        "any; unstarted; 0B Norwood Riders; 0B Rampaging Ceratops; 1B Grizzly Bears*3; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1]);
    let Shape::Pick { rules, .. } = &d.shape else {
        panic!("blocks")
    };
    let idx = |id| d.index(&Candidate::Object { object: g.obj(id) }).unwrap();
    assert_eq!(
        rules,
        &vec![
            JointRule::PickedAtLeast {
                candidates: vec![idx(1)],
                count: 3
            },
            JointRule::PickedAtMost {
                candidates: vec![idx(0)],
                count: 1
            }
        ]
    );
    refuses(&mut g, &d, &[(2, 0), (3, 0)]);
    refuses(&mut g, &d, &[(2, 1), (3, 1)]);
    accepts(&mut g, &d, &[(2, 1), (3, 1), (4, 1)]);
    let mut g = setup(
        SOURCES,
        "any; unstarted; 0B Rampaging Ceratops; 0B Grizzly Bears; 0B Familiar Ground; 1B Grizzly Bears*3; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1]);
    for bad in [&[(3, 0)][..], &[(3, 0), (4, 0), (5, 0)], &[(3, 1), (4, 1)]] {
        refuses(&mut g, &d, bad);
    }
    accepts(&mut g, &d, &[(3, 1)]);

    // Bident of Thassa: an opponent's class must attack, read at declaration (CR 611.2c).
    let mut g = setup(
        &[BIDENT],
        "any; unstarted; 0B Grizzly Bears; 1B Bident of Thassa; 1B Island*2; libs Island*8",
    );
    exec(&mut g, "pass; use 1; restore");
    let d = until(&mut g, &Reason::Attackers);
    assert!(attack_offer(&g, &d)[&0] == (vec![1, 2, 3], 1));
    assert!(g.respond(d.player, d.id, d.attack(vec![])).is_err());
    g.reply(&d, d.attack(vec![(g.obj(0), PlayerId(1))]));
    checked(&g);

    // Doran uses toughness for combat damage assignment.
    let mut g = setup(
        &[DORAN],
        "any; unstarted; 0B Doran, the Siege Tower; 1B Storm Crow; 1B Grizzly Bears; libs Island*8",
    );
    let d = attack(&mut g, &[0]);
    accepts(&mut g, &d, &[(1, 0), (2, 0)]);
    let s0 = g.obj(0);
    let d = until(
        &mut g,
        &Reason::CombatDamage {
            source: s0,
            power: 0.into(),
        },
    );
    assert!(matches!(&d.shape, Shape::Distribute { total, .. } if *total == 5.into()));
    checked(&g);
    exec(&mut g, "dmg_dist 1=2,2=3; req; chk dmg 0=4");
    checked(&g);

    // CR 609.4, 510.1b–d: blockers still assign back. The attacker’s controller
    // chooses, even if an opponent controls the Aura.
    mtg_witness::run_cases(&[
        (
            "source",
            &[TORNADO_ELEMENTAL],
            "any; unstarted; 0B Tornado Elemental; 1B Grizzly Bears; libs Island*8",
            "atk 0->1; blk 1->0; to_choice; flag y; req",
            "life 1=34; zone 1=B; dmg 1=0; dmg 0=2",
        ),
        (
            "enchanted creature",
            &[INDOMITABLE_MIGHT],
            "any; unstarted; 0B Grizzly Bears; 1B Grizzly Bears; 1H Indomitable Might; 1B Forest*4; libs Island*8",
            "pass; play 2 t=0 pay=3..=6; atk 0->1; blk 1->0; to_choice; chk reason=0:OptionalEffect; flag n; req",
            "life 1=40; zone 1=G1; dmg 0=2",
        ),
        (
            "each attacking creature separately",
            &[SIEGE_BEHEMOTH],
            "any; unstarted; 0B Siege Behemoth; 0B Grizzly Bears; 1B Grizzly Bears*2; libs Island*8",
            "atk 0->1,1->1; blk 2->0,3->1; to_choice; flag n; req; recover; flag y; req",
            "life 1=38; zone 2=G1; zone 3=B; zone 1=G0",
        ),
    ]);

    // Palace Guard unlimited blocking + joint trample CombatDistribute + candidate labels.
    let mut g = setup(
        &[PALACE_GUARD],
        "any; unstarted; 0B Colossal Dreadmaw*2; 0B Grizzly Bears; 1B Palace Guard; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1, 2]);
    assert!(matches!(&d.shape, Shape::Pick { slots, .. } if slots[0].max == 3));
    refuses(&mut g, &d, &[(3, 0), (3, 0)]);
    accepts(&mut g, &d, &[(3, 0), (3, 1)]);
    let s0 = g.obj(0);
    let d = until(
        &mut g,
        &Reason::CombatDamage {
            source: s0,
            power: 6.into(),
        },
    );
    let Shape::CombatDistribute {
        default_amounts, ..
    } = &d.shape
    else {
        panic!()
    };
    let default = Answer::Distribute {
        amounts: default_amounts.clone(),
    };
    assert_eq!(d.shape.gates_met(&default), [true, true]);
    assert!(d.shape.check(&default).is_ok());
    let labels = crate::checked_decision_labels(&g, &d)
        .decision_context
        .unwrap()
        .candidates;
    assert!(d.candidates.contains(&Candidate::Player {
        player: PlayerId(1)
    }));
    for (c, l) in d.candidates.iter().zip(labels) {
        let want = match c {
            Candidate::Object { object } if matches!(object.card, CardId(0 | 1)) => {
                "Colossal Dreadmaw"
            }
            Candidate::Object { object } if object.card == CardId(3) => "Palace Guard",
            Candidate::Player {
                player: PlayerId(1),
            } => "Seat 2",
            o => panic!("{o:?}"),
        };
        assert!(l.text == want && l.source.is_none());
    }
    checked(&g);
    let dist = |a: [i64; 4]| Answer::Distribute {
        amounts: a.into_iter().map(Quantity::from).collect(),
    };
    assert_eq!(default, dist([4, 2, 0, 6]));
    assert_eq!(d.shape.gates_met(&dist([1, 5, 2, 4])), [false, false]);
    assert!(g.respond(d.player, d.id, dist([1, 5, 2, 4])).is_err());
    g.reply(&d, dist([2, 4, 2, 4]));
    let s3 = g.obj(3);
    let d = until(
        &mut g,
        &Reason::CombatDamage {
            source: s3,
            power: 1.into(),
        },
    );
    g.reply(
        &d,
        d.damage_to(vec![(g.obj(0), 0.into()), (g.obj(1), 1.into())]),
    );
    let _ = until(&mut g, &Reason::Priority);
    check(&g, "life 1=30");
    checked(&g);
}

#[test]
fn combat_rule_reads_and_declaration_limits() {
    use Zone::Battlefield as B;
    use mtg_contracts::kir::CounterKind;
    // Moat, Tetsuko Umezawa, Kulrath Knight (+1/+1 and -1/-1 counters).
    for (cards, counters, atk_want, blk_want) in [
        (
            &[
                ("Moat", 1, B),
                ("Storm Crow", 0, B),
                ("Grizzly Bears", 0, B),
            ][..],
            false,
            Some(vec![1]),
            None,
        ),
        (
            &[
                ("Tetsuko Umezawa, Fugitive", 0, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 1, B),
            ],
            false,
            None,
            Some((vec![0u32, 1], BTreeMap::from([(2, vec![1])]))),
        ),
        (
            &[
                ("Kulrath Knight", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
            ],
            true,
            Some(vec![3]),
            None,
        ),
        (
            &[
                ("Kulrath Knight", 0, B),
                ("Grizzly Bears", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 1, B),
            ],
            true,
            None,
            Some((vec![2], BTreeMap::from([(3, vec![2])]))),
        ),
    ] {
        let mut g = game(&[MOAT, TETSUKO_UMEZAWA, KULRATH_KNIGHT], cards);
        if counters {
            let ts = g.state.rules.timestamps.test_allocate();
            g.state
                .rules
                .objects
                .get_mut(&CardId(1))
                .unwrap()
                .plus_one_counters = 1.into();
            g.state
                .rules
                .objects
                .get_mut(&CardId(2))
                .unwrap()
                .counters
                .push(CounterStack {
                    kind: CounterKind::MinusOneMinusOne,
                    count: 1.into(),
                    timestamp: ts,
                });
            g.refresh_visibility().unwrap();
        }
        let d = until(&mut g, &Reason::Attackers);
        if let Some(want) = atk_want {
            assert_eq!(attack_offer(&g, &d).into_keys().collect::<Vec<_>>(), want);
        } else if let Some((atks, want)) = blk_want {
            g.reply(
                &d,
                d.attack(atks.iter().map(|i| (g.obj(*i), PlayerId(1))).collect()),
            );
            let d = until(&mut g, &Reason::Blockers);
            let mut off = offered(&g, &d);
            off.retain(|_, a| !a.is_empty());
            assert_eq!(off, want);
        }
        if !counters {
            checked(&g);
        }
    }

    // Declaration limits: Silent Arbiter, Crawlspace, Ghostly Prison + Heckling Fiends + Juggernaut.
    enum T {
        A(&'static [(u32, u8)], bool),
        B(&'static [u32], &'static [(u32, u32)], bool),
    }
    const PAID: &[(&str, u8, Zone)] = &[
        ("Heckling Fiends", 0, B),
        ("Juggernaut", 0, B),
        ("Grizzly Bears", 0, B),
        ("Mountain", 0, B),
        ("Mountain", 0, B),
        ("Mountain", 0, B),
        ("Mountain", 0, B),
        ("Mountain", 0, B),
        ("Ghostly Prison", 1, B),
        ("Blazing Archon", 2, B),
        ("Reverence", 3, B),
        ("Silent Arbiter", 1, B),
    ];
    let recs = &[
        SILENT_ARBITER,
        CRAWLSPACE,
        GHOSTLY_PRISON,
        JUGGERNAUT,
        REVERENCE,
        BLAZING_ARCHON,
        HECKLING_FIENDS,
    ];
    #[allow(clippy::type_complexity)]
    let rows: [(&[(&str, u8, Zone)], Vec<T>); 8] = [
        (
            &[
                ("Silent Arbiter", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
            ],
            vec![T::A(&[(1, 1), (2, 1)], false), T::A(&[(1, 1)], true)],
        ),
        (
            &[
                ("Silent Arbiter", 1, B),
                ("Juggernaut", 0, B),
                ("Juggernaut", 0, B),
            ],
            vec![
                T::A(&[], false),
                T::A(&[(1, 1), (2, 1)], false),
                T::A(&[(1, 1)], true),
            ],
        ),
        (
            &[
                ("Crawlspace", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
            ],
            vec![
                T::A(&[(1, 1), (2, 1), (3, 1)], false),
                T::A(&[(1, 1), (2, 1), (3, 2)], true),
            ],
        ),
        (
            &[
                ("Silent Arbiter", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 1, B),
                ("Grizzly Bears", 1, B),
            ],
            vec![
                T::B(&[1], &[(2, 1), (3, 1)], false),
                T::B(&[1], &[(2, 1)], true),
            ],
        ),
        (&PAID[..11], vec![T::A(&[(1, 3)], true)]),
        (&PAID[..11], vec![T::A(&[(1, 3), (2, 1)], true)]),
        (&PAID[..11], vec![T::A(&[(2, 1)], false)]),
        (PAID, vec![T::A(&[(2, 1)], true)]),
    ];
    for (cards, tried) in rows {
        let mut g = game(recs, cards);
        if cards[0].0 == "Heckling Fiends" {
            exec(&mut g, "use 0 t=2; restore");
        }
        let mut d = until(&mut g, &Reason::Attackers);
        let mut attacked = false;
        for t in tried {
            let (ans, ok) = match t {
                T::A(a, ok) => (
                    d.attack(a.iter().map(|(i, s)| (g.obj(*i), PlayerId(*s))).collect()),
                    ok,
                ),
                T::B(a, bl, ok) => {
                    if !attacked {
                        g.reply(
                            &d,
                            d.attack(a.iter().map(|i| (g.obj(*i), PlayerId(1))).collect()),
                        );
                        d = until(&mut g, &Reason::Blockers);
                        attacked = true;
                    }
                    (
                        d.block(bl.iter().map(|(b, a)| (g.obj(*b), g.obj(*a))).collect()),
                        ok,
                    )
                }
            };
            let before = g.snapshot().unwrap();
            assert_eq!(g.respond(d.player, d.id, ans).is_ok(), ok);
            if !ok {
                assert_eq!(g.snapshot().unwrap(), before);
            }
        }
        checked(&g);
    }
}

#[test]
fn goad_weighs_defenders_and_only_elected_attack_costs() {
    let records = &[
        record!("9b084cd4-cc21-4f3a-9ac5-1e1160a31aa6"),
        record!("dbb8a3d9-6b1b-4ad1-b8b9-f92ead03d1d9"),
        record!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd"),
        SILENT_ARBITER,
        CRAWLSPACE,
        super::planeswalker::JACE,
    ];
    // Seat 0 goads all three. Seat 1's Aura adds a second goad to
    // creature 9. Only seat 3 satisfies both player requirements.
    let mut reasons = vec![];
    for (limit, legal, illegal) in [
        (
            "3B Jace Beleren",
            vec![(9, 3), (10, 1), (11, 1)],
            vec![(9, 1), (10, 1), (11, 1)],
        ),
        (
            "3B Propaganda",
            vec![(9, 1), (10, 1), (11, 1)],
            vec![(9, 1), (10, 0), (11, 1)],
        ),
        ("3B Silent Arbiter", vec![(9, 3)], vec![(10, 3)]),
        (
            "3B Silent Arbiter; 3B Propaganda",
            vec![(9, 1)],
            vec![(10, 1)],
        ),
        ("3B Forest", vec![(9, 3), (10, 1), (11, 1)], vec![(9, 3)]),
        (
            "3B Crawlspace",
            vec![(9, 3), (10, 1), (11, 3)],
            vec![(9, 1), (10, 3), (11, 3)],
        ),
    ] {
        let mut g = setup(
            records,
            &format!(
                "any; 0H Disrupt Decorum; 0B Mountain*4; 1H Coercive Impetus; 1B Swamp*3; 2B Grizzly Bears*3; {limit}; libs Forest*8"
            ),
        );
        exec(
            &mut g,
            "play 0 pay=1..=4; to_main 1; play 5 t=9 pay=6..=8; to_main 2; to Attackers; recover",
        );
        let d = g.req();
        let answer = |pairs: Vec<(u32, u8)>| {
            d.attack(
                pairs
                    .into_iter()
                    .map(|(object, seat)| (g.obj(object), PlayerId(seat)))
                    .collect(),
            )
        };
        let illegal = answer(illegal);
        assert!(d.shape.check(&illegal).is_err(), "{limit}");
        let ctx = g.observe_seat(d.player.0).decision_context.unwrap();
        let reason = |a| Some(requirement_reason(&ctx, &d.shape.unmet_requirements(a)?));
        reasons.extend(reason(&illegal));
        if let Shape::Pick { rules, .. } = &d.shape {
            for rule in rules {
                if let mtg_core::JointRule::Maximize { default_picks, .. } = rule {
                    assert!(
                        d.shape
                            .check(&Answer::Pick {
                                picks: default_picks.clone()
                            })
                            .is_ok()
                    );
                }
            }
        }
        let good = answer(legal);
        if limit == "3B Jace Beleren" {
            let mut walker = good.clone();
            let Answer::Pick { picks } = &mut walker else {
                unreachable!()
            };
            picks[d.subjects().iter().position(|id| *id == g.obj(9)).unwrap()] =
                vec![d.index(&Candidate::Object { object: g.obj(12) }).unwrap()];
            assert!(d.shape.check(&walker).is_err());
        }
        assert_eq!(reason(&good), None);
        g.reply(&d, good);
    }
    // CR 701.15b: only a short creature gets a reason; idle creatures sharing
    // a requirement read as one group.
    let nine = "Grizzly Bears must attack, a player other than Seat 1 and Seat 2 if able";
    let goaded = "Grizzly Bears must attack, a player other than Seat 1 if able";
    assert_eq!(
        reasons,
        [
            format!("{nine}."),
            format!("{nine}."),
            "Grizzly Bears ×2 must attack, a player other than Seat 1 if able.".to_owned(),
            format!("{nine}; {goaded}."),
        ]
    );
}
