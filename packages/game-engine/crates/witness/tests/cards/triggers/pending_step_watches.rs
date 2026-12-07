//! CR 400.7, 511.2, 603.7, 701.8, 701.21a, 800.4a: a one-shot
//! ability uses its own committed step occurrence and its original objects.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const CINDER_WALL: &str = record!("16128b90-9b81-476e-8999-3ef498728c39");
const COLOSSUS: &str = record!("b7f72e54-7e3a-4720-be69-fc8c5eb4c190");
const STONE_IDOL_TRAP: &str = record!("47cd98e2-0eaf-4292-a840-c5e8d035c83c");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const ORRERY: &str = record!("60d640a4-032b-4279-ac75-8f200ca776fb");
const MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");

fn cast(g: &mut Game, seat: u8, card: u32, target: Option<ObjectId>) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::Priority);
    if d.player != PlayerId(seat) {
        Driver::pass(g);
    }
    assert_eq!(Driver::request(g, u64::MAX).player, PlayerId(seat));
    mtg_witness::equipped::cast(
        g,
        u64::MAX,
        card,
        target
            .into_iter()
            .map(|object| TargetEntity::Object { object })
            .collect(),
    );
}

fn delayed_firing(g: &Game, step: TurnStep, source: ObjectId, controller: PlayerId) {
    assert_eq!(g.state.rules.turn.step, step);
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.source, Some(source));
    assert_eq!(entry.controller, controller);
    assert!(matches!(
        &entry.kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Followup { .. },
            witness: TriggerEventWitness::StepBegan { turn, .. },
            ..
        } if turn.step == step
    ));
    assert_recoverable(g.into());
}

#[test]
fn pending_step_watches_respect_the_printed_controller_and_strictly_later_step() {
    for seat in [0, 1] {
        let mut b = board(&[STONE_IDOL_TRAP], TurnStep::End).permanent_or_hand(
            "Stone Idol Trap",
            seat,
            seat,
            true,
        );
        for _ in 0..6 {
            b = b.permanent_or_hand("Mountain", seat, seat, false);
        }
        let mut g = Game::with_trace(prepare(b), TraceMode::Detailed);
        assert_eq!(g.state.rules.active, Some(PlayerId(0)));
        cast(&mut g, seat, 0, None);
        assert_eq!(g.state.rules.turn.step, TurnStep::End);
        assert_eq!(g.state.rules.resolution_triggers.len(), 1);
        let token = g
            .state
            .rules
            .objects
            .values()
            .find(|object| g.state.rules.tokens.contains_key(&object.id.card))
            .unwrap()
            .id;
        assert_eq!(g.zone(token), Some(Zone::Battlefield));
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_recoverable((&g).into());
        drive(&mut g, &[], triggered);
        assert_eq!(g.state.rules.turn.number, if seat == 0 { 5 } else { 2 });
        assert_eq!(g.state.rules.active, Some(PlayerId(seat)));
        let source = g.state.rules.stack.last().unwrap().source.unwrap();
        assert_eq!(source.card, CardId(0));
        delayed_firing(&g, TurnStep::End, source, PlayerId(seat));
        assert_eq!(g.zone(token), Some(Zone::Battlefield));
        settle(&mut g);
        assert!(g.trace().occurrences().any(|event| {
            event.actual.movement.as_ref().is_some_and(|movement| {
                movement.previous == token && movement.destination == Zone::Exile
            })
        }));
        assert_recoverable((&g).into());

        // Re-seal the state with the recorded firing removed. The step
        // proof itself must reject the re-armed watch before replay.
        let mut snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
        let row = snapshot["state"]["resolution_triggers"]
            .as_object_mut()
            .unwrap()
            .values_mut()
            .next()
            .unwrap();
        assert!(row["firing"].is_object());
        assert_eq!(row["retired"], true);
        row["firing"] = serde_json::Value::Null;
        row["retired"] = false.into();
        snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
        let error = Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string())
            .err()
            .expect("restore accepted a watch with its matching step already passed");
        assert!(
            error.contains("delayed trigger already passed its matching step"),
            "{error}"
        );
    }
}

#[test]
fn pending_step_watches_retire_when_their_controller_leaves() {
    let mut b =
        board(&[STONE_IDOL_TRAP], TurnStep::End).permanent_or_hand("Stone Idol Trap", 1, 1, true);
    for _ in 0..6 {
        b = b.permanent_or_hand("Mountain", 1, 1, false);
    }
    let mut g = Game::with_trace(prepare(b), TraceMode::Detailed);
    cast(&mut g, 1, 0, None);
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    assert_recoverable((&g).into());
    g.concede(PlayerId(1)).unwrap();
    drive(&mut g, &[], |g| {
        g.state.rules.turn.number == 2 && g.state.rules.turn.step == TurnStep::End
    });
    assert_eq!(g.state.rules.active, Some(PlayerId(2)));
    assert!(g.state.rules.stack.is_empty());
    let snapshot: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let row = snapshot["state"]["resolution_triggers"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert_eq!(row["retired"], true);
    assert!(row["firing"].is_null());
    assert_recoverable((&g).into());
}

fn wall_game(reaction: Option<(&str, &str, u8, usize)>) -> (Game, ObjectId) {
    let mut cards = vec![CINDER_WALL];
    if let Some((raw, ..)) = reaction {
        cards.push(raw);
    }
    let mut b = board_with(compiled(&cards, false), TurnStep::PrecombatMain)
        .permanent_or_hand("Cinder Wall", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    if let Some((_, name, seat, lands)) = reaction {
        b = b.permanent_or_hand(name, seat, seat, true);
        for _ in 0..lands {
            let land = if seat == 1 { "Plains" } else { "Mountain" };
            b = b.permanent_or_hand(land, seat, seat, false);
        }
    }
    let mut g = Game::new(prepare(b));
    let wall = Driver::object(&g, 0);
    let attacker = Driver::object(&g, 1);
    drive(&mut g, &[attacker], |g| {
        g.next_test_decision().reason == Reason::Blockers
    });
    let blockers = Driver::request(&mut g, u64::MAX);
    g.respond(
        blockers.player,
        blockers.id,
        blockers.block(vec![(wall, attacker)]),
    )
    .unwrap();
    drive(&mut g, &[], triggered);
    settle(&mut g);
    assert_eq!(g.state.rules.turn.step, TurnStep::DeclareBlockers);
    assert_eq!(g.state.rules.resolution_triggers.len(), 1);
    assert_recoverable((&g).into());
    (g, wall)
}

#[test]
fn pending_step_watches_destroy_the_same_wall_after_control_changes() {
    for reaction in [None, Some((BLIND_WITH_ANGER, "Blind with Anger", 0, 4))] {
        let (mut g, wall) = wall_game(reaction);
        if reaction.is_some() {
            cast(&mut g, 0, 2, Some(wall));
            assert_eq!(g.current(wall).unwrap().controller, PlayerId(0));
        }
        drive(&mut g, &[], triggered);
        delayed_firing(&g, TurnStep::EndCombat, wall, PlayerId(1));
        settle(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard { owner: PlayerId(1) })
        );
        assert_recoverable((&g).into());
    }
}

#[test]
fn pending_step_watches_leave_a_returned_wall_alone() {
    let (mut g, wall) = wall_game(Some((CLOUDSHIFT, "Cloudshift", 1, 1)));
    cast(&mut g, 1, 2, Some(wall));
    let returned = Driver::object(&g, 0);
    assert_ne!(returned, wall);
    drive(&mut g, &[], triggered);
    delayed_firing(&g, TurnStep::EndCombat, wall, PlayerId(1));
    settle(&mut g);
    assert_eq!(g.zone(returned), Some(Zone::Battlefield));
    assert_recoverable((&g).into());
}

#[test]
fn pending_step_watches_sacrifice_only_the_colossus_the_creator_controls() {
    for (name, raw, seat, lands, land) in [
        ("Cloudshift", CLOUDSHIFT, 0, 1, "Plains"),
        ("Blind with Anger", BLIND_WITH_ANGER, 1, 4, "Mountain"),
        ("Imprisoned in the Moon", MOON, 0, 3, "Island"),
    ] {
        let cards = if raw == MOON {
            vec![COLOSSUS, MOON, ORRERY]
        } else {
            vec![COLOSSUS, raw]
        };
        let mut b = board_with(compiled(&cards, false), TurnStep::PrecombatMain)
            .permanent_or_hand("Crumbling Colossus", 0, 0, false)
            .permanent_or_hand(name, seat, seat, true);
        if raw == MOON {
            b = b.permanent_or_hand("Vedalken Orrery", seat, seat, false);
        }
        for _ in 0..lands {
            b = b.permanent_or_hand(land, seat, seat, false);
        }
        let mut g = Game::new(prepare(b));
        let colossus = Driver::object(&g, 0);
        drive(&mut g, &[colossus], triggered);
        settle(&mut g);
        assert_eq!(g.state.rules.turn.step, TurnStep::DeclareAttackers);
        assert_eq!(g.state.rules.resolution_triggers.len(), 1);
        assert_recoverable((&g).into());

        cast(&mut g, seat, 1, Some(colossus));
        let current = Driver::object(&g, 0);
        match name {
            "Cloudshift" => assert_ne!(current, colossus),
            "Blind with Anger" => {
                assert_eq!(current, colossus);
                assert_eq!(g.current(colossus).unwrap().controller, PlayerId(1));
            }
            _ => {
                assert_eq!(current, colossus);
                let characteristics = g.characteristics(colossus).unwrap();
                assert!(characteristics.has_type(CardKind::Land));
                assert!(!characteristics.has_type(CardKind::Creature));
            }
        }
        let mut g = restore_snapshot(&g, &g.snapshot().unwrap());
        assert_recoverable((&g).into());
        drive(&mut g, &[], triggered);
        delayed_firing(&g, TurnStep::EndCombat, colossus, PlayerId(0));
        settle(&mut g);
        let zone = if raw == MOON {
            Zone::Graveyard { owner: PlayerId(0) }
        } else {
            Zone::Battlefield
        };
        assert_eq!(g.zone(Driver::object(&g, 0)), Some(zone));
        assert_recoverable((&g).into());
    }
}

#[test]
fn pending_step_watches_require_one_combat_and_no_skipped_steps() {
    // CR 500.8, 614.10a: these producers need occurrence evidence before
    // the monotone turn-and-step restore proof can coexist with them.
    compiled(&[CINDER_WALL, COLOSSUS, STONE_IDOL_TRAP], true);
    for (raw, code) in [
        (
            record!("dc1c0e8c-d0c1-445c-968f-7dec91e5d5fc"),
            "account:vocabulary:effect=add-phases",
        ),
        (
            record!("43af5041-a4bd-4b61-b1a1-bdea916afc59"),
            "account:vocabulary:effect=skip-time",
        ),
        (
            record!("94a844d2-0574-45a7-b347-e0e329767c42"),
            "account:vocabulary:static=skip-time",
        ),
    ] {
        crate::account_rejects(raw, code);
    }
}
