//! Per-part damage: summing hits to the same recipient into one event, prevention once,
//! planeswalker loyalty removal, and `AnyOf` quantified folding.
//! CR 115.3, 120.2, 120.3c, 120.4, 608.2c, 615.10, 702.64b.
use mtg_contracts::kir::{self, Context, DamageHit, DamageTo, SetExpr, Verb};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const GOBLIN_ARTILLERY: &str = record!("06db7444-0225-48c8-ab04-d69ff06e97b6");
const STAR_OF_EXTINCTION: &str = record!("48220e6c-5752-46e0-9b7f-f0eef274d929");
const URZAS_ARMOR: &str = record!("e5fa232a-c8f2-4532-88bf-60d1223181b0");

fn dealt(g: &mut Game) -> Vec<(DamageRecipient, Quantity)> {
    g.actual_journal
        .replace(Box::default())
        .unwrap()
        .actuals
        .iter()
        .filter_map(|m| match m.facet(FacetKind::Damage) {
            Some(Facet::Damage { hit, .. }) => Some((hit.recipient, hit.amount.clone())),
            _ => None,
        })
        .collect()
}

fn damage_verb(def: &Definition) -> (kir::Ref, Vec<DamageHit>) {
    fn find(v: &serde_json::Value, out: &mut Vec<Verb>) {
        match v {
            serde_json::Value::Object(m) => {
                if m.get("verb").and_then(|v| v.as_str()) == Some("damage") {
                    out.push(serde_json::from_value(v.clone()).unwrap());
                }
                m.values().for_each(|v| find(v, out));
            }
            serde_json::Value::Array(a) => a.iter().for_each(|v| find(v, out)),
            _ => {}
        }
    }
    let mut found = vec![];
    find(&serde_json::to_value(def).unwrap(), &mut found);
    let [Verb::Damage { source, hits }] = <[Verb; 1]>::try_from(found).expect("one damage verb")
    else {
        unreachable!()
    };
    (source, hits)
}

/// CR 115.3, 120.3c, 120.4, 615.10: Goblin Artillery's two hits sum into one 5-damage event when
/// self-targeted, Urza's Armor prevents 1 once (4 dealt), and targeting Jace removes 2 loyalty
/// while dealing 3 to controller.
#[test]
fn per_part_damage_sums_same_recipient_prevents_once_and_hits_planeswalker() {
    let (source, hits) = damage_verb(&mtg_witness::lower(GOBLIN_ARTILLERY));
    assert_eq!(source, kir::Ref::Source);
    assert_eq!(hits.len(), 2);
    assert_eq!(
        hits[0].to,
        [DamageTo::Ref {
            who: kir::Ref::Target { slot: 0 }
        }]
    );
    assert_eq!(
        hits[1].to,
        [DamageTo::Ref {
            who: kir::Ref::controller(Context::Activated)
        }]
    );

    // Self-target without armor -> one 5-damage event; with Urza's Armor -> prevented once (4).
    for (armor, expected_life, expected_dmg) in [(false, 35, 5), (true, 36, 4)] {
        let mut g = setup(
            &[GOBLIN_ARTILLERY, URZAS_ARMOR],
            if armor {
                "any; 0B Goblin Artillery; 0B Urza's Armor; libs Forest*6"
            } else {
                "any; 0B Goblin Artillery; libs Forest*6"
            },
        );
        g.actual_journal = Some(Box::default());
        exec(&mut g, "use 0 t=p0 check");
        check(&g, &format!("life 0={expected_life}"));
        assert_eq!(
            dealt(&mut g),
            [(
                DamageRecipient::Player {
                    player: PlayerId(0)
                },
                expected_dmg.into()
            )]
        );
    }

    // Target Jace Beleren -> 2 loyalty removed + 3 damage to P0.
    let mut g = setup(
        &[GOBLIN_ARTILLERY, super::planeswalker::JACE],
        "any; 0B Goblin Artillery; 1B Jace Beleren; libs Forest*6",
    );
    g.actual_journal = Some(Box::default());
    let jace = g.obj(1);
    exec(&mut g, "use 0 t=1 check");
    check(&g, "ctr 1:loyalty=1; life 0=37");
    assert_eq!(
        dealt(&mut g),
        [
            (DamageRecipient::Permanent { object: jace }, 2.into()),
            (
                DamageRecipient::Player {
                    player: PlayerId(0)
                },
                3.into()
            ),
        ]
    );
}

/// CR 120.2, 608.2c: Star of Extinction folds "each creature and each planeswalker" into one
/// `AnyOf` Matching set and deals 20 once to each.
#[test]
fn per_part_damage_each_parts_fold_into_one_set() {
    let (_, hits) = damage_verb(&mtg_witness::lower(STAR_OF_EXTINCTION));
    let [DamageHit { to, .. }] = hits.as_slice() else {
        panic!("{hits:?}")
    };
    let [
        DamageTo::Objects {
            set: SetExpr::Matching { filter, .. },
        },
    ] = to.as_slice()
    else {
        panic!("{to:?}");
    };
    assert!(
        matches!(filter.0.as_slice(), [kir::Atom::AnyOf { alternatives }] if alternatives.len() == 2)
    );

    let mut g = setup(
        &[STAR_OF_EXTINCTION, super::planeswalker::JACE],
        "any; 0H Star of Extinction; 0B Mountain*8; 1B Grizzly Bears; 1B Jace Beleren; 1B Forest; libs Forest*6",
    );
    g.actual_journal = Some(Box::default());
    let (bears, jace) = (g.obj(9), g.obj(10));
    exec(&mut g, "play 0 t=11 pay=1,2,3,4,5,6,7,8 check");
    assert_eq!(
        dealt(&mut g),
        [
            (DamageRecipient::Permanent { object: bears }, 20.into()),
            (DamageRecipient::Permanent { object: jace }, 20.into()),
        ]
    );
}
