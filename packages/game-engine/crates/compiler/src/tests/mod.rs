use super::*;

mod account_reference_tests;
mod board_filter_tests;
mod operand_tests;

pub(crate) const CURRENT: &str = crate::fixtures::CURRENT_HEADER;
pub(crate) const SUPERSEDED: &str = include_str!("superseded-header.json");

#[test]
fn single_record_cut_integrity_and_cast_filter_audit() {
    assert!(
        matches!(compile(SUPERSEDED, "bad"), CompileResult::Invalid { path, .. } if path == "manifest")
    );
    let raw =
        include_str!("../../../../tests/fixtures/cards/837182db-1bf3-4a2c-bd01-1af9d9873561.json");
    let cur = compile(CURRENT, raw);
    assert!(
        matches!(cur, CompileResult::Lowered { .. }) && cur == compile_frozen_witness(CURRENT, raw)
    );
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
            compile(CURRENT, &raw.replacen(a, b, 1)),
            CompileResult::Lowered { .. }
        ));
    }
    // Admission must check the mana ability's computed amount even when
    // the definition's shape is valid.
    let nardole =
        include_str!("../../../../tests/fixtures/cards/81c515b7-9174-4b34-ad07-4144e3dbaaac.json");
    assert!(matches!(
        compile(CURRENT, nardole),
        CompileResult::Unsupported { .. }
    ));
    let bad_hdr = CURRENT.replace("\"schemaVersion\":5", "\"schemaVersion\":3");
    assert!(matches!(
        compile(&bad_hdr, raw),
        CompileResult::Invalid { .. }
    ));

    let witness = include_str!(
        "../../../../tests/fixtures/witness-only/cards/416c70ab-f136-43e0-b5d5-9af8d4211c01.json"
    );
    assert!(matches!(
        compile(CURRENT, witness),
        CompileResult::Invalid { path, .. } if path == "record"
    ));
    assert!(matches!(
        compile_frozen_witness(CURRENT, witness),
        CompileResult::Lowered { .. }
    ));

    let flt: ast::ObjectFilter =
        serde_json::from_str(r#"{"cls":"spell","anyOf":[{"types":["artifact"]},{"kicked":true}]}"#)
            .unwrap();
    let f = lower_cast_filter(&flt).unwrap_err();
    assert!((f.path.as_str(), f.reason.as_str()) == ("abilities.trigger", "trigger:cast:what"));
}

fn typed_blocks_round_trip(row: &serde_json::Value) -> usize {
    let mut checked = 0;
    for face in row["faces"].as_array().into_iter().flatten() {
        let abs = &face["result"]["abilities"];
        if abs.is_null() || crate::operands::null_field(abs, "abilities").is_some() {
            continue;
        }
        if let Ok(blocks) = serde_json::from_value::<Vec<ast::Ability>>(abs.clone()) {
            assert!(
                serde_json::to_value(&blocks).unwrap() == *abs,
                "{}",
                row["oracleIdentity"]
            );
            checked += 1;
        }
    }
    checked
}

#[test]
fn frozen_typed_blocks_encode_to_their_archived_json() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/cards");
    let n: usize = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let b = std::fs::read(e.unwrap().path()).unwrap();
            typed_blocks_round_trip(&serde_json::from_slice(&b).unwrap())
        })
        .sum();
    assert!(n > 800, "{n} archived faces");
}

#[test]
#[ignore = "reads a full archive"]
fn archive_typed_blocks_encode_to_their_archived_json() {
    let text = std::fs::read_to_string(std::env::var("MTG_ROUND_TRIP_ARCHIVE").unwrap()).unwrap();
    let n: usize = text
        .lines()
        .map(|l| typed_blocks_round_trip(&serde_json::from_str(l).unwrap()))
        .sum();
    eprintln!("round-trip faces {n}");
}
