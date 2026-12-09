use super::*;
use mtg_compiler::compile_frozen_witness as compile_fixture;
use mtg_core::{Budget, Game, MatchConfig, Prepared, QueryResult, QueryValue};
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
            gained_abilities: vec![],
            copy_exceptions: vec![],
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
            copied_oracle_id: None,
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

fn stack_spell(v: &mut PermittedView, c: &Catalog, name: &str, controller: u8) {
    let o = board::card(c, name, controller, Zone::Stack);
    v.stack.push(VisibleStackEntry {
        mode_mask: None,
        chosen_modes: None,
        spell_copy: false,
        flashback: false,
        cant_be_countered: false,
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
mod permanent_owner_hand_policy_tests {}

// Synthetic public payload probes over admitted complete source IR, not
// accepted-pod/payment/replay evidence.
mod activated_permanent_tap_policy_tests {}

// Synthetic permitted-view probes over admitted source IR; paid game inputs
// and replay are qualified separately by core's accepted-pod witnesses.
mod activated_headless_policy_tests {}

// Synthetic public payload probes over admitted source IR. Core independently
// qualifies genuine paid pod inputs, source tapping and replay.
mod temporal_adept_policy_tests {}

// Synthetic public observations: preference/readiness only, separate from pod evidence.
mod untap_activation_policy_tests {}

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
            cant_be_countered: false,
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
