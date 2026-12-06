//! CR 701.38a-b: votes from frozen source, and the printed neighbours that
//! reject by name.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tests::{EditedSource, compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::{Instruction, kir};
use serde_json::json;

const TYRANTS_CHOICE: &str =
    include_str!("../../../../tests/fixtures/cards/ee7d2c2f-e32f-4be6-82ac-ff1e32055376.json");
const ORCHARD_ELEMENTAL: &str =
    include_str!("../../../../tests/fixtures/cards/189b7c2b-81df-41c3-94ae-6b32dbd48cec.json");

/// `raw`'s one ability's sentences, changed, with the line re-hashed.
fn changed(raw: &str, change: impl FnOnce(&mut Vec<serde_json::Value>)) -> EditedSource {
    edit_source(raw, |row| {
        let result = &mut row["faces"][0]["result"];
        let effects = result["abilities"][0]["effects"].as_array_mut().unwrap();
        change(effects);
        result["lines"][0]["ability"] = result["abilities"][0].clone();
    })
}

fn tyrant(change: impl FnOnce(&mut Vec<serde_json::Value>)) -> EditedSource {
    changed(TYRANTS_CHOICE, change)
}

/// `edited` with its one line printed as `text`.
fn printed(edited: EditedSource, text: &str) -> EditedSource {
    edit_source(&edited, |row| {
        row["source"]["oracle_text"] = json!(text);
        row["faces"][0]["result"]["lines"][0]["text"] = json!(text);
    })
}

fn reason(raw: &EditedSource) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => reason,
        CompileResult::Lowered { .. } => panic!("changed vote source lowered"),
    }
}

/// CR 701.38a: "gets more votes" is at least one vote more than the other
/// word; "gets more votes or the vote is tied" is at least as many.
#[test]
fn vote_results_compare_the_two_tallies() {
    let CompileResult::Lowered { definition } =
        compile(CURRENT, &edit_source(TYRANTS_CHOICE, |_| {}))
    else {
        panic!("Tyrant's Choice lowers");
    };
    let [Instruction::Kernel { node, .. }] =
        definition.spell.as_ref().unwrap().instructions.as_slice()
    else {
        panic!("one instruction");
    };
    let kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::Vote { starting },
        domain: kir::ChoiceDomain::Words { words },
        body,
    } = node
    else {
        panic!("a vote: {node:?}");
    };
    assert!(starting.is_you());
    assert_eq!(words, &["death", "torture"]);
    let kir::Node::Seq(results) = body.as_ref() else {
        panic!("two results: {body:?}");
    };
    let tally = |word| kir::Amount::Votes { var: *var, word };
    let conditions: Vec<_> = results
        .iter()
        .map(|result| match result {
            kir::Node::If {
                condition,
                otherwise: None,
                ..
            } => condition.clone(),
            other => panic!("a result: {other:?}"),
        })
        .collect();
    assert_eq!(
        conditions,
        [
            kir::Cond::Compare {
                left: tally(0),
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::Sum {
                    terms: vec![tally(1), kir::Amount::fixed(1)],
                },
            },
            kir::Cond::Compare {
                left: tally(1),
                cmp: kir::Cmp::AtLeast,
                right: tally(0),
            },
        ]
    );
}

/// Secret, repeated, extra and delegated votes, votes over objects or
/// players, more than two words, a "most" result, another reader and a vote
/// nothing reads reject by name.
#[test]
fn vote_neighbours_reject_by_name() {
    let vote = |change: fn(&mut serde_json::Value)| {
        tyrant(move |effects| change(&mut effects[0]["steps"][0]))
    };
    let cases = [
        (vote(|v| v["secret"] = json!(true)), "secret"),
        (
            vote(|v| v["forEachVote"] = json!({"choice": "death"})),
            "for_each_vote",
        ),
        (
            vote(|v| v["decidedBy"] = json!({"player": "you"})),
            "decided_by",
        ),
        (vote(|v| v["optional"] = json!(true)), "shape"),
        (
            vote(|v| {
                v["choices"] = json!({"choices": "objects", "filter": {"types": ["creature"]}})
            }),
            "object_votes",
        ),
        (
            vote(|v| v["choices"] = json!({"choices": "players"})),
            "player_votes",
        ),
        (
            vote(|v| v["choices"]["names"] = json!(["death", "torture", "exile"])),
            "word_count",
        ),
        (
            vote(|v| v["choices"]["names"] = json!(["death", "death"])),
            "words",
        ),
        (
            tyrant(|effects| effects[1]["condition"]["result"] = json!("most")),
            "result:most",
        ),
        (
            tyrant(|effects| effects[1]["condition"]["choice"] = json!("exile")),
            "unknown_word",
        ),
        (
            printed(
                tyrant(|effects| effects.truncate(1)),
                "Will of the council — Starting with you, each player votes for death or torture.",
            ),
            "unread",
        ),
    ];
    let wrong: Vec<_> = cases
        .into_iter()
        .map(|(raw, detail)| (detail, reason(&raw)))
        .filter(|(detail, reason)| !reason.ends_with(&format!("vote:{detail}")))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// CR 701.38b: a tally read outside a vote is unbound.
#[test]
fn a_vote_count_outside_a_vote_is_unbound() {
    let raw = printed(
        changed(ORCHARD_ELEMENTAL, |effects| {
            effects.remove(0);
        }),
        "Council's dilemma — When this creature enters, put two +1/+1 counters on this \
         creature for each sprout vote. You gain 3 life for each harvest vote.",
    );
    let reason = reason(&raw);
    assert!(reason.contains("vote-count:unbound"), "{reason}");
}
