//! Compiler unit tests: exact frozen rows and targeted shape/rejection cases.
use super::*;

mod account_reference_tests;
mod board_filter_tests;
mod operand_tests;

#[test]
fn bounded_token_types_preserve_single_type_bytes() {
    let mut source: ast::TokenSpecSpecifiedTokenSpec = serde_json::from_value(serde_json::json!({
        "types":["artifact","creature"], "supertypes":[], "subtypes":["Latticekin"],
        "colors":[], "keywords":[], "power":{"amount":"fixed","value":3},
        "toughness":{"amount":"fixed","value":7}
    }))
    .unwrap();
    let token = lower_creature_token(&source).unwrap();
    assert!(token.characteristics().has_type(CardKind::Artifact));
    source.types.reverse();
    assert_eq!(lower_creature_token(&source).unwrap(), token);
    source.types.pop();
    let single = lower_creature_token(&source).unwrap();
    let bytes = serde_json::to_value(&single).unwrap();
    assert!(bytes.get("additional_types").is_none());
    assert_eq!(
        serde_json::from_value::<CreatureToken>(bytes).unwrap(),
        single
    );
    assert!(!single.characteristics().has_type(CardKind::Artifact));
    source.types.push("land".into());
    assert!(lower_creature_token(&source).is_err());
}

pub(super) fn changed_source(raw: &str, change: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut r: serde_json::Value = serde_json::from_str(raw).unwrap();
    change(&mut r);
    r["sourceSha256"] = sha256(canonical(&r["source"]).unwrap().as_bytes()).into();
    let abilities = serde_json::json!([r["faces"][0]["result"]["abilities"]]);
    r["astSha256"] = sha256(canonical(&abilities).unwrap().as_bytes()).into();
    canonical(&r).unwrap()
}

#[test]
fn single_record_compile_requires_the_current_cut() {
    macro_rules! fixture {
        ($path:literal) => {
            include_str!(concat!("../../../../tests/fixtures/", $path))
        };
    }

    for manifest in [
        fixtures::MANIFEST,
        fixture!(
            "archive-manifest-r6-candidate-6a4226a5e7c5ed8d0044770ac4ededc8c2e5586217b80e53b454dd4a9f952b37.json"
        ),
        fixture!(
            "archive-manifest-r6-candidate-1732e894984e0574d8ae100411c9f01fc22aca12baaa46cd64bc43d7fab7b4af.json"
        ),
        // Superseded headers of the current cut.
        fixture!(
            "archive-manifest-r7-candidate-0afa21ef4e5f422c8594140c27e7c87e4c0680a3301594a47ac285e9c5f90322.json"
        ),
        fixture!(
            "archive-manifest-r7-candidate-33f7fe92d707c0e03fa5106b6db110bcedfd3446cd7bcb4e3e26944bee90d453.json"
        ),
        fixture!(
            "archive-manifest-r7-candidate-27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8.json"
        ),
    ] {
        assert!(matches!(
            compile(manifest, "not a record"),
            CompileResult::Invalid { path, .. } if path == "manifest"
        ));
    }

    let r7 = fixture!(
        "archive-manifest-r7-candidate-1e77a2cb5ce30388f5497b3c179642728ef0c75a2e6baaf48ee83b99686b9e42.json"
    );
    // Thopter Spy Network, from the newest registered R7 header.
    let raw = fixture!(
        "phase1-r7/1e77a2cb5ce30388f5497b3c179642728ef0c75a2e6baaf48ee83b99686b9e42/49be65fd-3755-410d-b0dc-2e5861ea2552.json"
    );
    let current = compile(r7, raw);
    assert!(matches!(current, CompileResult::Lowered { .. }));
    assert_eq!(current, compile_frozen_witness(r7, raw));
}

#[test]
fn rejects_hash_version_unknown_field_and_incomplete_face() {
    let raw = include_str!("../../../../tests/fixtures/phase1-r5/unsummon.json");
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
            compile_frozen_witness(fixtures::MANIFEST, &bad),
            CompileResult::Lowered { .. }
        ));
    }
    let bad = fixtures::MANIFEST.replace("\"schemaVersion\":4", "\"schemaVersion\":3");
    assert!(matches!(
        compile_frozen_witness(&bad, raw),
        CompileResult::Invalid { .. }
    ));
}

#[test]
fn synthetic_cast_color_uses_spell_characteristics() {
    let filter: ast::ObjectFilter =
        serde_json::from_str(r#"{"cls":"spell","colors":["blue"]}"#).unwrap();
    let predicate =
        lower_type_predicate(&filter, Some(ast::ObjectFilterCls::Spell), true, 0).unwrap();
    let mut spell: Characteristics = serde_json::from_value(serde_json::json!({
        "kind":"instant", "subtypes":[], "basic":false, "legendary":false,
        "mana_cost":{"generic":"0","colored":[]}, "colors":["R"], "color_identity":["R","U"],
        "power":null, "toughness":null
    }))
    .unwrap();
    assert_eq!(predicate, Pred(vec![Atom::Color { color: Color::U }]));
    assert!(!spell.colors.contains(&Color::U));
    spell.colors.push(Color::U);
    assert!(spell.colors.contains(&Color::U));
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
    let directory = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/phase1-r5"
    );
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
