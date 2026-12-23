use super::*;
use mtg_contracts::{Color, ManaCost};

#[test]
fn picks_payments_and_viewer_schema_enforce_constraints() {
    let pick: Shape = serde_json::from_str(r#"{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":0,"allowed":[2,3],"min":0,"max":1,"repeat":false},{"role":{"role":"choice"},"subject":1,"allowed":[2,3],"min":0,"max":1,"repeat":false}],"rules":[{"rule":"distinct","slots":[0,1]},{"rule":"filled","slots":[0,1],"min":2,"max":2}]}"#).unwrap();
    for (picks, ok) in [
        (vec![vec![2], vec![3]], true),
        (vec![vec![3], vec![3]], false),
        (vec![vec![], vec![3]], false),
        (vec![vec![2, 3], vec![]], false),
        (vec![vec![2]], false),
    ] {
        assert_eq!(pick.check(&Answer::Pick { picks }).is_ok(), ok);
    }
    let mut pay = Shape::Pay {
        anchor: None,
        any_mana: None,
        life: None,
        damage_due: None,
        cost: ManaCost {
            generic: 1.into(),
            colored: vec![Color::G],
        },
        pool: ManaPool::plain(&[(Color::R, 3.into()), (Color::G, 2.into())].into()),
        step: PayStep::Produce {
            sources: vec![ManaSource {
                candidate: 3,
                creature: None,
                options: vec![],
            }],
            tap_payers: vec![],
            tapped: vec![],
            waterbend: None,
            delve: None,
            equivalent: false,
        },
    };
    let ok = |s: &Shape, p| s.check(&Answer::Pay { pay: p }).is_ok();
    assert!(ok(&pay, PayAnswer::activate(3)) && !ok(&pay, PayAnswer::activate(0)));
    assert!(ok(
        &pay,
        PayAnswer::Finish {
            undo_on_failure: false
        }
    ));
    let Shape::Pay { step, .. } = &mut pay else {
        unreachable!()
    };
    *step = PayStep::Spend { forced: None };
    assert!(!ok(&pay, PayAnswer::activate(3)));
    for (g, r, want) in [
        (1, 1, true),
        (2, 0, true),
        (0, 2, false),
        (2, 1, false),
        (3, 0, false),
    ] {
        let units = [(0, r), (1, g)].into_iter().filter(|(_, n)| *n > 0);
        let units = units
            .map(|(group, n)| GroupSpend {
                group,
                amount: n.into(),
            })
            .collect();
        assert_eq!(ok(&pay, PayAnswer::Spend { units }), want);
    }
    let schema = serde_json::to_string(&schemars::schema_for!(Decision<Viewer>)).unwrap();
    let json: serde_json::Value = serde_json::from_str(&schema).unwrap();
    assert_eq!(json["properties"]["token"]["type"], "string");
    assert!(
        ["ObjectId", "CardId", "EffectKey", "TriggerId"]
            .into_iter()
            .all(|k| !schema.contains(k))
    );
    assert!(
        serde_json::from_str::<Answer>(r#"{"answer":"pick","picks":[[0]],"object":"v0-o1"}"#)
            .is_err()
    );
}
