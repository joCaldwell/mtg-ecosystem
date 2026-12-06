//! probe
macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}
const CONTACT_OTHER_PLANE: &str = record!("a352cc67-eae8-4fa5-abba-507821c4cf47");
const ANCIENT_COPPER_DRAGON: &str = record!("48daee9d-ddaf-410f-8c3a-12fa1064ab56");
const LAST_ONE_STANDING: &str = record!("b01465ea-cab9-4a59-81a6-8db4648b89f4");

#[test]
fn probe() {
    for raw in [CONTACT_OTHER_PLANE, ANCIENT_COPPER_DRAGON, LAST_ONE_STANDING] {
        let r = mtg_witness::compile_pinned(raw);
        match r {
            mtg_compiler::CompileResult::Lowered { definition } => eprintln!("OK {} {:?}\n{}", definition.name, definition.capabilities, serde_json::to_string(&definition).unwrap().chars().take(1500).collect::<String>()),
            other => eprintln!("FAIL {other:?}"),
        }
    }
}
