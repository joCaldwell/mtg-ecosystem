use super::*;
use serde_json::{Value, json};

fn res_with(paths: &[&str]) -> resolution::Resolution {
    let refs: Vec<Value> = paths
        .iter()
        .map(|p| json!({"path":p,"ref":{"ref":"source"}}))
        .collect();
    let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,"blocks":[{"refs":refs,"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
    resolution::Resolution::proved(serde_json::from_value(card).unwrap())
}

#[test]
fn reference_addressing_and_required_operand_entries() {
    let blk = |flt: &str| -> Vec<ast::Ability> {
        serde_json::from_str(&format!(r#"[{{"kind":"spell","effects":[{{"steps":[{{"effect":"lose-life","who":{{"player":"filtered","base":{{"player":"each-player"}},"filter":{flt}}},"amount":{{"amount":"x"}}}}]}}]}}]"#)).unwrap()
    };
    let other = blk(r#"{"other":true}"#);
    let covers = |path: &str, abs: &[ast::Ability]| {
        res_with(&[path]).unaccounted_steps(abs).unwrap_err().reason
            != format!("reference {path} does not cover the AST")
    };
    for p in [
        "/effects/0/steps/0/who",
        "/effects/0/steps/0/who/base/player",
        "/effects/0/steps/0/who/base",
        "/effects/0/steps/0/payer",
        "/effects/0/steps/0/who/filter/other",
    ] {
        assert!(covers(p, &other), "{p}");
    }
    for p in [
        "/effects/0/steps/0/who/player/role",
        "/effects/0/steps/1",
        "/effects/0/steps/0/who/filter/another/one",
    ] {
        assert!(!covers(p, &other), "{p}");
    }
    assert!(!covers("/effects/0/steps/0/who/filter/other", &blk("{}")));

    let excl: Vec<ast::Ability> = serde_json::from_str(r#"[{"kind":"spell","effects":[{"steps":[{"effect":"choose-value","who":{"player":"you"},"category":"creature-type","excluding":["Human"]}]}]}]"#).unwrap();
    assert!(covers("/effects/0/steps/0/excluding/0", &excl));
    assert!(!covers("/effects/0/steps/0/excluding/1", &excl));
    assert!(!covers("/effects/0/steps/0/excluding/bogus", &excl));

    // Every printed operand needs an entry; first missing names its path.
    let abs: Vec<ast::Ability> = serde_json::from_str(r#"[{"kind":"spell","effects":[{"steps":[{"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}},{"effect":"destroy","what":{"ref":"target","filter":{"types":["creature"],"control":"opponent"},"count":{"amount":"fixed","value":1},"selectionId":"line:0:9"}}]}]}]"#).unwrap();
    let missing = |paths: &[&str]| res_with(paths).referenced(&abs).err().map(|f| f.reason);
    let all = [
        "/effects/0/steps/0/who",
        "/effects/0/steps/1/what",
        "/effects/0/steps/1/what/filter/control",
    ];
    assert_eq!(missing(&all), None);
    for (i, p) in all.iter().enumerate() {
        let mut rest = all.to_vec();
        rest.remove(i);
        assert_eq!(
            missing(&rest),
            Some(format!("unresolved reference operand {p}"))
        );
    }
    assert_eq!(
        missing(&[]),
        Some("unresolved reference operand /effects/0/steps/0/who".into())
    );
}
