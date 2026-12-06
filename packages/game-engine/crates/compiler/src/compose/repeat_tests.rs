//! CR 608.2c: "repeat this process" from frozen source, and the printed
//! neighbours that reject by name.
use super::tests::{EditedSource, compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::kir;
use serde_json::json;

const PRIMAL_SURGE: &str =
    include_str!("../../../../tests/fixtures/cards/44b12ccc-81cb-4ec1-891e-4bf706e53aa4.json");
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

fn reason(raw: &EditedSource) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => reason,
        CompileResult::Lowered { .. } => panic!("changed repeat source lowered"),
    }
}

/// The repeat sentence of Primal Surge's spell and of Zimone and Dina's
/// activated ability, as printed.
fn surge(change: impl FnOnce(&mut serde_json::Value)) -> EditedSource {
    changed(PRIMAL_SURGE, 0, |effects| change(&mut effects[2]))
}

fn zimone(change: impl FnOnce(&mut serde_json::Value)) -> EditedSource {
    changed(ZIMONE_AND_DINA, 1, |effects| change(&mut effects[2]))
}

fn uncapped(repeat: &mut serde_json::Value) {
    repeat["steps"][0].as_object_mut().unwrap().remove("times");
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

/// "You may repeat this process any number of times" and a repeat for each
/// object are other constructs; an uncapped repeat that is not proved to
/// shrink a library each pass, and a read of what was not offered, reject.
#[test]
fn repeat_neighbours_reject_by_name() {
    let board = json!({"condition": "control-count", "who": {"player": "you"},
        "of": {"types": ["land"]},
        "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 8}}});
    let unbounded = |block: u32| {
        format!("kir unsupported kernel operation: repeat:unbounded at source block {block}")
    };
    for (raw, expected) in [
        (
            surge(|repeat| repeat["steps"][0]["times"] = json!("any-number")),
            "repeat:chosen".to_owned(),
        ),
        (
            surge(|repeat| repeat["steps"][0]["optional"] = json!(true)),
            "repeat:chosen".to_owned(),
        ),
        (
            surge(|repeat| repeat["steps"][0]["forEach"] = json!({"types": ["creature"]})),
            "repeat:for_each".to_owned(),
        ),
        // CR 104.4b: a board condition never proves the loop ends.
        (
            surge(|repeat| repeat["condition"] = board.clone()),
            unbounded(0),
        ),
        (
            surge(|repeat| {
                let sentence = repeat.as_object_mut().unwrap();
                sentence.remove("condition");
                sentence.remove("conditionKind");
            }),
            unbounded(0),
        ),
        (zimone(uncapped), unbounded(1)),
        // CR 118.12: a failed "if it's a permanent card" offered nothing,
        // which "if you don't" would read as declined.
        (
            surge(|repeat| repeat["condition"] = json!({"condition": "you-dont"})),
            "account:decision:unlinked".to_owned(),
        ),
    ] {
        assert_eq!(reason(&raw), expected);
    }
}
