//! Unit tests moved from `mtg-observe` so `mtg-observe` compiles once
//! (`[lib] test = false`).
use mtg_contracts::{
    CURRENT_IR_VERSION, Catalog, Color, RULES_EDITION, RULES_SHA256, RestrictedMana,
};
use mtg_core::{Answer, Decision, JointRule, PermittedView, Shape, TurnState, TurnStep, Viewer};
use mtg_observe::{
    action::{Composer, STOP, Step},
    catalog::ObservationCatalog,
    intrinsic_supply,
};
use std::{collections::BTreeMap, sync::Arc};

#[test]
fn composer_enforces_joint_prefixes_fail_to_find_and_complete_orders() {
    let j = |s: &str| serde_json::from_str::<Decision<Viewer>>(s).unwrap();
    let allowed = |d: &Decision<Viewer>, pfx: &[usize]| -> Vec<usize> {
        let Step::Choose(c) = Composer::compose(d, pfx, None).unwrap() else {
            panic!()
        };
        c.pointer
            .iter()
            .enumerate()
            .filter(|(_, v)| **v != 0)
            .map(|(i, _)| i)
            .collect()
    };
    let ans = |d: &Decision<Viewer>, pfx: &[usize]| match Composer::compose(d, pfx, None).unwrap() {
        Step::Answer(a) => a,
        _ => panic!("expected answer"),
    };
    let mut d = j(
        r#"{"token":"slots","player":0,"reason":{"reason":"blockers"},"candidates":[{"candidate":"player","player":1},{"candidate":"player","player":2}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0,1],"min":0,"max":1,"repeat":false},{"role":{"role":"choice"},"subject":null,"allowed":[0,1],"min":0,"max":1,"repeat":false}],"rules":[{"rule":"picked_at_least","candidates":[0],"count":2},{"rule":"total","min":1,"max":2}]}}"#,
    );
    assert_eq!(
        (allowed(&d, &[0]), allowed(&d, &[STOP])),
        (vec![0], vec![1])
    );
    let Shape::Pick { rules, .. } = &mut d.shape else {
        unreachable!()
    };
    rules.push(JointRule::Distinct { slots: vec![0, 1] });
    assert_eq!(allowed(&d, &[]), vec![1, STOP]);
    let Shape::Pick { slots, rules } = &mut d.shape else {
        unreachable!()
    };
    slots.truncate(1);
    (slots[0].repeat, slots[0].max) = (true, 2);
    rules.pop();
    assert_eq!(allowed(&d, &[0]), vec![0]);
    let _ = ans(&d, &[0, 0]);
    let search = j(
        r#"{"token":"search","player":0,"reason":{"reason":"search_library"},"candidates":[{"candidate":"object","object":"v0-o0"},{"candidate":"object","object":"v0-o1"}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0,1],"min":0,"max":1,"repeat":false}],"rules":[]}}"#,
    );
    assert_eq!(allowed(&search, &[]), vec![0, 1, STOP]);
    assert_eq!(
        ans(&search, &[STOP]),
        Answer::Pick {
            picks: vec![vec![]]
        }
    );
    assert_eq!(
        ans(&search, &[1]),
        Answer::Pick {
            picks: vec![vec![1]]
        }
    );
    let none = j(
        r#"{"token":"search","player":0,"reason":{"reason":"search_library"},"candidates":[],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[],"min":0,"max":0,"repeat":false}],"rules":[]}}"#,
    );
    assert_eq!(allowed(&none, &[]), vec![STOP]);
    assert_eq!(
        ans(&none, &[STOP]),
        Answer::Pick {
            picks: vec![vec![]]
        }
    );
    let ord = j(
        r#"{"token":"order","player":0,"reason":{"reason":"order_library_top"},"candidates":[{"candidate":"object","object":"v0-o0"},{"candidate":"object","object":"v0-o1"}],"shape":{"shape":"order","items":[0,1],"min":2,"max":2}}"#,
    );
    assert_eq!(allowed(&ord, &[1]), vec![0]);
    assert_eq!(ans(&ord, &[1, 0]), Answer::Order { order: vec![1, 0] });
}

#[test]
fn restricted_mana_leaves_intrinsic_supply_incomplete() {
    let cat = ObservationCatalog::new(Arc::new(Catalog {
        schema_version: CURRENT_IR_VERSION,
        rules_edition: RULES_EDITION.into(),
        rules_sha256: RULES_SHA256.into(),
        definitions: vec![],
    }));
    let pool = BTreeMap::from([(Color::C, 2.into())]);
    let turn = serde_json::to_string(&TurnState::new(1, TurnStep::PrecombatMain)).unwrap();
    let raw = r#"{"viewer":0,"active":0,"turn_owner":0,"turn":$T,"live_turn_order":[0],"commanders":[],"priority":0,"objects":[],"stack":[],"players":[{"player":0,"status":"live","life":"40","mana":{"C":"2"},"restricted_mana":[],"hand_count":0,"library_count":0,"graveyard":[],"exile":[],"library_shuffles":0,"poison_counters":"0","energy_counters":"0","monarch":false,"restrictions":[]}],"effects":[],"combat":[]}"#;
    let mut view: PermittedView = serde_json::from_str(&raw.replace("$T", &turn)).unwrap();
    assert_eq!(intrinsic_supply(&cat, &view), (pool.clone(), true));
    let rm: RestrictedMana = serde_json::from_str(r#"{"restriction":{"permit":[{"purchase":"activation","source":[],"battlefield":false}]},"color":"U","amount":"1"}"#).unwrap();
    view.players[0].restricted_mana.push(rm);
    assert_eq!(intrinsic_supply(&cat, &view), (pool, false));
}
