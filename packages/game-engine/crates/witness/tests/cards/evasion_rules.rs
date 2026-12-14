//! CR 506.4, 508.1b-d, 509.1b-c, 611.2c, 613.11, 702.111b, 802.3a/4b: combat rules & declaration limits.
use super::evasion::{accepts, attack, checked, game, lowered, offered, refuses, until};
use mtg_core::testkit::*;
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
const BOILING_BLOOD: &str = record!("cd55a003-da0d-4522-b08a-d0731b1050c6");
const DORAN: &str = record!("a46d96d9-8e59-4777-8208-7730b9e33240");
const PALACE_GUARD: &str = record!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b");
const MOAT: &str = record!("42208fea-8c24-451f-861d-6d70c0a7a502");
const TETSUKO_UMEZAWA: &str = record!("ceeeacbc-01b0-4421-aaca-2ce6cdbe45d7");
const KULRATH_KNIGHT: &str = record!("f3d1b2e9-6ede-416d-937b-2063ea278d2f");
const SILENT_ARBITER: &str = record!("1cdf30de-d88c-421a-80df-4917bbd2f09e");
const CRAWLSPACE: &str = record!("2296370c-fe34-4df6-92a5-260f1634bede");
const GHOSTLY_PRISON: &str = record!("e828b189-0e8f-43b8-b909-4c23e742e028");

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

    // Heckling Fiends + Boiling Blood: "attacks this turn if able" sets min=1 and refuses empty attack.
    assert!(lowered(BOILING_BLOOD).validate().is_ok());
    let mut g = setup(
        &[HECKLING_FIENDS],
        "any; unstarted; 0B Heckling Fiends; 0B Grizzly Bears; 0B Mountain*3; libs Island*8",
    );
    exec(&mut g, "use 0 t=1; restore");
    let d = until(&mut g, &Reason::Attackers);
    let offer = attack_offer(&g, &d);
    assert!(offer[&1] == (vec![1, 2, 3], 1) && offer[&0].1 == 0);
    let snap = g.snapshot().unwrap();
    assert!(g.respond(d.player, d.id, d.attack(vec![])).is_err() && g.snapshot().unwrap() == snap);
    g.reply(&d, d.attack(vec![(g.obj(1), PlayerId(2))]));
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
    let snap = g.snapshot().unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            d.damage_to(vec![(g.obj(1), 0.into()), (g.obj(2), 0.into())])
        )
        .is_err()
            && g.snapshot().unwrap() == snap
    );
    exec(&mut g, "dmg_dist 1=2,2=3; req; chk dmg 0=4");
    checked(&g);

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
            } => "Player 2",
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
    let mut reasons = vec![];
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
            reasons.extend(draft_reason(&g, &d, &ans));
            let before = g.snapshot().unwrap();
            assert_eq!(g.respond(d.player, d.id, ans).is_ok(), ok);
            if !ok {
                assert_eq!(g.snapshot().unwrap(), before);
            }
        }
        checked(&g);
    }
    // CR 508.1d: only drafts short on requirements alone get a reason.
    let jug = "Juggernaut attacks each combat if able";
    assert_eq!(
        reasons,
        [
            format!("1 more requirement can be obeyed: {jug}; {jug}."),
            format!("1 more requirement can be obeyed: {jug}."),
        ]
    );
}

/// The draft-check reason the observed decision gives this draft.
fn draft_reason(g: &Game, d: &Decision<Rules>, draft: &Answer) -> Option<String> {
    let seen = crate::checked_decision_labels(g, d);
    let unmet = seen.decision?.shape.unmet_requirements(draft)?;
    Some(mtg_core::requirement_reason(
        &seen.decision_context?,
        &unmet,
    ))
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
        (
            "3B Forest",
            vec![(9, 3), (10, 1), (11, 1)],
            vec![(10, 1), (11, 1)],
        ),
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
        reasons.extend(draft_reason(&g, &d, &illegal));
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
        assert_eq!(draft_reason(&g, &d, &good), None);
        g.reply(&d, good);
    }
    // CR 701.15b: unoffered defenders get no reason; under a limit only
    // the creature short of the joint optimum is named, with its goaders.
    // Unlimited, an idle creature counts every requirement it could obey.
    let goaded = "Grizzly Bears attacks each combat if able and attacks a player other than";
    let nine = format!("{goaded} Player 1 and Player 2 if able");
    assert_eq!(
        reasons,
        [
            format!("2 more requirements can be obeyed: {nine}."),
            format!("1 more requirement can be obeyed: {nine}."),
            format!("4 more requirements can be obeyed: {nine}."),
            format!("1 more requirement can be obeyed: {nine}; {goaded} Player 1 if able."),
        ]
    );
}
