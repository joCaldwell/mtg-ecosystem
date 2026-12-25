//! CR 506.4, 508.1b-d, 509.1b-c, 611.2c, 613.11, 701.15, 702.111b, 802.3a/4b: combat rules & limits.
use super::evasion::{accepts, attack, checked, game, offered, refuses, until};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};
use std::collections::BTreeMap;

const NORWOOD_RIDERS: &str = record!("1816b87c-73ba-4bfc-a51e-c982381c067d");
const JUGGERNAUT: &str = record!("4ac9116f-36bc-4d71-b696-d6ee064e1d58");
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");
const STEEL_LEAF_CHAMPION: &str = record!("666af637-9282-4121-962a-048e528f9221");
const CLOUD_ELEMENTAL: &str = record!("0b751cc7-3a19-4207-9e64-83e18d279588");
const RAMPAGING_CERATOPS: &str = record!("91d01119-9b3e-4629-8cf0-bbca2c19a7cc");
const SACRED_KNIGHT: &str = record!("fe8f5cc0-5849-437f-8d1f-cb191f2fc638");
const DORAN: &str = record!("a46d96d9-8e59-4777-8208-7730b9e33240");
const SIEGE_BEHEMOTH: &str = record!("cadf7be1-4a74-4163-bb2f-6bfbbb557973");
const PALACE_GUARD: &str = record!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b");
const MOAT: &str = record!("42208fea-8c24-451f-861d-6d70c0a7a502");
const SILENT_ARBITER: &str = record!("1cdf30de-d88c-421a-80df-4917bbd2f09e");
const CRAWLSPACE: &str = record!("2296370c-fe34-4df6-92a5-260f1634bede");
const CHAMPION_OF_LAMBHOLT: &str = record!("c549b0fd-1e08-4873-952e-a14dc45a0fd2");
const ANT_MAN: &str = record!("f334087a-deda-4e9e-ab58-68f7e226d7ce");
const ENCHANTMENTIZE: &str = record!("c1ad6624-ec54-48ce-b874-528a62e593a9");
const BIDENT: &str = record!("e1afaef7-9fa3-4662-a95f-adfb0da9fd11");
const SEA_MONSTER: &str = record!(witness_only "21b07ce7-b4f9-438c-8c09-e624557d62d2");
const HOODED_HORROR: &str = record!(witness_only "8267561e-bc25-4aaa-8242-f6d7ec88143e");

const SOURCES: &[&str] = &[
    NORWOOD_RIDERS,
    JUGGERNAUT,
    SILHANA_LEDGEWALKER,
    STEEL_LEAF_CHAMPION,
    CLOUD_ELEMENTAL,
    RAMPAGING_CERATOPS,
    SACRED_KNIGHT,
];

fn attack_offer(g: &Game, d: &Decision<Rules>) -> BTreeMap<u32, (Vec<u8>, bool)> {
    let Shape::Declare(problem) = &d.shape else {
        panic!("declaration")
    };
    (problem.rows.iter().enumerate())
        .map(|(at, s)| {
            let Candidate::Object { object } = &d.candidates[s.subject as usize] else {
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
            let needed = (problem.default.as_ref()).is_some_and(|d| !d[at].is_empty());
            (id, (p, needed))
        })
        .collect()
}

#[test]
fn blocker_filters_counts_and_combat_damage_assignment() {
    // Blocker filters read keywords, power, colors, and attacker's flying.
    let mut g = setup(
        SOURCES,
        "any; unstarted; 0B Silhana Ledgewalker; 0B Steel Leaf Champion; 0B Sacred Knight; 1B Storm Crow; 1B Grizzly Bears; 1B Royal Assassin; 1B Colossal Dreadmaw; 1B Cloud Elemental; 0B Storm Crow; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1, 2, 8]);
    let off = offered(&g, &d);
    assert_eq!(
        (&off[&3], &off[&4], &off[&5], &off[&6], &off[&7]),
        (&vec![0, 2, 8], &vec![2], &vec![], &vec![1, 2], &vec![8])
    );
    for pair in [(4, 0), (4, 1), (5, 2), (7, 2)] {
        refuses(&mut g, &d, &[pair]);
    }
    accepts(&mut g, &d, &[(3, 0), (4, 2), (6, 1), (7, 8)]);

    // Champion of Lambholt (2 power) stops smaller blockers for every creature P0 controls, and
    // Ant-Man (2 power) greater ones: equal power may block both. Royal Assassin has 1 power.
    let mut g = setup(
        &[CHAMPION_OF_LAMBHOLT, ANT_MAN],
        "any; unstarted; 0B Champion of Lambholt; 0B Ant-Man, Elusive Avenger; 0B Glorious Anthem; 1B Royal Assassin; 1B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1]);
    let off = offered(&g, &d);
    assert_eq!(
        (&off[&3], &off[&4], &off[&5]),
        (&vec![], &vec![0, 1], &vec![0])
    );
    refuses(&mut g, &d, &[(3, 1)]);
    accepts(&mut g, &d, &[(4, 1), (5, 0)]);

    // CR 208.3: a Champion that is no creature has no power to compare, so 0 power may block.
    let mut g = setup(
        &[CHAMPION_OF_LAMBHOLT, ENCHANTMENTIZE],
        "any; 0B Champion of Lambholt; 0B Grizzly Bears; 0H Enchantmentize; 0B Island*4; 1B Darksteel Myr; libs Island*8",
    );
    exec(&mut g, "play 2 t=0 pay=3..=6 prio; settle; to Attackers");
    let d = attack(&mut g, &[1]);
    accepts(&mut g, &d, &[(7, 1)]);

    // Blocker count joint rules (Norwood Riders max 1, Rampaging Ceratops min 3).
    let mut g = setup(
        SOURCES,
        "any; unstarted; 0B Norwood Riders; 0B Rampaging Ceratops; 1B Grizzly Bears*3; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1]);
    refuses(&mut g, &d, &[(2, 0), (3, 0)]);
    refuses(&mut g, &d, &[(2, 1), (3, 1)]);
    accepts(&mut g, &d, &[(2, 1), (3, 1), (4, 1)]);

    // Bident of Thassa: opponent's creatures must attack.
    let mut g = setup(
        &[BIDENT],
        "any; unstarted; 0B Grizzly Bears; 1B Bident of Thassa; 1B Island*2; libs Island*8",
    );
    exec(&mut g, "pass; use 1; restore");
    let d = until(&mut g, &Reason::Attackers);
    assert!(attack_offer(&g, &d)[&0] == (vec![1, 2, 3], true));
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
    // The offered split kills the Crow, then puts the rest on the last blocker.
    exec(&mut g, "div =; req; chk zone 1=G1; chk zone 2=G1");

    // Siege Behemoth assigns as though unblocked. CR 510.1c-d, 702.19b: in the
    // others, one damage answer is saved while the next question waits.
    mtg_witness::run_cases(&[
        (
            "CR 508.5: each creature asks of the player it attacks; a tie counts as the most",
            &[SEA_MONSTER, HOODED_HORROR],
            "any; 0B Sea Monster; 0B Hooded Horror*2; 1B Island; 1B Grizzly Bears*3; 2B Grizzly Bears; 3B Grizzly Bears*3; libs Forest*8",
            "refuse 0->2; atk 0->1,1->1,2->2; refuse 4->1; blk 4->0; blk 7->2; to Main2",
            "zone 4=G1; zone 7=G2; life 1=36; life 2=40",
        ),
        (
            "each attacking creature chooses separately; a trampler with no blocker left isn't asked",
            &[SIEGE_BEHEMOTH],
            "any; unstarted; 0B Siege Behemoth; 0B Colossal Dreadmaw; 0B Grizzly Bears; 1B Grizzly Bears*3; 0H Lightning Bolt; 0B Mountain; libs Island*8",
            "atk 0->1,1->1,2->1; blk 3->1,4->0,5->2; play 6 t=3 pay=7; to_choice; flag n; req; recover; flag y; req; chk reason=0:Priority",
            "life 1=32; zone 4=G1; zone 5=B; zone 2=G0",
        ),
        (
            "two attackers, each blocked by two creatures",
            &[],
            "any; unstarted; 0B Grizzly Bears*2; 1B Grizzly Bears*4; libs Island*8",
            "atk 0->1,1->1; blk 2->0,3->0,4->1,5->1; to_choice; dmg_dist 2=2,3=0; req; recover; dmg_dist 4=0,5=2; req",
            "zone 2=G1; zone 3=B; zone 4=B; zone 5=G1",
        ),
        (
            "one creature blocks a trampler and another attacker",
            &[PALACE_GUARD],
            "any; unstarted; 0B Colossal Dreadmaw; 0B Grizzly Bears; 1B Palace Guard; libs Island*8",
            "atk 0->1,1->1; blk 2->0,2->1; to_choice; div =; req; recover; dmg_dist 0=1,1=0; req",
            "life 1=36; zone 2=G1; dmg 0=1; dmg 1=0",
        ),
        (
            "a trampler that can't trample over its one blocker isn't asked",
            &[],
            "any; unstarted; 0B Colossal Dreadmaw; 1B Colossal Dreadmaw; libs Island*8",
            "atk 0->1; blk 1->0; pass 4; req; chk reason=0:Priority",
            "life 1=40; zone 0=G0; zone 1=G1",
        ),
    ]);

    // Palace Guard unlimited blocking + joint trample CombatDistribute.
    let mut g = setup(
        &[PALACE_GUARD],
        "any; unstarted; 0B Colossal Dreadmaw*2; 0B Grizzly Bears; 1B Palace Guard; libs Island*8",
    );
    let d = attack(&mut g, &[0, 1, 2]);
    assert!(matches!(&d.shape, Shape::Declare(problem) if problem.rows[0].most == 3));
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
    let dist = |a: [i64; 4]| Answer::Distribute {
        amounts: a.into_iter().map(Quantity::from).collect(),
    };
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
}

#[test]
fn combat_limits_and_goad_requirements() {
    use Zone::Battlefield as B;
    // Moat blocks non-flying attackers.
    let mut g = game(
        &[MOAT],
        &[
            ("Moat", 1, B),
            ("Storm Crow", 0, B),
            ("Grizzly Bears", 0, B),
        ],
    );
    let d = until(&mut g, &Reason::Attackers);
    assert_eq!(attack_offer(&g, &d).into_keys().collect::<Vec<_>>(), [1]);

    // Silent Arbiter caps attackers and blockers at 1 (reconciling with Juggernaut); Crawlspace caps per defender.
    let mut g = game(
        &[SILENT_ARBITER, JUGGERNAUT],
        &[
            ("Silent Arbiter", 1, B),
            ("Juggernaut", 0, B),
            ("Juggernaut", 0, B),
        ],
    );
    let d = until(&mut g, &Reason::Attackers);
    assert!(g.respond(d.player, d.id, d.attack(vec![])).is_err());
    assert!(
        g.respond(
            d.player,
            d.id,
            d.attack(vec![(g.obj(1), PlayerId(1)), (g.obj(2), PlayerId(1))])
        )
        .is_err()
    );
    g.reply(&d, d.attack(vec![(g.obj(1), PlayerId(1))]));

    let mut g = game(
        &[CRAWLSPACE],
        &[
            ("Crawlspace", 1, B),
            ("Grizzly Bears", 0, B),
            ("Grizzly Bears", 0, B),
            ("Grizzly Bears", 0, B),
        ],
    );
    let d = until(&mut g, &Reason::Attackers);
    assert!(
        g.respond(
            d.player,
            d.id,
            d.attack(vec![
                (g.obj(1), PlayerId(1)),
                (g.obj(2), PlayerId(1)),
                (g.obj(3), PlayerId(1)),
            ])
        )
        .is_err()
    );
    g.reply(
        &d,
        d.attack(vec![
            (g.obj(1), PlayerId(1)),
            (g.obj(2), PlayerId(1)),
            (g.obj(3), PlayerId(2)),
        ]),
    );

    // Goad maximizes satisfied defender requirements and never forces paying Propaganda.
    let records = &[
        record!("9b084cd4-cc21-4f3a-9ac5-1e1160a31aa6"),
        record!("dbb8a3d9-6b1b-4ad1-b8b9-f92ead03d1d9"),
        record!("ea9709b6-4c37-4d5a-b04d-cd4c42e4f9dd"),
        SILENT_ARBITER,
    ];
    for (limit, legal, illegal) in [
        (
            "3B Propaganda",
            vec![(9, 1), (10, 1), (11, 1)],
            vec![(9, 1), (10, 0), (11, 1)],
        ),
        ("3B Silent Arbiter", vec![(9, 3)], vec![(10, 3)]),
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
        let ans = |pairs: Vec<(u32, u8)>| {
            d.attack(
                pairs
                    .into_iter()
                    .map(|(object, seat)| (g.obj(object), PlayerId(seat)))
                    .collect(),
            )
        };
        assert!(d.shape.check(&ans(illegal)).is_err(), "{limit}");
        g.reply(&d, ans(legal));
    }
}
