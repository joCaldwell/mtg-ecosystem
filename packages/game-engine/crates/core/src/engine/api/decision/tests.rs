use super::*;
use mtg_contracts::{Color, ManaCost};

#[test]
fn picks_payments_and_viewer_schema_enforce_constraints() {
    let mut pick: Shape = serde_json::from_str(r#"{"shape":"pick","slots":[{"role":{"role":"block_with"},"subject":0,"allowed":[2,3],"min":0,"max":1,"repeat":false},{"role":{"role":"block_with"},"subject":1,"allowed":[2,3],"min":0,"max":1,"repeat":false}],"rules":[{"rule":"picked_at_least","candidates":[2],"count":2}]}"#).unwrap();
    for a in [None, Some(2), Some(3), Some(4)] {
        for b in [None, Some(2), Some(3), Some(4)] {
            let picks = vec![a.into_iter().collect(), b.into_iter().collect()];
            let ok = a != Some(4) && b != Some(4) && (a == Some(2)) == (b == Some(2));
            assert_eq!(pick.check(&Answer::Pick { picks }).is_ok(), ok);
        }
    }
    let Shape::Pick { rules, .. } = &mut pick else {
        unreachable!()
    };
    *rules = vec![
        JointRule::Distinct { slots: vec![0, 1] },
        JointRule::Total { min: 2, max: 2 },
    ];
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
        life: None,
        cost: ManaCost {
            generic: 1.into(),
            colored: vec![Color::G],
        },
        pool: ManaPool {
            unrestricted: [(Color::G, 2.into()), (Color::R, 3.into())].into(),
            restricted: vec![],
        },
        step: PayStep::Produce {
            sources: vec![ManaSource {
                candidate: 3,
                options: vec![],
            }],
            tap_payers: vec![],
            tapped: vec![],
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
        let u = [(Color::G, g), (Color::R, r)]
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .map(|(c, n)| (c, n.into()))
            .collect();
        assert_eq!(ok(&pay, PayAnswer::Spend { unrestricted: u }), want);
    }
    #[cfg(feature = "schema")]
    {
        let schema = serde_json::to_string(&schemars::schema_for!(Decision<Viewer>)).unwrap();
        let json: serde_json::Value = serde_json::from_str(&schema).unwrap();
        assert_eq!(json["properties"]["token"]["type"], "string");
        assert!(
            ["ObjectId", "CardId", "EffectKey", "TriggerId"]
                .into_iter()
                .all(|k| !schema.contains(k))
        );
    }
    assert!(
        serde_json::from_str::<Answer>(r#"{"answer":"pick","picks":[[0]],"object":"v0-o1"}"#)
            .is_err()
    );
}
