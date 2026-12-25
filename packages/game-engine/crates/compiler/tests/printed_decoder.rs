use mtg_compiler::ast::{
    printed::{
        Fault, PRINTED_GENERATOR_SHA256, PRINTED_SCHEMA_DESCRIPTOR, PRINTED_SCHEMA_SHA256,
        PRINTED_SCHEMA_VERSION, PrintedCard, PrintedFace,
    },
    vocab::{PRINTED_VOCABULARY_SHA256, VOCABULARY_TABLES},
};
use serde_json::{Value, json};

fn identity() -> Value {
    let sha256 = mtg_contracts::sha256;
    let generator = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../scripts/generate-rust-ast.ts"
    ));
    let vocabulary = serde_json::to_vec(VOCABULARY_TABLES).unwrap();
    assert_eq!(
        sha256(PRINTED_SCHEMA_DESCRIPTOR.as_bytes()),
        PRINTED_SCHEMA_SHA256
    );
    assert_eq!(sha256(&vocabulary), PRINTED_VOCABULARY_SHA256);
    assert_eq!(sha256(generator), PRINTED_GENERATOR_SHA256);
    json!({
        "schemaVersion": PRINTED_SCHEMA_VERSION,
        "schemaSha256": PRINTED_SCHEMA_SHA256,
        "vocabularySha256": PRINTED_VOCABULARY_SHA256,
        "generatorSha256": PRINTED_GENERATOR_SHA256,
    })
}

#[test]
fn rust_recomputes_the_typescript_identity() {
    identity();
}

fn evidence() -> Value {
    json!({
        "artifactKind": "oracle-printed-evidence",
        "schemaVersion": 1,
        "faces": [{
            "sourceFaceIndex": 0,
            "status": "read",
            "original": { "bytes": 2, "sha256": "x" },
            "normalized": { "bytes": 2, "sha256": "x" },
            "edits": [],
            "lines": [{
                "sourceId": "line:0",
                "status": "lexed",
                "tokens": [{ "t": "selfref", "grammarIndex": 0, "o": [0, 2], "n": [0, 2] }],
                "n": [0, 2],
            }],
            "blocks": [{
                "status": "read",
                "lines": [0, 1],
                "n": [0, 2],
                "nodes": [{ "path": "", "basis": "recorded", "span": [[0, 0, 1]] }],
                "facts": [
                    { "fact": "quantity", "form": "x", "at": "", "field": null, "tok": [0, 0, 1], "value": null },
                    { "fact": "quantity", "form": "digits", "at": "", "field": "/count", "tok": [0, 0, 1], "value": 2 },
                ],
            }],
            "removedReminders": [],
        }],
    })
}

fn reject(raw: &str, fault: Fault, path: &str) {
    let error = PrintedCard::decode(raw).unwrap_err();
    assert_eq!((error.fault, error.path.as_str()), (fault, path), "{error}");
}

fn change(path: &str, value: Value, fault: Fault) {
    let mut input = evidence();
    *input.pointer_mut(path).unwrap() = value;
    reject(&input.to_string(), fault, path);
}

#[test]
fn field_presence_and_discriminator_faults_keep_their_pointers() {
    let input = evidence();
    PrintedCard::decode(&input.to_string()).unwrap();

    for path in ["/faces/0/status", "/faces/0/blocks/0/facts/0/field"] {
        let mut missing = input.clone();
        let (parent, key) = path.rsplit_once('/').unwrap();
        missing
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key)
            .unwrap();
        reject(&missing.to_string(), Fault::Omitted, path);
    }

    change("/faces/0/status", Value::Null, Fault::Null);
    change("/faces/0/status", json!("partial"), Fault::Unknown);
    change("/faces/0/status", json!(0), Fault::Malformed);
    change(
        "/faces/0/blocks/0/facts/0/form",
        json!("other"),
        Fault::Unknown,
    );
    change("/schemaVersion", json!(2), Fault::Unknown);
    change("/schemaVersion", json!("1"), Fault::Malformed);

    let mut present = input.clone();
    let token = &mut present["faces"][0]["lines"][0]["tokens"][0];
    token["possessive"] = json!(true);
    assert!(PrintedCard::decode(&present.to_string()).is_ok());
    let possessive_path = "/faces/0/lines/0/tokens/0/possessive";
    for (value, fault) in [
        (Value::Null, Fault::Null),
        (json!(false), Fault::Unknown),
        (json!("true"), Fault::Malformed),
    ] {
        *present.pointer_mut(possessive_path).unwrap() = value;
        reject(&present.to_string(), fault, possessive_path);
    }
    change(
        "/faces/0/blocks/0/facts/0/field",
        json!([]),
        Fault::Malformed,
    );

    let mut extra = input.clone();
    extra["faces"][0]["lines"][0]["x/~"] = Value::Null;
    reject(&extra.to_string(), Fault::Unknown, "/faces/0/lines/0/x~1~0");
    let mut conflicting = input;
    conflicting["faces"][0]["blocks"][0]["nodes"][0]["of"] = json!("/other");
    reject(
        &conflicting.to_string(),
        Fault::Unknown,
        "/faces/0/blocks/0/nodes/0/of",
    );

    for field in ["absent", "null"] {
        let missing = json!({
            "sourceFaceIndex": 1, "status": "missing-oracle-text", "field": field,
        });
        PrintedFace::decode(&missing.to_string()).unwrap();
    }
}

#[test]
fn outlined_ast_traits_preserve_equality_clone_debug_and_tagged_wire_form() {
    let fixture_a: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/cards/837182db-1bf3-4a2c-bd01-1af9d9873561.json"
    ))
    .unwrap();
    let fixture_b: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/witness-only/cards/416c70ab-f136-43e0-b5d5-9af8d4211c01.json"
    ))
    .unwrap();
    let raw_a = fixture_a["faces"][0]["result"]["abilities"].clone();
    let raw_b = fixture_b["faces"][0]["result"]["abilities"].clone();
    let abilities_a = mtg_compiler::ast::decode_abilities_value(raw_a.clone()).unwrap();
    let abilities_b = mtg_compiler::ast::decode_abilities_value(raw_b).unwrap();
    assert_eq!(abilities_a, abilities_a.clone());
    assert_ne!(abilities_a, abilities_b);
    assert_eq!(
        mtg_compiler::ast::encode_abilities_value(&abilities_a).unwrap(),
        raw_a
    );
    let dbg = format!("{abilities_a:?}");
    assert!(!dbg.is_empty() && !dbg.contains("r#"));
}
