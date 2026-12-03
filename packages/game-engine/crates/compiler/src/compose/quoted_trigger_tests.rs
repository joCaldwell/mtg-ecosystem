//! A quoted triggered ability the holder's own trigger cannot represent
//! rejects at its located code (CR 113.10a, 603.4, 603.7, 201.5a, 303.4):
//! the exact Infernal Scarring row lowers, and each neighbour edits only its
//! quoted ability.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::tests::{EditedSource, changed, composed};
use super::*;
use crate::tests::CURRENT;
use serde_json::json;

/// "Enchanted creature gets +2/+0 and has \"When this creature dies, draw
/// a card.\""
const INFERNAL_SCARRING: &str =
    include_str!("../../../../tests/fixtures/cards/3fc640dd-6292-4d36-82fb-bd366bc00bd3.json");

/// "All Sliver creatures have defender. All Slivers have \"When this
/// permanent enters, draw a card.\""
const DORMANT_SLIVER: &str =
    include_str!("../../../../tests/fixtures/cards/2bc3d5b2-076f-4e01-87be-28d7eb70a2db.json");

/// The static's block: line 1, after "Enchant creature".
const GRANT: usize = 1;

/// The row with its quoted triggered ability edited by `edit`.
fn quoted(edit: impl FnOnce(&mut serde_json::Value)) -> EditedSource {
    changed(INFERNAL_SCARRING, |row| {
        let ability = &mut row["faces"][0]["result"]["abilities"][GRANT]["effect"]["modifiers"][1]
            ["abilities"][0]["ability"];
        assert_eq!(ability["kind"], "triggered");
        edit(ability);
    })
}

/// The failure that stops the grant's block.
fn code(fixture: &EditedSource) -> Option<String> {
    let found = super::tests::blockers(accepted_manifest(CURRENT).unwrap(), fixture);
    let failure = found
        .blocks
        .iter()
        .find(|(block, _)| *block == GRANT)
        .map(|(_, failure)| failure)
        .or(found.bindings.first())
        .or(found.card.as_ref());
    failure.map(|failure| crate::coverage::reason_code(&failure.path, &failure.reason, None))
}

fn rejects(fixture: EditedSource, what: &str) {
    assert_eq!(
        code(&fixture).as_deref(),
        Some(format!("static:modifier:grant:quoted:trigger:{what}").as_str()),
    );
}

#[test]
fn the_exact_quoted_trigger_lowers() {
    let definition = composed(INFERNAL_SCARRING);
    assert_eq!(definition.static_abilities.len(), 1);
}

/// CR 207.2c, 603.4, 603.2h: an ability word, an intervening "if" and a
/// limit each read printed rows a granted ability does not have.
#[test]
fn ability_words_intervening_ifs_and_limits_reject() {
    rejects(
        quoted(|ability| ability["abilityWord"] = json!("Revolt")),
        "ability_word",
    );
    rejects(
        quoted(|ability| {
            ability["condition"] = json!({
                "condition": "zone-change-history",
                "event": "leaves-battlefield",
                "subject": {
                    "match": "filter",
                    "filter": {"cls": "permanent"},
                    "comparison": {"op": "ge", "value": {"amount": "fixed", "value": 1}}
                },
                "from": {"zone": "battlefield"},
                "controllerAtMove": {"player": "you"},
                "during": "this-turn"
            })
        }),
        "intervening_if",
    );
    rejects(
        quoted(|ability| ability["limit"] = json!({"maximum": 1, "period": "turn"})),
        "limit",
    );
}

/// CR 201.5a, 303.4: inside the quotation the card's name is the grantor
/// and "enchanted creature" is the grantor's attachment, but the trigger's
/// source is the holder, so neither event subject can bind.
#[test]
fn events_naming_the_grantor_or_its_attachment_reject() {
    rejects(
        quoted(|ability| ability["trigger"]["what"] = json!({"ref": "self"})),
        "grantor_subject",
    );
    rejects(
        quoted(|ability| {
            ability["trigger"]["what"] = json!({"ref": "enchanted", "noun": "creature"})
        }),
        "attachment",
    );
}

/// CR 603.7, 603.12: a delayed trigger's creator is read from a printed
/// ability, so a granted body that creates one rejects.
#[test]
fn granted_delayed_triggers_reject() {
    rejects(
        quoted(|ability| {
            let draw = ability["effects"][0]["steps"][0].clone();
            ability["effects"] = json!([{"steps": [{
                "effect": "create-delayed-trigger",
                "trigger": {"trigger": "phase", "phase": "end-step", "whose": "each-player"},
                "occurrence": "next",
                "nextOnly": true,
                "effects": [{"steps": [draw]}],
                "targets": "enclosing-ability"
            }]}]);
        }),
        "delayed",
    );
}

/// CR 201.5a, 608.2h: inside the quotation the card's name is the grantor,
/// so "[Dormant Sliver]'s controller draws a card" lowers to the grantor's
/// controller. The runtime witness `a_granted_trigger_reads_its_departed_
/// grantor_as_last_known` runs exactly this player.
#[test]
fn a_draw_by_the_grantors_controller_reads_the_grantor() {
    let fixture = changed(DORMANT_SLIVER, |row| {
        let who = &mut row["faces"][0]["result"]["abilities"][1]["effect"]["modifiers"][0]["abilities"]
            [0]["ability"]["effects"][0]["steps"][0]["who"];
        assert_eq!(*who, json!({"player": "you"}));
        *who = json!({"player": "controller", "of": {"ref": "self"}});
    });
    let definition = composed(&fixture);
    let granted = serde_json::to_value(&definition.static_abilities[1]).unwrap();
    assert_eq!(
        granted["effect"]["continuous"]["changes"][0]["ability"]["ability"]["program"]["instructions"]
            [0]["node"]["do"]["player"],
        json!({"player": "controller_of", "object": {"ref": "grantor"}})
    );
}
