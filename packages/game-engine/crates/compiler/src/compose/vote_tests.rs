//! CR 701.38a-b: votes from frozen source, and the printed neighbours that
//! reject by name.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tests::{compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::{Instruction, kir};

const TYRANTS_CHOICE: &str =
    include_str!("../../../../tests/fixtures/cards/ee7d2c2f-e32f-4be6-82ac-ff1e32055376.json");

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
