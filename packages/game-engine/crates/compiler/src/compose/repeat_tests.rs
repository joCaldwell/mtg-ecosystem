use super::tests::{card_fixture as fx, changed, lowered_fixture as lowered};
use mtg_contracts::{Instruction, kir};
use serde_json::json;

#[test]
fn a_printed_count_caps_the_repeats() {
    let twice = changed(fx!("5bc66b18-22ac-4138-b527-fa711116e298"), |r| {
        r["faces"][0]["result"]["abilities"][1]["effects"][2]["steps"][0]["times"] =
            json!({"amount": "fixed", "value": 2});
    });
    let def = lowered(&twice);
    let [
        Instruction::Kernel {
            node: kir::Node::Repeat { more, .. },
            ..
        },
    ] = def.activated[0].program.instructions.as_slice()
    else {
        panic!("expected Repeat")
    };
    assert_eq!(more, &Some(kir::Amount::Fixed { value: 2.into() }));
}
