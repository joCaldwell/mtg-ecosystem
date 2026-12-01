//! CR 120.4, 500.7, 506.1, 601.2c/i, 603.4 and 714.2: history uses
//! the settled appearance, selected time window and exact invocation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const BLITZBALL: &str = record!("75719f87-ce1a-40d6-ac5a-5ebf0c936c84");
const DRAGSTER: &str = record!("6aa96a6e-9a88-4662-aa26-b4c16c0ef650");
const RETURN_TO_DUST: &str = record!("3029df1d-d02a-4fed-8ab4-000a2096f823");
const DESECRATE_REALITY: &str = record!("c9cd57f6-1f69-4ea1-9672-ca944759c7e8");
const MONDRONEN_SHAMAN: &str = record!("f94cb722-7e46-4569-b474-9654ecf7ec14");
const ELDEST_REBORN: &str = record!("44ed4c0c-a012-4895-a547-b04150553bba");

#[test]
fn frozen_history_operands_are_checked_in_complete_card_context() {
    for (name, raw) in [
        ("Blitzball", BLITZBALL),
        ("Daredevil Dragster", DRAGSTER),
        ("Return to Dust", RETURN_TO_DUST),
        ("Desecrate Reality", DESECRATE_REALITY),
        ("Mondronen Shaman", MONDRONEN_SHAMAN),
        ("The Eldest Reborn", ELDEST_REBORN),
    ] {
        match mtg_witness::compile_pinned(raw) {
            CompileResult::Lowered { definition } => {
                definition.validate().unwrap();
                eprintln!("{name}: lowers");
            }
            CompileResult::Unsupported { path, reason } => {
                eprintln!("{name}: {path}: {reason}");
            }
            invalid => panic!("{name}: {invalid:?}"),
        }
    }
}
