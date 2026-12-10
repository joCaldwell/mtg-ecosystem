use super::tests::{card_fixture as fx, changed, composed};
use super::*;
use crate::tests::CURRENT;
use serde_json::json;

#[test]
fn quoted_trigger_lowers_and_rejects_unsupported_clauses() {
    let scarring = fx!("3fc640dd-6292-4d36-82fb-bd366bc00bd3");
    assert_eq!(composed(scarring).static_abilities.len(), 1);

    let cut = accepted_manifest(CURRENT).unwrap();
    let check = |edit: fn(&mut serde_json::Value), what: &str| {
        let ed = changed(scarring, |r| {
            let ab = &mut r["faces"][0]["result"]["abilities"][1]["effect"]["modifiers"][1]["abilities"]
                [0]["ability"];
            edit(ab);
        });
        let found = super::tests::blockers(cut, &ed);
        let f = found
            .blocks
            .iter()
            .find(|(b, _)| *b == 1)
            .map(|(_, f)| f)
            .or(found.bindings.first())
            .or(found.card.as_ref())
            .unwrap();
        assert_eq!(
            crate::coverage::reason_code(&f.path, &f.reason, None),
            format!("static:modifier:grant:quoted:trigger:{what}")
        );
    };
    check(|a| a["abilityWord"] = json!("Revolt"), "ability_word");
    check(
        |a| {
            a["condition"] = json!({"condition":"zone-change-history","event":"leaves-battlefield","subject":{"match":"filter","filter":{"cls":"permanent"},"comparison":{"op":"ge","value":{"amount":"fixed","value":1}}},"from":{"zone":"battlefield"},"controllerAtMove":{"player":"you"},"during":"this-turn"});
        },
        "intervening_if",
    );
    check(
        |a| a["limit"] = json!({"maximum": 1, "period": "turn"}),
        "limit",
    );
}
