//! Unit tests moved from `mtg-observe` so `mtg-observe` compiles once
//! (`[lib] test = false`).
use mtg_contracts::{CURRENT_IR_VERSION, Catalog, Color, RULES_EDITION, RULES_SHA256};
use mtg_core::{
    Answer, Decision, JointRule, PermittedView, PlayerId, Shape, TurnState, TurnStep, Viewer,
};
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
        r#"{"token":"slots","player":0,"reason":{"reason":"resolve_entity_choice"},"candidates":[{"candidate":"player","player":1},{"candidate":"player","player":2}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0,1],"min":0,"max":1,"repeat":false},{"role":{"role":"choice"},"subject":null,"allowed":[0,1],"min":0,"max":1,"repeat":false}],"rules":[{"rule":"filled","slots":[0,1],"min":1,"max":2}]}}"#,
    );
    assert_eq!(allowed(&d, &[STOP]), vec![0, 1]);
    let Shape::Pick { rules, .. } = &mut d.shape else {
        unreachable!()
    };
    rules.push(JointRule::Distinct { slots: vec![0, 1] });
    assert_eq!(allowed(&d, &[0]), vec![1, STOP]);
    let Shape::Pick { slots, rules } = &mut d.shape else {
        unreachable!()
    };
    slots.truncate(1);
    (slots[0].repeat, slots[0].max) = (true, 2);
    rules.clear();
    assert_eq!(allowed(&d, &[0]), vec![0, 1, STOP]);
    let _ = ans(&d, &[0, 0]);
    // CR 508.1d: two creatures attack if able and one may. The second gets no
    // pointer beside the first, and declaring neither is made legal.
    let limited = j(
        r#"{"token":"attack","player":0,"reason":{"reason":"attackers"},"candidates":[{"candidate":"object","object":"v0-o0"},{"candidate":"object","object":"v0-o1"},{"candidate":"player","player":1}],"shape":{"shape":"declare","act":"attack","rows":[{"subject":0,"allowed":[2],"most":1,"wants":1,"others":0},{"subject":1,"allowed":[2],"most":1,"wants":1,"others":0}],"pairs":[],"ends":[],"limits":[{"most":1,"wants":0}],"default":[[2],[]]}}"#,
    );
    assert_eq!(allowed(&limited, &[2]), vec![STOP]);
    let Answer::Pick { picks } = ans(&limited, &[STOP, STOP]) else {
        unreachable!()
    };
    assert_eq!(picks.concat(), [2]);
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
    let turn = serde_json::to_string(&TurnState::new(1, 1, TurnStep::PrecombatMain)).unwrap();
    let raw = r#"{"viewer":0,"active":0,"turn_owner":0,"turn":$T,"live_turn_order":[0],"commanders":[],"priority":0,"objects":[],"stack":[],"players":[{"player":0,"status":"live","life":"40","mana":[{"key":"C","color":"C","amount":"2"}],"hand_count":0,"library_count":0,"graveyard":[],"exile":[],"library_shuffles":0,"monarch":false}],"effects":[],"combat":[]}"#;
    let mut view: PermittedView = serde_json::from_str(&raw.replace("$T", &turn)).unwrap();
    assert_eq!(intrinsic_supply(&cat, &view), (pool.clone(), true));
    view.players[0].mana.push(mtg_core::VisibleMana {
        rule: Some(mtg_core::VisibleManaRule {
            key: "test".into(),
            label: "Spend only to activate abilities of sources".into(),
            short_label: "abilities".into(),
        }),
        ..mtg_core::VisibleMana::plain(Color::U, 1.into())
    });
    assert_eq!(intrinsic_supply(&cat, &view), (pool, false));

    // Card-type candidates encode via their capitalized names, and creature restrictions encode via enum kind.
    let mut obj: mtg_core::VisibleObject = serde_json::from_value(serde_json::json!({
        "handle":"v0-o0","oracle_id":"","owner":0,"controller":0,"zone":{"zone":"battlefield"},
        "tapped":false,"attack_ready":true,"marked_damage":"0",
        "restrictions":[{"kind":"cant_block","label":"ignored-label"}]
    }))
    .unwrap();
    view.objects.push(std::mem::replace(
        &mut obj,
        serde_json::from_value(serde_json::json!({
            "handle":"v0-o1","oracle_id":"","owner":0,"controller":0,"zone":{"zone":"battlefield"},
            "tapped":false,"attack_ready":true,"marked_damage":"0"
        }))
        .unwrap(),
    ));
    let decision: Decision<Viewer> = serde_json::from_value(serde_json::json!({
        "token":"t","player":0,"reason":{"reason":"choose_value","kind":"card_type"},
        "candidates": mtg_contracts::kir::CardTypeName::PERMANENT.iter().map(|&k| serde_json::json!({
            "candidate":"card_type","kind": mtg_core::card_type_name_label(k)
        })).collect::<Vec<_>>(),
        "shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0,1,2,3,4,5],"min":1,"max":1,"repeat":false}],"rules":[]}
    }))
    .unwrap();
    // A row has room for exactly four players.
    let players = (0..4).map(|seat| mtg_core::VisiblePlayer {
        player: PlayerId(seat),
        ..view.players[0].clone()
    });
    view.players = players.collect();
    let obs = mtg_core::Observation {
        card_looks: Default::default(),
        combat_forecast: vec![],
        observation_version: mtg_core::formats::OBSERVATION_VERSION,
        view,
        decision: Some(decision.clone()),
        decision_context: None,
    };
    let Step::Choose(choices) = Composer::compose(&decision, &[], None).unwrap() else {
        panic!()
    };
    let row = mtg_observe::encode(&cat, &obs, 0, &choices, false).unwrap();
    assert_eq!(row.ent_num[0][13], 1 << 1);
    for (i, kind) in mtg_contracts::kir::CardTypeName::PERMANENT
        .iter()
        .enumerate()
    {
        assert_eq!(row.cand[i][3], i32::from(kind.index()));
    }
}
