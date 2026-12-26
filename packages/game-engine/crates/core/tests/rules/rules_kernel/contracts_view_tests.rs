//! Unit tests moved from `mtg-contracts` and `mtg-view` so those libraries
//! compile once (`[lib] test = false`) while their tests build at opt-level 0.
use mtg_contracts::{
    Catalog, RULES_EDITION, RULES_SHA256, accepted_manifest, accepted_provenance, bulk_catalog::*,
    canonical, sha256,
};
use std::sync::Arc;

#[path = "../../../../contracts/src/catalog_lookup_tests.rs"]
mod catalog_lookup_tests;

#[path = "../../../../contracts/src/schema_tests.rs"]
mod schema_tests;

#[path = "../../../../contracts/src/strict_io_tests.rs"]
mod strict_io_tests;

#[path = "../../../../contracts/src/kir_tests.rs"]
mod kir_tests;

#[test]
fn r7_header_validates_schema_and_rejects_legacy_fields() {
    let valid = serde_json::json!({
        "recordType": "manifest",
        "artifactKind": "oracle-ast-archive",
        "schemaVersion": 5,
        "executable": false,
        "corpus": { "sha256": "1".repeat(64), "bytes": 1, "canonicalRecordsSha256": "2".repeat(64), "snapshotFile": "o.json" },
        "paperEvidence": { "sha256": "3".repeat(64), "bytes": 1, "snapshotFile": "p.json" },
        "parser": { "sourceSha256": "4".repeat(64) },
        "rules": { "edition": RULES_EDITION, "url": "https://example.invalid/rules", "sha256": RULES_SHA256 },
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
            "schemaSha256": "5".repeat(64),
            "vocabularySha256": "6".repeat(64),
            "generatorSha256": "7".repeat(64),
            "recordsSha256": "8".repeat(64)
        },
        "nameCatalog": { "sha256": "9".repeat(64), "names": 1 },
        "printedSummary": {}
    });
    let header = valid.to_string();
    let parsed = accepted_manifest(&header).unwrap();
    assert!(accepted_provenance(
        &parsed.manifest_sha256,
        &parsed.parser_source_sha256
    ));
    assert!(!accepted_provenance(&parsed.manifest_sha256, "not-a-hash"));
    assert!(accepted_manifest(&format!("{header}\n\n")).is_err());

    let bad_edits: [fn(&mut serde_json::Value); 5] = [
        |m| m["cut"] = "unknown".into(),
        |m| m["schemaVersion"] = 3.into(),
        |m| m["rules"]["edition"] = "2020-01-01".into(),
        |m| m["legacy"] = serde_json::json!({}),
        |m| m["bindingSummary"] = serde_json::json!({}),
    ];
    for edit in bad_edits {
        let mut bad = valid.clone();
        edit(&mut bad);
        assert!(accepted_manifest(&bad.to_string()).is_err());
    }
}

#[test]
fn stage1d_streaming_bulk_catalog_matches_canonical_bytes_and_digest() {
    let mut catalog = Catalog::read(include_str!(
        "../../../../../tests/fixtures/expected-match-ir.json"
    ))
    .unwrap();
    for count in [catalog.definitions.len(), 2, 0] {
        catalog.definitions.truncate(count);
        let expected = canonical(&catalog).unwrap();
        let mut bytes = Vec::new();
        write_catalog_canonical(&catalog, &mut bytes).unwrap();
        assert_eq!(bytes, expected.as_bytes());
        let validated = ValidatedCatalog::new(catalog.clone()).unwrap();
        assert_eq!(validated.digest(), sha256(&bytes));
        assert!(Arc::ptr_eq(
            &validated.shared_catalog(),
            &validated.clone().shared_catalog()
        ));
    }
}

#[test]
fn provenance_sidecar_detaches_source_text_and_rejects_tampering() {
    let full = Catalog::read(include_str!(
        "../../../../../tests/fixtures/expected-match-ir.json"
    ))
    .unwrap();
    let mut detached = full.clone();
    let sidecar = BulkProvenance::detach(&mut detached);
    let (mut catalog_bytes, mut sidecar_bytes) = (Vec::new(), Vec::new());
    write_detached_catalog_canonical(&full, &mut catalog_bytes).unwrap();
    write_provenance_canonical(&full, &mut sidecar_bytes).unwrap();
    assert_eq!(catalog_bytes, canonical(&detached).unwrap().as_bytes());
    assert_eq!(sidecar_bytes, canonical(&sidecar).unwrap().as_bytes());
    assert!(ValidatedCatalog::detached(detached.clone()).is_ok());
    assert!(ValidatedCatalog::detached(full.clone()).is_err());
    assert!(ValidatedCatalog::new(detached.clone()).is_err());
    let mut attached = detached.clone();
    sidecar.clone().attach(&mut attached).unwrap();
    assert_eq!(attached, full);
    let mut tampered = sidecar;
    tampered.definitions[0].source_json =
        tampered.definitions[0]
            .source_json
            .replacen("\"name\":\"", "\"name\":\"X", 1);
    let mut attached = detached;
    tampered.attach(&mut attached).unwrap();
    assert!(attached.validate().is_err());
}

/// CR 201.4a-f: each printed face is its own name, with that face's own
/// characteristics; a refusal says why.
#[test]
fn a_card_name_is_found_by_part_and_refused_by_its_own_face() {
    use mtg_contracts::{card_names::*, kir::CardTypeName};
    let card = |name: &str, line: &str| serde_json::json!({"name": name, "type_line": line});
    let one = |name, line| {
        let mut card = card(name, line);
        card["oracle_id"] = name.into();
        card
    };
    let both = serde_json::json!({"oracle_id": "both", "card_faces": [
        card("Sejiri Shelter", "Instant"), card("Sejiri Glacier", "Land")]});
    let names = CardNames::new(
        [
            one("Command Tower", "Land"),
            one("Lim-Dûl's Vault", "Instant"),
            one("Tower Above", "Sorcery"),
            one("Aether Vial", "Artifact"),
            one("Vault Tower", "Token Creature — Wall"),
            one("Forest", "Basic Land — Forest"),
            both,
        ]
        .iter()
        .flat_map(CardNameRow::from_source)
        .collect(),
    );
    let nonland = CardNameFilter {
        without: vec![CardTypeName::Land],
        ..Default::default()
    };
    let find = |text: &str, filter: &CardNameFilter| {
        let found = names.search(text, filter, 9);
        let mut said: Vec<_> = found.names.into_iter().map(|name| name.name).collect();
        said.extend(found.misfit);
        said.join(", ")
    };
    let any = CardNameFilter::default();
    let nonbasic = CardNameFilter {
        card_type: Some(CardTypeName::Land),
        not_basic_land: true,
        ..Default::default()
    };
    for (text, filter, want) in [
        ("tower", &any, "Tower Above, Command Tower"),
        ("Æther", &any, "Aether Vial"),
        ("lim dul", &any, "Lim-Dûl's Vault"),
        ("sejiri", &nonland, "Sejiri Shelter"),
        ("command", &nonland, "Command Tower is a land"),
        ("forest", &nonbasic, "Forest is a basic land"),
        ("tower a", &nonbasic, "Tower Above isn’t a land"),
        ("'", &any, ""),
    ] {
        assert_eq!(find(text, filter), want, "{text}");
    }
}
