//! Delayed triggers capturing event objects: KIR audit checks (damage & gain-control) and runtime
//! capture in both block orientations + phased-out skip. CR 400.7, 511.2, 603.7a-c, 608.2k, 702.26b.
use super::*;
use mtg_contracts::{
    Capability,
    kir::{
        self, Change, DamageTo, Domain, EventObjectRole, Node, PlayerExpr, Ref, SetExpr, Until,
        Verb,
    },
};
use mtg_witness::{check, exec, record, setup};

const MEDUSA: &str = record!("2cf5ce1f-d5f6-44cd-96e5-87d990d7e770");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const OGRE: &str = record!("473c9f27-2091-4d87-b279-64b3662c9af8");
const ENTRANCER: &str = record!("50c8c7e2-1b45-44b2-a50b-3b514d4c4c42");

fn trig_env(a: &mtg_contracts::TriggeredAbility) -> kir::Env<'_> {
    kir::Env {
        context: kir::Context::Triggered,
        source_zone: FunctioningZone::Battlefield,
        in_combat: a.condition.only_in_combat(),
        linked_costs: &[],
        linked_type: false,
        aura: false,
        granted: false,
        targets: &[],
        event: a.condition.event(),
        announced_x: false,
        divided: false,
        single_cost_object: false,
        exiles_graveyard_source: false,
        chosen_counter_removal: false,
    }
}

fn captured(g: &Game) -> Vec<ObjectId> {
    let s: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    s["state"]["resolution_triggers"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|rows| rows.as_array().unwrap())
        .map(|r| serde_json::from_value(r["capture"]["event_object"].clone()).unwrap())
        .collect()
}

fn assert_followup(g: &Game, src: ObjectId) {
    let t = g.top().unwrap();
    assert!(
        g.turn().step == TurnStep::EndCombat
            && t.source == Some(src)
            && matches!(
                t.kind,
                StackKind::Triggered {
                    ability: EffectiveTriggerAbility::Followup { .. },
                    ..
                }
            )
    );
}

#[test]
fn delayed_event_object_kir_audits_and_runtime_captures() {
    // Ogre: delayed 1 dmg to captured combat counterpart; mutating target to Source fails KIR audit.
    let ogre = compiled(&[OGRE], true).pop().unwrap();
    let abil = &ogre.triggered[0];
    let Instruction::Kernel { node, .. } = &abil.program.instructions[0];
    assert!(
        matches!(node, Node::Delayed { capture_event_object: Some(EventObjectRole::CombatCounterpart), program, .. }
        if matches!(&program.instructions[0], Instruction::Kernel { node: Node::ForEach { var, over: Domain::Objects { set: SetExpr::Captured {} }, body }, .. }
            if matches!(body.verb(), Some(Verb::Damage { source: Ref::Source, hits })
                if hits.len() == 1 && hits[0].to == [DamageTo::Ref { who: Ref::BoundVar { id: *var } }] && hits[0].amount.as_fixed() == Some(&1.into()))))
    );
    let env = trig_env(abil);
    let caps = kir::check(node, &env).unwrap().capabilities;
    assert!(
        caps.contains(&Capability::NoncombatDamageV1) && !caps.contains(&Capability::BoardWipesV1)
    );
    let mut wrong = node.clone();
    if let Node::Delayed { program, .. } = &mut wrong
        && let Instruction::Kernel {
            node: Node::ForEach { body, .. },
            ..
        } = &mut program.instructions[0]
        && let Node::Do(Verb::Damage { hits, .. }) = body.as_mut()
    {
        hits[0].to = vec![DamageTo::Ref { who: Ref::Source }];
    }
    assert_eq!(
        kir::check(&wrong, &env).unwrap_err(),
        kir::KirError::Unaudited("delayed event capture body".into())
    );

    // Entrancer: delayed indefinite control change; fails without event, when granted, or with EndOfCombat.
    let ent = compiled(&[ENTRANCER], true).pop().unwrap();
    let abil = &ent.triggered[0];
    let Instruction::Kernel { node, .. } = &abil.program.instructions[0];
    let mut wrong = node.clone();
    if let Node::Delayed {
        capture_from: None,
        capture_event_object: Some(EventObjectRole::CombatCounterpart),
        program,
        ..
    } = &mut wrong
        && let Instruction::Kernel {
            node:
                Node::Do(Verb::Continuous {
                    what: SetExpr::Captured {},
                    changes,
                    until,
                }),
            ..
        } = &mut program.instructions[0]
    {
        assert!(
            changes.as_slice()
                == [Change::Controller {
                    player: PlayerExpr::you(kir::Context::Triggered)
                }]
                && *until == Until::Indefinite
        );
        *until = Until::EndOfCombat;
    } else {
        panic!();
    }
    let env = trig_env(abil);
    assert!(
        kir::check(node, &env).is_ok()
            && kir::check(node, &kir::Env { event: None, ..env }).is_err()
            && kir::check(
                node,
                &kir::Env {
                    granted: true,
                    ..env
                }
            )
            .is_err()
    );
    assert_eq!(
        kir::check(&wrong, &env).unwrap_err(),
        kir::KirError::Unaudited("gain control duration".into())
    );

    // Infernal Medusa captures Yoked Ox in both block orientations, destroys at EndCombat; phased-out skipped.
    for (board, script, gy) in [
        (
            "any; 0B Infernal Medusa; 1B Yoked Ox; libs Island*6",
            "atk 0->1; blk 1->0",
            "G1",
        ),
        (
            "any; 1B Infernal Medusa; 0B Yoked Ox; libs Island*6",
            "atk 1->1; blk 0->1",
            "G0",
        ),
    ] {
        let mut g = setup(&[MEDUSA, OX], board);
        let (med, ox) = (g.obj(0), g.obj(1));
        exec(&mut g, script);
        drive(&mut g, &[], triggered);
        exec(&mut g, "settle");
        assert_eq!(captured(&g), [ox]);
        drive(&mut g, &[], triggered);
        assert_followup(&g, med);
        exec(&mut g, "settle");
        check(&g, &format!("zone 0=B; zone 1={gy}"));
    }
    let mut g = setup(
        &[MEDUSA],
        "1B Infernal Medusa; 0B Colossal Dreadmaw; libs Island*6",
    );
    let (med, atk) = (g.obj(0), g.obj(1));
    exec(&mut g, "atk 1->1; blk 0->1");
    drive(&mut g, &[], triggered);
    exec(&mut g, "settle");
    assert_eq!(captured(&g), [atk]);
    g.phase_out_permanents(&[atk]).unwrap();
    drive(&mut g, &[], triggered);
    assert_followup(&g, med);
    drive(&mut g, &[], |g| g.state.rules.stack.is_empty());
    check(&g, "phased 1=y; zone 1=B");
    g.validate_trigger_state().unwrap();
}
