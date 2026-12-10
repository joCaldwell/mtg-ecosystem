use super::tests::{
    card_fixture as fx, edit_source, lowered_fixture as lowered, reject_reason as reason,
};
use mtg_contracts::kir::{Context, DelayedEvent, Node, PlayerExpr};
use mtg_contracts::{BeginningStep, Instruction, OpeningHandAction};
use serde_json::json;

#[test]
fn opening_hand_leylines_reveals_and_rejections() {
    let pigeons = fx!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40");
    let ley = lowered(fx!("4f597675-0f6d-438c-990c-337171927a5e")).opening_hand_action;
    assert!(ley == Some(OpeningHandAction::BeginOnBattlefield));
    assert!(lowered(pigeons).opening_hand_action.is_none());

    let rev = |raw: &str| {
        let Some(OpeningHandAction::Reveal { program }) = lowered(raw).opening_hand_action else {
            panic!()
        };
        let [
            Instruction::Kernel {
                node: Node::Delayed { event, .. },
                ..
            },
        ] = program.instructions.as_slice()
        else {
            panic!()
        };
        event.clone()
    };
    let you = PlayerExpr::you(Context::Triggered);
    let sphinx = fx!("d1108bd1-87b2-4795-9690-54ff4504e04f");
    assert!(
        rev(fx!("0aedf049-db6b-420e-80e7-591ed38d4fba"))
            == DelayedEvent::step(BeginningStep::Upkeep, PlayerExpr::EachPlayer, false)
    );
    assert!(
        rev(fx!("2a521811-7106-4531-b69c-631e207b8988"))
            == DelayedEvent::step(BeginningStep::PrecombatMain, you.clone(), false)
    );
    assert!(rev(sphinx) == DelayedEvent::step(BeginningStep::Upkeep, you, false));

    for row in [
        r#"/effect/who|{"player":"each-player"}|static:opening-hand:who"#,
        r#"/effect/effects/0/steps/0|{"effect":"scry","amount":{"amount":"fixed","value":3}}|static:opening-hand:reveal-effects"#,
        r#"/effect/effects/0/steps/0/trigger/phase|"end-step"|verb:create-delayed-trigger:trigger"#,
    ] {
        let p: Vec<_> = row.split('|').collect();
        let ed = edit_source(sphinx, |r| {
            let res = &mut r["faces"][0]["result"];
            let i = res["abilities"]
                .as_array()
                .unwrap()
                .iter()
                .position(|a| a["effect"]["action"] == "reveal")
                .unwrap();
            let v: serde_json::Value = serde_json::from_str(p[1]).unwrap();
            *res["abilities"][i].pointer_mut(p[0]).unwrap() = v.clone();
            *res["lines"][i]["ability"].pointer_mut(p[0]).unwrap() = v;
        });
        assert!(reason(&ed) == p[2]);
    }
    let first = edit_source(pigeons, |r| {
        let res = &mut r["faces"][0]["result"];
        for p in ["/abilities/1", "/lines/1/ability"] {
            res.pointer_mut(p).unwrap()["effects"][0]["steps"][0]["trigger"]["turn"] =
                json!({"turn": "first"});
        }
    });
    assert!(reason(&first) == "account:relation:turn=first");
}
