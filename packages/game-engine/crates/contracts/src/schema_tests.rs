use mtg_contracts::*;
use serde_json::{Value, json};

#[test]
fn schema_accepts_only_v1_and_rejects_malformed_fields() {
    let val = jsonschema::draft202012::options()
        .build(&catalog_schema())
        .unwrap();
    let cat: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/expected-ir.json")).unwrap();
    assert!(cat["schema_version"] == CURRENT_IR_VERSION && val.is_valid(&cat));
    let defs = cat["definitions"].as_array().unwrap();
    let sp = defs.iter().position(|d| !d["spell"].is_null()).unwrap();
    let inst = defs
        .iter()
        .position(|d| !d["spell"].is_null() && d["characteristics"]["kind"] == "instant")
        .unwrap();
    let edits: [&dyn Fn(&mut Value); 13] = [
        &|c| c["schema_version"] = json!(0),
        &|c| c["schema_version"] = json!(2),
        &|c| c["schema_version"] = json!("1"),
        &|c| {
            c.as_object_mut().unwrap().remove("schema_version");
        },
        &|c| c["unknownSemanticField"] = json!(true),
        &|c| {
            c["definitions"][sp]["spell"]
                .as_object_mut()
                .unwrap()
                .remove("timing");
        },
        &|c| {
            c["definitions"][sp]["spell"]
                .as_object_mut()
                .unwrap()
                .remove("resolution");
        },
        &|c| c["definitions"][sp]["spell"]["timing"] = json!("anytime"),
        &|c| c["definitions"][sp]["spell"]["resolution"] = json!("execute_text"),
        &|c| c["definitions"][0]["characteristics"]["power"] = json!("02"),
        &|c| c["definitions"][0]["characteristics"]["power"] = json!(2),
        &|c| c["definitions"][inst]["spell"]["instructions"][0]["op"] = json!("execute_text"),
        &|c| c["definitions"][inst]["spell"]["instructions"][0]["extra"] = json!(true),
    ];
    for f in edits {
        let mut bad = cat.clone();
        f(&mut bad);
        assert!(!val.is_valid(&bad));
    }
}
