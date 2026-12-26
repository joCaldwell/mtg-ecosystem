use super::*;

pub(crate) const SUPERSEDED: &str = include_str!("superseded-header.json");

pub(crate) fn sample_header() -> String {
    serde_json::json!({
        "recordType": "manifest",
        "artifactKind": "oracle-ast-archive",
        "schemaVersion": 5,
        "executable": false,
        "corpus": {
            "sha256": "1".repeat(64),
            "bytes": 1,
            "canonicalRecordsSha256": "2".repeat(64),
            "snapshotFile": "oracle.json"
        },
        "paperEvidence": {
            "sha256": "3".repeat(64),
            "bytes": 1,
            "snapshotFile": "paper.json"
        },
        "parser": { "sourceSha256": "4".repeat(64) },
        "rules": {
            "edition": mtg_contracts::RULES_EDITION,
            "url": "https://example.invalid/rules.txt",
            "sha256": mtg_contracts::RULES_SHA256
        },
        "scope": "paper-printing-evidence-non-silver-non-acorn-v2",
        "inputRecords": 1,
        "excluded": {},
        "cardsChecked": 1,
        "cardsOk": 1,
        "linesChecked": 1,
        "linesOk": 1,
        "cut": "r7",
        "printed": {
            "schemaVersion": 1,
            "schemaSha256": mtg_oracle_ast::printed::PRINTED_SCHEMA_SHA256,
            "vocabularySha256": mtg_oracle_ast::vocab::PRINTED_VOCABULARY_SHA256,
            "generatorSha256": mtg_oracle_ast::printed::PRINTED_GENERATOR_SHA256,
            "recordsSha256": "5".repeat(64)
        },
        "nameCatalog": { "sha256": "6".repeat(64), "names": 1 },
        "printedSummary": {}
    })
    .to_string()
}

#[test]
fn single_record_cut_integrity_and_cast_filter_audit() {
    assert!(
        matches!(compile(SUPERSEDED, "bad"), CompileResult::Invalid { path, .. } if path == "manifest")
    );
    let header = sample_header();
    let raw =
        include_str!("../../../../tests/fixtures/cards/837182db-1bf3-4a2c-bd01-1af9d9873561.json");
    let cur = compile(&header, raw);
    assert!(matches!(cur, CompileResult::Lowered { .. }));
    assert!(matches!(
        compile_frozen_witness(raw),
        CompileResult::Lowered { .. }
    ));
    for (a, b) in [
        ("\"status\":\"parsed\"", "\"status\":\"unsupported\""),
        (
            "\"sourceIndex\":",
            "\"extraSemanticField\":true,\"sourceIndex\":",
        ),
        ("Return target creature", "Destroy target creature"),
        ("\"sourceFaceIndex\":0", "\"sourceFaceIndex\":1"),
    ] {
        assert!(!matches!(
            compile(&header, &raw.replacen(a, b, 1)),
            CompileResult::Lowered { .. }
        ));
    }
    let bad_hdr = header.replace("\"schemaVersion\":5", "\"schemaVersion\":3");
    assert!(matches!(
        compile(&bad_hdr, raw),
        CompileResult::Invalid { .. }
    ));

    let witness = include_str!(
        "../../../../tests/fixtures/witness-only/cards/416c70ab-f136-43e0-b5d5-9af8d4211c01.json"
    );
    assert!(matches!(
        compile(&header, witness),
        CompileResult::Invalid { path, .. } if path == "record"
    ));
    assert!(matches!(
        compile_frozen_witness(witness),
        CompileResult::Lowered { .. }
    ));
}
