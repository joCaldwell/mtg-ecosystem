//! CR 103.6a-b: the begin-on-battlefield and reveal statics lower into
//! `Definition::opening_hand_action`, and their printed neighbours refuse by
//! name.
//! Pinned CR: https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tests::{EditedSource, compile, edit_source};
use crate::CompileResult;
use crate::tests::CURRENT;
use mtg_contracts::kir::{Context, DelayedEvent, Node, PlayerExpr};
use mtg_contracts::{BeginningStep, Definition, Instruction, OpeningHandAction};
use serde_json::json;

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
const VITALITY: &str = card!("cbf2b19e-32a3-489f-9979-ba2748c52845");
const YOKED_OX: &str = card!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const FORGE: &str = card!("0aedf049-db6b-420e-80e7-591ed38d4fba");
const TANGLE: &str = card!("2a521811-7106-4531-b69c-631e207b8988");
const SPHINX: &str = card!("d1108bd1-87b2-4795-9690-54ff4504e04f");

fn lowered(raw: &EditedSource) -> Definition {
    match compile(CURRENT, raw) {
        CompileResult::Lowered { definition } => *definition,
        other => panic!("expected a lowering, got {other:?}"),
    }
}

fn reason(raw: &EditedSource) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => reason,
        CompileResult::Lowered { .. } => panic!("changed opening-hand source lowered"),
    }
}

/// Leyline of Vitality with its line `index` replaced by `ability`, printed
/// as `text`.
fn vitality_line(index: usize, text: &str, ability: serde_json::Value) -> EditedSource {
    edit_source(VITALITY, |row| {
        let result = &mut row["faces"][0]["result"];
        result["abilities"][index] = ability.clone();
        result["lines"][index]["ability"] = ability;
        result["lines"][index]["text"] = json!(text);
        let lines: Vec<_> = result["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line["text"].as_str().unwrap().to_owned())
            .collect();
        row["source"]["oracle_text"] = json!(lines.join("\n"));
    })
}

/// Vitality's opening-hand line with `field` changed.
fn begin_with(field: &str, value: serde_json::Value) -> EditedSource {
    let mut ability: serde_json::Value = serde_json::from_str::<serde_json::Value>(VITALITY)
        .unwrap()["faces"][0]["result"]["abilities"][0]
        .clone();
    ability["effect"][field] = value;
    vitality_line(
        0,
        "If this card is in your opening hand, you may begin the game with it on the battlefield.",
        ability,
    )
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

/// Only the card itself, from its owner's opening hand (CR 103.6a): `~`
/// names the card as "this card" does; another player refuses by name.
#[test]
fn another_player_refuses_by_name() {
    assert_eq!(
        lowered(&begin_with("what", json!({"ref": "self"}))).opening_hand_action,
        Some(OpeningHandAction::BeginOnBattlefield)
    );
    assert_eq!(
        reason(&begin_with("who", json!({"player": "each-player"}))),
        "static:opening-hand:who"
    );
}

/// A card offers at most one opening-hand action.
#[test]
fn a_second_action_refuses_by_name() {
    let begin = serde_json::from_str::<serde_json::Value>(VITALITY).unwrap()["faces"][0]["result"]
        ["abilities"][0]
        .clone();
    assert_eq!(
        reason(&vitality_line(
            1,
            "If this card is in your opening hand, you may begin the game with it on the battlefield.",
            begin,
        )),
        "static:opening-hand:second-action"
    );
}

/// CR 614.12: an entry choice cannot be answered before the first turn.
#[test]
fn an_entry_choice_refuses_by_name() {
    let choose = json!({
        "kind": "static",
        "effect": {
            "static": "as-enters",
            "what": {"ref": "this", "noun": "enchantment"},
            "effects": [{"steps": [{
                "effect": "choose-value",
                "who": {"player": "you"},
                "category": "creature-type"
            }]}]
        }
    });
    assert_eq!(
        reason(&vitality_line(
            1,
            "As this enchantment enters, choose a creature type.",
            choose
        )),
        "static:opening-hand:entry-choice"
    );
}

/// The delayed event of a lowered reveal's one instruction.
fn reveal_event(raw: &str) -> DelayedEvent {
    let definition = lowered(&edit_source(raw, |_| {}));
    let Some(OpeningHandAction::Reveal { program }) = definition.opening_hand_action else {
        panic!("{} lowered no reveal", definition.name);
    };
    let [
        Instruction::Kernel {
            node: Node::Delayed { event, .. },
            ..
        },
    ] = program.instructions.as_slice()
    else {
        panic!("{} reveal is not one delayed trigger", definition.name);
    };
    event.clone()
}

/// CR 103.6b: each reveal creates its printed delayed trigger. "The first
/// upkeep" is the game's; "your first" upkeep or main phase is the
/// revealer's (the trigger's controller).
#[test]
fn the_reveal_cards_lower_their_delayed_trigger() {
    let you = PlayerExpr::you(Context::Triggered);
    assert_eq!(
        reveal_event(FORGE),
        DelayedEvent::step(BeginningStep::Upkeep, PlayerExpr::EachPlayer, false)
    );
    assert_eq!(
        reveal_event(TANGLE),
        DelayedEvent::step(BeginningStep::PrecombatMain, you.clone(), false)
    );
    assert_eq!(
        reveal_event(SPHINX),
        DelayedEvent::step(BeginningStep::Upkeep, you, false)
    );
}

/// Sphinx of Foresight's reveal line with `edit` applied to its ability.
fn sphinx_reveal(edit: impl Fn(&mut serde_json::Value)) -> EditedSource {
    edit_source(SPHINX, |row| {
        let result = &mut row["faces"][0]["result"];
        let index = result["abilities"]
            .as_array()
            .unwrap()
            .iter()
            .position(|ability| ability["effect"]["action"] == "reveal")
            .unwrap();
        edit(&mut result["abilities"][index]);
        edit(&mut result["lines"][index]["ability"]);
    })
}

/// Negative neighbours: another revealer, a sentence other than one
/// delayed trigger, and a first step other than upkeep or main phase.
#[test]
fn reveal_neighbours_refuse_by_name() {
    assert_eq!(
        reason(&sphinx_reveal(|ability| {
            ability["effect"]["who"] = json!({"player": "each-player"});
        })),
        "static:opening-hand:who"
    );
    assert_eq!(
        reason(&sphinx_reveal(|ability| {
            ability["effect"]["effects"][0]["steps"][0] =
                json!({"effect": "scry", "amount": {"amount": "fixed", "value": 3}});
        })),
        "static:opening-hand:reveal-effects"
    );
    assert_eq!(
        reason(&sphinx_reveal(|ability| {
            ability["effect"]["effects"][0]["steps"][0]["trigger"]["phase"] = json!("end-step");
        })),
        "verb:create-delayed-trigger:trigger"
    );
}

/// Negative neighbour: only an opening-hand reveal may name the game's first
/// turn. Carrier Pigeons' enters trigger with "the first upkeep" refuses.
#[test]
fn the_first_turn_refuses_outside_a_reveal() {
    const PIGEONS: &str = card!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40");
    let first = edit_source(PIGEONS, |row| {
        let result = &mut row["faces"][0]["result"];
        for path in ["/abilities/1", "/lines/1/ability"] {
            let ability = result.pointer_mut(path).unwrap();
            ability["effects"][0]["steps"][0]["trigger"]["turn"] = json!({"turn": "first"});
        }
    });
    assert_eq!(
        lowered(&edit_source(PIGEONS, |_| {})).opening_hand_action,
        None
    );
    assert_eq!(reason(&first), "account:relation:turn=first");
}
