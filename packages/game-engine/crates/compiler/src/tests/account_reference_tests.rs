//! The account's reference vocabulary and addressing: event-player roles,
//! the typed member a reference path addresses, the entry every printed
//! operand needs, and the source self-reference.
use super::*;
use serde_json::{Value, json};

/// One block with a single resolved reference entry.
fn reference_block(path: &str, resolved: Value) -> resolution::Resolution {
    let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
        "blocks":[{"refs":[{"path":path,"ref":resolved}],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
    resolution::Resolution::proved(serde_json::from_value(card).unwrap())
}

fn typed(abilities: Value) -> Vec<ast::Ability> {
    serde_json::from_value(abilities).unwrap()
}

#[test]
fn a_reference_addresses_a_typed_member_or_an_implicit_member_of_an_object() {
    // A filtered "each other player" loses life; the filter prints only `other`.
    let block = |filter: Value| {
        typed(
            json!([{"kind":"spell","effects":[{"steps":[{"effect":"lose-life",
            "who":{"player":"filtered","base":{"player":"each-player"},"filter":filter},
            "amount":{"amount":"x"}}]}]}]),
        )
    };
    let other = block(json!({"other":true}));
    let covers = |path: &str, abilities: &[ast::Ability]| {
        let failure = reference_block(path, json!({"ref":"source"}))
            .unaccounted_steps(abilities)
            .unwrap_err();
        // Steps are checked after references; a covered reference reaches them.
        failure.reason != format!("reference {path} does not cover the AST")
    };
    for path in [
        // A typed operand node, a string member, and an object holding one.
        "/effects/0/steps/0/who",
        "/effects/0/steps/0/who/base/player",
        "/effects/0/steps/0/who/base",
        // An unprinted payer of a printed step object.
        "/effects/0/steps/0/payer",
        // "Each other player": the filter's printed `other` exclusion.
        "/effects/0/steps/0/who/filter/other",
    ] {
        assert!(covers(path, &other), "{path}");
    }
    for path in [
        // Below a string, past the end of a list, and beside an absent member.
        "/effects/0/steps/0/who/player/role",
        "/effects/0/steps/1",
        "/effects/0/steps/0/who/filter/another/one",
    ] {
        assert!(!covers(path, &other), "{path}");
    }
    assert!(!covers(
        "/effects/0/steps/0/who/filter/other",
        &block(json!({}))
    ));
    // A list of strings is not an object: only its printed items exist.
    let excluding = typed(
        json!([{"kind":"spell","effects":[{"steps":[{"effect":"choose-value",
        "who":{"player":"you"},"category":"creature-type","excluding":["Human"]}]}]}]),
    );
    assert!(covers("/effects/0/steps/0/excluding/0", &excluding));
    for path in [
        "/effects/0/steps/0/excluding/1",
        "/effects/0/steps/0/excluding/bogus",
    ] {
        assert!(!covers(path, &excluding), "{path}");
    }
}

#[test]
fn every_printed_operand_needs_an_entry_and_the_first_missing_names_its_path() {
    // CR 608.2c: the operands are a player, a relation word and a reference.
    let abilities = typed(json!([{"kind":"spell","effects":[{"steps":[
        {"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}},
        {"effect":"destroy","what":{"ref":"target","filter":{"types":["creature"],"control":"opponent"},
            "count":{"amount":"fixed","value":1},"selectionId":"line:0:9"}}]}]}]));
    let missing = |paths: &[&str]| {
        let refs: Vec<Value> = paths
            .iter()
            .map(|path| json!({"path":path,"ref":{"ref":"source"}}))
            .collect();
        let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
            "blocks":[{"refs":refs,"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
        resolution::Resolution::proved(serde_json::from_value(card).unwrap())
            .referenced(&abilities)
            .err()
            .map(|f| f.reason)
    };
    let all = [
        "/effects/0/steps/0/who",
        "/effects/0/steps/1/what",
        "/effects/0/steps/1/what/filter/control",
    ];
    assert_eq!(missing(&all), None);
    for (index, path) in all.iter().enumerate() {
        let mut rest = all.to_vec();
        rest.remove(index);
        assert_eq!(
            missing(&rest),
            Some(format!("unresolved reference operand {path}"))
        );
    }
    // Archive order: a member before its descendants, list items by index.
    assert_eq!(
        missing(&[]),
        Some("unresolved reference operand /effects/0/steps/0/who".into())
    );
}
