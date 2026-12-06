use super::*;
use mtg_compiler::compile_frozen_witness as compile_fixture;
use mtg_contracts::canonical;
use mtg_core::{Budget, Game, MatchConfig, ObjectId, Prepared, QueryResult, QueryValue};
#[cfg(test)]
mod reactive_tests {}

#[cfg(test)]
mod board {
    use super::*;
    pub(super) fn view() -> PermittedView {
        let p = Prepared::admit_pod(
            mtg_compiler::catalog::embedded_catalog("match").unwrap(),
            MatchConfig::for_profile("commander-foundations-v1", [3; 32], PlayerId(3)).unwrap(),
        )
        .unwrap();
        let mut g = Game::new(p);
        g.advance(Budget::unlimited());
        let QueryResult::Complete(QueryValue::Observation(o)) =
            g.observe(PlayerId(3), Budget::unlimited())
        else {
            panic!("view")
        };
        let mut v = o.view;
        v.objects.clear();
        v.stack.clear();
        v.commanders.clear();
        v
    }
    pub(super) fn card(c: &Catalog, name: &str, owner: u8, zone: Zone) -> VisibleObject {
        let d = c.definitions.iter().find(|d| d.name == name).unwrap();
        VisibleObject {
            entry_selection: None,
            faces: None,
            face_down: false,
            exiled_by: None,
            phased_out: false,
            entered_this_turn: false,
            mana_ability_used: None,
            attached_to: None,
            attached_player: None,
            attachments: vec![],
            keywords: d.keywords.clone(),
            granted_abilities: vec![],
            restrictions: vec![],
            activation_ban: None,
            token: None,
            loyalty_counters: 0.into(),
            loyalty_used_this_turn: false,
            plus_one_counters: 0.into(),
            counters: vec![],
            characteristics: Some(d.characteristics.clone()),
            names: Some(vec![d.name.clone()]),
            marked_damage: 0.into(),
            attack_ready: true,
            handle: ObjectHandle(name.into()),
            oracle_id: d.oracle_id.clone(),
            owner: PlayerId(owner),
            controller: PlayerId(owner),
            zone,
            tapped: false,
        }
    }
}

fn strategy(c: &Catalog) -> Strategy<'_> {
    Strategy::new(c, Policy::Develop, [0; 4])
}
fn pick_fixture(
    player: PlayerId,
    reason: Reason<Viewer>,
    candidates: Vec<Candidate<Viewer>>,
    roles: Vec<mtg_core::SlotRole>,
    rules: Vec<JointRule>,
) -> Decision<Viewer> {
    let allowed: Vec<_> = (0..candidates.len() as u32).collect();
    let slots = roles
        .into_iter()
        .map(|role| mtg_core::Slot {
            role,
            allowed: allowed.clone(),
            subject: None,
            min: 1,
            max: 1,
            repeat: false,
        })
        .collect();
    Decision {
        id: mtg_core::DecisionToken("policy-fixture".into()),
        player,
        reason,
        candidates,
        shape: Shape::Pick { slots, rules },
    }
}
fn targets(
    player: PlayerId,
    specs: &[mtg_contracts::TargetSpec],
    objects: Vec<ObjectHandle>,
) -> Decision<Viewer> {
    pick_fixture(
        player,
        Reason::Targets {
            specs: specs.to_vec(),
        },
        objects
            .into_iter()
            .map(|object| Candidate::Object { object })
            .collect(),
        (0..specs.len() as u32)
            .map(|spec| mtg_core::SlotRole::Target { spec })
            .collect(),
        vec![],
    )
}
fn observation(view: PermittedView) -> Observation {
    Observation {
        observation_version: mtg_core::formats::OBSERVATION_VERSION,
        decision_context: None,
        decision: None,
        view,
    }
}

macro_rules! entry_record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

fn entry_catalog(records: &[&str]) -> Catalog {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    for record in records {
        let lowered = compile_fixture(mtg_compiler::fixtures::CURRENT_HEADER, record);
        let mtg_compiler::CompileResult::Lowered { definition } = lowered else {
            panic!("entry choice fixture failed to lower: {lowered:?}");
        };
        insert_mana_fixture(&mut catalog, *definition);
    }
    catalog
}

fn entry_observation(
    catalog: &Catalog,
    source: &str,
    candidates: Vec<Candidate<Viewer>>,
) -> Observation {
    let mut view = board::view();
    let owner = view.viewer;
    let card = board::card(catalog, source, owner.0, Zone::Hand { owner });
    let object = card.handle.clone();
    view.objects.push(card);
    let mut decision = pick_fixture(
        owner,
        Reason::Replacement {
            affected: Some(PlayerTargetEntity::Object {
                object: object.clone(),
            }),
        },
        candidates,
        vec![mtg_core::SlotRole::Choice],
        vec![],
    );
    let Shape::Pick { slots, .. } = &mut decision.shape else {
        unreachable!()
    };
    slots[0].subject = Some(decision.candidates.len() as u32);
    decision.candidates.push(Candidate::Object { object });
    let mut observation = observation(view);
    observation.decision = Some(decision);
    observation
}

fn entry_pick(catalog: &Catalog, observation: &Observation, deck: &[&str]) -> Candidate<Viewer> {
    let decision = observation.decision.as_ref().unwrap();
    let Shape::Pick { slots, .. } = &decision.shape else {
        unreachable!()
    };
    let own_deck = deck.iter().map(|name| {
        catalog
            .definitions
            .iter()
            .find(|d| d.name == *name)
            .unwrap()
            .oracle_id
            .as_str()
    });
    let pick = crate::policy::entry_choice::pick(
        catalog,
        &observation.view,
        decision,
        &slots[0],
        own_deck,
    )
    .expect("entry choice policy handles the offered values");
    decision.candidate(pick).unwrap().clone()
}

fn creature_type(name: &str) -> Candidate<Viewer> {
    Candidate::CreatureType {
        kind: kir::CreatureType::from_name(name).unwrap(),
    }
}

#[test]
fn entry_choice_tribal_lands_prefer_their_own_decks_goblins() {
    let catalog = entry_catalog(&[
        entry_record!("584b15f2-6ae9-413a-8b8d-9244dbea4878"),
        entry_record!("79ba18fd-f184-43c1-86df-56ee18ce806c"),
        entry_record!("50608184-90d3-43d2-a221-deb186c78323"),
        entry_record!("343ecf2f-0bbc-4840-8fb3-f5f61b26e76f"),
    ]);
    for source in ["Unclaimed Territory", "Secluded Courtyard"] {
        let mut candidates: Vec<_> = kir::CreatureType::all()
            .map(|kind| Candidate::CreatureType { kind })
            .collect();
        for deck in [
            ["Goblin Piker", "Swab Goblin", "Elvish Visionary"],
            ["Elvish Visionary", "Swab Goblin", "Goblin Piker"],
        ] {
            let observation = entry_observation(&catalog, source, candidates.clone());
            assert_eq!(
                entry_pick(&catalog, &observation, &deck),
                creature_type("Goblin")
            );
            assert_eq!(
                entry_pick(&catalog, &observation, &["Goblin Piker"]),
                creature_type("Goblin")
            );
            candidates.reverse();
        }
    }
}

#[test]
fn entry_choice_engineered_plague_prefers_visible_opponents() {
    let catalog = entry_catalog(&[
        entry_record!("dc8210b4-8e17-4156-994b-e95e215e3e34"),
        entry_record!("50608184-90d3-43d2-a221-deb186c78323"),
    ]);
    let mut observation = entry_observation(
        &catalog,
        "Engineered Plague",
        vec![
            creature_type("Goblin"),
            creature_type("Bear"),
            creature_type("Elf"),
        ],
    );
    let deck = ["Goblin Piker", "Grizzly Bears"];
    assert_eq!(
        entry_pick(&catalog, &observation, &deck),
        creature_type("Elf")
    );

    let bear = board::card(&catalog, "Grizzly Bears", 0, Zone::Battlefield);
    let mut phased = board::card(&catalog, "Goblin Piker", 0, Zone::Battlefield);
    phased.phased_out = true;
    let exiled = board::card(&catalog, "Goblin Piker", 1, Zone::Exile);
    observation.view.objects.extend([bear, phased, exiled]);
    assert_eq!(
        entry_pick(&catalog, &observation, &deck),
        creature_type("Bear")
    );
    let decision = observation.decision.as_ref().unwrap();
    assert_eq!(
        strategy(&catalog).choose(&observation).unwrap(),
        decision.pick_one(&creature_type("Bear")).unwrap(),
    );
}

#[test]
fn entry_choice_mono_green_deck_names_green() {
    let catalog = entry_catalog(&[entry_record!("716632dd-2947-4641-a1db-50e0a2b0b4e8")]);
    let observation = entry_observation(
        &catalog,
        "Hall of Triumph",
        [Color::W, Color::U, Color::B, Color::R, Color::G]
            .into_iter()
            .map(|color| Candidate::Color { color })
            .collect(),
    );
    assert_eq!(
        entry_pick(
            &catalog,
            &observation,
            &["Grizzly Bears", "Elvish Visionary", "Forest"]
        ),
        Candidate::Color { color: Color::G },
    );
}

fn stack_spell(v: &mut PermittedView, c: &Catalog, name: &str, controller: u8) {
    let o = board::card(c, name, controller, Zone::Stack);
    v.stack.push(VisibleStackEntry {
        mode_mask: None,
        chosen_modes: None,
        spell_copy: false,
        flashback: false,
        hybrid_colors: vec![],
        selected_additional_costs: None,
        x: None,
        mana_value: None,
        triggered: None,
        entity_targets: vec![],
        handle: Some(StackHandle(name.into())),
        stack_targets: vec![],
        spell: Some(o.handle.clone()),
        ability: None,
        player_targets: vec![],
        controller: PlayerId(controller),
        cast_complete: true,
        targets: vec![],
    });
    v.objects.push(o);
}

#[test]
fn split_development_plays_a_land_first_and_retries_only_the_other_half() {
    let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/fcdeb83f-531c-4087-9254-7f19eb065f00.json"),
    ) else {
        panic!("expected the frozen split spell")
    };
    insert_mana_fixture(&mut catalog, *definition);

    let mut v = board::view();
    let seat = v.viewer;
    v.active = Some(seat);
    v.turn.step = TurnStep::PrecombatMain;
    let hand = Zone::Hand { owner: seat };
    let mut spell = board::card(&catalog, "Assault", seat.0, hand);
    let printed = catalog.definition_by_oracle_id(&spell.oracle_id).unwrap();
    spell.characteristics = Some(printed.card_characteristics().into_owned());
    spell.faces = serde_json::from_value(serde_json::json!({
        "layout": printed.layout, "front_name": printed.name,
        "back_name": printed.back_face.as_ref().unwrap().name, "active_face": null
    }))
    .unwrap();
    let land = board::card(&catalog, "Forest", seat.0, hand);
    let front = Action::Cast {
        card: spell.handle.clone(),
    };
    let back = Action::CastBackFace {
        card: spell.handle.clone(),
    };
    let play = Action::PlayLand {
        object: land.handle.clone(),
    };
    v.objects.extend([spell, land]);
    let player = v.players.iter_mut().find(|p| p.player == seat).unwrap();
    player.mana.insert(Color::R, 3.into());
    player.mana.insert(Color::G, 1.into());
    let mut obs = observation(v);
    obs.decision = Some(pick_fixture(
        seat,
        Reason::Priority,
        [play.clone(), front.clone(), back.clone()]
            .into_iter()
            .map(|action| Candidate::Action { action })
            .collect(),
        vec![mtg_core::SlotRole::Choice],
        vec![],
    ));
    let mut policy = strategy(&catalog);
    assert_eq!(policy.priority(&obs).unwrap(), play);
    obs.view.turn.lands_played = 1;
    assert_eq!(policy.priority(&obs).unwrap(), front);
    policy.memory.payment.abandoned(seat);
    assert_eq!(policy.priority(&obs).unwrap(), back);
    policy.memory.payment.abandoned(seat);
    assert_eq!(policy.priority(&obs).unwrap(), Action::Pass);
}

#[test]
fn selective_set_damage_uses_the_stack_controller_and_scores_lethal_recipients() {
    for (to, hits_controller, score) in [
        (
            kir::DamageTo::Players {
                players: kir::PlayerExpr::opponents(kir::Context::Spell),
            },
            false,
            i64::MAX,
        ),
        (
            kir::DamageTo::Ref {
                who: kir::Ref::controller(kir::Context::Spell),
            },
            true,
            i64::MIN,
        ),
    ] {
        let mut catalog = mtg_compiler::catalog::embedded_catalog("match").unwrap();
        let card = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Lightning Bolt")
            .unwrap();
        let program = card.spell.as_mut().unwrap();
        program.targets.clear();
        program.instructions = vec![I::act(
            kir::Verb::damage(kir::Ref::Source, to, kir::Amount::fixed(2)),
            0,
        )];
        let mut view = board::view();
        for player in &mut view.players {
            player.life = 2.into();
        }
        let controller = PlayerId(0);
        stack_spell(&mut view, &catalog, "Lightning Bolt", controller.0);
        let policy = strategy(&catalog);
        let target = |player| PlayerTargetEntity::Player { player };
        assert_eq!(
            policy.incoming_damage(&view, &target(controller)),
            Quantity::from(if hits_controller { 2 } else { 0 })
        );
        assert_eq!(
            policy.incoming_damage(&view, &target(view.viewer)),
            Quantity::from(if hits_controller { 0 } else { 2 })
        );
        let (_, program) = policy.top_program(&view).unwrap();
        assert_eq!(
            policy.wipe_score(&view, program, &0.into()),
            Some(score.into())
        );
    }
}

#[test]
fn tap_cantrip_policy_consumes_admitted_program_and_offered_candidates() {
    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = board::view();
    v.active = Some(v.viewer);
    v.turn.step = TurnStep::PrecombatMain;
    v.turn.lands_played = 1;
    v.players
        .iter_mut()
        .find(|p| p.player == v.viewer)
        .unwrap()
        .mana
        .insert(Color::W, 2.into());
    let mut enemy = board::card(&c, "Isamaru, Hound of Konda", 0, Zone::Battlefield);
    enemy.handle = ObjectHandle("enemy-isamaru".into());
    let mut own = board::card(&c, "Isamaru, Hound of Konda", v.viewer.0, Zone::Battlefield);
    own.handle = ObjectHandle("own-isamaru".into());
    v.objects = vec![
        board::card(
            &c,
            "Pressure Point",
            v.viewer.0,
            Zone::Hand { owner: v.viewer },
        ),
        enemy,
        own,
    ];
    let d = c
        .definitions
        .iter()
        .find(|d| d.name == "Pressure Point")
        .unwrap();
    let p = d.spell.as_ref().unwrap();
    let before = canonical(&v).unwrap();
    assert_eq!(
        strategy(&c).priority(&observation(v.clone())).unwrap(),
        Action::Cast {
            card: ObjectHandle("Pressure Point".into())
        }
    );
    assert_eq!(
        strategy(&c).object_target(&v, d, p, &p.targets[0], None),
        Some(ObjectHandle("enemy-isamaru".into()))
    );
    assert_eq!(
        strategy(&c).object_target(
            &v,
            d,
            p,
            &p.targets[0],
            Some(&[ObjectHandle("own-isamaru".into())])
        ),
        None
    );
    assert_eq!(canonical(&v).unwrap(), before);
    v.objects[1].tapped = true;
    assert!(
        strategy(&c).definition_ready(&v, d),
        "the cantrip remains legal on an already-tapped creature"
    );
    v.objects[1].zone = Zone::Graveyard { owner: PlayerId(0) };
    assert!(!strategy(&c).definition_ready(&v, d));
}

#[test]
fn mana_planner_preserves_flexible_source_for_the_second_color() {
    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = board::view();
    v.objects = vec![
        board::card(&c, "Birds of Paradise", v.viewer.0, Zone::Battlefield),
        board::card(&c, "Plains", v.viewer.0, Zone::Battlefield),
    ];
    let plan = mana_policy::plan_for(
        &c,
        &v,
        &ManaCost {
            generic: 0.into(),
            colored: vec![Color::W, Color::U],
        },
        None,
    )
    .unwrap();
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[0].source, ObjectHandle("Plains".into()));
    assert_eq!(plan[1].source, ObjectHandle("Birds of Paradise".into()));
    assert_eq!(plan[1].color, Some(Color::U));
}

#[test]
fn optional_effect_uses_the_bound_target_slot_and_entity_targets_spread() {
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = board::view();
    v.objects = vec![board::card(&c, "Storm Crow", 0, Zone::Battlefield)];
    stack_spell(&mut v, &c, "Lightning Bolt", 3);
    let bolt = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap();
    let p = bolt.spell.as_mut().unwrap();
    p.instructions = vec![
        I::pump(kir::SetExpr::target(0), 1.into(), 1.into(), 0),
        I::Kernel {
            node: kir::Node::Optional {
                chooser: kir::PlayerExpr::you(kir::Context::Spell),
                node: Box::new(kir::Node::Do(kir::Verb::Destroy {
                    what: kir::SetExpr::target(1),
                    regeneration_forbidden: false,
                })),
            },
            source_block: 0,
        },
    ];
    v.stack.last_mut().unwrap().targets = vec![
        mtg_core::VisibleTarget {
            announced: ObjectHandle("gone".into()),
            current: None,
        },
        mtg_core::VisibleTarget {
            announced: ObjectHandle("Storm Crow".into()),
            current: Some(ObjectHandle("Storm Crow".into())),
        },
    ];
    assert!(strategy(&c).optional_effect(&v, None));
    let bolt = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Lightning Bolt")
        .unwrap();
    let p = bolt.spell.as_mut().unwrap();
    p.instructions = vec![
        I::act(
            kir::Verb::damage(
                kir::Ref::Source,
                kir::DamageTo::Ref {
                    who: kir::Ref::Target { slot: 0 },
                },
                kir::Amount::fixed(3),
            ),
            0,
        ),
        I::act(
            kir::Verb::damage(
                kir::Ref::Source,
                kir::DamageTo::Ref {
                    who: kir::Ref::Target { slot: 1 },
                },
                kir::Amount::fixed(3),
            ),
            0,
        ),
    ];
    let mut second = p.targets[0].clone();
    second.slot = 1;
    second.selection_id = "second".into();
    p.targets.push(second);
    let mut o = observation(v);
    o.decision = Some(pick_fixture(
        o.view.viewer,
        Reason::Targets {
            specs: p.targets.clone(),
        },
        vec![
            Candidate::Player {
                player: PlayerId(0),
            },
            Candidate::Player {
                player: PlayerId(1),
            },
        ],
        vec![
            mtg_core::SlotRole::Target { spec: 0 },
            mtg_core::SlotRole::Target { spec: 1 },
        ],
        vec![JointRule::Distinct { slots: vec![0, 1] }],
    ));
    let Answer::Pick { picks } = strategy(&c).choose(&o).unwrap() else {
        panic!("expected indexed targets")
    };
    assert_eq!(picks.len(), 2);
    assert!(picks.iter().all(|pick| pick.len() == 1 && pick[0] < 2));
    assert_ne!(picks[0], picks[1]);
}

#[test]
fn generic_policy_develops_flash_at_opponents_end_and_chooses_legends() {
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = board::view();
    let viewer = v.viewer;
    let d = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    d.keywords.push(mtg_contracts::KeywordAbility::Flash);
    d.spell.as_mut().unwrap().timing = mtg_contracts::SpellTiming::Instant;
    d.characteristics.mana_cost = ManaCost {
        generic: 0.into(),
        colored: vec![],
    };
    d.capabilities = d.requirements();
    d.validate().unwrap();
    v.active = Some(PlayerId((viewer.0 + 1) % 4));
    v.turn.step = TurnStep::End;
    v.objects = vec![board::card(
        &c,
        "Grizzly Bears",
        viewer.0,
        Zone::Hand { owner: viewer },
    )];
    assert_eq!(
        strategy(&c).priority(&observation(v.clone())).unwrap(),
        Action::Cast {
            card: ObjectHandle("Grizzly Bears".into())
        }
    );
    c.definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap()
        .keywords
        .clear();
    assert_eq!(
        strategy(&c).priority(&observation(v)).unwrap(),
        Action::Pass
    );
    let mut o = observation(board::view());
    o.decision = Some(pick_fixture(
        viewer,
        Reason::LegendRule { previous: vec![] },
        ["one", "two"]
            .map(|name| Candidate::Object {
                object: ObjectHandle(name.into()),
            })
            .into(),
        vec![mtg_core::SlotRole::Choice],
        vec![],
    ));
    assert_eq!(
        strategy(&c).choose(&o).unwrap(),
        Answer::Pick {
            picks: vec![vec![1]]
        }
    );
}

// Public payload policy probes, not accepted-input engine games or replay.

// Public IR/observation probes, not accepted-input games or replay evidence.

// Synthetic public payload probes over the admitted complete source catalog;
// these do not claim accepted-pod gameplay or replay coverage.
mod permanent_owner_hand_policy_tests {
    use super::*;

    fn fixture(name: &str, target: &str) -> (Catalog, PermittedView) {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let d = c.definitions.iter().find(|d| d.name == name).unwrap();
        assert!(
            d.capabilities
                .contains(&mtg_contracts::Capability::PermanentOwnerHandMoveV1)
        );
        let mut v = board::view();
        v.active = Some(v.viewer);
        v.turn_owner = v.viewer;
        v.priority = Some(v.viewer);
        v.turn.step = TurnStep::PrecombatMain;
        v.turn.lands_played = 1;
        v.players
            .iter_mut()
            .find(|p| p.player == v.viewer)
            .unwrap()
            .mana = BTreeMap::from([(Color::U, 1.into()), (Color::C, 2.into())]);
        v.objects = vec![
            board::card(&c, name, v.viewer.0, Zone::Hand { owner: v.viewer }),
            board::card(&c, "Grizzly Bears", v.viewer.0, Zone::Battlefield),
            board::card(&c, target, 0, Zone::Battlefield),
        ];
        v.objects[2].owner = v.viewer; // Harmful preference follows control, not ownership.
        (c, v)
    }

    #[test]
    fn permanent_bounce_develops_against_opposing_noncreatures_and_honors_offered_targets() {
        for (name, target) in [("Regress", "Island"), ("Disperse", "Sol Ring")] {
            let (c, mut v) = fixture(name, target);
            let d = c.definitions.iter().find(|d| d.name == name).unwrap();
            let p = d.spell.as_ref().unwrap();
            let selected = ObjectHandle(target.into());
            let before = canonical(&v).unwrap();
            assert_eq!(
                strategy(&c).priority(&observation(v.clone())).unwrap(),
                Action::Cast {
                    card: ObjectHandle(name.into())
                }
            );
            assert_eq!(
                strategy(&c).object_target(&v, d, p, &p.targets[0], None),
                Some(selected.clone())
            );
            assert_eq!(
                strategy(&c).object_target(
                    &v,
                    d,
                    p,
                    &p.targets[0],
                    Some(std::slice::from_ref(&selected))
                ),
                Some(selected.clone())
            );
            assert_eq!(
                strategy(&c).object_target(
                    &v,
                    d,
                    p,
                    &p.targets[0],
                    Some(&[ObjectHandle("Grizzly Bears".into())])
                ),
                None
            );
            assert_eq!(canonical(&v).unwrap(), before);

            let unsummon = c.definitions.iter().find(|d| d.name == "Unsummon").unwrap();
            let old = unsummon.spell.as_ref().unwrap();
            assert_eq!(
                strategy(&c).object_target(&v, unsummon, old, &old.targets[0], None),
                None,
                "the old creature-only domain must not acquire permanent targets"
            );
            if name == "Disperse" {
                v.objects
                    .push(board::card(&c, "Island", 0, Zone::Battlefield));
                assert_eq!(
                    strategy(&c).object_target(
                        &v,
                        d,
                        p,
                        &p.targets[0],
                        Some(&[ObjectHandle("Island".into())])
                    ),
                    None,
                    "an offered handle does not erase the nonland filter"
                );
            }
            v.objects.remove(0);
            let viewer = v.viewer.0;
            stack_spell(&mut v, &c, name, viewer);
            v.stack.last_mut().unwrap().cast_complete = false;
            let mut o = observation(v);
            o.decision = Some(targets(
                o.view.viewer,
                &p.targets,
                vec![ObjectHandle("Grizzly Bears".into()), selected.clone()],
            ));
            let before = canonical(&o).unwrap();
            assert_eq!(
                strategy(&c).choose(&o).unwrap(),
                o.decision
                    .as_ref()
                    .unwrap()
                    .pick_one(&Candidate::Object { object: selected })
                    .unwrap()
            );
            assert_eq!(canonical(&o).unwrap(), before);
        }
    }

    #[test]
    fn permanent_bounce_requires_current_enemy_targetability_payment_and_development_timing() {
        for (name, target) in [("Regress", "Island"), ("Disperse", "Sol Ring")] {
            let (c, v) = fixture(name, target);
            for case in [
                "own",
                "shroud",
                "hexproof",
                "departed",
                "graveyard",
                "unaffordable",
                "opponent-priority",
            ] {
                let mut v = v.clone();
                match case {
                    "own" => v.objects[2].controller = v.viewer,
                    "shroud" => v.objects[2].keywords.push(KeywordAbility::Shroud),
                    "hexproof" => v.objects[2].keywords.push(KeywordAbility::Hexproof),
                    "departed" => {
                        v.objects.remove(2);
                    }
                    "graveyard" => v.objects[2].zone = Zone::Graveyard { owner: v.viewer },
                    "unaffordable" => v
                        .players
                        .iter_mut()
                        .find(|p| p.player == v.viewer)
                        .unwrap()
                        .mana
                        .clear(),
                    "opponent-priority" => {
                        v.active = Some(PlayerId(0));
                        v.turn_owner = PlayerId(0);
                    }
                    _ => unreachable!(),
                }
                let before = canonical(&v).unwrap();
                assert_eq!(
                    strategy(&c).priority(&observation(v.clone())).unwrap(),
                    Action::Pass,
                    "{name}: {case}"
                );
                assert_eq!(canonical(&v).unwrap(), before);
            }
            let d = c.definitions.iter().find(|d| d.name == name).unwrap();
            let p = d.spell.as_ref().unwrap();
            for candidates in [vec![], vec![ObjectHandle("stale-incarnation".into())]] {
                assert_eq!(
                    strategy(&c).object_target(&v, d, p, &p.targets[0], Some(&candidates)),
                    None
                );
            }
            let mut departed = v;
            departed.objects.remove(2);
            assert_eq!(
                strategy(&c).object_target(
                    &departed,
                    d,
                    p,
                    &p.targets[0],
                    Some(&[ObjectHandle(target.into())])
                ),
                None,
                "direct preference never invents a disappeared object; existing mandatory-choice fallback is separate"
            );
        }
    }
}

// Synthetic public payload probes over admitted complete source IR, not
// accepted-pod/payment/replay evidence.
mod activated_permanent_tap_policy_tests {
    use super::*;

    fn fixture() -> (Catalog, PermittedView) {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let d = c
            .definitions
            .iter()
            .find(|d| d.name == "Icy Manipulator")
            .unwrap();
        assert!(
            d.capabilities
                .contains(&mtg_contracts::Capability::ActivatedTapPermanentV1)
        );
        assert!(
            d.activated[0].cost.taps_source()
                && !d.activated[0]
                    .cost
                    .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
                && d.activated[0]
                    .cost
                    .mana()
                    .is_some_and(|m| m.generic == Quantity::from(1) && m.colored.is_empty())
        );
        let mut v = board::view();
        v.active = Some(v.viewer);
        v.turn_owner = v.viewer;
        v.priority = Some(v.viewer);
        v.turn.step = TurnStep::PrecombatMain;
        v.turn.lands_played = 1;
        v.players
            .iter_mut()
            .find(|p| p.player == v.viewer)
            .unwrap()
            .mana
            .clear();
        let mut source = board::card(&c, "Icy Manipulator", v.viewer.0, Zone::Battlefield);
        source.handle = ObjectHandle("own-icy".into());
        source.owner = PlayerId(2);
        source.attack_ready = false; // An artifact has no creature tap restriction.
        let mut tapped = board::card(&c, "Icy Manipulator", 0, Zone::Battlefield);
        tapped.handle = ObjectHandle("enemy-icy".into());
        tapped.tapped = true;
        let mut enemy = board::card(&c, "Isamaru, Hound of Konda", 0, Zone::Battlefield);
        enemy.handle = ObjectHandle("enemy-defender".into());
        let mut own = board::card(&c, "Isamaru, Hound of Konda", v.viewer.0, Zone::Battlefield);
        own.handle = ObjectHandle("own-defender".into());
        v.objects = vec![
            source,
            board::card(&c, "Plains", v.viewer.0, Zone::Battlefield),
            tapped,
            enemy,
            own,
        ];
        (c, v)
    }

    #[test]
    fn activated_tap_prefers_untapped_enemy_and_uses_independent_printed_cost_plan() {
        let (c, mut v) = fixture();
        let d = c
            .definitions
            .iter()
            .find(|d| d.name == "Icy Manipulator")
            .unwrap();
        let p = &d.activated[0].program;
        assert!(strategy(&c).value(&v.objects[2]) > strategy(&c).value(&v.objects[3]));
        let before = canonical(&v).unwrap();
        let mut s = strategy(&c);
        assert_eq!(
            s.priority(&observation(v.clone())).unwrap(),
            Action::ActivateAbility {
                object: ObjectHandle("own-icy".into()),
                ability: ActivatedAbilityIdentity::Printed { index: 0 }
            }
        );
        assert_eq!(s.memory.mana_plan.len(), 1);
        assert_eq!(
            s.memory.mana_plan[0].source,
            ObjectHandle("Plains".into()),
            "the printed generic1 plan excludes the tapped-as-cost source"
        );
        assert_eq!(
            s.object_target(&v, d, p, &p.targets[0], None),
            Some(ObjectHandle("enemy-defender".into()))
        );
        assert_eq!(
            s.object_target(
                &v,
                d,
                p,
                &p.targets[0],
                Some(&[ObjectHandle("enemy-icy".into())])
            ),
            None,
            "a legal already-tapped target is not a useful activation preference"
        );
        assert_eq!(canonical(&v).unwrap(), before);
        v.stack.push(VisibleStackEntry {
            mode_mask: None,
            chosen_modes: None,
            spell_copy: false,
            flashback: false,
            hybrid_colors: vec![],
            selected_additional_costs: None,
            x: None,
            mana_value: None,
            triggered: None,
            entity_targets: vec![],
            handle: Some(StackHandle("icy-activation".into())),
            stack_targets: vec![],
            spell: None,
            ability: Some(mtg_core::VisibleAbility {
                oracle_id: d.oracle_id.clone(),
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
                handle: StackHandle("icy-activation".into()),
                source: mtg_core::VisibleTarget {
                    announced: ObjectHandle("own-icy".into()),
                    current: Some(ObjectHandle("own-icy".into())),
                },
            }),
            player_targets: vec![],
            controller: v.viewer,
            cast_complete: false,
            targets: vec![],
        });
        let mut o = observation(v);
        o.decision = Some(targets(
            o.view.viewer,
            &p.targets,
            vec![
                ObjectHandle("enemy-icy".into()),
                ObjectHandle("own-defender".into()),
                ObjectHandle("enemy-defender".into()),
            ],
        ));
        let before = canonical(&o).unwrap();
        assert_eq!(
            strategy(&c).choose(&o).unwrap(),
            o.decision
                .as_ref()
                .unwrap()
                .pick_one(&Candidate::Object {
                    object: ObjectHandle("enemy-defender".into())
                })
                .unwrap()
        );
        assert_eq!(canonical(&o).unwrap(), before);
    }
}

// Synthetic permitted-view probes over admitted source IR; paid game inputs
// and replay are qualified separately by core's accepted-pod witnesses.
mod activated_headless_policy_tests {
    use super::*;

    fn baseline() -> (Catalog, PermittedView) {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let mut v = board::view();
        v.active = Some(v.viewer);
        v.turn_owner = v.viewer;
        v.priority = Some(v.viewer);
        v.turn.step = TurnStep::PrecombatMain;
        v.turn.lands_played = 1;
        v.players
            .iter_mut()
            .find(|p| p.player == v.viewer)
            .unwrap()
            .mana
            .clear();
        (c, v)
    }
    fn proposed_activation(v: &mut PermittedView, d: &Definition, source: &str) {
        v.stack.push(VisibleStackEntry {
            mode_mask: None,
            chosen_modes: None,
            spell_copy: false,
            flashback: false,
            hybrid_colors: vec![],
            selected_additional_costs: None,
            x: None,
            mana_value: None,
            triggered: None,
            entity_targets: vec![],
            handle: Some(StackHandle("policy-activation".into())),
            stack_targets: vec![],
            spell: None,
            ability: Some(mtg_core::VisibleAbility {
                oracle_id: d.oracle_id.clone(),
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
                handle: StackHandle("policy-activation".into()),
                source: mtg_core::VisibleTarget {
                    announced: ObjectHandle(source.into()),
                    current: Some(ObjectHandle(source.into())),
                },
            }),
            player_targets: vec![],
            controller: v.viewer,
            cast_complete: false,
            targets: vec![],
        });
    }

    #[test]
    fn royal_policy_uses_mature_zero_mana_source_and_current_enemy_tapped_creature() {
        let (c, mut v) = baseline();
        let d = c
            .definitions
            .iter()
            .find(|d| d.name == "Royal Assassin")
            .unwrap();
        assert!(
            d.capabilities
                .contains(&mtg_contracts::Capability::TapSourceDestroyV1)
        );
        assert_eq!(d.activated[0].cost.0, [mtg_contracts::CostTerm::TapSource]);
        let p = &d.activated[0].program;
        assert!(p.targets[0].filter.as_ref().unwrap().tapped);
        let mut source = board::card(&c, "Royal Assassin", v.viewer.0, Zone::Battlefield);
        source.handle = ObjectHandle("royal-source".into());
        let mut tapped = board::card(&c, "Isamaru, Hound of Konda", 0, Zone::Battlefield);
        tapped.handle = ObjectHandle("enemy-tapped".into());
        tapped.tapped = true;
        let mut untapped = board::card(&c, "Grizzly Bears", 0, Zone::Battlefield);
        untapped.handle = ObjectHandle("enemy-untapped".into());
        let mut own = board::card(&c, "Isamaru, Hound of Konda", v.viewer.0, Zone::Battlefield);
        own.handle = ObjectHandle("own-tapped".into());
        own.tapped = true;
        v.objects = vec![source, tapped, untapped, own];
        let before = canonical(&v).unwrap();
        let mut s = strategy(&c);
        assert_eq!(
            s.priority(&observation(v.clone())).unwrap(),
            Action::ActivateAbility {
                object: ObjectHandle("royal-source".into()),
                ability: ActivatedAbilityIdentity::Printed { index: 0 }
            }
        );
        assert!(
            s.memory.mana_plan.is_empty(),
            "source-tap has no mana payment"
        );
        assert_eq!(
            s.object_target(&v, d, p, &p.targets[0], None),
            Some(ObjectHandle("enemy-tapped".into()))
        );
        for handle in ["enemy-untapped", "own-tapped", "stale"] {
            assert_eq!(
                s.object_target(
                    &v,
                    d,
                    p,
                    &p.targets[0],
                    Some(&[ObjectHandle(handle.into())])
                ),
                None
            );
        }
        assert_eq!(canonical(&v).unwrap(), before);
        for case in [
            "fresh",
            "source-tapped",
            "enemy-untapped",
            "own",
            "opponent-priority",
            "combat-priority",
        ] {
            let mut v = v.clone();
            match case {
                "fresh" => v.objects[0].attack_ready = false,
                "source-tapped" => v.objects[0].tapped = true,
                "enemy-untapped" => v.objects[1].tapped = false,
                "own" => v.objects[1].controller = v.viewer,
                "opponent-priority" => {
                    v.active = Some(PlayerId(0));
                    v.turn_owner = PlayerId(0);
                }
                "combat-priority" => v.turn.step = TurnStep::DeclareAttackers,
                _ => unreachable!(),
            }
            let before = canonical(&v).unwrap();
            assert_eq!(
                strategy(&c).priority(&observation(v.clone())).unwrap(),
                Action::Pass,
                "{case}"
            );
            assert_eq!(canonical(&v).unwrap(), before);
        }
        proposed_activation(&mut v, d, "royal-source");
        let mut o = observation(v);
        o.decision = Some(targets(
            o.view.viewer,
            &p.targets,
            vec![
                ObjectHandle("own-tapped".into()),
                ObjectHandle("enemy-tapped".into()),
            ],
        ));
        let before = canonical(&o).unwrap();
        assert_eq!(
            strategy(&c).choose(&o).unwrap(),
            o.decision
                .as_ref()
                .unwrap()
                .pick_one(&Candidate::Object {
                    object: ObjectHandle("enemy-tapped".into())
                })
                .unwrap()
        );
        assert_eq!(canonical(&o).unwrap(), before);
    }
}

// Synthetic public payload probes over admitted source IR. Core independently
// qualifies genuine paid pod inputs, source tapping and replay.
mod temporal_adept_policy_tests {
    use super::*;

    fn fixture(target: &str) -> (Catalog, PermittedView) {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let d = c
            .definitions
            .iter()
            .find(|d| d.name == "Temporal Adept")
            .unwrap();
        assert!(
            d.capabilities
                .contains(&mtg_contracts::Capability::ActivatedPermanentOwnerHandV1)
        );
        assert!(
            d.activated[0].cost.taps_source()
                && !d.activated[0]
                    .cost
                    .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
                && d.activated[0]
                    .cost
                    .mana()
                    .is_some_and(|m| m.generic == Quantity::zero()
                        && m.colored == [Color::U, Color::U, Color::U])
        );
        let mut v = board::view();
        v.active = Some(v.viewer);
        v.turn_owner = v.viewer;
        v.priority = Some(v.viewer);
        v.turn.step = TurnStep::PrecombatMain;
        v.turn.lands_played = 1;
        v.players
            .iter_mut()
            .find(|p| p.player == v.viewer)
            .unwrap()
            .mana
            .clear();
        let mut source = board::card(&c, "Temporal Adept", v.viewer.0, Zone::Battlefield);
        source.handle = ObjectHandle("return-source".into());
        source.owner = PlayerId(2);
        v.objects = vec![source];
        for n in 0..3 {
            let mut island = board::card(&c, "Island", v.viewer.0, Zone::Battlefield);
            island.handle = ObjectHandle(format!("return-island-{n}"));
            v.objects.push(island);
        }
        let mut enemy = board::card(&c, target, 0, Zone::Battlefield);
        enemy.handle = ObjectHandle("enemy-return-target".into());
        enemy.owner = v.viewer;
        enemy.tapped = true; // Preference follows current control, not owner/status.
        let mut own = board::card(&c, "Grizzly Bears", v.viewer.0, Zone::Battlefield);
        own.handle = ObjectHandle("own-bears".into());
        v.objects.extend([enemy, own]);
        (c, v)
    }

    #[test]
    fn temporal_policy_activates_in_own_main_and_binds_current_offered_permanent() {
        for target in ["Icy Manipulator", "Island"] {
            let (c, mut v) = fixture(target);
            let d = c
                .definitions
                .iter()
                .find(|d| d.name == "Temporal Adept")
                .unwrap();
            let p = &d.activated[0].program;
            let before = canonical(&v).unwrap();
            let mut s = strategy(&c);
            assert_eq!(
                s.priority(&observation(v.clone())).unwrap(),
                Action::ActivateAbility {
                    object: ObjectHandle("return-source".into()),
                    ability: ActivatedAbilityIdentity::Printed { index: 0 }
                }
            );
            let mut plan = s
                .memory
                .mana_plan
                .iter()
                .map(|p| p.source.0.clone())
                .collect::<Vec<_>>();
            plan.sort();
            assert_eq!(
                plan,
                (0..3)
                    .map(|n| format!("return-island-{n}"))
                    .collect::<Vec<_>>(),
                "the UUU plan uses three independent Islands, never the tap-cost source"
            );
            assert_eq!(
                s.object_target(&v, d, p, &p.targets[0], None),
                Some(ObjectHandle("enemy-return-target".into()))
            );
            assert_eq!(
                s.object_target(
                    &v,
                    d,
                    p,
                    &p.targets[0],
                    Some(&[ObjectHandle("own-bears".into())])
                ),
                None
            );
            assert_eq!(canonical(&v).unwrap(), before);
            v.stack.push(VisibleStackEntry {
                mode_mask: None,
                chosen_modes: None,
                spell_copy: false,
                flashback: false,
                hybrid_colors: vec![],
                selected_additional_costs: None,
                x: None,
                mana_value: None,
                triggered: None,
                entity_targets: vec![],
                handle: Some(StackHandle("temporal-activation".into())),
                stack_targets: vec![],
                spell: None,
                ability: Some(mtg_core::VisibleAbility {
                    oracle_id: d.oracle_id.clone(),
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                    handle: StackHandle("temporal-activation".into()),
                    source: mtg_core::VisibleTarget {
                        announced: ObjectHandle("return-source".into()),
                        current: Some(ObjectHandle("return-source".into())),
                    },
                }),
                player_targets: vec![],
                controller: v.viewer,
                cast_complete: false,
                targets: vec![],
            });
            let mut o = observation(v);
            o.decision = Some(targets(
                o.view.viewer,
                &p.targets,
                vec![
                    ObjectHandle("own-bears".into()),
                    ObjectHandle("enemy-return-target".into()),
                ],
            ));
            let before = canonical(&o).unwrap();
            assert_eq!(
                strategy(&c).choose(&o).unwrap(),
                o.decision
                    .as_ref()
                    .unwrap()
                    .pick_one(&Candidate::Object {
                        object: ObjectHandle("enemy-return-target".into())
                    })
                    .unwrap()
            );
            assert_eq!(canonical(&o).unwrap(), before);
        }
    }

    #[test]
    fn temporal_policy_rejects_unready_unfunded_or_ineligible_public_choices() {
        let (c, v) = fixture("Icy Manipulator");
        for case in [
            "fresh",
            "source-tapped",
            "two-islands",
            "wrong-color",
            "friendly",
            "shroud",
            "hexproof",
            "graveyard",
            "departed",
            "foreign-source",
            "opponent-priority",
            "combat-priority",
        ] {
            let mut v = v.clone();
            match case {
                "fresh" => v.objects[0].attack_ready = false,
                "source-tapped" => v.objects[0].tapped = true,
                "two-islands" => v.objects[1].tapped = true,
                "wrong-color" => {
                    v.objects[1] = board::card(&c, "Plains", v.viewer.0, Zone::Battlefield)
                }
                "friendly" => v.objects[4].controller = v.viewer,
                "shroud" => v.objects[4].keywords.push(KeywordAbility::Shroud),
                "hexproof" => v.objects[4].keywords.push(KeywordAbility::Hexproof),
                "graveyard" => v.objects[4].zone = Zone::Graveyard { owner: v.viewer },
                "departed" => {
                    v.objects.remove(4);
                }
                "foreign-source" => v.objects[0].controller = PlayerId(0),
                "opponent-priority" => {
                    v.active = Some(PlayerId(0));
                    v.turn_owner = PlayerId(0);
                }
                "combat-priority" => v.turn.step = TurnStep::DeclareAttackers,
                _ => unreachable!(),
            }
            let before = canonical(&v).unwrap();
            assert_eq!(
                strategy(&c).priority(&observation(v.clone())).unwrap(),
                Action::Pass,
                "{case}"
            );
            assert_eq!(canonical(&v).unwrap(), before);
        }
        let d = c
            .definitions
            .iter()
            .find(|d| d.name == "Temporal Adept")
            .unwrap();
        let p = &d.activated[0].program;
        for candidates in [
            vec![],
            vec![ObjectHandle("stale-incarnation".into())],
            vec![ObjectHandle("own-bears".into())],
        ] {
            assert_eq!(
                strategy(&c).object_target(&v, d, p, &p.targets[0], Some(&candidates)),
                None,
                "direct preference cannot invent a current offered opponent; mandatory-choice fallback is separate"
            );
        }
        let mut stack = v;
        stack_spell(&mut stack, &c, "Icy Manipulator", 0);
        let before = canonical(&stack).unwrap();
        assert_eq!(
            strategy(&c).object_target(
                &stack,
                d,
                p,
                &p.targets[0],
                Some(&[ObjectHandle("Icy Manipulator".into())])
            ),
            None,
            "a permanent card spell on the stack is not a battlefield permanent"
        );
        assert_eq!(canonical(&stack).unwrap(), before);
    }
}

// Synthetic public observations: preference/readiness only, separate from pod evidence.
mod untap_activation_policy_tests {
    use super::*;
    fn fixture() -> (Catalog, PermittedView) {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let mut v = board::view();
        v.active = Some(v.viewer);
        v.turn_owner = v.viewer;
        v.priority = Some(v.viewer);
        v.turn.step = TurnStep::PrecombatMain;
        v.turn.lands_played = 1;
        let source = board::card(&c, "Seeker of Skybreak", v.viewer.0, Zone::Battlefield);
        let mut elf = board::card(&c, "Llanowar Elves", v.viewer.0, Zone::Battlefield);
        elf.tapped = true;
        v.objects = vec![source, elf];
        (c, v)
    }
    #[test]
    fn strict_untap_activation_uses_current_control_and_offered_useful_creature() {
        let (c, mut v) = fixture();
        let d = definition(&c, &v.objects[0].oracle_id).unwrap();
        let p = &d.activated[0].program;
        assert!(tap_source_creature_untap(d, p));
        let expected = Some(v.objects[1].handle.clone());
        assert_eq!(
            strategy(&c).object_target(&v, d, p, &p.targets[0], None),
            expected
        );
        assert_eq!(
            strategy(&c).priority(&observation(v.clone())).unwrap(),
            Action::ActivateAbility {
                object: v.objects[0].handle.clone(),
                ability: ActivatedAbilityIdentity::Printed { index: 0 }
            }
        );
        assert_eq!(
            strategy(&c).object_target(&v, d, p, &p.targets[0], Some(&[])),
            None
        );
        assert_eq!(
            strategy(&c).object_target(
                &v,
                d,
                p,
                &p.targets[0],
                Some(&[ObjectHandle("stale".into())])
            ),
            None
        );
        assert_eq!(
            strategy(&c).object_target(
                &v,
                d,
                p,
                &p.targets[0],
                Some(&[v.objects[1].handle.clone()])
            ),
            expected
        );
        v.objects[1].owner = PlayerId(0); // Current control, not ownership.
        assert_eq!(
            strategy(&c).object_target(&v, d, p, &p.targets[0], None),
            expected
        );
        v.objects[1].controller = PlayerId(0);
        assert_eq!(
            strategy(&c).priority(&observation(v.clone())).unwrap(),
            Action::Pass
        );
    }
    #[test]
    fn strict_untap_activation_declines_fresh_tapped_foreign_and_wrong_timing_sources() {
        let (c, v) = fixture();
        for n in 0..6 {
            let mut v = v.clone();
            match n {
                0 => v.objects[0].attack_ready = false,
                1 => v.objects[0].tapped = true,
                2 => v.objects[0].controller = PlayerId(0),
                3 => v.active = Some(PlayerId(0)),
                4 => v.turn.step = TurnStep::End,
                5 => v.objects[0].zone = Zone::Graveyard { owner: v.viewer },
                _ => unreachable!(),
            }
            assert_eq!(
                strategy(&c).priority(&observation(v)).unwrap(),
                Action::Pass,
                "case{n}"
            );
        }
    }
    #[test]
    fn strict_untap_activation_declines_untapped_ineligible_missing_and_stale_targets() {
        let (c, v) = fixture();
        let d = definition(&c, &v.objects[0].oracle_id).unwrap();
        let p = &d.activated[0].program;
        for n in 0..7 {
            let mut v = v.clone();
            match n {
                0 => v.objects[1].tapped = false,
                1 => v.objects[1].keywords.push(KeywordAbility::Shroud),
                2 => v.objects[1].zone = Zone::Hand { owner: v.viewer },
                3 => v.objects[1] = board::card(&c, "Forest", v.viewer.0, Zone::Battlefield),
                4 => {
                    v.objects.pop();
                }
                5 => v.objects[1].oracle_id = "unknown-definition".into(),
                6 => v.objects[1].characteristics = None,
                _ => unreachable!(),
            }
            assert_eq!(
                strategy(&c).object_target(&v, d, p, &p.targets[0], None),
                None,
                "case{n}"
            );
            assert_eq!(
                strategy(&c).priority(&observation(v)).unwrap(),
                Action::Pass,
                "case{n}"
            );
        }
    }
    #[test]
    fn two_untappers_never_autonomously_alternate_and_postcombat_creatures_are_useful() {
        let (c, mut v) = fixture();
        let mut second = v.objects[0].clone();
        second.handle = ObjectHandle("second-untapper".into());
        second.tapped = true;
        v.objects[1] = second;
        assert_eq!(
            strategy(&c).priority(&observation(v.clone())).unwrap(),
            Action::Pass
        );
        v.objects[0].tapped = true;
        v.objects[1].tapped = false;
        assert_eq!(
            strategy(&c).priority(&observation(v.clone())).unwrap(),
            Action::Pass
        );
        v.objects[0].tapped = false;
        let mut creature = board::card(&c, "Yargle and Multani", v.viewer.0, Zone::Battlefield);
        creature.tapped = true;
        v.objects.push(creature);
        v.turn.step = TurnStep::PostcombatMain;
        assert_eq!(
            strategy(&c).priority(&observation(v.clone())).unwrap(),
            Action::ActivateAbility {
                object: v.objects[0].handle.clone(),
                ability: ActivatedAbilityIdentity::Printed { index: 0 }
            }
        );
    }
}

// Synthetic permitted observations using actual newly admitted source IR.
#[test]
fn indestructible_policy_sole_destruction_declines_and_announced_choice_falls_back() {
    use mtg_contracts::KeywordAbility;
    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    for (spell, protected, ordinary) in [
        ("Murder", "Darksteel Myr", "Grizzly Bears"),
        ("Shatter", "Darksteel Relic", "Sol Ring"),
    ] {
        let mut v = board::view();
        v.active = Some(v.viewer);
        v.turn.step = TurnStep::PrecombatMain;
        let d = c.definitions.iter().find(|d| d.name == spell).unwrap();
        let p = d.spell.as_ref().unwrap();
        v.objects = vec![board::card(&c, protected, 0, Zone::Battlefield)];
        let h = v.objects[0].handle.clone();
        assert!(
            v.objects[0]
                .keywords
                .contains(&KeywordAbility::Indestructible)
        );
        assert!(!strategy(&c).definition_ready(&v, d));
        assert_eq!(
            strategy(&c).object_target(&v, d, p, &p.targets[0], Some(std::slice::from_ref(&h))),
            None
        );
        let initiation = |view: &PermittedView| {
            let mut view = view.clone();
            view.turn.lands_played = 1;
            let mut mana =
                BTreeMap::from([(Color::C, d.characteristics.mana_cost.generic.clone())]);
            for color in &d.characteristics.mana_cost.colored {
                mana.entry(*color).or_default().add(&1.into());
            }
            view.players
                .iter_mut()
                .find(|p| p.player == view.viewer)
                .unwrap()
                .mana = mana;
            view.objects.push(board::card(
                &c,
                spell,
                view.viewer.0,
                Zone::Hand { owner: view.viewer },
            ));
            strategy(&c).priority(&observation(view)).unwrap()
        };
        assert_eq!(initiation(&v), Action::Pass);
        // Existing mandatory choice fallback remains legal after announcement.
        let viewer = v.viewer;
        stack_spell(&mut v, &c, spell, viewer.0);
        let mut o = observation(v.clone());
        o.decision = Some(targets(viewer, &p.targets, vec![h.clone()]));
        assert_eq!(
            strategy(&c).choose(&o).unwrap(),
            o.decision
                .as_ref()
                .unwrap()
                .pick_one(&Candidate::Object { object: h.clone() })
                .unwrap()
        );
        v.stack.clear();
        v.objects.retain(|o| o.zone == Zone::Battlefield);
        v.objects
            .push(board::card(&c, ordinary, 0, Zone::Battlefield));
        let ordinary_handle = v.objects[1].handle.clone();
        assert_eq!(
            initiation(&v),
            Action::Cast {
                card: ObjectHandle(spell.into())
            }
        );
        assert!(strategy(&c).definition_ready(&v, d));
        assert_eq!(
            strategy(&c).object_target(&v, d, p, &p.targets[0], None),
            Some(ordinary_handle.clone())
        );
        assert_eq!(
            strategy(&c).object_target(&v, d, p, &p.targets[0], Some(&[])),
            None
        );
        assert_eq!(
            strategy(&c).object_target(
                &v,
                d,
                p,
                &p.targets[0],
                Some(&[ObjectHandle("stale".into())])
            ),
            None
        );
        v.objects[1].controller = viewer;
        assert!(!strategy(&c).definition_ready(&v, d));
        v.objects[1].controller = PlayerId(0);
        v.objects[1].zone = Zone::Graveyard { owner: PlayerId(0) };
        assert!(!strategy(&c).definition_ready(&v, d));
        v.objects[0].keywords.clear();
        // Current public keywords, rather than catalog identity, govern preference.
        assert!(strategy(&c).definition_ready(&v, d));
        v.objects[0].keywords = vec![KeywordAbility::Indestructible];
        v.objects[0].characteristics = Some(
            c.definitions
                .iter()
                .find(|d| d.name == "Mountain")
                .unwrap()
                .characteristics
                .clone(),
        );
        assert!(!strategy(&c).definition_ready(&v, d));
        // Other mandatory benefits keep their previous policy.
        let mut compound = d.clone();
        compound
            .spell
            .as_mut()
            .unwrap()
            .instructions
            .push(mtg_contracts::Instruction::act(
                mtg_contracts::kir::Verb::Draw {
                    player: mtg_contracts::kir::PlayerExpr::you(mtg_contracts::kir::Context::Spell),
                    amount: mtg_contracts::kir::Amount::fixed(1),
                },
                0,
            ));
        v.objects[0] = board::card(&c, protected, 0, Zone::Battlefield);
        assert!(strategy(&c).definition_ready(&v, &compound));
    }
}

#[cfg(test)]
mod shared_query_tests {
    use super::board::{card, view};
    use super::*;
    use mtg_contracts::{Chooser, CreaturePowerFilter, EvaluationStage, PermanentFilter};

    // The policy ranks candidates through `mtg_core::query`. Its retired
    // copies ignored a power bound, counted a creature land as a nonland
    // permanent and counted phased-out permanents.
    #[test]
    fn policy_filters_and_sets_follow_the_shared_core_predicates() {
        let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
        let mut v = view();
        let me = v.viewer;
        let opponent = (0..4).find(|p| PlayerId(*p) != me).unwrap();
        let named = |name: &str, handle: &str| {
            let mut o = card(&c, name, opponent, Zone::Battlefield);
            o.handle = ObjectHandle(handle.into());
            o
        };
        let small = named("Storm Crow", "small");
        let large = named("Colossal Dreadmaw", "large");
        let mut creature_land = named("Storm Crow", "creature land");
        creature_land
            .characteristics
            .as_mut()
            .unwrap()
            .additional_types = vec![CardKind::Land];
        let mut phased = named("Colossal Dreadmaw", "phased");
        phased.phased_out = true;
        v.objects = vec![
            small.clone(),
            large.clone(),
            creature_land.clone(),
            phased.clone(),
        ];
        let s = Strategy::new(&c, Policy::Develop, [0; 4]);
        let strong = TargetSpec {
            announcement: Default::default(),
            slot: 0,
            selection_id: "line:0:0".into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain: TargetDomain::BattlefieldPermanent,
            filter: Some(PermanentFilter {
                types: vec![CardKind::Creature],
                non_types: vec![],
                non_colors: vec![],
                opponent: true,
                tapped: false,
                power: Some(CreaturePowerFilter::AtLeast { value: 4.into() }),
                predicate: None,
            }),
        };
        assert!(s.object_matches(&v, &large, &strong, false));
        assert!(!s.object_matches(&v, &small, &strong, false));
        assert!(!s.object_matches(&v, &phased, &strong, true));
        let nonland = kir::Pred::nonland_permanents();
        let mut opposing_nonland = nonland.clone();
        opposing_nonland.0.push(kir::Atom::ControlledBy {
            player: kir::PlayerExpr::opponents(kir::Context::Spell),
        });
        for filter in [nonland, opposing_nonland] {
            let set = SetExpr::battlefield(filter);
            assert!(s.in_kernel_set(&v, &small, &set));
            assert!(!s.in_kernel_set(&v, &creature_land, &set));
            assert!(!s.in_kernel_set(&v, &phased, &set));
        }
        let creatures = SetExpr::battlefield(kir::Pred::creatures());
        assert!(s.in_kernel_set(&v, &creature_land, &creatures));
        assert!(!s.in_kernel_set(&v, &phased, &creatures));
    }
}

// Public payload policy probes, not accepted-input engine games or replay.

/// CR 119.4: a player with insufficient life cannot pay the activation cost.
/// Develop selects an affordable life payment only when offered.
#[test]
fn life_payment_activation_respects_affordability_and_offered_candidates() {
    let mtg_compiler::CompileResult::Lowered { definition: greed } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        include_str!("../../../../tests/fixtures/cards/1ff62220-be95-4901-b8d8-812b9a1a1b0a.json"),
    ) else {
        panic!("Greed lowers");
    };
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    insert_mana_fixture(&mut c, *greed);
    let mut v = board::view();
    v.active = Some(v.viewer);
    v.turn.step = TurnStep::PrecombatMain;
    v.turn.lands_played = 1;
    let me = v.players.iter_mut().find(|p| p.player == v.viewer).unwrap();
    me.mana.insert(Color::B, 1.into());
    me.library_count = 10;
    v.objects = vec![board::card(&c, "Greed", v.viewer.0, Zone::Battlefield)];
    let activate = Action::ActivateAbility {
        object: ObjectHandle("Greed".into()),
        ability: ActivatedAbilityIdentity::Printed { index: 0 },
    };
    let offered = |v: &PermittedView, actions: Vec<Action<Viewer>>| {
        let mut o = observation(v.clone());
        o.decision = Some(pick_fixture(
            v.viewer,
            Reason::Priority,
            actions
                .into_iter()
                .map(|action| Candidate::Action { action })
                .collect(),
            vec![mtg_core::SlotRole::Choice],
            vec![],
        ));
        o
    };
    assert_eq!(
        strategy(&c)
            .priority(&offered(&v, vec![Action::Pass, activate.clone()]))
            .unwrap(),
        activate
    );
    // Not offered: Develop passes instead of selecting it.
    assert_eq!(
        strategy(&c)
            .priority(&offered(&v, vec![Action::Pass]))
            .unwrap(),
        Action::Pass
    );
    // Insufficient life: a stale offer cannot fund the activation.
    v.players
        .iter_mut()
        .find(|p| p.player == v.viewer)
        .unwrap()
        .life = 1.into();
    assert_eq!(
        strategy(&c)
            .priority(&offered(&v, vec![Action::Pass, activate.clone()]))
            .unwrap(),
        Action::Pass
    );
    assert_eq!(
        strategy(&c).priority(&observation(v.clone())).unwrap(),
        Action::Pass
    );
}

/// CR 614.12, 701.20a: the policy reveals the first offered hand card, and
/// plays a land that would enter untapped before a reveal land with no
/// matching hand card.
#[test]
fn generic_policy_reveals_for_entry_and_prefers_untapped_land_plays() {
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let plains = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Plains")
        .unwrap();
    plains.source_labels = None;
    plains.static_abilities.push(mtg_contracts::StaticAbility {
        functioning_zone: mtg_contracts::FunctioningZone::Battlefield,
        effect: kir::StaticEffect::RevealOrEnterTapped {
            filter: kir::Pred(vec![kir::Atom::Subtype {
                subtype: "Elf".into(),
            }]),
        },
    });
    plains.capabilities = plains.requirements();
    let mut v = board::view();
    let viewer = v.viewer;
    v.active = Some(viewer);
    v.turn.step = TurnStep::PrecombatMain;
    v.turn.lands_played = 0;
    let hand = Zone::Hand { owner: viewer };
    v.objects = vec![
        board::card(&c, "Plains", viewer.0, hand),
        board::card(&c, "Forest", viewer.0, hand),
    ];
    let play = |v: &PermittedView| strategy(&c).priority(&observation(v.clone())).unwrap();
    assert_eq!(
        play(&v),
        Action::PlayLand {
            object: ObjectHandle("Forest".into())
        }
    );
    v.objects
        .push(board::card(&c, "Llanowar Elves", viewer.0, hand));
    assert_eq!(
        play(&v),
        Action::PlayLand {
            object: ObjectHandle("Plains".into())
        }
    );
    let mut o = observation(v);
    o.decision = Some(Decision {
        id: mtg_core::DecisionToken("policy-fixture".into()),
        player: viewer,
        reason: Reason::OptionalEffect,
        candidates: vec![
            Candidate::Flag {
                flag: Flag::Decline,
            },
            Candidate::Object {
                object: ObjectHandle("Plains".into()),
            },
            Candidate::Object {
                object: ObjectHandle("Llanowar Elves".into()),
            },
        ],
        shape: Shape::Pick {
            slots: vec![mtg_core::Slot {
                role: mtg_core::SlotRole::Choice,
                subject: Some(1),
                allowed: vec![0, 2],
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    });
    assert_eq!(
        strategy(&c).choose(&o).unwrap(),
        Answer::Pick {
            picks: vec![vec![2]]
        }
    );
}

/// CR 400.2: a reveal with no matching hand card offers Decline alone.
#[test]
fn generic_policy_declines_a_decline_only_entry_reveal() {
    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut o = observation(board::view());
    let viewer = o.view.viewer;
    o.decision = Some(Decision {
        id: mtg_core::DecisionToken("policy-fixture".into()),
        player: viewer,
        reason: Reason::OptionalEffect,
        candidates: vec![
            Candidate::Flag {
                flag: Flag::Decline,
            },
            Candidate::Object {
                object: ObjectHandle("Plains".into()),
            },
        ],
        shape: Shape::Pick {
            slots: vec![mtg_core::Slot {
                role: mtg_core::SlotRole::Choice,
                subject: Some(1),
                allowed: vec![0],
                min: 1,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    });
    assert_eq!(
        strategy(&c).choose(&o).unwrap(),
        Answer::Pick {
            picks: vec![vec![0]]
        }
    );
}

/// CR 509.1b, 702.111b: the policy completes a counted block only within
/// the attacker's least and greatest counts; least above most (menace and
/// "can't be blocked by more than one creature") leaves it unblocked.
#[test]
fn block_policy_respects_least_and_greatest_blocker_counts() {
    let c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let mut v = board::view();
    let viewer = v.viewer;
    let attacker_seat = (viewer.0 + 1) % 4;
    let object = |name: &str, handle: &str, owner: u8| {
        let mut o = board::card(&c, name, owner, Zone::Battlefield);
        o.handle = ObjectHandle(handle.into());
        o
    };
    v.objects = vec![
        object("Grizzly Bears", "attacker", attacker_seat),
        object("Colossal Dreadmaw", "first", viewer.0),
        object("Colossal Dreadmaw", "second", viewer.0),
    ];
    let candidates: Vec<_> = ["attacker", "first", "second"]
        .map(|h| Candidate::Object {
            object: ObjectHandle(h.into()),
        })
        .into();
    let slot = |subject| mtg_core::Slot {
        role: mtg_core::SlotRole::BlockWith,
        allowed: vec![0],
        subject: Some(subject),
        min: 0,
        max: 1,
        repeat: false,
    };
    let at_least = |count| JointRule::PickedAtLeast {
        candidates: vec![0],
        count,
    };
    let at_most = JointRule::PickedAtMost {
        candidates: vec![0],
        count: 1,
    };
    for (rules, blocked) in [
        (vec![at_least(2)], true),
        (vec![at_least(2), at_most.clone()], false),
        (vec![at_least(3)], false),
        (vec![at_most], true),
    ] {
        let mut o = observation(v.clone());
        let d = Decision {
            id: mtg_core::DecisionToken("blocks".into()),
            player: viewer,
            reason: Reason::Blockers,
            candidates: candidates.clone(),
            shape: Shape::Pick {
                slots: vec![slot(1), slot(2)],
                rules: rules.clone(),
            },
        };
        o.decision = Some(d.clone());
        let answer = strategy(&c).choose(&o).unwrap();
        d.shape.check(&answer).unwrap();
        let Answer::Pick { picks } = answer else {
            panic!("blocks are picks")
        };
        assert_eq!(picks.iter().any(|p| !p.is_empty()), blocked, "{rules:?}");
    }
}

/// CR 702.37a, e: from an observation alone Develop plans no face-down cast
/// (the witness covers the quoted one) and turns a face-down permanent face
/// up once the mana is there. Both actions come only from the offered
/// candidates.
#[test]
fn generic_policy_casts_face_down_and_turns_face_up() {
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let dreadmaw = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Colossal Dreadmaw")
        .unwrap();
    dreadmaw.face_down = Some(mtg_contracts::FaceDownCast {
        kind: mtg_contracts::FaceDownKind::Morph,
        cost: ManaCost {
            generic: 0.into(),
            colored: vec![Color::G],
        },
    });
    let mut v = board::view();
    let viewer = v.viewer;
    v.active = Some(viewer);
    v.turn.step = TurnStep::PrecombatMain;
    v.turn.lands_played = 1;
    let hand = Zone::Hand { owner: viewer };
    let card = ObjectHandle("Colossal Dreadmaw".into());
    v.objects = (0..3)
        .map(|n| {
            let mut forest = board::card(&c, "Forest", viewer.0, Zone::Battlefield);
            forest.handle = ObjectHandle(format!("Forest {n}"));
            forest
        })
        .collect();
    v.objects
        .push(board::card(&c, "Colossal Dreadmaw", viewer.0, hand));
    let offer = |v: &PermittedView, actions: Vec<Action<Viewer>>| {
        let mut o = observation(v.clone());
        o.decision = Some(pick_fixture(
            viewer,
            Reason::Priority,
            actions
                .into_iter()
                .map(|action| Candidate::Action { action })
                .collect(),
            vec![mtg_core::SlotRole::Choice],
            vec![],
        ));
        o
    };
    // Without the rules quote (CR 601.2f) an observation alone plans no
    // face-down cast, even when it is offered.
    let cast = Action::CastFaceDown { card: card.clone() };
    let o = offer(
        &v,
        vec![
            Action::Pass,
            Action::Cast { card: card.clone() },
            cast.clone(),
        ],
    );
    assert_eq!(strategy(&c).priority(&o).unwrap(), Action::Pass);

    // The controller sees its face-down permanent (CR 708.5).
    let creature = v.objects.last_mut().unwrap();
    creature.zone = Zone::Battlefield;
    creature.face_down = true;
    let turn = Action::TurnFaceUp {
        object: card.clone(),
    };
    let o = offer(&v, vec![Action::Pass, turn.clone()]);
    assert_eq!(strategy(&c).priority(&o).unwrap(), turn);
    // Without untapped mana for the morph cost it waits.
    for forest in v.objects.iter_mut().filter(|o| !o.face_down) {
        forest.tapped = true;
    }
    let o = offer(&v, vec![Action::Pass, turn]);
    assert_eq!(strategy(&c).priority(&o).unwrap(), Action::Pass);
}

#[test]
fn observation_only_delve_applies_after_hybrid_choice() {
    let mut c = mtg_compiler::catalog::embedded_catalog("witness").unwrap();
    let bears = c
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    bears.characteristics.mana_cost = ManaCost {
        generic: 0.into(),
        colored: vec![],
    };
    bears.characteristics.hybrid_mana = vec![mtg_contracts::ColorHybridSymbol {
        colors: [
            mtg_contracts::HybridPayment::Mana(Color::W),
            mtg_contracts::HybridPayment::PayTwoGeneric,
        ],
    }];
    bears.delve = true;
    bears.capabilities = bears.requirements();
    bears.validate().unwrap();
    let mut v = board::view();
    let viewer = v.viewer;
    v.active = Some(viewer);
    v.turn_owner = viewer;
    v.priority = Some(viewer);
    v.turn.step = TurnStep::PrecombatMain;
    v.turn.lands_played = 1;
    let mut gy0 = board::card(&c, "Forest", viewer.0, Zone::Graveyard { owner: viewer });
    gy0.handle = ObjectHandle("Gy 0".into());
    let mut gy1 = board::card(&c, "Forest", viewer.0, Zone::Graveyard { owner: viewer });
    gy1.handle = ObjectHandle("Gy 1".into());
    v.objects = vec![
        board::card(&c, "Grizzly Bears", viewer.0, Zone::Hand { owner: viewer }),
        gy0,
        gy1,
    ];
    assert_eq!(
        strategy(&c).priority(&observation(v.clone())).unwrap(),
        Action::Cast {
            card: ObjectHandle("Grizzly Bears".into())
        }
    );
    v.objects.pop();
    assert_eq!(
        strategy(&c).priority(&observation(v)).unwrap(),
        Action::Pass
    );
}

/// CR 702.21a: an opponent's ward trigger on the stack offers this view's
/// player its payment. The policy pays a generic ward cost it can fund,
/// declines one it cannot, and pays a life ward only with at least twice
/// that life.
#[test]
fn generic_policy_pays_an_opponents_ward_it_can_afford() {
    let c = entry_catalog(&[
        entry_record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017"), // Tomakul Honor Guard
        entry_record!("50c477c1-8457-40f6-bba9-1a4ba0862178"), // Owlin Shieldmage
    ]);
    let ward = |name: &str, forests: usize, life: i64| {
        let mut v = board::view();
        let viewer = v.viewer;
        let opponent = PlayerId((viewer.0 + 1) % 4);
        let d = c.definitions.iter().find(|d| d.name == name).unwrap();
        let index = d
            .triggered
            .iter()
            .position(|t| {
                matches!(
                    t.condition.pattern(),
                    kir::EventPattern::BecomesTarget { .. }
                )
            })
            .unwrap() as u32;
        let source = board::card(&c, name, opponent.0, Zone::Battlefield);
        v.stack.push(VisibleStackEntry {
            mode_mask: None,
            chosen_modes: None,
            spell_copy: false,
            flashback: false,
            hybrid_colors: vec![],
            selected_additional_costs: None,
            x: None,
            mana_value: None,
            triggered: Some(mtg_core::VisibleTriggered {
                handle: StackHandle("ward".into()),
                source: Some(mtg_core::VisibleTarget {
                    announced: source.handle.clone(),
                    current: Some(source.handle.clone()),
                }),
                oracle_id: Some(d.oracle_id.clone()),
                ability: mtg_core::VisibleTriggerAbility::Intrinsic { index },
            }),
            entity_targets: vec![],
            handle: Some(StackHandle("ward".into())),
            stack_targets: vec![],
            spell: None,
            ability: None,
            player_targets: vec![],
            controller: opponent,
            cast_complete: true,
            targets: vec![],
        });
        v.objects.push(source);
        for _ in 0..forests {
            v.objects
                .push(board::card(&c, "Forest", viewer.0, Zone::Battlefield));
        }
        for (n, o) in v.objects.iter_mut().enumerate() {
            if o.oracle_id != d.oracle_id {
                o.handle = ObjectHandle(format!("land-{n}"));
            }
        }
        for player in &mut v.players {
            if player.player == viewer {
                player.life = Quantity::from(life);
            }
        }
        strategy(&c).optional_effect(&v, None)
    };
    assert!(ward("Tomakul Honor Guard", 2, 40));
    assert!(!ward("Tomakul Honor Guard", 1, 40));
    assert!(ward("Owlin Shieldmage", 0, 6));
    assert!(!ward("Owlin Shieldmage", 0, 5));
}

#[test]
fn mana_policy_stops_when_a_triggered_addition_pays_the_cost() {
    use mtg_core::testkit::{Board, CardId, Driver, FixtureCatalog, TurnStep};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        entry_record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
    ) else {
        panic!("Wild Growth fixture did not lower");
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut game = Game::new(
        Board::new(catalog.clone(), "mana-policy-triggered-addition")
            .seats(2)
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Wild Growth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let enchanted = Driver::object(&game, 1);
    let spare = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(0));
    Driver::pick_object(&mut game, enchanted);
    Driver::pay(&mut game, &[3]);
    for _ in game.live_players() {
        Driver::pass(&mut game);
    }
    Driver::cast(&mut game, CardId(4));
    assert_mana_policy_finishes_after_one_activation(&catalog, &mut game, enchanted, spare);
}

#[test]
fn printed_sacrifice_pays_the_spell_only_when_needed() {
    use mtg_core::testkit::{Board, CardId, Driver, FixtureCatalog, TurnStep};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        entry_record!("32e5339e-9e4f-46f8-b305-f9d6d3ba8bb5"),
    ) else {
        panic!("frozen printed mana fixture must lower");
    };
    insert_mana_fixture(&mut catalog, *definition);
    for forest_owner in [0, 1] {
        let mut game = Game::new(
            Board::new(catalog.clone(), "mana-policy-printed-sacrifice")
                .seats(2)
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Lotus Petal", 0, 0, false)
                .permanent_or_hand("Forest", forest_owner, forest_owner, false)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, true)
                .libraries("Forest", 4)
                .prepare(),
        );
        Driver::cast(&mut game, CardId(3));
        finish_policy_payment(&catalog, &mut game);
        let QueryResult::Complete(QueryValue::Observation(before_resolution)) =
            game.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("no public spell on the stack");
        };
        assert_eq!(before_resolution.view.stack.len(), 1);
        assert!(before_resolution.view.stack[0].cast_complete);
        for _ in game.live_players() {
            Driver::pass(&mut game);
        }
        let _ = Driver::request(&mut game, 1);
        let QueryResult::Complete(QueryValue::Observation(after_resolution)) =
            game.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("no public result");
        };
        let zone = |name| {
            after_resolution.view.objects.iter().find_map(|object| {
                object
                    .names
                    .as_ref()?
                    .iter()
                    .any(|n| n == name)
                    .then_some(object.zone)
            })
        };
        assert_eq!(zone("Grizzly Bears"), Some(Zone::Battlefield));
        assert_eq!(
            zone("Lotus Petal"),
            Some(if forest_owner == 0 {
                Zone::Battlefield
            } else {
                Zone::Graveyard { owner: PlayerId(0) }
            })
        );
    }
}

fn finish_policy_payment(catalog: &Catalog, game: &mut Game) {
    use mtg_core::testkit::Driver;

    let mut policy = strategy(catalog);
    for _ in 0..12 {
        let request = Driver::request(game, 1);
        if request.reason == Reason::Priority {
            return;
        }
        let QueryResult::Complete(QueryValue::Observation(observation)) =
            game.observe(request.player, Budget::unlimited())
        else {
            panic!("no permitted payment decision");
        };
        let answer = policy.choose_with_game(&observation, game).unwrap();
        game.respond(request.player, request.id, answer).unwrap();
    }
    panic!("policy did not finish payment");
}

#[test]
fn mana_template_pays_gold_and_treasure_only_when_needed() {
    use mtg_contracts::PredefinedToken;
    use mtg_core::testkit::{Board, CardId, Driver, FixtureCatalog, GameTestkit, TurnStep};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in [
        entry_record!("a5530fac-0bae-451d-921d-0dd4865ec91d"),
        entry_record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe"),
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } =
            compile_fixture(mtg_compiler::fixtures::CURRENT_HEADER, record)
        else {
            panic!("frozen token producer must lower");
        };
        insert_mana_fixture(&mut catalog, *definition);
    }
    for kind in [PredefinedToken::Gold, PredefinedToken::Treasure] {
        for forest_owner in [0, 1] {
            let gold = kind == PredefinedToken::Gold;
            let mut board = Board::new(catalog.clone(), "mana-policy-predefined-sacrifice")
                .seats(2)
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand(if gold { "Gild" } else { "Rapacious Dragon" }, 0, 0, true);
            for _ in 0..5 {
                board =
                    board.permanent_or_hand(if gold { "Swamp" } else { "Mountain" }, 0, 0, false);
            }
            let mut game = Game::new(
                board
                    .permanent_or_hand("Mountain", 0, 0, false)
                    .permanent_or_hand("Forest", forest_owner, forest_owner, false)
                    .permanent_or_hand("Grizzly Bears", 0, 0, true)
                    .permanent_or_hand("Grizzly Bears", 1, 1, false)
                    .permanent_or_hand("Icy Manipulator", 1, 1, false)
                    .permanent_or_hand("Island", 1, 1, false)
                    .libraries("Forest", 4)
                    .prepare(),
            );
            let settle = |game: &mut Game| {
                while !game.state.rules.stack.is_empty() {
                    Driver::pass(game);
                    Driver::request(game, 1);
                }
            };
            Driver::cast(&mut game, CardId(0));
            if gold {
                let target = Driver::object(&game, 9);
                Driver::pick_object(&mut game, target);
                Driver::pay(&mut game, &[1, 2, 3, 4]);
            } else {
                Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
            }
            settle(&mut game);
            let tokens: Vec<_> = game
                .state
                .rules
                .tokens
                .keys()
                .map(|card| game.object_id(*card).unwrap())
                .collect();
            assert_eq!(tokens.len(), if gold { 1 } else { 2 });
            Driver::pass(&mut game);
            let icy = Driver::object(&game, 10);
            Driver::action(
                &mut game,
                Action::ActivateAbility {
                    object: icy,
                    ability: mtg_core::ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            Driver::pick_object(&mut game, tokens[0]);
            Driver::pay(&mut game, &[11]);
            settle(&mut game);
            assert!(game.current(tokens[0]).unwrap().tapped);
            Driver::cast(&mut game, CardId(8));
            finish_policy_payment(&catalog, &mut game);
            assert_eq!(game.state.rules.stack.len(), 1);
            let QueryResult::Complete(QueryValue::Observation(observation)) =
                game.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!("no public spell on the stack");
            };
            assert!(observation.view.stack[0].cast_complete);
            settle(&mut game);
            assert_eq!(
                game.current(Driver::object(&game, 8)).unwrap().zone,
                Zone::Battlefield
            );
            assert_eq!(game.current(tokens[0]).is_ok(), !gold || forest_owner == 0);
            if !gold {
                assert_eq!(game.current(tokens[1]).is_ok(), forest_owner == 0);
            }
        }
    }
}

#[test]
fn printed_mana_requires_a_public_proof_against_ability_loss() {
    use mtg_core::testkit::{Board, Driver, FixtureCatalog, TurnStep};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        entry_record!("c1cbbda0-e02b-4b9c-8669-ea87ca629520"),
    ) else {
        panic!("frozen Dress Down fixture must lower");
    };
    insert_mana_fixture(&mut catalog, *definition);
    let green = ManaCost {
        generic: 0.into(),
        colored: vec![Color::G],
    };
    let two_generic = ManaCost {
        generic: 2.into(),
        colored: vec![],
    };
    for dress_down in [false, true] {
        let mut game = Game::new(
            Board::new(catalog.clone(), "mana-policy-ability-loss")
                .seats(2)
                .step(TurnStep::PrecombatMain)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Sol Ring", 0, 0, false)
                .permanent_or_hand("Dress Down", 1, 1, !dress_down)
                .libraries("Forest", 4)
                .prepare(),
        );
        Driver::request(&mut game, 1);
        let QueryResult::Complete(QueryValue::Observation(observation)) =
            game.observe(PlayerId(0), Budget::unlimited())
        else {
            panic!("public battlefield required");
        };
        let mut view = observation.view;
        assert_eq!(
            mana_policy::plan_for(&catalog, &view, &green, None).is_none(),
            dress_down
        );
        if !dress_down {
            continue;
        }

        let ring_id = mtg_core::testkit::oracle_id(&catalog, "Sol Ring");
        let ring = view
            .objects
            .iter()
            .position(|object| object.oracle_id == ring_id)
            .unwrap();
        let plan = mana_policy::plan_for(&catalog, &view, &two_generic, None).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].source, view.objects[ring].handle);
        view.objects[ring].characteristics = None;
        assert!(mana_policy::plan_for(&catalog, &view, &two_generic, None).is_none());
    }
}

#[test]
fn mana_policy_stops_when_a_replaced_production_pays_the_cost() {
    use mtg_core::testkit::{Board, CardId, Driver, FixtureCatalog, TurnStep};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    let mtg_compiler::CompileResult::Lowered { definition } = compile_fixture(
        mtg_compiler::fixtures::CURRENT_HEADER,
        entry_record!("a3a8a044-283d-443e-bc40-c2f826d70c22"),
    ) else {
        panic!("Mana Reflection fixture did not lower");
    };
    insert_mana_fixture(&mut catalog, *definition);
    let mut game = Game::new(
        Board::new(catalog.clone(), "mana-policy-multiplied-production")
            .seats(2)
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Mana Reflection", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    let forest = Driver::object(&game, 1);
    let spare = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(3));
    assert_mana_policy_finishes_after_one_activation(&catalog, &mut game, forest, spare);
}

#[test]
fn mana_policy_answers_a_produced_type_choice_during_payment() {
    use mtg_core::testkit::{Board, CardId, Driver, FixtureCatalog, TurnStep};

    let mut catalog = FixtureCatalog::Witness.get().clone();
    for row in [
        entry_record!("97159138-c34b-416e-b079-5c952383a243"),
        entry_record!("046f5783-cc7b-416a-8cf6-2bcef9c2cc1a"),
    ] {
        let mtg_compiler::CompileResult::Lowered { definition } =
            compile_fixture(mtg_compiler::fixtures::CURRENT_HEADER, row)
        else {
            panic!("frozen mana fixture did not lower");
        };
        insert_mana_fixture(&mut catalog, *definition);
    }
    let mut game = Game::new(
        Board::new(catalog.clone(), "mana-policy-produced-type")
            .seats(2)
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand("Simic Growth Chamber", 0, 0, false)
            .permanent_or_hand("Mana Flare", 1, 1, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Forest", 4)
            .prepare(),
    );
    Driver::cast(&mut game, CardId(2));
    let mut policy = strategy(&catalog);
    let mut step = || {
        let request = Driver::request(&mut game, 1);
        assert_eq!(request.player, PlayerId(0));
        let QueryResult::Complete(QueryValue::Observation(observation)) =
            game.observe(request.player, Budget::unlimited())
        else {
            panic!("no permitted payment decision");
        };
        let picked = policy.choose_with_game(&observation, &game).unwrap();
        game.respond(request.player, request.id, picked.clone())
            .unwrap();
        (request.reason, picked)
    };
    assert!(matches!(
        step().1,
        Answer::Pay {
            pay: PayAnswer::Activate { .. }
        }
    ));
    assert!(matches!(
        step(),
        (Reason::ManaColor { .. }, Answer::Pick { .. })
    ));
    assert!(matches!(
        step().1,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    ));
    assert!(matches!(
        step().1,
        Answer::Pay {
            pay: PayAnswer::Spend { .. }
        }
    ));
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(game.state.rules.stack.len(), 1);
}

fn assert_mana_policy_finishes_after_one_activation(
    catalog: &Catalog,
    game: &mut Game,
    activated: ObjectId,
    spare: ObjectId,
) {
    use mtg_core::testkit::{Driver, GameTestkit};

    let mut strategy = strategy(catalog);
    let mut choose = |game: &mut Game| {
        let request = Driver::request(game, 1);
        let QueryResult::Complete(QueryValue::Observation(observation)) =
            game.observe(request.player, Budget::unlimited())
        else {
            panic!("no permitted mana payment");
        };
        strategy.choose_with_game(&observation, game).unwrap()
    };
    let first = choose(game);
    assert!(matches!(
        first,
        Answer::Pay {
            pay: PayAnswer::Activate { .. }
        }
    ));
    Driver::answer(game, 1, first);
    let second = choose(game);
    assert!(game.current(activated).unwrap().tapped);
    assert!(matches!(
        second,
        Answer::Pay {
            pay: PayAnswer::Finish { .. }
        }
    ));
    Driver::answer(game, 1, second);
    let spend = choose(game);
    assert!(matches!(
        spend,
        Answer::Pay {
            pay: PayAnswer::Spend { .. }
        }
    ));
    Driver::answer(game, 1, spend);
    assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
    assert!(!game.current(spare).unwrap().tapped);
}
