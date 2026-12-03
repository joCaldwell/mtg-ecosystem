//! current-cut delayed and reflexive trigger witnesses.
//! CR 400.7j, 513.2, 603.3b, 603.7, 603.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const LIBERATE: &str = record!("f17e6c85-4813-4b0f-a0e9-d295822e9bb5");
const CARRIER_PIGEONS: &str = record!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40");
const TRANSLUMINANT: &str = record!("f4d54a89-8409-4fbc-b01f-3b03f352820f");
const CASEY_JONES: &str = record!("bc163b5a-0b1a-4257-8c07-5c7d5284015f");
const SPARKTONGUE_DRAGON: &str = record!("1817acd5-5ed0-47b8-8e56-4715a488867e");
const LUCIUS: &str = record!("fa726aac-f4ae-4e34-ac08-36c1f50215f3");

fn deliveries(g: &Game) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| {
            matches!(
                e,
                Event::TriggerCollected {
                    ability: EffectiveTriggerAbility::Followup { .. },
                    ..
                }
            )
        })
        .count()
}

fn recover_pending_step_watcher(g: &Game) {
    let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let watchers = snapshot["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap();
    assert_eq!(watchers.len(), 1);
    let row = watchers
        .values_mut()
        .next()
        .unwrap()
        .as_object_mut()
        .unwrap();
    assert!(row.get("capture").unwrap().is_null());
    assert!(row.get("firing").unwrap().is_null());
    assert!(!row.contains_key("watched"));
    row.insert("watched".into(), serde_json::Value::Null);
    assert!(serde_json::from_value::<mtg_core::Snapshot>(snapshot).is_err());
    assert_recoverable(g.into());
}

/// CR 110.2a, 603.7c: Liberate targets a creature you control and returns
/// that card under its owner's control.
#[test]
fn liberate_returns_a_creature_you_control_to_its_owner() {
    let mut g = Game::new(prepare(
        board(&[LIBERATE], TurnStep::PrecombatMain)
            .permanent_or_hand("Liberate", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    ));
    Driver::cast(&mut g, CardId(0));
    let choice = Driver::request(&mut g, u64::MAX);
    assert!(matches!(choice.reason, Reason::Targets { .. }));
    for id in [2, 3] {
        assert!(
            choice
                .pick_one(&Candidate::Object {
                    object: Driver::object(&g, id),
                })
                .is_err()
        );
    }
    let target = Driver::object(&g, 1);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[4, 5]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    assert_recoverable((&g).into());
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.turn.step, TurnStep::End);
    settle(&mut g);
    let returned = g.current(Driver::object(&g, 1)).unwrap();
    assert_eq!(returned.zone, Zone::Battlefield);
    assert_eq!(returned.controller, PlayerId(1));
    checked(&g);
}

#[test]
fn resolution_created_next_turn_upkeep_draws_for_the_creator() {
    let mut setup = board(&[CARRIER_PIGEONS], TurnStep::PrecombatMain).permanent_or_hand(
        "Carrier Pigeons",
        0,
        0,
        true,
    );
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    mtg_witness::equipped::cast(&mut g, u64::MAX, 0, vec![]);
    assert_eq!(deliveries(&g), 0);
    recover_pending_step_watcher(&g);
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.turn.step, TurnStep::Upkeep);
    assert_eq!(g.state.rules.active, Some(PlayerId(1)));
    assert_eq!(g.state.rules.stack[0].controller, PlayerId(0));
    checked(&g);
    settle(&mut g);
    assert_eq!((hand(&g, 0), hand(&g, 1)), (1, 0));
    assert_recoverable((&g).into());
}

#[test]
fn resolution_created_your_next_upkeep_skips_the_other_players_upkeep() {
    let mut setup = board(&[CASEY_JONES], TurnStep::PrecombatMain)
        .seats(4)
        .seed([41; 32])
        .permanent_or_hand("Casey Jones, Vigilante", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, true);
    for _ in 0..8 {
        setup = setup.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    mtg_witness::equipped::cast(&mut g, u64::MAX, 0, vec![]);
    assert_eq!(hand(&g, 0), 4);
    drive(&mut g, &[], |g| {
        g.state.rules.turn.number == 2 && g.state.rules.turn.step == TurnStep::Upkeep
    });
    assert_eq!(deliveries(&g), 0);
    drive(&mut g, &[], triggered);
    assert_eq!(
        (g.state.rules.turn.number, g.state.rules.turn.step),
        (5, TurnStep::Upkeep)
    );
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), 1);
    assert_recoverable((&g).into());
}

#[test]
fn resolution_created_end_step_token_survives_the_activated_sources_sacrifice() {
    let prepared = prepare(
        board(&[TRANSLUMINANT], TurnStep::PostcombatMain)
            .permanent_or_hand("Transluminant", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    );
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let source = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    mtg_witness::equipped::pay_to_priority(&mut g, u64::MAX, vec![]);
    settle(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    recover_pending_step_watcher(&g);
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.stack[0].source, Some(source));
    assert_eq!(g.state.rules.turn.step, TurnStep::End);
    settle(&mut g);
    assert_eq!(g.state.rules.tokens.len(), 1);
    assert_recoverable((&g).into());
}

#[test]
fn resolution_created_reflexive_targets_after_the_payment() {
    let mut game = Game::new(prepare(
        board(&[SPARKTONGUE_DRAGON], TurnStep::PrecombatMain)
            .permanent_or_hand("Sparktongue Dragon", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    ));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
    let payment = vocabulary::until_reason(&mut game, Reason::OptionalEffect);
    assert_eq!(payment.player, PlayerId(0));
    assert!(game.top().unwrap().entity_targets.is_empty());
    let answer = payment
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    game.respond(payment.player, payment.id, answer).unwrap();
    Driver::pay(&mut game, &[6, 7, 8]);
    let target = Driver::request(&mut game, 1);
    assert!(target.candidates.contains(&Candidate::Player {
        player: PlayerId(1)
    }));
    assert_recoverable((&game).into());
    let answer = target.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(target.player, target.id, answer).unwrap();
    settle(&mut game);
    assert_eq!(game.state.rules.players[1].life, 37.into());
}

/// Lucius the Eternal's "exile it ... return this card from exile" leaves
/// "it" ambiguous for the block account, so it rejects whole.
#[test]
fn resolution_created_departure_rejects_its_exile_zone_reference() {
    crate::account_rejects(LUCIUS, "account:ref:ambiguous");
}
