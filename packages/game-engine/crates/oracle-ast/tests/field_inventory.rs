use mtg_oracle_ast::{Effect, Trigger};
use serde_json::json;

#[test]
fn effect_admission_keeps_sorted_wire_keys_including_false_and_inserted_tags() {
    let movement: Effect = serde_json::from_value(json!({
        "effect": "move-zone",
        "what": {"ref": "self"},
        "to": {"zone": "battlefield"},
        "tapped": false,
        "decidedBy": {"player": "you"}
    }))
    .unwrap();
    assert_eq!(movement.tag(), "move-zone");
    assert_eq!(
        movement.first_unread_field(&["to", "what"]),
        Some("decidedBy")
    );
    assert_eq!(
        movement.first_unread_field(&["to", "what", "decidedBy"]),
        Some("tapped")
    );
    assert_eq!(
        movement.first_unread_field(&["to", "what", "decidedBy", "tapped"]),
        None
    );

    let choice: Effect = serde_json::from_value(json!({
        "effect": "choose-value",
        "category": "color",
        "who": {"player": "you"}
    }))
    .unwrap();
    assert_eq!(choice.tag(), "choose-value");
    assert_eq!(choice.first_unread_field(&["who"]), Some("category"));
    assert_eq!(choice.first_unread_field(&["who", "category"]), None);
}

#[test]
fn trigger_admission_keeps_dynamic_and_literal_phase_tags() {
    for tag in ["becomes-tapped", "becomes-untapped"] {
        let trigger: Trigger = serde_json::from_value(json!({
            "trigger": tag,
            "what": {"ref": "self"}
        }))
        .unwrap();
        assert_eq!(trigger.tag(), tag);
        assert_eq!(trigger.first_unread_field(&["what"]), None);
    }

    let phase: Trigger = serde_json::from_value(json!({
        "trigger": "phase",
        "phase": "upkeep",
        "whose": {"player": "enchanted-player"},
        "firstEachTurn": true,
        "grouping": "one-or-more"
    }))
    .unwrap();
    assert_eq!(phase.tag(), "phase");
    assert_eq!(
        phase.first_unread_field(&["phase", "whose"]),
        Some("firstEachTurn")
    );
    assert_eq!(
        phase.first_unread_field(&["phase", "whose", "firstEachTurn"]),
        Some("grouping")
    );
}
