//! CR 103.6a: the begin-on-battlefield static lowers into
//! `Definition::opening_hand_action`, and its printed neighbours refuse by
//! name.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tests::{EditedSource, compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::{Definition, OpeningHandAction};

macro_rules! card {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// The eight Leylines in the pinned cut that lower whole.
const LEYLINES: [&str; 8] = [
    card!("4f597675-0f6d-438c-990c-337171927a5e"),
    card!("971f7b30-0088-4e12-bc1a-262acc7f5f90"),
    card!("9dc65ffe-17fc-4280-b4bd-78073ac7e12b"),
    card!("1197a595-3afc-4f18-b868-bbb096771922"),
    card!("997478aa-b790-4269-a626-abf0cb30fea0"),
    card!("bb87ec08-bb1b-43d8-8809-92904cbba685"),
    card!("2608df54-dfbe-417d-aef5-49afbdfb03da"),
    card!("cbf2b19e-32a3-489f-9979-ba2748c52845"),
];
const YOKED_OX: &str = card!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");

fn lowered(raw: &EditedSource) -> Definition {
    match compile(CURRENT, raw) {
        CompileResult::Lowered { definition } => *definition,
        other => panic!("expected a lowering, got {other:?}"),
    }
}

#[test]
fn the_leylines_lower_their_begin_action() {
    for raw in LEYLINES {
        let definition = lowered(&edit_source(raw, |_| {}));
        assert_eq!(
            definition.opening_hand_action,
            Some(OpeningHandAction::BeginOnBattlefield),
            "{}",
            definition.name
        );
    }
    // Negative neighbour: a card without the static has no action.
    assert_eq!(
        lowered(&edit_source(YOKED_OX, |_| {})).opening_hand_action,
        None
    );
}
