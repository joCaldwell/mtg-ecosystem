//! CR 400.7, 511.2, 603.7a–c, 608.2k, 702.26b: a delayed action
//! keeps the incarnation named by the creator's event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::Capability;
use mtg_contracts::kir::{
    self, Change, DamageTo, Domain, EventObjectRole, Node, PlayerExpr, Ref, SetExpr, Until, Verb,
};
use serde_json::{Value, json};

const SERPENTINE: &str = record!("bf0f3d2a-6b6a-4822-888d-1d897a8b5aea");
const VIPER: &str = record!("879fdcd8-62ea-4d39-abd4-44e6d82adf4d");
const MEDUSA: &str = record!("2cf5ce1f-d5f6-44cd-96e5-87d990d7e770");
const DRAGONFLY: &str = record!("8e3e5264-d472-41ce-ad65-a53f8b24fc40");
const COCKATRICE: &str = record!("af354337-424c-4c7e-8ca5-6149261368d2");
const BASILISK: &str = record!("effe239e-ade0-4ee2-99d7-f93b2f5ef585");
const BITE_DOWN: &str = record!("623903de-3c04-4745-9af3-d7ec9fb2574d");
const BLINK: &str = record!("a3ec6b5d-08ec-4ae0-b1db-c4b87a1849c7");
const ENTITY: &str = record!("17e905ca-c0bd-473d-95a7-e180ba5fea43");
const SONG: &str = record!("7c3944fa-7c86-4979-85a9-86196aa94594");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const OGRE: &str = record!("473c9f27-2091-4d87-b279-64b3662c9af8");
const ENTRANCER: &str = record!("50c8c7e2-1b45-44b2-a50b-3b514d4c4c42");
const ORRERY: &str = record!("60d640a4-032b-4279-ac75-8f200ca776fb");

#[test]
fn delayed_event_roles_lower_from_whole_cards_and_require_intrinsic_battlefield_proof() {
    // The event role lowers; the independent snow shell fence still applies.
    assert!(matches!(mtg_witness::compile_pinned(VIPER),
        mtg_compiler::CompileResult::Unsupported { path, reason }
            if path == "composition" && reason == "cell:shell:characteristics"
    ));
    for (raw, role, count) in [
        (SERPENTINE, EventObjectRole::Damaged, 1),
        (MEDUSA, EventObjectRole::CombatCounterpart, 2),
        (DRAGONFLY, EventObjectRole::CombatCounterpart, 1),
        (COCKATRICE, EventObjectRole::CombatCounterpart, 1),
        (BASILISK, EventObjectRole::Damaged, 1),
    ] {
        let def = compiled(&[raw], true).pop().unwrap();
        let mut delayed = 0;
        for ability in &def.triggered {
            for Instruction::Kernel { node, .. } in &ability.program.instructions {
                let Node::Delayed {
                    capture_from,
                    capture_event_object,
                    program,
                    ..
                } = node
                else {
                    continue;
                };
                delayed += 1;
                assert_eq!(*capture_from, None);
                assert_eq!(*capture_event_object, Some(role));
                assert!(matches!(
                    program.instructions.as_slice(),
                    [Instruction::Kernel {
                        node: Node::Do(Verb::Destroy {
                            what: SetExpr::Captured {},
                            ..
                        }),
                        ..
                    }]
                ));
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
                assert!(kir::check(node, &kir::Env { event: None, ..env }).is_err());
                let mut edited = node.clone();
                let Node::Delayed { capture_from, .. } = &mut edited else {
                    unreachable!()
                };
                *capture_from = Some(0);
                assert_eq!(
                    kir::check(&edited, &env).unwrap_err(),
                    kir::KirError::Unaudited(
                        "delayed trigger has multiple capture producers".into()
                    )
                );
            }
        }
        assert_eq!(delayed, count, "{}", def.name);
    }
}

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

fn cast_at(g: &mut Game, seat: u8, card: u32, targets: &[ObjectId], lands: &[u32]) {
    for _ in 0..3 {
        if Driver::request(g, u64::MAX).player == PlayerId(seat) {
            break;
        }
        Driver::pass(g);
    }
    assert_eq!(Driver::request(g, u64::MAX).player, PlayerId(seat));
    Driver::cast(g, CardId(card));
    let decision = Driver::request(g, u64::MAX);
    let answer = decision.entity_targets(
        targets
            .iter()
            .map(|&object| TargetEntity::Object { object })
            .collect(),
    );
    g.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(g, lands);
    let spell = g.top().unwrap().id;
    drive(g, &[], |g| {
        g.state.rules.stack.iter().all(|entry| entry.id != spell)
    });
}

fn checkpoint(g: &Game) -> Game {
    assert_recoverable_pending(g);
    restore_snapshot(g, &g.snapshot().unwrap())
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
fn a_departed_ogre_damages_only_its_live_damage_eligible_counterpart() {
    for (ogre_seat, response) in [
        (0, None),
        (1, None),
        (0, Some(("Momentary Blink", &[5, 6][..]))),
        (0, Some(("Song of the Dryads", &[5, 6, 7][..]))),
    ] {
        let recipient_seat = 1 - ogre_seat;
        let mut board = board_with(
            compiled(&[OGRE, BLINK, SONG, ORRERY], false),
            TurnStep::PrecombatMain,
        )
        .permanent_or_hand("Sawtooth Ogre", ogre_seat, ogre_seat, false)
        .permanent_or_hand("Colossal Dreadmaw", recipient_seat, recipient_seat, false)
        .permanent_or_hand("Colossal Dreadmaw", 2, 2, false);
        if let Some((name, _)) = response {
            board = board
                .permanent_or_hand(name, recipient_seat, recipient_seat, true)
                .permanent_or_hand("Vedalken Orrery", recipient_seat, recipient_seat, false)
                .permanent_or_hand("Plains", recipient_seat, recipient_seat, false)
                .permanent_or_hand("Forest", recipient_seat, recipient_seat, false)
                .permanent_or_hand("Forest", recipient_seat, recipient_seat, false);
        }
        let mut g = Game::new(prepare(board));
        let ogre = Driver::object(&g, 0);
        let counterpart = Driver::object(&g, 1);
        let decoy = Driver::object(&g, 2);
        if ogre_seat == 0 {
            block(&mut g, ogre, counterpart);
        } else {
            block(&mut g, counterpart, ogre);
        }
        assert_eq!(g.top().unwrap().source, Some(ogre));
        g = checkpoint(&g);
        settle(&mut g);
        assert_eq!(captured(&g), [counterpart]);
        g = checkpoint(&g);
        if ogre_seat == 1 {
            drive(&mut g, &[], |g| {
                matches!(g.next_test_decision().reason,
                    Reason::CombatDamage { source, .. } if source == counterpart)
            });
            let decision = Driver::request(&mut g, u64::MAX);
            assert_eq!(
                decision.candidates,
                [
                    Candidate::Object { object: ogre },
                    Candidate::Player {
                        player: PlayerId(1)
                    }
                ]
            );
            g.respond(
                decision.player,
                decision.id,
                Answer::Distribute {
                    amounts: vec![6.into(), 0.into()],
                },
            )
            .unwrap();
        }
        drive(&mut g, &[], triggered);
        assert_followup(&g, ogre);
        assert_eq!(g.top().unwrap().controller, PlayerId(ogre_seat));
        assert!(g.current(ogre).is_err());
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard {
                owner: PlayerId(ogre_seat),
            })
        );
        assert_eq!(g.current(counterpart).unwrap().marked_damage, 3.into());
        g = checkpoint(&g);
        if let Some((name, lands)) = response {
            cast_at(&mut g, recipient_seat, 3, &[counterpart], lands);
            let current = Driver::object(&g, 1);
            if name == "Momentary Blink" {
                assert_ne!(current, counterpart);
            } else {
                assert_eq!(current, counterpart);
                let changed = g.characteristics(current).unwrap();
                assert!(changed.has_type(CardKind::Land));
                assert!(!changed.has_type(CardKind::Creature));
            }
            assert_followup(&g, ogre);
            g = checkpoint(&g);
        }
        let groups_before = g
            .trace()
            .occurrences()
            .filter(|row| row.actual.damage.is_some())
            .count();
        settle(&mut g);
        let hits: Vec<_> = g
            .trace()
            .occurrences()
            .filter_map(|row| row.actual.damage.as_ref())
            .skip(groups_before)
            .flat_map(|damage| &damage.hits)
            .collect();
        if response.is_none() {
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].source.object, ogre);
            assert_eq!(hits[0].source.zone, Zone::Battlefield);
            assert_eq!(hits[0].controller, PlayerId(ogre_seat));
            assert_eq!(hits[0].amount, 1.into());
            assert_eq!(
                hits[0].recipient,
                DamageRecipient::Permanent {
                    object: counterpart
                }
            );
            assert_eq!(g.current(counterpart).unwrap().marked_damage, 4.into());
        } else {
            assert!(hits.is_empty());
        }
        assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Battlefield));
        assert_eq!(g.current(decoy).unwrap().marked_damage, 0.into());
        assert_recoverable((&g).into());
    }
}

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
fn a_departed_entrancer_wins_control_of_its_blocker_even_if_it_became_a_land() {
    for (response, lands, expected_controller) in [
        ("Song of the Dryads", &[5, 6, 7][..], PlayerId(0)),
        ("Momentary Blink", &[5, 6][..], PlayerId(1)),
    ] {
        let mut g = Game::new(prepare(
            board_with(
                compiled(&[ENTRANCER, BLINK, SONG, ORRERY], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Tolarian Entrancer", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand(response, 1, 1, true)
            .permanent_or_hand("Vedalken Orrery", 1, 1, false)
            .permanent_or_hand("Plains", 1, 1, false)
            .permanent_or_hand("Forest", 1, 1, false)
            .permanent_or_hand("Forest", 1, 1, false),
        ));
        let entrancer = Driver::object(&g, 0);
        let blocker = Driver::object(&g, 1);
        let decoy = Driver::object(&g, 2);
        block(&mut g, entrancer, blocker);
        assert_eq!(g.top().unwrap().source, Some(entrancer));
        assert_eq!(g.top().unwrap().controller, PlayerId(0));
        g = checkpoint(&g);
        settle(&mut g);
        assert_eq!(captured(&g), [blocker]);
        g = checkpoint(&g);

        drive(&mut g, &[], triggered);
        assert_followup(&g, entrancer);
        assert!(g.current(entrancer).is_err());
        assert_eq!(g.top().unwrap().controller, PlayerId(0));
        assert_eq!(g.current(blocker).unwrap().controller, PlayerId(1));
        g = checkpoint(&g);

        cast_at(&mut g, 1, 3, &[blocker], lands);
        let current = Driver::object(&g, 1);
        if response == "Song of the Dryads" {
            assert_eq!(current, blocker);
            let changed = g.characteristics(current).unwrap();
            assert!(changed.has_type(CardKind::Land));
            assert!(!changed.has_type(CardKind::Creature));
        } else {
            assert_ne!(current, blocker);
        }
        assert_followup(&g, entrancer);
        g = checkpoint(&g);
        assert_eq!(g.current(current).unwrap().controller, PlayerId(1));
        settle(&mut g);
        assert_eq!(g.current(current).unwrap().controller, expected_controller);
        assert_eq!(g.current(decoy).unwrap().controller, PlayerId(1));
        assert_recoverable((&g).into());

        for seat in [1, 2, 3, 0] {
            drive(&mut g, &[], |g| {
                g.state.rules.turn_owner == PlayerId(seat)
                    && g.state.rules.turn.step == TurnStep::PrecombatMain
            });
            assert_eq!(g.current(current).unwrap().controller, expected_controller);
            assert_eq!(g.current(decoy).unwrap().controller, PlayerId(1));
        }
    }
}

fn reject_capture(g: &Game, capture: Value, expected: &str) {
    let mut snapshot: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let original = snapshot["state_sha256"].clone();
    snapshot["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap()["capture"] = capture;
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    assert_ne!(original, snapshot["state_sha256"]);
    let error = Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string())
        .err()
        .expect("forged capture restored");
    assert!(error.contains(expected), "{error}");
}

#[test]
fn the_creator_binding_authenticates_the_role_on_the_stack_and_detached() {
    let mut g = Game::new(prepare(
        board(&[SERPENTINE], TurnStep::PrecombatMain)
            .permanent_or_hand("Serpentine Basilisk", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Plains", 1, 1, false),
    ));
    let dealer = Driver::object(&g, 0);
    let recipient = Driver::object(&g, 1);
    let bystander = Driver::object(&g, 2);
    block(&mut g, dealer, recipient);
    let creator = g.top().unwrap().id;
    for _ in 0..4 {
        Driver::pass(&mut g);
    }
    for _ in 0..32 {
        if !g.state.rules.resolution_triggers.is_empty() {
            break;
        }
        assert_eq!(
            g.advance(Budget::new(1)),
            Advance::Suspended {
                required_minimum: 1
            }
        );
    }
    assert_eq!(captured(&g), [recipient]);
    assert!(g.state.rules.stack.iter().any(|entry| entry.id == creator));
    g = checkpoint(&g);
    let future = ObjectId {
        incarnation: recipient.incarnation + 1,
        ..recipient
    };
    for wrong in [dealer, bystander, future] {
        reject_capture(
            &g,
            json!({"event_object": wrong}),
            "delayed event object capture invariant",
        );
    }
    for wrong in [
        Value::Null,
        json!({"watched": recipient}),
        json!({"created": [recipient]}),
    ] {
        reject_capture(
            &g,
            wrong,
            "delayed trigger is missing its event object capture",
        );
    }

    g.concede(PlayerId(0)).unwrap();
    assert_eq!(
        g.advance(Budget::new(1)),
        Advance::Suspended {
            required_minimum: 1
        }
    );
    assert!(g.state.rules.detached.contains_key(&creator));
    assert_eq!(captured(&g), [recipient]);
    g = checkpoint(&g);
    reject_capture(
        &g,
        json!({"event_object": bystander}),
        "delayed event object capture invariant",
    );
    assert_recoverable((&g).into());
}

#[test]
fn a_delayed_destroy_keeps_the_original_object_across_both_resolutions() {
    for blink_before_registration in [None, Some(true), Some(false)] {
        let mut g = Game::new(prepare(
            board_with(
                compiled(&[SERPENTINE, BLINK], false),
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Serpentine Basilisk", 0, 0, false)
            .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
            .permanent_or_hand("Momentary Blink", 1, 1, true)
            .permanent_or_hand("Plains", 1, 1, false)
            .permanent_or_hand("Plains", 1, 1, false),
        ));
        let basilisk = Driver::object(&g, 0);
        let dreadmaw = Driver::object(&g, 1);
        block(&mut g, basilisk, dreadmaw);
        assert!(g.current(basilisk).is_err());
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        assert!(matches!(
            g.top().unwrap().kind,
            StackKind::Triggered {
                ability: EffectiveTriggerAbility::Intrinsic { index: 0 },
                ..
            }
        ));
        g = checkpoint(&g);
        if blink_before_registration == Some(true) {
            cast_at(&mut g, 1, 2, &[dreadmaw], &[3, 4]);
        }
        settle(&mut g);
        assert_eq!(captured(&g), [dreadmaw]);
        g = checkpoint(&g);
        if blink_before_registration == Some(false) {
            cast_at(&mut g, 1, 2, &[dreadmaw], &[3, 4]);
        }
        drive(&mut g, &[], triggered);
        assert_followup(&g, basilisk);
        g = checkpoint(&g);
        settle(&mut g);
        let current = Driver::object(&g, 1);
        if blink_before_registration.is_some() {
            assert_ne!(current, dreadmaw);
            assert_eq!(g.zone(current), Some(Zone::Battlefield));
        } else {
            assert_eq!(
                g.zone(current),
                Some(Zone::Graveyard { owner: PlayerId(1) })
            );
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn a_block_counterpart_remains_captured_after_it_becomes_a_wall() {
    let mut g = Game::new(prepare(
        board_with(
            compiled(&[COCKATRICE, ENTITY], false),
            TurnStep::PrecombatMain,
        )
        .permanent_or_hand("Cockatrice", 1, 1, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Mirror Entity", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false),
    ));
    let cockatrice = Driver::object(&g, 0);
    let attacker = Driver::object(&g, 1);
    let entity = Driver::object(&g, 2);
    block(&mut g, attacker, cockatrice);
    assert!(!g.characteristics(attacker).unwrap().has_subtype("Wall"));
    settle(&mut g);
    assert_eq!(captured(&g), [attacker]);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: entity,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::answer(&mut g, 1, Answer::Number { value: 3.into() });
    Driver::pay(&mut g, &[3, 4, 5]);
    settle(&mut g);
    assert!(g.characteristics(attacker).unwrap().has_subtype("Wall"));
    drive(&mut g, &[], triggered);
    assert_followup(&g, cockatrice);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(g.zone(entity), Some(Zone::Battlefield));
    assert_recoverable((&g).into());
}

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
    g.phase_out_permanents(phasing::PhaseSelection::Target(attacker))
        .unwrap();
    drive(&mut g, &[], triggered);
    assert_followup(&g, medusa);
    drive(&mut g, &[], |g| g.state.rules.stack.is_empty());
    assert!(g.current(attacker).unwrap().phased_out.is_some());
    assert_eq!(g.zone(attacker), Some(Zone::Battlefield));
    g.validate_trigger_state().unwrap();
}

fn basilisk_game(step: TurnStep, double: bool) -> Game {
    let mut board = board_with(compiled(&[BASILISK, BITE_DOWN, SONG], false), step)
        .permanent_or_hand("Lowland Basilisk", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
        .permanent_or_hand("Colossal Dreadmaw", 2, 2, false)
        .permanent_or_hand("Bite Down", 0, 0, true)
        .permanent_or_hand(
            if double {
                "Bite Down"
            } else {
                "Song of the Dryads"
            },
            0,
            0,
            true,
        );
    for _ in 0..5 {
        board = board.permanent_or_hand("Forest", 0, 0, false);
    }
    Game::new(prepare(board))
}

#[test]
fn main_phase_damage_registers_for_the_upcoming_combat_and_keeps_a_changed_permanent() {
    let mut g = basilisk_game(TurnStep::PrecombatMain, false);
    let basilisk = Driver::object(&g, 0);
    let recipient = Driver::object(&g, 1);
    let other = Driver::object(&g, 2);
    cast_at(&mut g, 0, 3, &[basilisk, recipient], &[5, 6]);
    settle(&mut g);
    assert_eq!(captured(&g), [recipient]);
    cast_at(&mut g, 0, 4, &[recipient], &[7, 8, 9]);
    let changed = g.characteristics(recipient).unwrap();
    assert!(changed.has_type(CardKind::Land));
    assert!(!changed.has_type(CardKind::Creature));
    drive(&mut g, &[], triggered);
    assert_followup(&g, basilisk);
    assert_eq!(g.state.rules.turn_owner, PlayerId(0));
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
    assert_eq!(g.zone(basilisk), Some(Zone::Battlefield));
    assert_eq!(g.zone(other), Some(Zone::Battlefield));
    assert_recoverable((&g).into());
}

#[test]
fn registrations_during_end_of_combat_wait_and_keep_separate_invocations() {
    let mut g = basilisk_game(TurnStep::EndCombat, true);
    let source = Driver::object(&g, 0);
    let first = Driver::object(&g, 1);
    let second = Driver::object(&g, 2);
    for (card, recipient, lands) in [(3, first, [5, 6]), (4, second, [7, 8])] {
        cast_at(&mut g, 0, card, &[source, recipient], &lands);
        settle(&mut g);
    }
    assert_eq!(captured(&g), [first, second]);
    g = checkpoint(&g);
    let mut snapshot: Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    snapshot["state"]["resolution_triggers"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .next()
        .unwrap()["capture"]["event_object"] = json!(second);
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    assert!(Game::restore(g.prepared.as_ref().clone(), &snapshot.to_string()).is_err());

    for _ in 0..256 {
        let decision = Driver::request(&mut g, u64::MAX);
        if triggered(&g) {
            break;
        }
        assert!(g.state.rules.turn.number <= 2);
        for recipient in [first, second] {
            assert_eq!(g.zone(recipient), Some(Zone::Battlefield));
        }
        let answer = match decision.reason {
            Reason::Priority => mtg_witness::temporary::pass(&decision),
            Reason::Attackers => decision.attack(vec![]),
            Reason::OrderTriggers => Answer::Order { order: vec![0, 1] },
            reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(decision.player, decision.id, answer).unwrap();
    }
    assert_eq!(g.state.rules.turn_owner, PlayerId(1));
    assert_followup(&g, source);
    g = checkpoint(&g);
    settle(&mut g);
    for recipient in [first, second] {
        assert!(matches!(
            g.zone(Driver::object(&g, recipient.card.0)),
            Some(Zone::Graveyard { .. })
        ));
    }
    assert_recoverable((&g).into());
    for seat in [2, 3] {
        drive(&mut g, &[], |g| {
            g.state.rules.turn_owner == PlayerId(seat)
                && g.state.rules.turn.step == TurnStep::PrecombatMain
        });
        assert!(g.state.rules.stack.is_empty());
        assert_eq!(captured(&g), [first, second]);
    }
    assert!(
        g.state
            .rules
            .history
            .records
            .iter()
            .all(|record| record.turn > 1)
    );
    assert_recoverable((&g).into());
}
