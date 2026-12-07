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
fn synthetic_cast_color_uses_spell_characteristics() {
    let filter: ast::ObjectFilter =
        serde_json::from_str(r#"{"cls":"spell","colors":["blue"]}"#).unwrap();
    let predicate = lower_cast_filter(&filter).unwrap();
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

/// CR 105.2b: "multicolored" is the shared two-of-five-colours predicate;
/// its negation and "monocolored" stay refused.
#[test]
fn cast_multicolored_reads_two_frozen_colours() {
    let read = |json: &str| {
        let filter: ast::ObjectFilter = serde_json::from_str(json).unwrap();
        lower_cast_filter(&filter)
    };
    let printed = read(r#"{"multicolored":true,"cls":"spell"}"#).unwrap();
    let card: ast::ObjectFilter = serde_json::from_str(r#"{"multicolored":true}"#).unwrap();
    assert_eq!(printed, lower_card_filter(&card).unwrap());
    let [Atom::AnyOf { alternatives }] = &printed.0[..] else {
        panic!("{printed:?}");
    };
    assert_eq!(alternatives.len(), 10);
    let negated = read(r#"{"multicolored":false,"cls":"spell"}"#).unwrap_err();
    assert_eq!(negated.reason, "operand:filter:multicolored:false");
    let mono = read(r#"{"monocolored":true,"cls":"spell"}"#).unwrap_err();
    assert_eq!(mono.reason, "trigger:cast:what");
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
