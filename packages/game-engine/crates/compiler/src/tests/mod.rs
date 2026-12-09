//! Compiler unit tests: exact frozen rows and targeted shape/rejection cases.
use super::*;

mod account_reference_tests;
mod board_filter_tests;
mod operand_tests;

pub(crate) const CURRENT: &str = crate::fixtures::CURRENT_HEADER;
pub(crate) const SUPERSEDED: &str = include_str!("superseded-header.json");

#[test]
fn single_record_compile_requires_the_current_cut() {
    macro_rules! fixture {
        ($path:literal) => {
            include_str!(concat!("../../../../tests/fixtures/", $path))
        };
    }

    assert!(matches!(
        compile(SUPERSEDED, "not a record"),
        CompileResult::Invalid { path, .. } if path == "manifest"
    ));

    // Thopter Spy Network, from the newest registered R7 header.
    let raw = fixture!("cards/49be65fd-3755-410d-b0dc-2e5861ea2552.json");
    let current = compile(CURRENT, raw);
    assert!(matches!(current, CompileResult::Lowered { .. }));
    assert_eq!(current, compile_frozen_witness(CURRENT, raw));

    let witness = fixture!("cards/416c70ab-f136-43e0-b5d5-9af8d4211c01.json");
    assert!(matches!(
        compile(CURRENT, witness),
        CompileResult::Invalid { path, .. } if path == "record"
    ));
    assert!(matches!(
        compile_frozen_witness(CURRENT, witness),
        CompileResult::Lowered { .. }
    ));
}

#[test]
fn rejects_hash_version_unknown_field_and_incomplete_face() {
    let raw =
        include_str!("../../../../tests/fixtures/cards/837182db-1bf3-4a2c-bd01-1af9d9873561.json");
    for bad in [
        raw.replace("\"status\":\"parsed\"", "\"status\":\"unsupported\""),
        raw.replacen(
            "\"sourceIndex\":",
            "\"extraSemanticField\":true,\"sourceIndex\":",
            1,
        ),
        raw.replace("Return target creature", "Destroy target creature"),
        raw.replace("\"sourceFaceIndex\":0", "\"sourceFaceIndex\":1"),
    ] {
        assert!(!matches!(
            compile(CURRENT, &bad),
            CompileResult::Lowered { .. }
        ));
    }
    let bad = CURRENT.replace("\"schemaVersion\":5", "\"schemaVersion\":3");
    assert!(matches!(compile(&bad, raw), CompileResult::Invalid { .. }));
}

#[test]
fn cast_predicates_audit_every_alternative() {
    let filter: ast::ObjectFilter =
        serde_json::from_str(r#"{"cls":"spell","anyOf":[{"types":["artifact"]},{"kicked":true}]}"#)
            .unwrap();
    let rejected = lower_cast_filter(&filter).unwrap_err();
    assert_eq!(rejected.path, "abilities.trigger");
    assert_eq!(rejected.reason, "trigger:cast:what");
}

/// Every typed ability block encodes back to the archived JSON it decoded
/// from, so a typed field handed to an operand decoder reads the archived
/// spelling exactly.
fn typed_blocks_round_trip(row: &serde_json::Value) -> usize {
    let mut checked = 0;
    for face in row["faces"].as_array().into_iter().flatten() {
        let abilities = &face["result"]["abilities"];
        if abilities.is_null() || crate::operands::null_field(abilities, "abilities").is_some() {
            continue;
        }
        let Ok(blocks) = serde_json::from_value::<Vec<ast::Ability>>(abilities.clone()) else {
            continue;
        };
        assert!(
            serde_json::to_value(&blocks).unwrap() == *abilities,
            "{} does not round-trip",
            row["oracleIdentity"]
        );
        checked += 1;
    }
    checked
}

#[test]
fn frozen_typed_blocks_encode_to_their_archived_json() {
    let directory = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/cards");
    let mut checked = 0;
    for entry in std::fs::read_dir(directory).unwrap() {
        let row: serde_json::Value =
            serde_json::from_slice(&std::fs::read(entry.unwrap().path()).unwrap()).unwrap();
        checked += typed_blocks_round_trip(&row);
    }
    assert!(checked > 800, "{checked}");
}

/// The same identity over a whole archive (`MTG_ROUND_TRIP_ARCHIVE`).
#[test]
#[ignore = "reads a full archive"]
fn archive_typed_blocks_encode_to_their_archived_json() {
    let path = std::env::var("MTG_ROUND_TRIP_ARCHIVE").unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    let checked: usize = text
        .lines()
        .map(|line| typed_blocks_round_trip(&serde_json::from_str(line).unwrap()))
        .sum();
    eprintln!("round-trip faces {checked}");
}
