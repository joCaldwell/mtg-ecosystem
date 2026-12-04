//! CR 400.7j, 603.7c: a delayed return follows the actual exile of the
//! announced target and enters it under its owner's control (CR 110.2a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const FLICKERWISP: &str =
    include_str!("../../../../../tests/fixtures/cards/b23a3d30-6b8e-4aad-890f-db0c3af43ace.json");
const TWINING_TWINS: &str =
    include_str!("../../../../../tests/fixtures/cards/105aea98-8eb9-4fb2-a0cb-7c7513317c5b.json");
const SWORDS: &str =
    include_str!("../../../../../tests/fixtures/cards/b1544f21-7e98-461b-aed5-e748b0168c52.json");
const P1: PlayerId = PlayerId(1);

fn next_nonpriority(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..12 {
        let decision = Driver::request(g, quantum);
        if decision.reason != Reason::Priority {
            return decision;
        }
        g.respond(
            decision.player,
            decision.id,
            mtg_witness::temporary::pass(&decision),
        )
        .unwrap();
    }
    panic!("expected an announced target or commander decision");
}

fn cast_flickerwisp(g: &mut Game, quantum: u64, target: ObjectId, lands: &[u32]) -> ObjectId {
    Driver::cast(g, CardId(0));
    Driver::pay(g, lands);
    let decision = next_nonpriority(g, quantum);
    assert!(matches!(decision.reason, Reason::Targets { .. }));
    let source = Driver::object(g, 0);
    assert!(
        decision
            .pick_one(&Candidate::Object { object: source })
            .is_err()
    );
    let answer = decision
        .pick_one(&Candidate::Object { object: target })
        .unwrap();
    g.respond(decision.player, decision.id, answer).unwrap();
    source
}

fn capture(state: &mut serde_json::Value) -> &mut serde_json::Value {
    &mut state["resolution_triggers"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap()["capture"]
}

#[test]
fn a_departed_flickerwisp_returns_the_artifact_to_its_owner() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::new(
            board(vec![lowered(FLICKERWISP)])
                .permanent_or_hand("Flickerwisp", 0, 0, true)
                .permanent_or_hand("Sol Ring", 1, 0, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Island", 8)
                .prepare(),
        );
        let turn = g.turn().number;
        let artifact = Driver::object(&g, 1);
        assert_eq!(g.current(artifact).unwrap().controller, P0);
        assert!(
            g.characteristics(artifact)
                .unwrap()
                .has_type(CardKind::Artifact)
        );
        let source = cast_flickerwisp(&mut g, quantum, artifact, &[3, 4, 5]);
        run_until(&mut g, quantum, settled);
        let exiled = Driver::object(&g, 1);
        assert_eq!(g.zone(exiled), Some(Zone::Exile));
        assert_eq!(artifact.incarnation + 1, exiled.incarnation);
        checked(&g);
        assert_eq!(
            restore_rejection(&g, |state| capture(state)["exiled"] = serde_json::json!([])),
            "resolution trigger committed exile invariant"
        );
        assert_eq!(
            restore_rejection(&g, |state| {
                let history = state["history"]["records"].as_array_mut().unwrap();
                let fact = history
                    .iter_mut()
                    .find_map(|record| record["fact"].get_mut("exiling_instruction"))
                    .unwrap();
                fact["source_block"] = u32::MAX.into();
            }),
            "invalid committed exile origin"
        );
        assert_eq!(
            restore_rejection(&g, |state| {
                let history = state["history"]["records"].as_array_mut().unwrap();
                let moved = history
                    .iter_mut()
                    .map(|record| &mut record["fact"])
                    .find(|fact| fact.get("exiling_instruction").is_some())
                    .unwrap();
                moved["to"] = serde_json::to_value(Zone::Graveyard { owner: P1 }).unwrap();
            }),
            "snapshot history exiling instruction invariant"
        );

        Driver::cast(&mut g, CardId(2));
        Driver::pick_object(&mut g, source);
        Driver::pay(&mut g, &[6]);
        run_until(&mut g, quantum, settled);
        assert!(g.zone(source).is_none());
        run_until(&mut g, quantum, end_step_trigger(turn));
        let delayed = g.state.rules.stack.last().unwrap();
        assert_eq!((delayed.controller, delayed.source), (P0, Some(source)));
        assert!(delayed.targets.is_empty());
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        let entered = g.current(Driver::object(&g, 1)).unwrap();
        assert_eq!((entered.zone, entered.controller), (Zone::Battlefield, P1));
        assert_eq!(entered.id.incarnation, exiled.incarnation + 1);
        checked(&g);
    }
}

#[test]
fn a_flickerwisp_capture_never_follows_a_commander_to_its_next_exile() {
    for quantum in [1, u64::MAX] {
        let mut g = Game::new(
            board(vec![lowered(FLICKERWISP), lowered(SWORDS)])
                .permanent_or_hand("Flickerwisp", 0, 0, true)
                .permanent_or_hand("Isamaru, Hound of Konda", 0, 1, false)
                .permanent_or_hand("Swords to Plowshares", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .commander(CardId(1))
                .libraries("Island", 8)
                .prepare(),
        );
        let turn = g.turn().number;
        let original = Driver::object(&g, 1);
        cast_flickerwisp(&mut g, quantum, original, &[3, 4, 5]);
        let d = next_nonpriority(&mut g, quantum);
        assert!(matches!(d.reason, Reason::CommanderReturn { .. }));
        let first_exile = Driver::object(&g, 1);
        assert_eq!(g.zone(first_exile), Some(Zone::Exile));
        assert_recoverable_pending(&g);
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag {
                flag: Flag::CommandZone,
            })
            .unwrap(),
        )
        .unwrap();
        run_until(&mut g, quantum, settled);
        assert_eq!(
            g.zone(Driver::object(&g, 1)),
            Some(Zone::Command { owner: P0 })
        );
        checked(&g);

        Driver::cast(&mut g, CardId(1));
        Driver::pay(&mut g, &[6]);
        run_until(&mut g, quantum, settled);
        let recast = Driver::object(&g, 1);
        Driver::cast(&mut g, CardId(2));
        Driver::pick_object(&mut g, recast);
        Driver::pay(&mut g, &[7]);
        let d = next_nonpriority(&mut g, quantum);
        assert!(matches!(d.reason, Reason::CommanderReturn { .. }));
        let second_exile = Driver::object(&g, 1);
        assert!(first_exile.incarnation < second_exile.incarnation);
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag {
                flag: Flag::Destination,
            })
            .unwrap(),
        )
        .unwrap();
        run_until(&mut g, quantum, settled);
        assert_eq!(
            restore_rejection(&g, |state| {
                capture(state)["exiled"] = serde_json::json!([second_exile]);
            }),
            "resolution trigger committed exile invariant"
        );
        run_until(&mut g, quantum, end_step_trigger(turn));
        checked(&g);
        run_until(&mut g, quantum, end_step_done(turn));
        assert_eq!(g.zone(second_exile), Some(Zone::Exile));
        checked(&g);
    }
}

#[test]
fn swift_spiral_captures_only_if_the_adventure_resolves() {
    for quantum in [1, u64::MAX] {
        for target_survives in [false, true] {
            let mut g = Game::new(
                board(vec![lowered(TWINING_TWINS)])
                    .permanent_or_hand("Twining Twins", 0, 0, true)
                    .permanent_or_hand("Grizzly Bears", 1, 0, false)
                    .permanent_or_hand("Island", 0, 0, false)
                    .permanent_or_hand("Plains", 0, 0, false)
                    .permanent_or_hand("Lightning Bolt", 0, 0, true)
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .libraries("Island", 8)
                    .prepare(),
            );
            let turn = g.turn().number;
            let card = Driver::object(&g, 0);
            let target = Driver::object(&g, 1);
            Driver::action(&mut g, Action::CastBackFace { card });
            Driver::pick_object(&mut g, target);
            Driver::pay(&mut g, &[2, 3]);
            let source = Driver::object(&g, 0);
            assert_eq!(source.face, CardFace::Back);
            if !target_survives {
                Driver::cast(&mut g, CardId(4));
                Driver::pick_object(&mut g, target);
                Driver::pay(&mut g, &[5]);
            }
            run_until(&mut g, quantum, settled);
            let adventure = g.current(Driver::object(&g, 0)).unwrap();
            let moved_target = Driver::object(&g, 1);
            if target_survives {
                assert_eq!(
                    (adventure.zone, adventure.adventure_player),
                    (Zone::Exile, Some(P0))
                );
                assert_eq!(g.zone(moved_target), Some(Zone::Exile));
                checked(&g);
                run_until(&mut g, quantum, end_step_trigger(turn));
                assert_eq!(g.state.rules.stack.last().unwrap().source, Some(source));
                checked(&g);
                run_until(&mut g, quantum, end_step_done(turn));
                let permanent = g.current(Driver::object(&g, 1)).unwrap();
                assert_eq!(
                    (permanent.zone, permanent.controller),
                    (Zone::Battlefield, P1)
                );
            } else {
                assert_eq!(adventure.zone, Zone::Graveyard { owner: P0 });
                assert!(g.state.rules.resolution_triggers.is_empty());
                run_until(&mut g, quantum, end_step_done(turn));
                assert_eq!(g.zone(moved_target), Some(Zone::Graveyard { owner: P1 }));
            }
            checked(&g);
        }
    }
}
