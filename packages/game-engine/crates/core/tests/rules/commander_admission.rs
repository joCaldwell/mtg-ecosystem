//! Independent closed-pool admission and retained-input checks. These fixtures
//! are reviewed archive-derived IR, never a dependency on the compiler in core.
use crate::support;
use mtg_contracts::{Catalog, Color, Quantity};
use mtg_core::*;

fn commander_profiles() -> [ScenarioConfig; 3] {
    [
        ScenarioConfig::command_casting(),
        ScenarioConfig::commander_lifecycle(),
        ScenarioConfig::commander_exile(),
    ]
}

#[test]
fn structural_ir_validity_never_substitutes_for_definition_admission() {
    type Mutation = fn(&mut Catalog);
    let mutations: Vec<Mutation> = vec![
        |c| {
            c.definitions
                .iter_mut()
                .find(|d| d.name == "Plains")
                .unwrap()
                .name
                .push_str(" renamed")
        },
        |c| {
            c.definitions
                .iter_mut()
                .find(|d| d.name == "Plains")
                .unwrap()
                .characteristics
                .color_identity = vec![Color::U]
        },
        |c| {
            c.definitions
                .iter_mut()
                .find(|d| d.name.starts_with("Isamaru"))
                .unwrap()
                .characteristics
                .mana_cost
                .generic = Quantity::from(2)
        },
        |c| {
            c.definitions
                .iter_mut()
                .find(|d| d.name.starts_with("Isamaru"))
                .unwrap()
                .characteristics
                .mana_cost
                .colored = vec![Color::U]
        },
        |c| {
            c.definitions
                .iter_mut()
                .find(|d| d.name.starts_with("Isamaru"))
                .unwrap()
                .characteristics
                .power = Some(Quantity::from(3))
        },
        |c| {
            c.definitions
                .iter_mut()
                .find(|d| d.name == "Plains")
                .unwrap()
                .provenance
                .source_index += 1
        },
    ];
    for config in commander_profiles() {
        for mutate in &mutations {
            let mut catalog = support::action_catalog();
            mutate(&mut catalog);
            catalog.validate().unwrap();
            assert!(Prepared::admit(catalog, config.clone()).is_err());
        }
    }
}

fn reject_forged_snapshot(
    prepared: &Prepared,
    snapshot: &str,
    mutate: impl FnOnce(&mut serde_json::Value),
) {
    let mut value: serde_json::Value = serde_json::from_str(snapshot).unwrap();
    mutate(&mut value);
    value["state_sha256"] = mtg_contracts::digest(&value["state"]).unwrap().into();
    let raw = serde_json::to_string(&value).unwrap();
    let result = std::panic::catch_unwind(|| Game::restore(prepared.clone(), &raw));
    assert!(
        result.is_ok(),
        "malformed snapshots must reject without panicking"
    );
    assert!(result.unwrap().is_err(), "forged snapshot was accepted");
}

fn answer(game: &mut Game, response: Answer) {
    let finish = matches!(
        response,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    );
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!("expected a decision");
    };
    game.respond(request.player, request.id, response).unwrap();
    if finish {
        support::complete_mana(game);
    }
}

#[test]
fn command_tax_is_frozen_before_completed_cast_history_changes() {
    let prepared =
        Prepared::admit(support::action_catalog(), ScenarioConfig::command_casting()).unwrap();
    let mut game = Game::new(prepared.clone());
    {
        let selected_answer = game.next_test_decision().cast(CardId(0));
        answer(&mut game, selected_answer)
    };
    let Advance::AwaitingDecision(Decision {
        shape: Shape::Pay { cost, .. },
        reason: Reason::Mana { .. },
        ..
    }) = game.advance(Budget::unlimited())
    else {
        panic!("expected casting mana request");
    };
    assert_eq!(cost.generic, Quantity::zero());
    assert_eq!(cost.colored, [Color::W]);
    assert_eq!(
        game.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::zero()
    );
    let announcement = game.snapshot().unwrap();
    assert!(Game::restore(prepared.clone(), &announcement).is_ok());
    reject_forged_snapshot(&prepared, &announcement, |v| {
        v["state"]["stack"][0]["total_cost"]["generic"] = "2".into();
    });
    reject_forged_snapshot(&prepared, &announcement, |v| {
        v["state"]["stack"][0]["cast_from"] = serde_json::json!({"zone":"hand","owner":0});
    });
    let plains = game.object_id(CardId(1)).unwrap();
    {
        let selected_answer = game.next_test_decision().activate_mana(plains);
        answer(&mut game, selected_answer)
    };
    {
        let selected_answer = Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        };
        answer(&mut game, selected_answer)
    };
    assert!(matches!(
        game.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            reason: Reason::Priority,
            ..
        })
    ));
    assert_eq!(
        game.commander_ledger().tax(CardId(0), PlayerId(0)).unwrap(),
        Quantity::from(2)
    );
    let completed = game.snapshot().unwrap();
    assert!(Game::restore(prepared.clone(), &completed).is_ok());
    let value: serde_json::Value = serde_json::from_str(&completed).unwrap();
    assert_eq!(value["state"]["stack"][0]["total_cost"]["generic"], "0");
    assert_eq!(value["state"]["stack"][0]["paid"]["generic"], "0");
    reject_forged_snapshot(&prepared, &completed, |v| {
        v["state"]["stack"][0]["total_cost"]["generic"] = "2".into();
        v["state"]["stack"][0]["paid"]["generic"] = "2".into();
    });
}
