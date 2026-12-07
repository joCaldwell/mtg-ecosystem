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
const RUTHLESS_LAWBRINGER: &str = record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b");
const CORNERED_CROOK: &str = record!("4477eeab-a51a-4dc2-9c97-83f2551d8b54");
const AMBULATORY_EDIFICE: &str = record!("b46351cf-73c7-493c-b8a7-5d7bedc8b205");
const SAVAI_THUNDERMANE: &str = record!("620a2037-8bf5-48e0-af94-f4f7d3650c60");
const BELOVED_BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");

pub(super) fn deliveries(g: &Game) -> usize {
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

/// The existing next-end-step token program can also name a checked
/// predefined recipe. The source has left before the follow-up creates it.
#[test]
fn resolution_created_blood_uses_the_delayed_programs_exact_recipe() {
    use mtg_contracts::kir::{Node, TokenSpec};

    let mut definitions = compiled(&[TRANSLUMINANT], true);
    let maker = &mut definitions[0];
    let Instruction::Kernel {
        node: Node::Delayed { program, .. },
        ..
    } = &mut maker.activated[0].program.instructions[0]
    else {
        panic!("expected the existing delayed token program");
    };
    let Instruction::Kernel {
        node: Node::Do(Verb::CreateTokens { token, .. }),
        ..
    } = &mut program.instructions[0]
    else {
        panic!("expected the delayed token creation");
    };
    *token = TokenSpec::Predefined {
        kind: PredefinedToken::Blood,
    };
    maker.capabilities = maker.requirements();

    let mut g = Game::with_trace(
        prepare(
            board_with(definitions, TurnStep::PostcombatMain)
                .permanent_or_hand("Transluminant", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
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
    drive(&mut g, &[], triggered);
    settle(&mut g);
    let (id, identity) = g.state.rules.tokens.iter().next().unwrap();
    assert_eq!(identity.source, source);
    assert_eq!(
        identity.definition,
        PredefinedToken::Blood.definition(format!("token:{}", id.0))
    );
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

/// Ruthless Lawbringer: "When this creature enters, you may sacrifice
/// another creature. When you do, destroy target nonland permanent." Cards:
/// 0 the Lawbringer in hand, 1-3 its lands and 4 an opponent's Sol Ring.
/// With `soul`, Beloved Beggar (5) is first cast from the graveyard with
/// disturb {4}{W}{W} (6-11), so Generous Soul is on the battlefield: "If
/// Generous Soul would be put into a graveyard from anywhere, exile it
/// instead."
fn lawbringer(soul: bool) -> Game {
    let mut setup = board(
        &[RUTHLESS_LAWBRINGER, BELOVED_BEGGAR],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Ruthless Lawbringer", 0, 0, true)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Sol Ring", 1, 1, false);
    if soul {
        setup = setup.card(
            "Beloved Beggar",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        );
        for _ in 0..6 {
            setup = setup.permanent_or_hand("Plains", 0, 0, false);
        }
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    if soul {
        let card = Driver::object(&g, 5);
        Driver::action(&mut g, Action::CastBackFace { card });
        Driver::pay(&mut g, &[6, 7, 8, 9, 10, 11]);
        settle(&mut g);
        let soul = g.current(Driver::object(&g, 5)).unwrap();
        assert_eq!(
            (soul.zone, soul.id.face),
            (Zone::Battlefield, CardFace::Back)
        );
    }
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    g
}

/// The Lawbringer's resolution payment (CR 118.12), offering only the
/// Generous Soul: "another creature" never offers the Lawbringer itself.
fn lawbringer_payment() -> (Game, Decision<Rules>) {
    let mut g = lawbringer(true);
    let payment = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    assert_eq!(payment.player, PlayerId(0));
    assert_eq!(
        payment.candidates,
        vec![
            Candidate::Flag {
                flag: Flag::Decline
            },
            Candidate::Object {
                object: Driver::object(&g, 5)
            },
        ]
    );
    checked(&g);
    assert_recoverable((&g).into());
    (g, payment)
}

/// Sacrifice the Generous Soul; its own replacement exiles it instead of
/// putting it into the graveyard. It was still sacrificed (CR 701.21a), and
/// the payment was made (CR 118.12), so the reflexive trigger is created and
/// its target chosen as it is put on the stack (CR 603.12, 603.3d). Returns
/// the game at that target choice.
fn lawbringer_paid() -> (Game, Decision<Rules>) {
    let (mut g, payment) = lawbringer_payment();
    let soul = Driver::object(&g, 5);
    g.respond(payment.player, payment.id, payment.pick_object(soul))
        .unwrap();
    let target = Driver::request(&mut g, u64::MAX);
    assert!(
        matches!(target.reason, Reason::Targets { .. }),
        "{target:?}"
    );
    let exiled = g.current(Driver::object(&g, 5)).unwrap();
    assert_eq!(
        (exiled.zone, exiled.id.face),
        (Zone::Exile, CardFace::Front)
    );
    assert_eq!(deliveries(&g), 1);
    checked(&g);
    assert_recoverable((&g).into());
    (g, target)
}

/// No payment, no trigger: the payment declined, or impossible because no
/// other creature can be sacrificed, so nothing is asked (CR 118.3).
pub(super) fn no_reflexive_trigger(g: &mut Game) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        assert_ne!(d.reason, Reason::OptionalEffect);
        if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() {
            break;
        }
        assert_eq!(d.reason, Reason::Priority);
        Driver::pass(g);
    }
    assert_eq!(deliveries(g), 0);
    assert!(g.state.rules.resolution_triggers.is_empty());
    checked(g);
    assert_recoverable((&*g).into());
}

#[test]
fn when_you_do_follows_a_sacrifice_replaced_into_exile() {
    let (mut g, target) = lawbringer_paid();
    let lawbringer = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.id.card == CardId(0))
        .unwrap()
        .id;
    let sol_ring = Driver::object(&g, 4);
    assert!(
        target
            .candidates
            .contains(&Candidate::Object { object: sol_ring })
    );
    g.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Object { object: sol_ring }]),
    )
    .unwrap();
    // The trigger is its own stack object, and a player gets priority
    // before it resolves (CR 603.3, 117.3b).
    let priority = Driver::request(&mut g, u64::MAX);
    assert_eq!(priority.reason, Reason::Priority);
    let top = g.top().unwrap();
    assert!(matches!(top.kind, StackKind::Triggered { .. }));
    assert_eq!(top.source, Some(lawbringer));
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 4)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(deliveries(&g), 1);
    assert_recoverable((&g).into());
}

#[test]
fn when_you_do_does_not_trigger_when_the_payment_is_declined_or_impossible() {
    let (mut g, payment) = lawbringer_payment();
    let answer = payment
        .pick_one(&Candidate::Flag {
            flag: Flag::Decline,
        })
        .unwrap();
    g.respond(payment.player, payment.id, answer).unwrap();
    no_reflexive_trigger(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 5)).unwrap().zone,
        Zone::Battlefield
    );
    let mut g = lawbringer(false);
    no_reflexive_trigger(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 4)).unwrap().zone,
        Zone::Battlefield
    );
}

/// The controller leaves the game while the reflexive trigger waits for its
/// target: the ability ceases to exist (CR 800.4a) and play goes on.
#[test]
fn when_you_do_ends_with_its_controller_leaving_the_game() {
    let (mut g, _target) = lawbringer_paid();
    g.concede(PlayerId(0)).unwrap();
    settle(&mut g);
    // Play goes on among the other three seats.
    assert_eq!(g.live_players(), [PlayerId(1), PlayerId(2), PlayerId(3)]);
    assert!(g.state.rules.stack.is_empty());
    let snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    assert!(
        snapshot["state"]["resolution_triggers"]
            .as_object()
            .unwrap()
            .values()
            .all(|row| row["retired"] == true)
    );
    assert_eq!(
        g.current(Driver::object(&g, 4)).unwrap().zone,
        Zone::Battlefield
    );
    assert_recoverable((&g).into());
}

/// The pending trigger's payment witness must be the `IfPays` payment
/// committed in the batch before its first: a changed payment kind, action
/// or amount, or another batch, is refused on restore.
#[test]
fn when_you_do_restore_refuses_a_forged_payment_witness() {
    let (g, _target) = lawbringer_paid();
    let valid = g.snapshot().unwrap();
    let restores = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut forged: serde_json::Value = mtg_contracts::strict_read(&valid).unwrap();
        let rows = forged["state"]["resolution_triggers"]
            .as_object_mut()
            .unwrap();
        assert_eq!(rows.len(), 1);
        edit(rows.values_mut().next().unwrap());
        let mut forged: mtg_core::Snapshot =
            mtg_contracts::strict_read(&serde_json::to_string(&forged).unwrap()).unwrap();
        forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
        Game::restore(
            g.prepared.as_ref().clone(),
            &serde_json::to_string(&forged).unwrap(),
        )
        .is_ok()
    };
    assert!(restores(&|_| {}));
    let probe: serde_json::Value = mtg_contracts::strict_read(&valid).unwrap();
    let row = probe["state"]["resolution_triggers"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    let paid = &row["firing"]["witness"]["payment"];
    assert_eq!(
        (&paid["paid"], &paid["action"], &paid["object"]["card"]),
        (&"object".into(), &"sacrifice".into(), &5.into())
    );
    assert!(!restores(&|row| {
        row["firing"]["witness"]["payment"]["action"] = "discard".into();
    }));
    assert!(!restores(&|row| {
        row["firing"]["witness"]["payment"] = serde_json::json!({"paid": "life", "amount": "2"});
    }));
    assert!(!restores(&|row| {
        let batch = row["firing"]["occurrence"]["batch"].as_u64().unwrap();
        row["firing"]["occurrence"]["batch"] = (batch - 1).into();
    }));
    assert!(!restores(&|row| {
        row["firing"]["witness"]["player"] = 1.into();
    }));
    // Every copy of the payment witness in the state (the pending row and
    // the pending trigger's) names a different object, Sol Ring. The copies
    // agree and `pays` reads only the action, so replay of the accepted
    // inputs is what refuses it.
    let soul = paid["object"].clone();
    let mut sol_ring = soul.clone();
    sol_ring["card"] = 4.into();
    fn swap(value: &mut serde_json::Value, from: &serde_json::Value, to: &serde_json::Value) {
        if value == from {
            *value = to.clone();
            return;
        }
        match value {
            serde_json::Value::Array(items) => items.iter_mut().for_each(|v| swap(v, from, to)),
            serde_json::Value::Object(map) => map.values_mut().for_each(|v| swap(v, from, to)),
            _ => {}
        }
    }
    fn swap_witnesses(
        value: &mut serde_json::Value,
        from: &serde_json::Value,
        to: &serde_json::Value,
    ) -> usize {
        match value {
            serde_json::Value::Array(items) => {
                items.iter_mut().map(|v| swap_witnesses(v, from, to)).sum()
            }
            serde_json::Value::Object(map) => map
                .iter_mut()
                .map(|(key, v)| {
                    if key == "witness" && v["payment"]["object"] == *from {
                        swap(v, from, to);
                        1
                    } else {
                        swap_witnesses(v, from, to)
                    }
                })
                .sum(),
            _ => 0,
        }
    }
    let mut forged: serde_json::Value = mtg_contracts::strict_read(&valid).unwrap();
    assert!(swap_witnesses(&mut forged["state"], &soul, &sol_ring) >= 2);
    let mut forged: mtg_core::Snapshot =
        mtg_contracts::strict_read(&serde_json::to_string(&forged).unwrap()).unwrap();
    forged.state_sha256 = mtg_contracts::digest(&forged.state).unwrap();
    let Err(error) = Game::restore(
        g.prepared.as_ref().clone(),
        &serde_json::to_string(&forged).unwrap(),
    ) else {
        panic!("a witness naming Sol Ring restored");
    };
    assert!(error.contains("not reachable"), "{error}");
}

/// Cornered Crook: "When this creature enters, you may sacrifice an
/// artifact. When you do, this creature deals 3 damage to any target."
/// The payment is type-blind: a noncreature artifact, Sol Ring, pays it.
#[test]
fn when_you_do_accepts_a_noncreature_sacrifice() {
    let mut setup = board(&[CORNERED_CROOK], TurnStep::PrecombatMain)
        .permanent_or_hand("Cornered Crook", 0, 0, true)
        .permanent_or_hand("Sol Ring", 0, 0, false);
    for _ in 0..5 {
        setup = setup.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[2, 3, 4, 5, 6]);
    let payment = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    let sol_ring = Driver::object(&g, 1);
    assert!(
        payment
            .candidates
            .contains(&Candidate::Object { object: sol_ring })
    );
    assert_recoverable((&g).into());
    g.respond(payment.player, payment.id, payment.pick_object(sol_ring))
        .unwrap();
    let target = Driver::request(&mut g, u64::MAX);
    assert!(
        matches!(target.reason, Reason::Targets { .. }),
        "{target:?}"
    );
    assert_eq!(
        g.current(Driver::object(&g, 1)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_recoverable((&g).into());
    g.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]),
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(life(&g, 1), 37.into());
    assert_eq!(deliveries(&g), 1);
    assert_recoverable((&g).into());
}

/// Ambulatory Edifice: "When this creature enters, you may pay 2 life. When
/// you do, target creature gets -1/-1 until end of turn." A player with
/// less life than the payment cannot pay it (CR 119.4): nothing is asked
/// and no trigger follows.
#[test]
fn when_you_do_follows_a_life_payment() {
    for able in [true, false] {
        let mut setup = board(&[AMBULATORY_EDIFICE], TurnStep::PrecombatMain)
            .permanent_or_hand("Ambulatory Edifice", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false);
        if !able {
            setup = setup.life(PlayerId(0), 1.into());
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let before = life(&g, 0);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        if able {
            let payment = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
            assert_recoverable((&g).into());
            let answer = payment
                .pick_one(&Candidate::Flag { flag: Flag::Accept })
                .unwrap();
            g.respond(payment.player, payment.id, answer).unwrap();
            let target = Driver::request(&mut g, u64::MAX);
            assert!(
                matches!(target.reason, Reason::Targets { .. }),
                "{target:?}"
            );
            assert_eq!(life(&g, 0), plus(&before, -2));
            assert_recoverable((&g).into());
            let bears = Driver::object(&g, 4);
            g.respond(
                target.player,
                target.id,
                target.entity_targets(vec![TargetEntity::Object { object: bears }]),
            )
            .unwrap();
            settle(&mut g);
        } else {
            no_reflexive_trigger(&mut g);
        }
        let bears = g.characteristics(Driver::object(&g, 4)).unwrap();
        assert_eq!(
            (life(&g, 0), bears.power.unwrap(), deliveries(&g)),
            if able {
                (plus(&before, -2), 1.into(), 1)
            } else {
                (before, 2.into(), 0)
            }
        );
        assert_recoverable((&g).into());
    }
}

/// Savai Thundermane: "Whenever you cycle a card, you may pay {2}. When you
/// do, this creature deals 2 damage to target creature and you gain 2
/// life." Both instructions of the reflexive body run, and "this creature"
/// is the trigger's source (CR 603.7e). Flourishing Fox ("Cycling {1}") is
/// the cycled card.
#[test]
fn when_you_do_runs_a_two_step_body_from_its_source() {
    let mut setup = board(
        &[SAVAI_THUNDERMANE, FLOURISHING_FOX],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Savai Thundermane", 0, 0, false)
    .permanent_or_hand("Flourishing Fox", 0, 0, true)
    .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let (savai, fox, bears) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    let before = life(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: fox,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[3]);
    let payment = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    let answer = payment
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    g.respond(payment.player, payment.id, answer).unwrap();
    Driver::pay(&mut g, &[4, 5]);
    let target = Driver::request(&mut g, u64::MAX);
    assert!(
        target
            .candidates
            .contains(&Candidate::Object { object: bears })
    );
    assert_recoverable((&g).into());
    g.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Object { object: bears }]),
    )
    .unwrap();
    assert_eq!(g.top().unwrap().source, Some(savai));
    settle(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 2)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(life(&g, 0), plus(&before, 2));
    assert_recoverable((&g).into());
}
