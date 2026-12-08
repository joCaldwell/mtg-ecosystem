//! CR 400.7, 511.2, 603.7a–c, 608.2k, 702.26b: a delayed action
//! keeps the incarnation named by the creator's event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::Capability;
use mtg_contracts::kir::{
    self, Change, DamageTo, Domain, EventObjectRole, Node, PlayerExpr, Ref, SetExpr, Until, Verb,
};
use serde_json::Value;

const MEDUSA: &str = record!("2cf5ce1f-d5f6-44cd-96e5-87d990d7e770");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const OGRE: &str = record!("473c9f27-2091-4d87-b279-64b3662c9af8");
const ENTRANCER: &str = record!("50c8c7e2-1b45-44b2-a50b-3b514d4c4c42");

fn block(g: &mut Game, attacker: ObjectId, blocker: ObjectId) {
    drive(g, &[attacker], |g| {
        g.next_test_decision().reason == Reason::Blockers
    });
    let decision = Driver::request(g, u64::MAX);
    g.respond(
        decision.player,
        decision.id,
        decision.block(vec![(blocker, attacker)]),
    )
    .unwrap();
    drive(g, &[], triggered);
}

fn captured(g: &Game) -> Vec<ObjectId> {
    let snapshot: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    snapshot["state"]["resolution_triggers"]
        .as_object()
        .unwrap()
        .values()
        .map(|row| serde_json::from_value(row["capture"]["event_object"].clone()).unwrap())
        .collect()
}

fn assert_followup(g: &Game, source: ObjectId) {
    assert_eq!(g.state.rules.turn.step, TurnStep::EndCombat);
    let top = g.top().unwrap();
    assert_eq!(top.source, Some(source));
    assert!(matches!(
        top.kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Followup { .. },
            ..
        }
    ));
}

#[test]
fn delayed_event_damage_admits_a_directed_hit_to_the_bound_capture() {
    let ogre = compiled(&[OGRE], true).pop().unwrap();
    let [ability] = ogre.triggered.as_slice() else {
        panic!("expected one printed trigger");
    };
    let [Instruction::Kernel { node, .. }] = ability.program.instructions.as_slice() else {
        panic!("expected one creator instruction");
    };
    let Node::Delayed {
        capture_event_object: Some(EventObjectRole::CombatCounterpart),
        program,
        ..
    } = node
    else {
        panic!("expected a delayed capture of the combat counterpart");
    };
    let [Instruction::Kernel { node: body, .. }] = program.instructions.as_slice() else {
        panic!("expected one delayed instruction");
    };
    let Node::ForEach {
        var,
        over: Domain::Objects {
            set: SetExpr::Captured {},
        },
        body,
    } = body
    else {
        panic!("expected a loop over the captured object");
    };
    let Some(Verb::Damage {
        source: Ref::Source,
        hits,
    }) = body.verb()
    else {
        panic!("expected damage from the creating ability's source");
    };
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].to,
        [DamageTo::Ref {
            who: Ref::BoundVar { id: *var },
        }]
    );
    assert_eq!(hits[0].amount.as_fixed(), Some(&1.into()));
    let env = kir::Env {
        context: kir::Context::Triggered,
        source_zone: FunctioningZone::Battlefield,
        in_combat: ability.condition.only_in_combat(),
        granted: false,
        targets: &[],
        event: Some(&ability.condition),
        announced_x: false,
        single_cost_object: false,
        chosen_counter_removal: false,
    };
    let capabilities = kir::check(node, &env).unwrap().capabilities;
    assert!(capabilities.contains(&Capability::NoncombatDamageV1));
    assert!(!capabilities.contains(&Capability::BoardWipesV1));

    let mut wrong = node.clone();
    let Node::Delayed { program, .. } = &mut wrong else {
        unreachable!()
    };
    let [
        Instruction::Kernel {
            node: Node::ForEach { body, .. },
            ..
        },
    ] = program.instructions.as_mut_slice()
    else {
        unreachable!()
    };
    let Node::Do(Verb::Damage { hits, .. }) = body.as_mut() else {
        unreachable!()
    };
    hits[0].to = vec![DamageTo::Ref { who: Ref::Source }];
    assert_eq!(
        kir::check(&wrong, &env).unwrap_err(),
        kir::KirError::Unaudited("delayed event capture body".into())
    );
}

// CR 120.1, 400.7, 603.7c/e, 608.2h: the departed Ogre deals the hit
// only if the captured incarnation is still a legal damage recipient.
#[test]
fn delayed_event_control_uses_the_captured_blocker_and_the_normal_control_audit() {
    let entrancer = compiled(&[ENTRANCER], true).pop().unwrap();
    let [ability] = entrancer.triggered.as_slice() else {
        panic!("expected one printed trigger");
    };
    let [Instruction::Kernel { node, .. }] = ability.program.instructions.as_slice() else {
        panic!("expected one creator instruction");
    };
    let mut wrong = node.clone();
    let Node::Delayed {
        capture_from: None,
        capture_event_object: Some(EventObjectRole::CombatCounterpart),
        program,
        ..
    } = &mut wrong
    else {
        panic!("expected a delayed capture of the combat counterpart");
    };
    let [
        Instruction::Kernel {
            node:
                Node::Do(Verb::Continuous {
                    what: SetExpr::Captured {},
                    changes,
                    until,
                }),
            ..
        },
    ] = program.instructions.as_mut_slice()
    else {
        panic!("expected a continuous effect on the captured object");
    };
    assert_eq!(
        changes.as_slice(),
        [Change::Controller {
            player: PlayerExpr::you(kir::Context::Triggered),
        }]
    );
    assert_eq!(*until, Until::Indefinite);
    let env = kir::Env {
        context: kir::Context::Triggered,
        source_zone: FunctioningZone::Battlefield,
        in_combat: ability.condition.only_in_combat(),
        granted: false,
        targets: &[],
        event: Some(&ability.condition),
        announced_x: false,
        single_cost_object: false,
        chosen_counter_removal: false,
    };
    assert!(kir::check(node, &env).is_ok());
    assert!(kir::check(node, &kir::Env { event: None, ..env }).is_err());
    assert!(
        kir::check(
            node,
            &kir::Env {
                granted: true,
                ..env
            }
        )
        .is_err()
    );
    *until = Until::EndOfCombat;
    assert_eq!(
        kir::check(&wrong, &env).unwrap_err(),
        kir::KirError::Unaudited("gain control duration".into())
    );
}

// CR 400.7, 603.7c/e, 611.2a/c, 613.1b: the controller of the creating
// ability gains the same blocker if it still exists when the effect begins.

#[test]
fn medusa_captures_the_other_creature_in_both_block_orientations() {
    for seat in [0, 1] {
        let mut g = Game::new(prepare(
            board_with(compiled(&[MEDUSA, OX], false), TurnStep::PrecombatMain)
                .permanent_or_hand("Infernal Medusa", seat, seat, false)
                .permanent_or_hand("Yoked Ox", 1 - seat, 1 - seat, false),
        ));
        let medusa = Driver::object(&g, 0);
        let ox = Driver::object(&g, 1);
        if seat == 0 {
            block(&mut g, medusa, ox);
        } else {
            block(&mut g, ox, medusa);
        }
        settle(&mut g);
        assert_eq!(captured(&g), [ox]);
        drive(&mut g, &[], triggered);
        assert_followup(&g, medusa);
        settle(&mut g);
        assert_eq!(g.zone(medusa), Some(Zone::Battlefield));
        assert_eq!(
            g.zone(Driver::object(&g, 1)),
            Some(Zone::Graveyard {
                owner: PlayerId(1 - seat)
            })
        );
        assert_recoverable((&g).into());
    }
}

#[test]
fn a_phased_out_capture_is_skipped_when_the_delayed_trigger_resolves() {
    let mut g = Game::new(prepare(
        board(&[MEDUSA], TurnStep::PrecombatMain)
            .permanent_or_hand("Infernal Medusa", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 0, 0, false),
    ));
    let medusa = Driver::object(&g, 0);
    let attacker = Driver::object(&g, 1);
    block(&mut g, attacker, medusa);
    settle(&mut g);
    assert_eq!(captured(&g), [attacker]);
    assert_recoverable((&g).into());
    // Phasing is available through the engine's private test operation.
    g.phase_out_permanents(&[attacker]).unwrap();
    drive(&mut g, &[], triggered);
    assert_followup(&g, medusa);
    drive(&mut g, &[], |g| g.state.rules.stack.is_empty());
    assert!(g.current(attacker).unwrap().phased_out.is_some());
    assert_eq!(g.zone(attacker), Some(Zone::Battlefield));
    g.validate_trigger_state().unwrap();
}
