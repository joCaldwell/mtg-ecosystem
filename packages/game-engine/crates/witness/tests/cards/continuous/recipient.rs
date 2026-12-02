//! Each recipient of a static continuous effect (CAP-7 PR 7). "Its mana
//! value" in a static's change names each object the effect applies to, read
//! as the change applies to it (CR 611.3a, 613.1). Mana value is a copiable
//! value (CR 202.3, 707.2). A layer-4 effect's set is fixed for its later
//! layers (CR 613.6).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{
    Amount, Atom, Change, Cond, PlayerExpr, Ref, Scope, SetExpr, Stat, StaticEffect, StaticRule,
};

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Each other non-Aura enchantment is a creature in addition to its other
/// types and has base power and base toughness each equal to its mana value."
const OPALESCENCE: &str = fixture!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
/// "Each noncreature artifact is an artifact creature with power and
/// toughness each equal to its mana value."
const MARCH_OF_THE_MACHINES: &str = fixture!("51092634-308e-4779-aa51-182715dbc734");
/// "As long as you control five or more enchantments, each other non-Aura
/// enchantment you control is a creature in addition to its other types and
/// has base power and base toughness each equal to its mana value."
const STARFIELD_OF_NYX: &str = fixture!("922d603e-6623-4455-b91f-fad76f94045a");
/// "All creatures lose all abilities and have base power and toughness 1/1."
const HUMILITY: &str = fixture!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
/// Mana value 1 enchantment.
const HARDENED_SCALES: &str = fixture!("a1f3da21-af6d-450e-bf0b-985d158418e6");
/// Mana value 5 enchantment.
const SPHERE_OF_SAFETY: &str = fixture!("92f6c063-a740-4c3c-a60a-569fd298854d");
/// An Aura, mana value 2.
const SUN_CLASP: &str = fixture!("cb8f5ee4-285a-4c37-adcb-514b3e4bdad3");

fn member_mana_value() -> Amount {
    Amount::StatOf {
        object: Ref::BoundVar { id: 0 },
        stat: Stat::ManaValue,
    }
}

/// The three consumers lower to one shape: their scope binds member 0 and
/// the 7b change reads its mana value for both stats.
#[test]
fn each_recipient_reads_its_own_mana_value() {
    for raw in [OPALESCENCE, MARCH_OF_THE_MACHINES, STARFIELD_OF_NYX] {
        let d = lowered(raw);
        let continuous = d
            .static_abilities
            .iter()
            .find_map(|s| match &s.effect {
                StaticEffect::Continuous {
                    affects, changes, ..
                } => Some((affects, changes)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{}: no continuous effect", d.name));
        assert_eq!(continuous.0.member(), Some(0), "{}", d.name);
        assert!(matches!(continuous.0, Scope::Matching { .. }));
        assert!(
            continuous.1.contains(&Change::SetPowerToughness {
                power: Some(member_mana_value()),
                toughness: Some(member_mana_value()),
            }),
            "{}: {:?}",
            d.name,
            continuous.1
        );
    }
}

fn pt(g: &Game, object: ObjectId) -> (Quantity, Quantity) {
    let c = g.characteristics(object).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

fn creature(g: &Game, object: ObjectId) -> bool {
    g.characteristics(object)
        .unwrap()
        .has_type(CardKind::Creature)
}

fn sized(n: i64) -> (Quantity, Quantity) {
    (n.into(), n.into())
}

/// Opalescence animates each other non-Aura enchantment with base P/T equal
/// to that enchantment's own mana value. The Aura and Opalescence itself are
/// outside the set and stay noncreatures.
#[test]
fn opalescence_sizes_each_enchantment_by_its_mana_value() {
    let mut g = with(
        board(&[OPALESCENCE, HARDENED_SCALES, SPHERE_OF_SAFETY, SUN_CLASP]),
        &[
            ("Opalescence", 0, false),
            ("Hardened Scales", 0, false),
            ("Rhystic Study", 0, false),
            ("Sphere of Safety", 0, false),
            ("Sun Clasp", 0, true),
            ("Grizzly Bears", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    let bears = object(&g, 5);
    cast_on(&mut g, 4, &[target(bears)], &[6, 7]);
    for (index, size) in [(1, 1), (2, 3), (3, 5)] {
        let enchantment = object(&g, index);
        assert!(creature(&g, enchantment), "{index}");
        assert_eq!(pt(&g, enchantment), sized(size), "{index}");
    }
    for index in [0, 4] {
        let card = object(&g, index);
        assert!(!creature(&g, card), "{index}");
        assert!(matches!(g.current(card).unwrap().zone, Zone::Battlefield));
    }
    // Sun Clasp: "Enchanted creature gets +1/+3."
    assert_eq!(pt(&g, bears), (3.into(), 5.into()));
    checked(&g);
}

/// Humility and Opalescence in both timestamp orders (CR 613.7a). Their
/// layer-7b setters apply in timestamp order; Opalescence is not a creature
/// and keeps its ability in both.
#[test]
fn humility_and_opalescence_apply_in_timestamp_order() {
    // The second enchantment is cast, so it has the later timestamp.
    let order = |first: &str, second: &str| {
        let mut g = with(
            board(&[OPALESCENCE, HUMILITY]),
            &[
                (first, 0, false),
                (second, 0, true),
                ("Rhystic Study", 0, false),
                ("Grizzly Bears", 0, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
                ("Plains", 0, false),
            ],
        );
        cast_on(&mut g, 1, &[], &[4, 5, 6, 7]);
        g
    };
    // Humility later: every creature, Humility included, is 1/1.
    let g = order("Opalescence", "Humility");
    let humility = object(&g, 1);
    for index in [1, 2, 3] {
        assert!(creature(&g, object(&g, index)), "{index}");
        assert_eq!(pt(&g, object(&g, index)), sized(1), "{index}");
    }
    assert!(!creature(&g, object(&g, 0)));
    assert!(
        g.characteristics(humility)
            .unwrap()
            .has_type(CardKind::Enchantment)
    );
    checked(&g);
    // Opalescence later: each enchantment creature is sized by its mana
    // value over Humility's 1/1; other creatures stay 1/1.
    let g = order("Humility", "Opalescence");
    assert_eq!(pt(&g, object(&g, 0)), sized(4));
    assert_eq!(pt(&g, object(&g, 2)), sized(3));
    assert_eq!(pt(&g, object(&g, 3)), sized(1));
    assert!(!creature(&g, object(&g, 1)));
    checked(&g);
}

/// March of the Machines fixes its set in layer 4 (CR 613.6): each artifact
/// that was not already a creature becomes one with P/T equal to its mana
/// value. The 0/0 dies (CR 704.5f); an artifact creature keeps its printed
/// P/T.
#[test]
fn march_sizes_each_noncreature_artifact_by_its_mana_value() {
    let mut g = with(
        board(&[MARCH_OF_THE_MACHINES]),
        &[
            ("March of the Machines", 0, true),
            ("Darksteel Relic", 0, false),
            ("Izzet Signet", 0, false),
            ("Icy Manipulator", 0, false),
            ("Darksteel Myr", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    cast_on(&mut g, 0, &[], &[5, 6, 7, 8]);
    assert!(matches!(
        g.current(object(&g, 1)).unwrap().zone,
        Zone::Graveyard { .. }
    ));
    for (index, size) in [(2, 2), (3, 4)] {
        assert!(creature(&g, object(&g, index)), "{index}");
        assert_eq!(pt(&g, object(&g, index)), sized(size), "{index}");
    }
    assert_eq!(pt(&g, object(&g, 4)), (0.into(), 1.into()));
    assert!(!creature(&g, object(&g, 0)));
}

/// Starfield of Nyx's gate counts enchantments, Starfield included (CR
/// 613.1d, 613.8a): with four nothing animates; a fifth makes each other
/// non-Aura enchantment a creature sized by its own mana value.
#[test]
fn starfield_animates_at_five_enchantments() {
    let mut g = with(
        board(&[
            STARFIELD_OF_NYX,
            HARDENED_SCALES,
            SPHERE_OF_SAFETY,
            DARKEST_HOUR,
        ]),
        &[
            ("Starfield of Nyx", 0, false),
            ("Rhystic Study", 0, false),
            ("Sphere of Safety", 0, false),
            ("Darkest Hour", 0, false),
            ("Hardened Scales", 0, true),
            ("Forest", 0, false),
        ],
    );
    for index in 0..4 {
        assert!(!creature(&g, object(&g, index)), "{index}");
    }
    cast_on(&mut g, 4, &[], &[5]);
    for (index, size) in [(1, 3), (2, 5), (3, 1), (4, 1)] {
        assert!(creature(&g, object(&g, index)), "{index}");
        assert_eq!(pt(&g, object(&g, index)), sized(size), "{index}");
    }
    assert!(!creature(&g, object(&g, 0)));
    checked(&g);
}

/// The kernel checker admits the member only as the scope binder of a static
/// continuous effect whose 7b or 7c change reads its mana value, and a
/// layer-4 gate only when it counts what layer 4 settles.
#[test]
fn the_checker_rejects_a_member_or_gate_outside_its_reading() {
    type Edit<'a> = &'a dyn Fn(&mut StaticEffect);
    let edited = |d: &Definition, edit: Edit| {
        let mut d = d.clone();
        let effect = d
            .static_abilities
            .iter_mut()
            .find(|s| matches!(s.effect, StaticEffect::Continuous { .. }))
            .unwrap();
        edit(&mut effect.effect);
        d.capabilities = d.requirements();
        d.validate()
    };
    let setter = |effect: &mut StaticEffect, amount: Amount| {
        let StaticEffect::Continuous { changes, .. } = effect else {
            unreachable!()
        };
        for change in changes {
            if let Change::SetPowerToughness { power, .. } = change {
                *power = Some(amount.clone());
            }
        }
    };
    let opalescence = lowered(OPALESCENCE);
    let starfield = lowered(STARFIELD_OF_NYX);
    let rejected = [
        // A bound variable that is not the scope's member.
        edited(&opalescence, &|e| {
            setter(
                e,
                Amount::StatOf {
                    object: Ref::BoundVar { id: 1 },
                    stat: Stat::ManaValue,
                },
            )
        }),
        // Power is a layer-7 value, not a copiable one.
        edited(&opalescence, &|e| {
            setter(
                e,
                Amount::StatOf {
                    object: Ref::BoundVar { id: 0 },
                    stat: Stat::Power,
                },
            )
        }),
        // A member no change reads.
        edited(&opalescence, &|e| {
            let StaticEffect::Continuous { changes, .. } = e else {
                unreachable!()
            };
            for change in changes {
                if let Change::SetPowerToughness { power, toughness } = change {
                    *power = Some(Amount::fixed(1));
                    *toughness = Some(Amount::fixed(1));
                }
            }
        }),
        // A member on a static rule's scope.
        edited(&opalescence, &|e| {
            let StaticEffect::Continuous { affects, .. } = e else {
                unreachable!()
            };
            *e = StaticEffect::rule(StaticRule::CastAsThoughFlash {
                affects: affects.clone(),
                caster: PlayerExpr::static_controller(),
            });
        }),
        // A layer-4 gate that counts by color, a layer-5 value.
        edited(&starfield, &|e| {
            let StaticEffect::Continuous {
                condition: Some(Cond::Compare { left, right, .. }),
                ..
            } = e
            else {
                unreachable!()
            };
            for amount in [left, right] {
                if let Amount::Count {
                    set: SetExpr::Matching { filter, .. },
                } = amount
                {
                    filter.0.push(Atom::Color { color: Color::W });
                }
            }
        }),
    ]
    .map(|result| result.unwrap_err());
    assert_eq!(
        rejected,
        [
            "cell:static:continuous-change",
            "cell:static:continuous-change",
            "cell:static:member-unread",
            "cell:static:rule:member-unconsumed",
            "cell:static:condition:higher_layer_read",
        ]
    );
}
