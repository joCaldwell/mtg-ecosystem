//! CR 608.2c: "repeat this process" from frozen source, and the printed
//! neighbours that reject by name.
use super::tests::{EditedSource, compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::kir;
use serde_json::json;

const ZIMONE_AND_DINA: &str =
    include_str!("../../../../tests/fixtures/cards/5bc66b18-22ac-4138-b527-fa711116e298.json");

/// Re-hash a changed archive row's ability `ability`, keeping each line's
/// AST equal to the aggregate.
fn changed(raw: &str, ability: usize, change: impl FnOnce(&mut serde_json::Value)) -> EditedSource {
    edit_source(raw, |row| {
        let result = &mut row["faces"][0]["result"];
        change(&mut result["abilities"][ability]["effects"]);
        result["lines"][ability]["ability"] = result["abilities"][ability].clone();
    })
}

fn zimone(change: impl FnOnce(&mut serde_json::Value)) -> EditedSource {
    changed(ZIMONE_AND_DINA, 1, |effects| change(&mut effects[2]))
}

/// CR 608.2c: "repeat this process N times" caps the repeats at N; the
/// condition is the same board read.
#[test]
fn a_printed_count_caps_the_repeats() {
    let twice = zimone(|repeat| {
        repeat["steps"][0]["times"] = json!({"amount": "fixed", "value": 2});
    });
    let CompileResult::Lowered { definition } = compile(CURRENT, &twice) else {
        panic!("a printed count lowers");
    };
    let [mtg_contracts::Instruction::Kernel { node, .. }] =
        definition.activated[0].program.instructions.as_slice()
    else {
        panic!("one instruction");
    };
    let kir::Node::Repeat { more, .. } = node else {
        panic!("a repeat: {node:?}");
    };
    assert_eq!(more, &Some(kir::Amount::Fixed { value: 2.into() }));
}
