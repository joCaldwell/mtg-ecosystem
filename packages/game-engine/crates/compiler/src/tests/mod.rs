use super::*;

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

    let flt = ast::decode_object_filter_str(
        r#"{"cls":"spell","anyOf":[{"types":["artifact"]},{"kicked":true}]}"#,
    )
    .unwrap();
    let f = lower_cast_filter(&flt).unwrap_err();
    assert!((f.path.as_str(), f.reason.as_str()) == ("abilities.trigger", "trigger:cast:what"));
}
