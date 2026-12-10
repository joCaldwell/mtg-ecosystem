use super::tests::{card_fixture as fx, lowered_fixture as lowered};
use mtg_contracts::{Instruction, kir};

#[test]
fn vote_results_compare_the_two_tallies() {
    let def = lowered(fx!("ee7d2c2f-e32f-4be6-82ac-ff1e32055376"));
    let [
        Instruction::Kernel {
            node:
                kir::Node::Choose {
                    var,
                    chooser: kir::ChoiceBy::Vote { starting },
                    domain: kir::ChoiceDomain::Words { words },
                    body,
                },
            ..
        },
    ] = def.spell.as_ref().unwrap().instructions.as_slice()
    else {
        panic!("expected vote Choose")
    };
    assert!(starting.is_you() && words == &["death", "torture"]);
    let kir::Node::Seq(results) = body.as_ref() else {
        panic!("Seq")
    };
    let tally = |w| kir::Amount::Votes { var: *var, word: w };
    let conds: Vec<_> = results
        .iter()
        .map(|r| match r {
            kir::Node::If {
                condition,
                otherwise: None,
                ..
            } => condition.clone(),
            x => panic!("{x:?}"),
        })
        .collect();
    assert_eq!(
        conds,
        [
            kir::Cond::Compare {
                left: tally(0),
                cmp: kir::Cmp::AtLeast,
                right: kir::Amount::Sum {
                    terms: vec![tally(1), kir::Amount::fixed(1)]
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
