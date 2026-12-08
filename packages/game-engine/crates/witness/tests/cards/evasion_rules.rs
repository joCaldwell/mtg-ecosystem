//! Static block and attack restrictions from exact current-cut source.
//! Pinned CR 508.1b-d, 509.1b, 613.11, 702.111b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::evasion::{accepts, attack, checked, game, lowered, offered, refuses, until};
use mtg_core::testkit::*;
use std::collections::BTreeMap;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const HUNTED_GHOUL: &str = record!("12827076-450d-42b1-98ca-9f9279a539fc");
const NORWOOD_RIDERS: &str = record!("1816b87c-73ba-4bfc-a51e-c982381c067d");
const FAMILIAR_GROUND: &str = record!("3b92c4dc-2605-42f4-a374-c3be4de3279e");
// The must-attack form reads as the attack-requirement combat rule from
// grammar batch R7-1; earlier cuts' rows carry the retired variant.
const JUGGERNAUT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/cards/4ac9116f-36bc-4d71-b696-d6ee064e1d58.json"
));
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");
const REVERENCE: &str = record!("60963292-2dee-4b1c-9c1c-c35cf8ea3496");
const STEEL_LEAF_CHAMPION: &str = record!("666af637-9282-4121-962a-048e528f9221");
const BLAZING_ARCHON: &str = record!("82a70e4c-01ed-4280-80e4-86cb2bf6e63d");
const CLOUD_ELEMENTAL: &str = record!("0b751cc7-3a19-4207-9e64-83e18d279588");
const RAMPAGING_CERATOPS: &str = record!("91d01119-9b3e-4629-8cf0-bbca2c19a7cc");
const SPIRE_TRACER: &str = record!("9b38ab81-7ee7-4d89-878b-3507e44836ca");
const ORCISH_VETERAN: &str = record!("a3b66180-ee08-4bef-90aa-7859dc77cb10");
const BOWER_PASSAGE: &str = record!("f91ef713-5289-4901-9291-0a5afe6f997b");
const SACRED_KNIGHT: &str = record!("fe8f5cc0-5849-437f-8d1f-cb191f2fc638");

const SOURCES: &[&str] = &[
    HUNTED_GHOUL,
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
    ORCISH_VETERAN,
    BOWER_PASSAGE,
    SACRED_KNIGHT,
];

use Zone::Battlefield as B;

/// CR 509.1b: "except by creatures with flying", "with flying or reach",
/// "by creatures with power 2 or less" and "by black and/or red
/// creatures" read the blocker's current keywords, power and colors;
/// "can block only creatures with flying" reads the attacker's.
#[test]
fn blocker_filters_read_current_blockers() {
    let mut g = game(
        SOURCES,
        &[
            ("Silhana Ledgewalker", 0, B),
            ("Steel Leaf Champion", 0, B),
            ("Sacred Knight", 0, B),
            ("Spire Tracer", 0, B),
            ("Storm Crow", 1, B),
            ("Grizzly Bears", 1, B),
            ("Royal Assassin", 1, B),
            ("Colossal Dreadmaw", 1, B),
            ("Cloud Elemental", 1, B),
            ("Storm Crow", 0, B),
        ],
    );
    let d = attack(&mut g, &[0, 1, 2, 3, 9]);
    let offered = offered(&g, &d);
    assert_eq!(offered[&4], vec![0, 2, 3, 9]);
    assert_eq!(offered[&5], vec![2]);
    assert_eq!(offered[&6], Vec::<u32>::new());
    assert_eq!(offered[&7], vec![1, 2]);
    assert_eq!(offered[&8], vec![9]);
    refuses(&mut g, &d, &[(5, 0)]);
    refuses(&mut g, &d, &[(5, 1)]);
    refuses(&mut g, &d, &[(6, 2)]);
    refuses(&mut g, &d, &[(8, 2)]);
    accepts(&mut g, &d, &[(4, 0), (5, 2), (7, 1), (8, 9)]);
}

/// CR 509.1b, 702.111b: "more than one" and "three or more" bound each
/// nonempty block, across the whole declaration; both together leave no
/// legal block.
#[test]
fn blocker_counts_bound_the_whole_declaration() {
    let mut g = game(
        SOURCES,
        &[
            ("Norwood Riders", 0, B),
            ("Rampaging Ceratops", 0, B),
            ("Grizzly Bears", 1, B),
            ("Grizzly Bears", 1, B),
            ("Grizzly Bears", 1, B),
        ],
    );
    let d = attack(&mut g, &[0, 1]);
    let Shape::Pick { rules, .. } = &d.shape else {
        panic!("blocks are picks")
    };
    let index = |id| {
        d.index(&Candidate::Object {
            object: Driver::object(&g, id),
        })
        .unwrap()
    };
    assert_eq!(
        rules,
        &vec![
            JointRule::PickedAtLeast {
                candidates: vec![index(1)],
                count: 3
            },
            JointRule::PickedAtMost {
                candidates: vec![index(0)],
                count: 1
            },
        ]
    );
    refuses(&mut g, &d, &[(2, 0), (3, 0)]);
    refuses(&mut g, &d, &[(2, 1), (3, 1)]);
    accepts(&mut g, &d, &[(2, 1), (3, 1), (4, 1)]);

    let mut g = game(
        SOURCES,
        &[
            ("Rampaging Ceratops", 0, B),
            ("Grizzly Bears", 0, B),
            ("Familiar Ground", 0, B),
            ("Grizzly Bears", 1, B),
            ("Grizzly Bears", 1, B),
            ("Grizzly Bears", 1, B),
        ],
    );
    let d = attack(&mut g, &[0, 1]);
    refuses(&mut g, &d, &[(3, 0)]);
    refuses(&mut g, &d, &[(3, 0), (4, 0), (5, 0)]);
    refuses(&mut g, &d, &[(3, 1), (4, 1)]);
    accepts(&mut g, &d, &[(3, 1)]);
}

/// Each attacker's offered defenders and slot minimum, by board id.
fn attack_offer(g: &Game, d: &Decision<Rules>) -> BTreeMap<u32, (Vec<u8>, u32)> {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("attacks are picks")
    };
    slots
        .iter()
        .map(|s| {
            let Candidate::Object { object } = &d.candidates[s.subject.unwrap() as usize] else {
                panic!("attackers are objects")
            };
            let id = (0..16).find(|i| Driver::object(g, *i) == *object).unwrap();
            let mut players: Vec<_> = s
                .allowed
                .iter()
                .map(|a| match &d.candidates[*a as usize] {
                    Candidate::Player { player } => player.0,
                    other => panic!("defender {other:?}"),
                })
                .collect();
            players.sort_unstable();
            (id, (players, s.min))
        })
        .collect()
}

const MOBILE_FORT: &str = record!("0547e426-e23e-4c60-ba6b-cfd4b5ff8485");
const HECKLING_FIENDS: &str = record!("4b8fb8dc-f1c5-4994-8a58-4849e7e85539");
const ROLLING_STONES: &str = record!("7ce533d0-8b6e-46d8-b21e-a2932bdffb67");
const BOILING_BLOOD: &str = record!("cd55a003-da0d-4522-b08a-d0731b1050c6");
const RETURNED_PHALANX: &str = record!("f8d64a8e-1bff-4960-bc36-1fbb4fc18c8f");

const TURN_SOURCES: &[&str] = &[
    MOBILE_FORT,
    HECKLING_FIENDS,
    ROLLING_STONES,
    RETURNED_PHALANX,
];

/// Activate the board object's first ability, paying and resolving it.
fn activate(g: &mut Game, id: u32, targets: Vec<TargetEntity>) {
    let object = Driver::object(g, id);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, targets);
    checked(g);
}

/// CR 508.1d, 611.2c: "Target creature attacks this turn if able" makes
/// the announced creature's slot required for this turn only.
#[test]
fn attacks_this_turn_if_able_requires_the_target() {
    assert!(lowered(BOILING_BLOOD).validate().is_ok());
    let mut g = game(
        TURN_SOURCES,
        &[
            ("Heckling Fiends", 0, B),
            ("Grizzly Bears", 0, B),
            ("Mountain", 0, B),
            ("Mountain", 0, B),
            ("Mountain", 0, B),
        ],
    );
    let bears = Driver::object(&g, 1);
    activate(&mut g, 0, vec![TargetEntity::Object { object: bears }]);
    let d = until(&mut g, &Reason::Attackers);
    let offer = attack_offer(&g, &d);
    assert_eq!(offer[&1], (vec![1, 2, 3], 1));
    assert_eq!(offer[&0].1, 0);
    let before = g.snapshot().unwrap();
    assert!(g.respond(d.player, d.id, d.attack(vec![])).is_err());
    assert_eq!(g.snapshot().unwrap(), before);
    g.respond(d.player, d.id, d.attack(vec![(bears, PlayerId(2))]))
        .unwrap();
    checked(&g);
}

const DORAN: &str = record!("a46d96d9-8e59-4777-8208-7730b9e33240");

#[test]
fn combat_damage_assignment_uses_toughness_for_attackers_and_blockers() {
    let mut g = game(
        &[DORAN],
        &[
            ("Doran, the Siege Tower", 0, B),
            ("Storm Crow", 1, B),
            ("Grizzly Bears", 1, B),
        ],
    );
    let d = attack(&mut g, &[0]);
    accepts(&mut g, &d, &[(1, 0), (2, 0)]);
    let source = Driver::object(&g, 0);
    let d = until(
        &mut g,
        &Reason::CombatDamage {
            source,
            power: 0.into(),
        },
    );
    let Shape::Distribute { total, .. } = &d.shape else {
        panic!("two blockers require a damage distribution");
    };
    assert_eq!(*total, 5.into());
    checked(&g);
    let crow = Driver::object(&g, 1);
    let bears = Driver::object(&g, 2);
    let before = g.snapshot().unwrap();
    assert!(
        g.respond(
            d.player,
            d.id,
            d.damage_to(vec![(crow, 0.into()), (bears, 0.into())])
        )
        .is_err()
    );
    assert_eq!(g.snapshot().unwrap(), before);
    g.respond(
        d.player,
        d.id,
        d.damage_to(vec![(crow, 2.into()), (bears, 3.into())]),
    )
    .unwrap();
    let _ = until(&mut g, &Reason::Priority);
    let doran = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.id == source)
        .unwrap();
    assert_eq!(doran.marked_damage, 4.into());
    checked(&g);
}

const PALACE_GUARD: &str = record!("5c92f375-ae6a-4be5-a499-ab87d6bdc49b");

#[test]
fn unlimited_blocking_allows_joint_lethal_assignments_from_two_tramplers() {
    let mut g = game(
        &[PALACE_GUARD],
        &[
            ("Colossal Dreadmaw", 0, B),
            ("Colossal Dreadmaw", 0, B),
            ("Grizzly Bears", 0, B),
            ("Palace Guard", 1, B),
        ],
    );
    let d = attack(&mut g, &[0, 1, 2]);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("block declaration must be a pick");
    };
    assert_eq!(slots[0].max, 3);
    refuses(&mut g, &d, &[(3, 0), (3, 0)]);
    // Leave the Bears unblocked so only the two chosen sources contribute
    // to the shared blocker. Joint assignments can divide lethal 2 + 2.
    accepts(&mut g, &d, &[(3, 0), (3, 1)]);
    let source = Driver::object(&g, 0);
    let d = until(
        &mut g,
        &Reason::CombatDamage {
            source,
            power: 6.into(),
        },
    );
    let Shape::CombatDistribute { groups, lethal } = &d.shape else {
        panic!("shared blockers require joint trample validation");
    };
    assert_eq!(groups.len(), 2);
    assert_eq!(lethal.len(), 2);
    let seen = crate::checked_decision_labels(&g, &d);
    let labels = seen.decision_context.unwrap().candidates;
    assert!(d.candidates.iter().any(|candidate| matches!(
        candidate,
        Candidate::Player {
            player: PlayerId(1)
        }
    )));
    for (candidate, label) in d.candidates.iter().zip(labels) {
        match candidate {
            Candidate::Object { object } => {
                let name = match object.card {
                    CardId(0 | 1) => "Colossal Dreadmaw",
                    CardId(3) => "Palace Guard",
                    _ => panic!("{candidate:?}"),
                };
                assert_eq!(label.text, name);
            }
            Candidate::Player {
                player: PlayerId(1),
            } => assert_eq!(label.text, "Player 2"),
            _ => panic!("{candidate:?}"),
        }
        assert_eq!(label.source, None);
    }
    checked(&g);
    let answer = |amounts: [i64; 4]| Answer::Distribute {
        amounts: amounts.into_iter().map(Quantity::from).collect(),
    };
    assert!(g.respond(d.player, d.id, answer([1, 5, 2, 4])).is_err());
    g.respond(d.player, d.id, answer([2, 4, 2, 4])).unwrap();
    let source = Driver::object(&g, 3);
    let d = until(
        &mut g,
        &Reason::CombatDamage {
            source,
            power: 1.into(),
        },
    );
    let targets = [Driver::object(&g, 0), Driver::object(&g, 1)];
    g.respond(
        d.player,
        d.id,
        d.damage_to(vec![(targets[0], 0.into()), (targets[1], 1.into())]),
    )
    .unwrap();
    let _ = until(&mut g, &Reason::Priority);
    assert_eq!(g.state.rules.players[1].life, 30.into());
    checked(&g);
}

/// "Creatures without flying can't attack."
const MOAT: &str = record!("42208fea-8c24-451f-861d-6d70c0a7a502");
/// "Creatures you control with power or toughness 1 or less can't be
/// blocked."
const TETSUKO_UMEZAWA: &str = record!("ceeeacbc-01b0-4421-aaca-2ce6cdbe45d7");
/// "Creatures your opponents control with counters on them can't attack or
/// block."
const KULRATH_KNIGHT: &str = record!("f3d1b2e9-6ede-416d-937b-2063ea278d2f");

/// What a row reads at the declaration.
enum Declared {
    /// The board ids seat 0 is offered as attackers.
    Attackers(Vec<u32>),
    /// Seat 0 attacks with these; each blocker seat 1 is offered with the
    /// attackers it may block.
    Blocks(Vec<u32>, BTreeMap<u32, Vec<u32>>),
}

/// CR 506.4, 508.1c, 509.1b: a combat rule reads each creature as it is
/// when attackers or blockers are declared: its keywords (Moat), power or
/// toughness (Tetsuko Umezawa), and counters of any kind (Kulrath Knight,
/// whose controller's creatures it leaves alone). Kulrath's rows give card
/// 1 a +1/+1 counter and card 2 a -1/-1 counter directly rather than by
/// combat, so those boards are not replayed.
#[test]
fn a_combat_rule_reads_each_creature_as_it_is_declared() {
    use mtg_contracts::kir::CounterKind;
    // (cards, whether Kulrath's counters are placed, the read)
    type Row = (&'static [(&'static str, u8, Zone)], bool, Declared);
    let rows: [Row; 4] = [
        (
            &[
                ("Moat", 1, B),
                ("Storm Crow", 0, B),
                ("Grizzly Bears", 0, B),
            ],
            false,
            Declared::Attackers(vec![1]),
        ),
        (
            &[
                ("Tetsuko Umezawa, Fugitive", 0, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 1, B),
            ],
            false,
            Declared::Blocks(vec![0, 1], BTreeMap::from([(2, vec![1])])),
        ),
        (
            &[
                ("Kulrath Knight", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 0, B),
            ],
            true,
            Declared::Attackers(vec![3]),
        ),
        (
            &[
                ("Kulrath Knight", 0, B),
                ("Grizzly Bears", 1, B),
                ("Grizzly Bears", 0, B),
                ("Grizzly Bears", 1, B),
            ],
            true,
            Declared::Blocks(vec![2], BTreeMap::from([(3, vec![2])])),
        ),
    ];
    for (cards, counters, declared) in rows {
        let mut g = game(&[MOAT, TETSUKO_UMEZAWA, KULRATH_KNIGHT], cards);
        if counters {
            let timestamp = g.state.rules.timestamps.test_allocate();
            let rules = &mut g.state.rules;
            rules.objects.get_mut(&CardId(1)).unwrap().plus_one_counters = Quantity::from(1);
            rules
                .objects
                .get_mut(&CardId(2))
                .unwrap()
                .counters
                .push(CounterStack {
                    kind: CounterKind::MinusOneMinusOne,
                    count: Quantity::from(1),
                    timestamp,
                });
            g.refresh_visibility().unwrap();
        }
        let d = until(&mut g, &Reason::Attackers);
        match declared {
            Declared::Attackers(expected) => {
                let offer: Vec<_> = attack_offer(&g, &d).into_keys().collect();
                assert_eq!(offer, expected, "{cards:?}");
            }
            Declared::Blocks(attackers, expected) => {
                let attacks = attackers
                    .iter()
                    .map(|id| (Driver::object(&g, *id), PlayerId(1)))
                    .collect();
                g.respond(d.player, d.id, d.attack(attacks)).unwrap();
                let d = until(&mut g, &Reason::Blockers);
                let mut offer = offered(&g, &d);
                offer.retain(|_, attackers| !attackers.is_empty());
                assert_eq!(offer, expected, "{cards:?}");
            }
        }
        if !counters {
            checked(&g);
        }
    }
}

const SILENT_ARBITER: &str = record!("1cdf30de-d88c-421a-80df-4917bbd2f09e");
const CRAWLSPACE: &str = record!("2296370c-fe34-4df6-92a5-260f1634bede");
const GHOSTLY_PRISON: &str = record!("e828b189-0e8f-43b8-b909-4c23e742e028");

/// One declaration tried on the offered decision, by board id: attacks as
/// (attacker, seat), blocks as (blocker, attacker); whether it stands.
enum Tried {
    Attacks(&'static [(u32, u8)], bool),
    Blocks(&'static [u32], &'static [(u32, u32)], bool),
}

/// A board's cards: (name, owner seat, zone).
type Board<'a> = &'a [(&'static str, u8, Zone)];

/// CR 508.1c-d, 509.1b, 509.1c, 802.3a, 802.4b: a declaration limit counts
/// the whole declaration, a limit on "you" counts only creatures attacking
/// that player, and the requirements obeyed must be the most obeyable, with the declaration's
/// paid attacks counted as free. Each row answers the offered decision; a
/// refused answer leaves the game unchanged.
#[test]
fn a_declaration_limit_counts_the_whole_declaration() {
    use Tried::{Attacks, Blocks};
    // Juggernaut (1) attacks free only seat 3; the Bears (2), required by
    // Heckling Fiends, only seat 1, paying Ghostly Prison's {2}.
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
    let bears = [("Grizzly Bears", 0, B); 3];
    let arbiter_bears: &[_] = &[("Silent Arbiter", 1, B), bears[0], bears[1]];
    let jugger: &[_] = &[
        ("Silent Arbiter", 1, B),
        ("Juggernaut", 0, B),
        ("Juggernaut", 0, B),
    ];
    let crawl: &[_] = &[("Crawlspace", 1, B), bears[0], bears[1], bears[2]];
    let arbiter_blocks: &[_] = &[
        ("Silent Arbiter", 1, B),
        bears[0],
        ("Grizzly Bears", 1, B),
        ("Grizzly Bears", 1, B),
    ];
    let rows: [(Board, Vec<Tried>); 8] = [
        // Rule 1: a second attacker is refused.
        (
            arbiter_bears,
            vec![Attacks(&[(1, 1), (2, 1)], false), Attacks(&[(1, 1)], true)],
        ),
        // Rule 2: of two creatures that must attack, one attacks.
        (
            jugger,
            vec![
                Attacks(&[], false),
                Attacks(&[(1, 1), (2, 1)], false),
                Attacks(&[(1, 1)], true),
            ],
        ),
        // Rule 1: "attack you" counts only Crawlspace's controller.
        (
            crawl,
            vec![
                Attacks(&[(1, 1), (2, 1), (3, 1)], false),
                Attacks(&[(1, 1), (2, 1), (3, 2)], true),
            ],
        ),
        // Rule 3: a second blocker is refused.
        (
            arbiter_blocks,
            vec![
                Blocks(&[1], &[(2, 1), (3, 1)], false),
                Blocks(&[1], &[(2, 1)], true),
            ],
        ),
        // CR 508.1d with no limit: a paid attack never excuses a free one.
        (&PAID[..11], vec![Attacks(&[(1, 3)], true)]),
        (&PAID[..11], vec![Attacks(&[(1, 3), (2, 1)], true)]),
        (&PAID[..11], vec![Attacks(&[(2, 1)], false)]),
        // Under a limit of one, the paid attack obeys as many.
        (PAID, vec![Attacks(&[(2, 1)], true)]),
    ];
    for (cards, tried) in rows {
        let mut g = game(
            &[
                SILENT_ARBITER,
                CRAWLSPACE,
                GHOSTLY_PRISON,
                JUGGERNAUT,
                REVERENCE,
                BLAZING_ARCHON,
                HECKLING_FIENDS,
            ],
            cards,
        );
        if cards[0].0 == "Heckling Fiends" {
            let bears = Driver::object(&g, 2);
            activate(&mut g, 0, vec![TargetEntity::Object { object: bears }]);
        }
        let mut d = until(&mut g, &Reason::Attackers);
        let mut attacked = false;
        for tried in tried {
            let (answer, stands) = match tried {
                Attacks(attacks, stands) => (
                    d.attack(
                        attacks
                            .iter()
                            .map(|(id, seat)| (Driver::object(&g, *id), PlayerId(*seat)))
                            .collect(),
                    ),
                    stands,
                ),
                Blocks(attackers, blocks, stands) => {
                    if !attacked {
                        let attacks = attackers
                            .iter()
                            .map(|id| (Driver::object(&g, *id), PlayerId(1)))
                            .collect();
                        g.respond(d.player, d.id, d.attack(attacks)).unwrap();
                        d = until(&mut g, &Reason::Blockers);
                        attacked = true;
                    }
                    let blocks = blocks
                        .iter()
                        .map(|(b, a)| (Driver::object(&g, *b), Driver::object(&g, *a)))
                        .collect();
                    (d.block(blocks), stands)
                }
            };
            let before = g.snapshot().unwrap();
            let result = g.respond(d.player, d.id, answer);
            assert_eq!(result.is_ok(), stands, "{cards:?}: {result:?}");
            if !stands {
                assert_eq!(g.snapshot().unwrap(), before);
            }
        }
        checked(&g);
    }
}
