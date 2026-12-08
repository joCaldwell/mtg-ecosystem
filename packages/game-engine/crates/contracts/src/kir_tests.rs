//! KIR signatures, operand scope, and executor qualification.
use super::*;

#[test]
fn distinct_power_requires_a_trigger_and_a_creature_set() {
    let amount = |kind| Amount::Distinct {
        set: SetExpr::battlefield(Pred(vec![Atom::Type { kind }])),
        characteristic: DistinctCharacteristic::Power,
    };
    let condition = |kind| Cond::Compare {
        left: amount(kind),
        cmp: Cmp::AtLeast,
        right: Amount::fixed(3),
    };
    let pattern = EventPattern::your_upkeep();
    let trigger = CondSite::Trigger { pattern: &pattern };
    assert!(check_cond(trigger, &condition(CardKind::Creature)).is_ok());
    assert!(
        check_cond(trigger, &condition(CardKind::Artifact))
            .unwrap_err()
            .to_string()
            .contains("distinct_power_of_noncreatures")
    );
    for site in [
        CondSite::Activation { source: true },
        CondSite::Duration { recipient: None },
        CondSite::Entry,
        CondSite::Static,
    ] {
        assert!(
            check_cond(site, &condition(CardKind::Creature))
                .unwrap_err()
                .to_string()
                .contains("distinct_power_site")
        );
    }
    assert!(check_cond(CondSite::SpellAnnouncement, &condition(CardKind::Creature)).is_err());
    assert!(!super::statics::cda_amount(&amount(CardKind::Creature)));
}

/// CR 105.2, 400.2, 608.2h: an effect counts the colours of one event
/// object, a public appearance. A bound object or pool can hold a card no
/// other seat sees; sets and card types have no effect-site reader.
#[test]
fn distinct_colours_at_an_effect_read_only_public_objects() {
    let distinct = |set, characteristic| {
        gain(
            PlayerExpr::you(Context::Triggered),
            Amount::Distinct {
                set,
                characteristic,
            },
        )
    };
    let colours = |set| distinct(set, DistinctCharacteristic::Color);
    let spell_object = || SetExpr::One {
        object: Ref::EventObject {
            role: EventObjectRole::CastSpell,
        },
    };
    let cast = TriggerCondition::on(EventPattern::Cast {
        caster: PlayerExpr::you(Context::Triggered),
        spell: Pred::default(),
        targets_source: false,
        target: Pred::default(),
    });
    let dies = TriggerCondition::on(EventPattern::self_dies());
    let triggered = |event| Env {
        in_combat: false,
        granted: false,
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        targets: &[],
        event,
        announced_x: false,
        single_cost_object: false,
        chosen_counter_removal: false,
    };
    check(&colours(spell_object()), &triggered(Some(&cast))).unwrap();
    // The event must supply the object.
    assert!(matches!(
        check(&colours(spell_object()), &triggered(Some(&dies))),
        Err(KirError::Scope(_))
    ));
    assert!(matches!(
        check(&colours(spell_object()), &triggered(None)),
        Err(KirError::Scope(_))
    ));
    for characteristic in [
        DistinctCharacteristic::CardType,
        DistinctCharacteristic::BasicLandType,
    ] {
        assert_eq!(
            check(
                &distinct(spell_object(), characteristic),
                &triggered(Some(&cast))
            ),
            Err(KirError::Type(
                "distinct card or land types outside a static or condition".into()
            ))
        );
    }
    // A bound object may be a card in a hand or library.
    assert_eq!(
        check(
            &colours(SetExpr::One {
                object: Ref::BoundVar { id: 1 },
            }),
            &triggered(Some(&cast))
        ),
        Err(KirError::Scope(
            "distinct colours of an object not every seat sees".into()
        ))
    );
    // CR 105.2, 400.2: the permanents a battlefield set matches are public.
    let you = PlayerExpr::you(Context::Triggered);
    let yours = SetExpr::battlefield(Pred(vec![Atom::ControlledBy {
        player: you.clone(),
    }]));
    check(&colours(yours.clone()), &triggered(Some(&cast))).unwrap();
    check(&colours(yours.clone()), &triggered(None)).unwrap();
    // A hidden zone, or a pool or nested set that can hold a hidden card,
    // never reaches the count; another public zone has no reader.
    for (set, refusal) in [
        (
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of: you.clone() },
                filter: Pred::default(),
            },
            KirError::Scope("distinct colours among cards no other seat sees".into()),
        ),
        (
            SetExpr::Matching {
                zone: ZoneExpr::Library { of: you.clone() },
                filter: Pred::default(),
            },
            KirError::Scope("distinct colours among cards no other seat sees".into()),
        ),
        (
            SetExpr::Matching {
                zone: ZoneExpr::Anywhere,
                filter: Pred::default(),
            },
            KirError::Scope("distinct colours among cards no other seat sees".into()),
        ),
        (
            SetExpr::Pool {
                pool: Ref::BoundVar { id: 1 },
            },
            KirError::Scope("distinct colours of a set that can hold a hidden card".into()),
        ),
        (
            SetExpr::Union {
                parts: vec![
                    yours.clone(),
                    SetExpr::Pool {
                        pool: Ref::BoundVar { id: 1 },
                    },
                ],
            },
            KirError::Scope("distinct colours of a set that can hold a hidden card".into()),
        ),
        (
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of: you.clone() },
                filter: Pred::default(),
            },
            KirError::Type("distinct colours of a set outside the battlefield".into()),
        ),
    ] {
        assert_eq!(
            check(&colours(set.clone()), &triggered(Some(&cast))),
            Err(refusal),
            "{set:?}"
        );
    }
    // CR 105.2: no filter reads a colour count per candidate, so one inside
    // a comparison is refused, not read.
    let compared = SetExpr::battlefield(Pred(vec![Atom::Power {
        cmp: Cmp::AtMost,
        value: Amount::Times {
            factor: 2.into(),
            of: Box::new(Amount::Distinct {
                set: yours,
                characteristic: DistinctCharacteristic::Color,
            }),
        },
    }]));
    assert_eq!(
        check(
            &gain(you, Amount::Count { set: compared }),
            &triggered(None)
        ),
        Err(KirError::Type(
            "distinct count inside a filter comparison".into()
        ))
    );
}

#[test]
fn event_alternatives_check_each_branch_and_intersect_scalar_roles() {
    let entry = EventPattern::self_enters();
    let pair = |first, second| EventPattern::AnyOf {
        first: Box::new(first),
        second: Box::new(second),
    };
    let attack = EventPattern::Attacks {
        attacker: Pred::source(),
        defender: None,
    };
    let death = EventPattern::Dies {
        object: Pred::creatures(),
    };
    let valid = pair(attack.clone(), pair(entry.clone(), death.clone()));
    check_event(&valid, false).unwrap();
    assert!(!valid.supplies_object(EventObjectRole::Attacked));
    assert!(!valid.supplies_object(EventObjectRole::ZoneChangeSuccessor));
    assert!(valid.supplies_player(EventPlayerRole::ControllerOfEventObject));
    assert!(pair(entry.clone(), death).supplies_object(EventObjectRole::ZoneChangeSuccessor));
    check_event(&pair(attack.clone(), attack), false).unwrap();

    let placement = EventPattern::CountersPlaced {
        object: Pred::default(),
        counter: CounterKind::Loyalty,
        placer: Some(PlayerExpr::you(Context::Triggered)),
        per_counter: false,
    };
    assert!(placement.supplies_amount(EventAmountRole::Occurrence));
    let mixed = pair(placement, entry.clone());
    check_event(&mixed, false).unwrap();
    assert!(!mixed.supplies_amount(EventAmountRole::Occurrence));

    let bad = EventPattern::Enters {
        object: Pred(vec![Atom::Is {
            object: Ref::AttachedTo,
        }]),
    };
    assert!(check_event(&pair(entry.clone(), bad), false).is_err());
    let own_cast = EventPattern::Cast {
        caster: PlayerExpr::you(Context::Triggered),
        spell: Pred::source(),
        targets_source: false,
        target: Pred::default(),
    };
    assert!(check_event(&pair(entry, own_cast), false).is_err());
}
use crate::{BeginningStep, PermanentFilter};

#[test]
fn attack_destinations_check_selectors_and_expose_only_their_occurrence_roles() {
    let defender = AttackDefenderTest {
        player: Some(AttackPlayerTest::AttachedPlayer),
        planeswalker_controller: None,
    };
    let attack = |defender| EventPattern::Attacks {
        attacker: Pred::creatures(),
        defender,
    };
    let declaration = |defender| EventPattern::AttackDeclaration {
        player: PlayerExpr::EachPlayer,
        attackers: Pred::creatures(),
        cmp: Cmp::AtLeast,
        count: 1,
        per_defender: true,
        defender,
    };
    for event in [attack(Some(defender.clone())), declaration(Some(defender))] {
        assert!(check_event(&event, false).is_err());
        check_event(&event, true).unwrap();
        assert!(event.supplies_player(EventPlayerRole::AttackingPlayer));
    }
    let attack = attack(Some(AttackDefenderTest {
        player: None,
        planeswalker_controller: Some(PlayerExpr::you(Context::Triggered)),
    }));
    check_event(&attack, false).unwrap();
    assert!(attack.supplies_player(EventPlayerRole::DefendingPlayer));
    assert!(!declaration(None).supplies_player(EventPlayerRole::DefendingPlayer));
    assert!(check_event(&declaration(None), false).is_err());
    assert!(check_event(&declaration(Some(AttackDefenderTest::default())), false).is_err());
}

fn spell<'a>(targets: &'a [TargetSpec]) -> Env<'a> {
    Env {
        in_combat: false,
        granted: false,
        context: Context::Spell,
        source_zone: crate::FunctioningZone::Stack,
        targets,
        event: None,
        announced_x: false,
        single_cost_object: false,
        chosen_counter_removal: false,
    }
}
fn gain(player: PlayerExpr, amount: Amount) -> Node {
    Node::Do(Verb::GainLife { player, amount })
}
fn player_target() -> Vec<TargetSpec> {
    vec![TargetSpec::new(0, "line:0:1", TargetDomain::AnyPlayer)]
}
fn creature_target() -> Vec<TargetSpec> {
    vec![
        TargetSpec::new(0, "line:0:1", TargetDomain::BattlefieldPermanent)
            .with_filter(PermanentFilter::any().with_types([CardKind::Creature])),
    ]
}

#[test]
fn controller_role_must_be_the_one_the_context_defines() {
    // CR 109.5: "you" in a spell is its controller, never an ability's.
    let you = |context| gain(PlayerExpr::you(context), Amount::fixed(3));
    assert!(check(&you(Context::Spell), &spell(&[])).is_ok());
    for wrong in [Context::Activated, Context::Triggered] {
        assert!(matches!(
            check(&you(wrong), &spell(&[])),
            Err(KirError::Scope(_))
        ));
    }
    let mut ability = spell(&[]);
    ability.context = Context::Activated;
    assert!(check(&you(Context::Activated), &ability).is_ok());
    assert!(matches!(
        check(&you(Context::Spell), &ability),
        Err(KirError::Scope(_))
    ));
    for role in [
        ControllerRole::StaticController,
        ControllerRole::EnteringController,
        ControllerRole::ProspectiveCaster,
        ControllerRole::SpecialActionPlayer,
        ControllerRole::CardOwner,
        ControllerRole::AbilityHolder,
    ] {
        let node = gain(
            PlayerExpr::Is {
                who: Ref::Controller { role },
            },
            Amount::fixed(1),
        );
        assert!(matches!(check(&node, &spell(&[])), Err(KirError::Scope(_))));
    }
}

#[test]
fn target_references_need_an_announced_slot_of_the_right_kind() {
    let node = gain(PlayerExpr::target(0), Amount::fixed(2));
    // CR 601.2c: no announced occurrence.
    assert!(matches!(check(&node, &spell(&[])), Err(KirError::Scope(_))));
    let requirements = check(&node, &spell(&player_target())).unwrap();
    assert_eq!(requirements.target_slots, BTreeSet::from([0]));
    // A creature target is not a player.
    assert!(matches!(
        check(&node, &spell(&creature_target())),
        Err(KirError::Type(_))
    ));
    assert_eq!(target_slots(&node), BTreeSet::from([0]));
}

#[test]
fn grouped_trigger_proof_reads_event_subjects_in_nested_programs() {
    use crate::{Instruction, ManaCost, SpellProgram, SpellTiming};

    let program = |node| {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            node,
            source_block: 0,
        });
        program
    };
    let effect = |player| gain(player, Amount::fixed(1));
    let target = effect(PlayerExpr::target(0));
    assert!(!reads_event_subject(&program(target.clone())));
    assert_eq!(target_slots(&target), BTreeSet::from([0]));

    let event_player = effect(PlayerExpr::event(EventPlayerRole::ControllerOfEventObject));
    assert!(reads_event_subject(&program(event_player)));
    let event_object = effect(PlayerExpr::ControllerOf {
        object: Ref::EventObject {
            role: EventObjectRole::Died,
        },
    });
    let nested = Node::IfPays {
        payer: PlayerExpr::you(Context::Triggered),
        payment: ResolutionCost::mana(ManaCost {
            generic: 1.into(),
            colored: vec![],
        }),
        required: false,
        node: Box::new(Node::Reflexive {
            when: ReflexiveWhen::Paid,
            program: Box::new(program(event_object)),
        }),
    };
    assert!(reads_event_subject(&program(nested)));
}

#[test]
fn antecedent_movement_scan_checks_explicit_references_in_nested_verbs() {
    use crate::{Instruction, SpellProgram, SpellTiming};

    let reference = Ref::Target { slot: 0 };
    let moves = Verb::Move {
        what: SetExpr::target(1),
        to: Destination::Battlefield {
            controller: PlayerExpr::OwnerOf { object: reference },
            tapped: false,
        },
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::act(moves, 0));
    let nested = Instruction::Kernel {
        node: Node::Delayed {
            event: DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, false),
            capture_from: None,
            capture_event_object: None,
            program: Box::new(program),
        },
        source_block: 0,
    };
    assert!(references_moved_object(&[nested], reference));

    let only_implicit_slot = Instruction::act(
        Verb::Destroy {
            what: SetExpr::Targets { slots: vec![0] },
            regeneration_forbidden: false,
        },
        0,
    );
    let non_movement = Instruction::act(
        Verb::Tap {
            what: SetExpr::target(0),
        },
        0,
    );
    assert!(!references_moved_object(
        &[only_implicit_slot, non_movement],
        reference
    ));
}

#[test]
fn event_players_exist_only_for_events_that_supply_the_role() {
    let caster = gain(PlayerExpr::event(EventPlayerRole::Caster), Amount::fixed(1));
    let cast = TriggerCondition::on(EventPattern::Cast {
        caster: PlayerExpr::EachPlayer,
        spell: Pred::default(),
        targets_source: false,
        target: Pred::default(),
    });
    let step = TriggerCondition::on(EventPattern::StepBegins {
        step: BeginningStep::Upkeep,
        active: PlayerExpr::EachPlayer,
    });
    let self_dies = TriggerCondition::on(EventPattern::self_dies());
    let triggered = |event| Env {
        in_combat: false,
        granted: false,
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        targets: &[],
        event,
        announced_x: false,
        single_cost_object: false,
        chosen_counter_removal: false,
    };
    let requirements = check(&caster, &triggered(Some(&cast))).unwrap();
    assert!(requirements.event_player);
    assert!(
        requirements
            .capabilities
            .contains(&Capability::EventPlayerRecipientV1)
    );
    // CR 603.2: a beginning-of-step event has an active player, no caster.
    assert!(matches!(
        check(&caster, &triggered(Some(&step))),
        Err(KirError::Scope(_))
    ));
    let active = gain(
        PlayerExpr::event(EventPlayerRole::ActivePlayer),
        Amount::fixed(1),
    );
    assert!(check(&active, &triggered(Some(&step))).is_ok());
    assert!(matches!(
        check(&caster, &triggered(Some(&self_dies))),
        Err(KirError::Scope(_))
    ));
    assert!(matches!(
        check(&caster, &triggered(None)),
        Err(KirError::Scope(_))
    ));
    assert!(matches!(
        check(&caster, &spell(&[])),
        Err(KirError::Scope(_))
    ));
}

#[test]
fn announced_x_is_in_scope_only_when_the_object_has_x() {
    let node = gain(
        PlayerExpr::you(Context::Spell),
        Amount::Var {
            of: Ref::AnnouncedX,
        },
    );
    assert!(matches!(check(&node, &spell(&[])), Err(KirError::Scope(_))));
    let mut with_x = spell(&[]);
    with_x.announced_x = true;
    let requirements = check(&node, &with_x).unwrap();
    assert!(requirements.announced_x);
    assert_eq!(requirements.tiers, Tiers::EXECUTES);
    // CR 107.3: the same announced value can feed a player or a group.
    let targets = player_target();
    let targeted = Env {
        announced_x: true,
        single_cost_object: false,
        chosen_counter_removal: false,
        ..spell(&targets)
    };
    for (player, env) in [
        (PlayerExpr::you(Context::Spell), &with_x),
        (PlayerExpr::target(0), &targeted),
        (PlayerExpr::opponents(Context::Spell), &with_x),
    ] {
        let node = Node::Do(Verb::LoseLife {
            player,
            amount: Amount::announced_x(),
        });
        assert_eq!(check(&node, env).unwrap().tiers, Tiers::EXECUTES);
    }
    // A battlefield count does not consume the announced X.
    let counted = gain(
        PlayerExpr::you(Context::Spell),
        Amount::Count {
            set: SetExpr::battlefield(Pred::default()),
        },
    );
    let requirements = check(&counted, &with_x).unwrap();
    assert!(!requirements.announced_x);
    assert_eq!(requirements.tiers, Tiers::EXECUTES);
}

#[test]
fn life_loss_projects_actual_amount_to_a_later_verb() {
    let pair = |amount| {
        Node::Seq(vec![
            Node::Do(Verb::LoseLife {
                player: PlayerExpr::opponents(Context::Spell),
                amount,
            }),
            gain(
                PlayerExpr::you(Context::Spell),
                Amount::Var {
                    of: Ref::StepResult {
                        step: 0,
                        role: StepRole::Amount,
                    },
                },
            ),
        ])
    };
    let node = pair(Amount::fixed(0));
    let requirements = check(&node, &spell(&[])).unwrap();
    assert_eq!(requirements.capabilities, node_capabilities(&node));
    assert!(requirements.capabilities.contains(&Capability::LifeLossV1));
    assert!(check(&pair(Amount::announced_x()), &spell(&[])).is_err());
    let env = Env {
        announced_x: true,
        single_cost_object: false,
        chosen_counter_removal: false,
        ..spell(&[])
    };
    assert!(
        check(&pair(Amount::announced_x()), &env)
            .unwrap()
            .announced_x
    );
}

#[test]
fn a_binder_rejects_an_id_already_in_scope() {
    let each = |var, body| Node::ForEach {
        var,
        over: Domain::Players {
            players: PlayerExpr::opponents(Context::Spell),
        },
        body: Box::new(body),
    };
    let gain_to = |id| {
        gain(
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            },
            Amount::fixed(1),
        )
    };
    let already = |checked: Result<_, KirError>| matches!(checked, Err(KirError::Scope(message)) if message == "variable 0 is already bound");
    // An inner binder may not reuse an enclosing id: nothing shadows.
    assert!(already(check(&each(0, each(0, gain_to(0))), &spell(&[]))));
    // A player binder that the body never reads has no iteration semantics.
    assert!(matches!(
        check(&each(0, gain(PlayerExpr::you(Context::Spell), Amount::fixed(1))), &spell(&[])),
        Err(KirError::Unaudited(message)) if message == "unused player member binder"
    ));
    // CR 701.20a: a reveal's found subset is a second binder, under the
    // same rule.
    let reveal = |found| Node::Inspect {
        var: 0,
        viewer: PlayerExpr::you(Context::Spell),
        source: InspectSource::LibraryTop {
            player: PlayerExpr::you(Context::Spell),
            count: 1,
            until: Some(RevealUntil {
                filter: Pred(vec![Atom::Type {
                    kind: CardKind::Creature,
                }]),
                found,
            }),
        },
        visibility: InspectVisibility::Public,
        body: Box::new(Node::Do(Verb::Move {
            what: SetExpr::Revealed {
                var: found,
                filter: Pred::default(),
                except: None,
            },
            to: Destination::OwnerHand,
        })),
    };
    assert!(already(check(&reveal(0), &spell(&[]))));
    assert!(check(&reveal(1), &spell(&[])).is_ok());
    // Sibling binders may reuse the same id.
    assert!(check(&Node::Seq(vec![reveal(1), reveal(1)]), &spell(&[])).is_ok());
}

#[test]
fn bound_variables_and_step_results_follow_lexical_scope() {
    let you = PlayerExpr::you(Context::Spell);
    let each = |body| Node::ForEach {
        var: 7,
        over: Domain::Players {
            players: PlayerExpr::opponents(Context::Spell),
        },
        body: Box::new(body),
    };
    let bound = gain(
        PlayerExpr::Is {
            who: Ref::BoundVar { id: 7 },
        },
        Amount::fixed(1),
    );
    // Unbound outside the loop, bound inside it.
    assert!(matches!(
        check(&bound, &spell(&[])),
        Err(KirError::Scope(_))
    ));
    assert!(check(&each(bound), &spell(&[])).is_ok());
    let bound_draw = Node::Do(Verb::Draw {
        player: PlayerExpr::Is {
            who: Ref::BoundVar { id: 7 },
        },
        amount: Amount::fixed(1),
    });
    assert!(check(&each(bound_draw), &spell(&[])).is_ok());
    let other = gain(
        PlayerExpr::Is {
            who: Ref::BoundVar { id: 8 },
        },
        Amount::fixed(1),
    );
    assert!(matches!(
        check(&each(other), &spell(&[])),
        Err(KirError::Scope(_))
    ));
    // A step may read only steps performed before it (CR 608.2c).
    let result = |step| {
        gain(
            you.clone(),
            Amount::Var {
                of: Ref::StepResult {
                    step,
                    role: StepRole::Amount,
                },
            },
        )
    };
    let first = gain(you.clone(), Amount::fixed(1));
    assert!(check(&Node::Seq(vec![first.clone(), result(0)]), &spell(&[])).is_ok());
    let step_draw = Node::Do(Verb::Draw {
        player: you.clone(),
        amount: Amount::Var {
            of: Ref::StepResult {
                step: 0,
                role: StepRole::Amount,
            },
        },
    });
    assert!(check(&Node::Seq(vec![first.clone(), step_draw]), &spell(&[])).is_ok());
    for forward in [
        Node::Seq(vec![result(0), first.clone()]),
        Node::Seq(vec![first.clone(), result(1)]),
        result(0),
    ] {
        assert!(matches!(
            check(&forward, &spell(&[])),
            Err(KirError::Scope(_))
        ));
    }
}

/// CR 608.2c: a reader resolves against its nearest enclosing sequence,
/// through single-child control bodies (`If`, `Optional`, `IfPays`,
/// `UnlessPays`) only. A multi-node body is its own sequence, and a loop
/// starts a new scope.
#[test]
fn step_and_decision_reads_pass_through_single_child_control_bodies() {
    let you = PlayerExpr::you(Context::Spell);
    let scoped = |node: &Node| matches!(check(node, &spell(&[])), Err(KirError::Scope(_)));
    let result = |step| {
        gain(
            you.clone(),
            Amount::Var {
                of: Ref::StepResult {
                    step,
                    role: StepRole::Amount,
                },
            },
        )
    };
    let first = gain(you.clone(), Amount::fixed(1));
    let when = |then: Node| Node::If {
        condition: HistoryQuery::paid_cost("kicker").compare(Cmp::AtLeast, 1.into()),
        then: Box::new(then),
        otherwise: None,
    };
    let optional = |node: Node| Node::Optional {
        chooser: you.clone(),
        node: Box::new(node),
    };
    // A wrapped member reads step 0, directly or one body deeper.
    for nested in [
        when(result(0)),
        optional(result(0)),
        when(optional(result(0))),
    ] {
        let node = Node::Seq(vec![first.clone(), nested]);
        assert!(check(&node, &spell(&[])).is_ok(), "{node:?}");
    }
    // A decision read one body deeper names the same sibling (CR 118.12).
    let decided = Node::Seq(vec![
        optional(first.clone()),
        when(Node::If {
            condition: Cond::Decision {
                step: 0,
                is: StepDecision::Accepted,
            },
            then: Box::new(first.clone()),
            otherwise: None,
        }),
    ]);
    assert!(check(&decided, &spell(&[])).is_ok());
    // An admitted multi-member wrap: its body is a sequence of its own, and
    // a later member reads only a step before the wrap.
    let wrapped = Node::Seq(vec![
        first.clone(),
        when(Node::Seq(vec![first.clone(), result(0)])),
        result(0),
    ]);
    assert!(check(&wrapped, &spell(&[])).is_ok());
    // A rejected one: a read of a wrapped step names the wrap, which
    // supplies nothing, and the body cannot read the outer step 0 (its
    // own step 0 is the reader itself).
    for renumbered in [
        Node::Seq(vec![
            first.clone(),
            when(Node::Seq(vec![first.clone(), first.clone()])),
            result(1),
        ]),
        Node::Seq(vec![
            first.clone(),
            when(Node::Seq(vec![result(0), first.clone()])),
        ]),
    ] {
        assert!(scoped(&renumbered), "{renumbered:?}");
    }
    // A loop body starts a new scope.
    let each = Node::ForEach {
        var: 7,
        over: Domain::Players {
            players: PlayerExpr::opponents(Context::Spell),
        },
        body: Box::new(result(0)),
    };
    assert!(scoped(&Node::Seq(vec![first.clone(), each.clone()])));
    // The compiler's wrap guard reads the same steps: results and decisions,
    // nested ones included, conservatively across scopes.
    let reads =
        |node: &Node| crate::kir::step_reads(node).map(|s| s.into_iter().collect::<Vec<_>>());
    assert_eq!(reads(&first), Some(vec![]));
    assert_eq!(reads(&when(optional(result(2)))), Some(vec![2]));
    assert_eq!(reads(&decided), Some(vec![0]));
    assert_eq!(reads(&each), Some(vec![0]));
    assert_eq!(
        reads(&Node::Seq(vec![result(1), when(result(3))])),
        Some(vec![1, 3])
    );
}

/// CR 118.12, 608.2c: a decision an `If` guards was never offered when its
/// condition did not hold, and no rule says what "doesn't" or "can't" means
/// then. Only a positive read passes through it; every negative read of it
/// is refused by name, while an unguarded decision keeps all of them.
#[test]
fn a_guarded_decision_admits_only_a_positive_read() {
    let you = PlayerExpr::you(Context::Spell);
    let first = gain(you.clone(), Amount::fixed(1));
    let kicked = HistoryQuery::paid_cost("kicker").compare(Cmp::AtLeast, 1.into());
    let optional = Node::Optional {
        chooser: you.clone(),
        node: Box::new(first.clone()),
    };
    let guarded = Node::If {
        condition: kicked.clone(),
        then: Box::new(optional.clone()),
        otherwise: None,
    };
    let read = |is| Cond::Decision { step: 0, is };
    let reader = |decision: Node, condition: Cond| {
        Node::Seq(vec![
            decision,
            Node::If {
                condition,
                then: Box::new(first.clone()),
                otherwise: None,
            },
        ])
    };
    let not = |condition| Cond::Not {
        condition: Box::new(condition),
    };
    let negative = [
        not(read(StepDecision::Accepted)),
        not(Cond::All {
            conditions: vec![read(StepDecision::Accepted), kicked.clone()],
        }),
        read(StepDecision::Declined),
        read(StepDecision::Unable),
    ];
    let refused = Err(KirError::Unaudited(
        "condition:guarded_decision_negative".into(),
    ));
    for condition in &negative {
        let node = reader(guarded.clone(), condition.clone());
        assert_eq!(check(&node, &spell(&[])).map(|_| ()), refused, "{node:?}");
        // The same read of an unguarded decision stays admitted.
        let node = reader(optional.clone(), condition.clone());
        assert!(check(&node, &spell(&[])).is_ok(), "{node:?}");
    }
    let node = reader(guarded, read(StepDecision::Accepted));
    assert!(check(&node, &spell(&[])).is_ok(), "{node:?}");
}

/// CR 608.2c, 107.1b: a capped repeat's count is a printed count of at
/// least one; zero, a negative count and a computed one are refused.
#[test]
fn a_capped_repeat_admits_only_a_fixed_count_of_at_least_one() {
    let you = PlayerExpr::you(Context::Spell);
    let repeat = |more| Node::Repeat {
        body: Box::new(Node::Seq(vec![gain(you.clone(), Amount::fixed(1))])),
        again: HistoryQuery::paid_cost("kicker").compare(Cmp::AtLeast, 1.into()),
        more: Some(more),
    };
    for admitted in [Amount::fixed(1), Amount::fixed(3)] {
        let node = repeat(admitted);
        assert!(check(&node, &spell(&[])).is_ok(), "{node:?}");
    }
    for refused in [
        Amount::fixed(-1),
        Amount::fixed(0),
        HistoryQuery::paid_cost("kicker").amount(),
    ] {
        let node = repeat(refused);
        assert_eq!(
            check(&node, &spell(&[])).map(|_| ()),
            Err(KirError::Unaudited(
                "repeat count is not a fixed count of at least one".into()
            )),
            "{node:?}"
        );
    }
}

/// CR 608.2h, 701.21a: an amount measures an earlier step's object only
/// when that step is one player's sacrifice of one permanent; the spell's
/// cost object only when its cost records exactly one (CR 601.2h, 118.8).
#[test]
fn measured_step_and_cost_objects_need_exactly_one_object() {
    let you = PlayerExpr::you(Context::Spell);
    let power = |object| Amount::StatOf {
        object,
        stat: Stat::Power,
    };
    let sacrifice = |player, count| {
        Node::Do(Verb::Sacrifice {
            player,
            count,
            what: SetExpr::battlefield(Pred::creatures()),
            greatest_power: false,
        })
    };
    let read = gain(
        you.clone(),
        power(Ref::StepResult {
            step: 0,
            role: StepRole::Objects,
        }),
    );
    let targets = player_target();
    let one = sacrifice(PlayerExpr::target(0), Some(Amount::fixed(1)));
    assert!(check(&Node::Seq(vec![one, read.clone()]), &spell(&targets)).is_ok());
    for producer in [
        sacrifice(PlayerExpr::target(0), None),
        sacrifice(
            PlayerExpr::opponents(Context::Spell),
            Some(Amount::fixed(1)),
        ),
        sacrifice(PlayerExpr::target(0), Some(Amount::fixed(2))),
    ] {
        assert!(matches!(
            check(&Node::Seq(vec![producer, read.clone()]), &spell(&targets)),
            Err(KirError::Scope(_))
        ));
    }
    let cost = gain(
        you,
        power(Ref::CostResult {
            role: StepRole::Objects,
        }),
    );
    assert!(matches!(check(&cost, &spell(&[])), Err(KirError::Scope(_))));
    let mut paid = spell(&[]);
    paid.single_cost_object = true;
    assert!(check(&cost, &paid).is_ok());
}

#[test]
fn chosen_counter_removal_binds_only_an_activated_cost_amount() {
    let chosen = |minimum| crate::CostTerm::RemoveSourceCounters {
        cost: crate::RemoveCounterCost {
            kind: CounterKind::PlusOnePlusOne,
            amount: crate::CounterCostAmount::Chosen { minimum },
        },
    };
    let [zero, one] = [0, 1].map(|minimum| crate::ActivationCost(vec![chosen(minimum.into())]));
    for cost in [&zero, &one] {
        assert!(cost.validate_terms(crate::FunctioningZone::Battlefield, false));
        assert!(!cost.validate_terms(crate::FunctioningZone::Battlefield, true));
        assert!(!cost.validate_terms(crate::FunctioningZone::Hand, false));
    }
    for terms in [
        vec![chosen((-1).into())],
        vec![chosen(0.into()), chosen(0.into())],
    ] {
        assert!(
            !crate::ActivationCost(terms)
                .validate_terms(crate::FunctioningZone::Battlefield, false)
        );
    }
    let fixed = crate::CounterCostAmount::Fixed(3.into());
    assert_eq!(
        serde_json::to_value(&fixed).unwrap(),
        serde_json::json!("3")
    );
    assert_eq!(
        serde_json::from_value::<crate::CounterCostAmount>(serde_json::json!("3")).unwrap(),
        fixed
    );
    assert!(
        serde_json::from_value::<crate::CounterCostAmount>(
            serde_json::json!({"minimum":"0","maximum":"3"})
        )
        .is_err()
    );
    let env = Env {
        context: Context::Activated,
        chosen_counter_removal: true,
        ..spell(&[])
    };
    let you = PlayerExpr::you(Context::Activated);
    let paid = Ref::CostResult {
        role: StepRole::Amount,
    };
    let read = gain(you.clone(), Amount::Var { of: paid });
    assert!(check(&read, &env).is_ok());
    assert!(
        check(
            &read,
            &Env {
                chosen_counter_removal: false,
                ..env
            }
        )
        .is_err()
    );
    for role in [StepRole::Objects, StepRole::Player] {
        let read_wrong_role = gain(
            you.clone(),
            Amount::Var {
                of: Ref::CostResult { role },
            },
        );
        assert!(check(&read_wrong_role, &env).is_err());
    }
    let payment = ResolutionCost::RemoveSourceCounters {
        cost: zero.removed_counters().unwrap().clone(),
    };
    let pass = Box::new(gain(you.clone(), Amount::fixed(1)));
    for node in [
        Node::UnlessPays {
            payer: you.clone(),
            payment: payment.clone(),
            node: pass.clone(),
        },
        Node::IfPays {
            payer: you,
            payment,
            required: false,
            node: pass,
        },
    ] {
        assert!(check(&node, &env).is_err());
    }
}

#[test]
fn control_checks_branches_bindings_payments_and_capabilities() {
    let you = PlayerExpr::you(Context::Spell);
    let set = SetExpr::Matching {
        zone: ZoneExpr::Graveyards,
        filter: Pred::default(),
    };
    let size = Amount::Count { set: set.clone() };
    let body = Node::ForEach {
        var: 2,
        over: Domain::Objects {
            set: SetExpr::Pool {
                pool: Ref::BoundVar { id: 1 },
            },
        },
        body: Box::new(gain(
            PlayerExpr::OwnerOf {
                object: Ref::BoundVar { id: 2 },
            },
            Amount::Count {
                set: SetExpr::One {
                    object: Ref::BoundVar { id: 2 },
                },
            },
        )),
    };
    let choose = Node::Choose {
        var: 1,
        chooser: ChoiceBy::decision(you.clone()),
        domain: ChoiceDomain::Objects {
            set: set.clone(),
            minimum: size.clone(),
            maximum: size,
        },
        body: Box::new(body),
    };
    let pay = |payment| Node::UnlessPays {
        payer: you.clone(),
        payment,
        node: Box::new(Node::Do(Verb::LoseLife {
            player: you.clone(),
            amount: Amount::fixed(1),
        })),
    };
    let control = Node::If {
        condition: Cond::All {
            conditions: vec![
                Cond::Exists { set },
                Cond::Not {
                    condition: Box::new(
                        HistoryQuery::paid_cost("kicker").compare(Cmp::AtLeast, 1.into()),
                    ),
                },
                Cond::Compare {
                    left: Amount::announced_x(),
                    cmp: Cmp::AtLeast,
                    right: Amount::fixed(1),
                },
            ],
        },
        then: Box::new(Node::Seq(vec![
            Node::Optional {
                chooser: you.clone(),
                node: Box::new(Node::Do(Verb::LoseLife {
                    player: you.clone(),
                    amount: Amount::fixed(1),
                })),
            },
            choose.clone(),
        ])),
        otherwise: Some(Box::new(Node::Seq(vec![
            pay(ResolutionCost::PayLife {
                amount: Amount::fixed(1),
            }),
            pay(ResolutionCost::mana(ManaRequirement {
                generic: Amount::announced_x(),
                colored: vec![],
                hybrid_mana: vec![],
            })),
        ]))),
    };
    let env = Env {
        announced_x: true,
        single_cost_object: false,
        chosen_counter_removal: false,
        ..spell(&[])
    };
    let requirements = check(&control, &env).unwrap();
    // CR 118.3: an optional choice has no single feasibility rule, so it is
    // not admitted as an optional action.
    let undecidable = Node::Optional {
        chooser: you.clone(),
        node: Box::new(choose),
    };
    assert!(matches!(
        check(&undecidable, &env),
        Err(KirError::Unaudited(_))
    ));
    assert!(requirements.announced_x);
    // CR 608.2d: the object choice derives its own capability.
    assert_eq!(
        requirements.capabilities,
        BTreeSet::from([
            Capability::KernelControlV1,
            Capability::LifeGainV1,
            Capability::LifeLossV1,
            Capability::ResolutionObjectChoiceV1,
        ])
    );
    assert_eq!(requirements.capabilities, node_capabilities(&control));
}

#[test]
fn control_rejects_unsupported_operands_and_children() {
    let you = PlayerExpr::you(Context::Spell);
    let child = || Box::new(gain(you.clone(), Amount::fixed(1)));
    let choice = |minimum, maximum| Node::Choose {
        var: 0,
        chooser: ChoiceBy::decision(you.clone()),
        domain: ChoiceDomain::Objects {
            set: SetExpr::battlefield(Pred::creatures()),
            minimum: Amount::fixed(minimum),
            maximum: Amount::fixed(maximum),
        },
        body: child(),
    };
    assert!(check(&choice(0, 0), &spell(&[])).is_ok());
    assert!(check(&choice(1, 1), &spell(&[])).is_ok());
    assert!(matches!(
        check(&choice(2, 1), &spell(&[])),
        Err(KirError::Type(_))
    ));
    assert!(matches!(
        check(
            &Node::UnlessPays {
                payer: you.clone(),
                payment: ResolutionCost::PayLife {
                    amount: Amount::fixed(-1)
                },
                node: child(),
            },
            &spell(&[])
        ),
        Err(KirError::Type(_))
    ));
    for node in [
        Node::Delayed {
            event: DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, false),
            capture_from: None,
            capture_event_object: None,
            program: Box::new(crate::SpellProgram::instructions(
                crate::SpellTiming::Instant,
            )),
        },
        Node::Reflexive {
            when: ReflexiveWhen::Paid,
            program: Box::new(crate::SpellProgram::instructions(
                crate::SpellTiming::Instant,
            )),
        },
        Node::ForEach {
            var: 0,
            over: Domain::Objects {
                set: SetExpr::Matching {
                    zone: ZoneExpr::Exile,
                    filter: Pred::default(),
                },
            },
            body: child(),
        },
        Node::Optional {
            chooser: PlayerExpr::opponents(Context::Spell),
            node: child(),
        },
        Node::If {
            condition: Cond::Exists {
                set: SetExpr::source(),
            },
            then: child(),
            otherwise: Some(Box::new(Node::Do(Verb::Shuffle {
                player: you.clone(),
            }))),
        },
        Node::Seq(vec![gain(
            PlayerExpr::ControllerOf {
                object: Ref::Source,
            },
            Amount::fixed(1),
        )]),
        Node::Seq(vec![Node::Do(Verb::Continuous {
            what: SetExpr::source(),
            changes: vec![Change::PowerToughness {
                power: Amount::fixed(1),
                toughness: Amount::fixed(1),
            }],
            until: Until::EndOfTurn,
        })]),
        choice(1, 2),
    ] {
        assert!(
            matches!(check(&node, &spell(&[])), Err(KirError::Unaudited(_))),
            "{node:?}"
        );
    }
    let optional_destroy = Node::Optional {
        chooser: you,
        node: Box::new(Node::Do(Verb::Destroy {
            what: SetExpr::target(0),
            regeneration_forbidden: false,
        })),
    };
    let targets = [TargetSpec::new(
        0,
        "line:0:0",
        TargetDomain::BattlefieldPermanent,
    )];
    let env = spell(&targets);
    for node in [optional_destroy.clone(), Node::Seq(vec![optional_destroy])] {
        let checked = check(&node, &env).unwrap();
        assert_eq!(checked.tiers, Tiers::EXECUTES);
        assert!(checked.capabilities.contains(&Capability::KernelControlV1));
        assert!(check(&node, &spell(&[])).is_err());
    }
}

#[test]
fn permanent_source_modifications_require_an_executable_context() {
    let pump = Node::Do(Verb::Continuous {
        what: SetExpr::source(),
        changes: vec![Change::PowerToughness {
            power: Amount::fixed(1),
            toughness: Amount::fixed(1),
        }],
        until: Until::EndOfTurn,
    });
    let grant = |keyword| {
        Node::Do(Verb::Continuous {
            what: SetExpr::source(),
            changes: vec![Change::AddKeywords {
                keywords: vec![keyword],
            }],
            until: Until::EndOfTurn,
        })
    };
    let activated = Env {
        context: Context::Activated,
        source_zone: crate::FunctioningZone::Battlefield,
        ..spell(&[])
    };
    let triggered = Env {
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        ..spell(&[])
    };
    assert!(check(&pump, &spell(&[])).is_err());
    assert!(check(&pump, &activated).is_ok());
    assert!(check(&grant(KeywordAbility::Flying), &activated).is_ok());
    // CR 400.7, 611.2c: a triggered ability's grant reaches its source's
    // battlefield incarnation, as an activated ability's does; a source
    // outside the battlefield has none.
    assert!(check(&grant(KeywordAbility::Flying), &triggered).is_ok());
    let graveyard = Env {
        source_zone: crate::FunctioningZone::Graveyard,
        ..triggered
    };
    assert!(check(&grant(KeywordAbility::Flying), &graveyard).is_err());
    assert!(check(&grant(KeywordAbility::Flying), &spell(&[])).is_err());
    assert!(check(&grant(KeywordAbility::Menace), &activated).is_ok());
    assert!(check(&grant(KeywordAbility::Shroud), &activated).is_ok());
    for keyword in [
        KeywordAbility::Defender,
        KeywordAbility::ProtectionFromEachColor,
    ] {
        assert!(check(&grant(keyword), &activated).is_err());
    }
}

#[test]
fn continuous_effects_require_battlefield_sources_only_for_source_recipients() {
    use crate::FunctioningZone::{Battlefield, Graveyard, Hand, Stack};

    let targets = creature_target();
    for (context, source_zone) in [
        (Context::Triggered, Graveyard),
        (Context::Triggered, Stack),
        (Context::Activated, Hand),
        (Context::Activated, Graveyard),
    ] {
        let env = Env {
            context,
            source_zone,
            ..spell(&targets)
        };
        let verbs = |what: SetExpr| {
            [
                Verb::Continuous {
                    what: what.clone(),
                    changes: vec![Change::Controller {
                        player: PlayerExpr::you(context),
                    }],
                    until: Until::EndOfTurn,
                },
                Verb::Continuous {
                    what: what.clone(),
                    changes: vec![Change::SetColors {
                        colors: ColorsValue::Listed {
                            colors: vec![crate::Color::R],
                        },
                    }],
                    until: Until::EndOfTurn,
                },
                Verb::Continuous {
                    what,
                    changes: vec![Change::PowerToughness {
                        power: Amount::fixed(1),
                        toughness: Amount::fixed(1),
                    }],
                    until: Until::EndOfTurn,
                },
            ]
        };
        for verb in verbs(SetExpr::source()) {
            let node = Node::Do(verb);
            assert_eq!(
                check(&node, &env),
                Err(KirError::Unaudited(
                    "continuous effect on a source outside the battlefield".into()
                ))
            );
            check(
                &node,
                &Env {
                    source_zone: Battlefield,
                    ..env
                },
            )
            .unwrap();
        }
        for what in [SetExpr::target(0), SetExpr::battlefield(Pred::creatures())] {
            for verb in verbs(what) {
                check(&Node::Do(verb), &env).unwrap();
            }
        }
    }
}

#[test]
fn control_admits_counted_draw_leaves() {
    let targets = [TargetSpec::new(0, "line:0:0", TargetDomain::AnyPlayer)];
    let env = Env {
        announced_x: true,
        single_cost_object: false,
        chosen_counter_removal: false,
        ..spell(&targets)
    };
    let you = PlayerExpr::you(Context::Spell);
    let target = PlayerExpr::Is {
        who: Ref::Target { slot: 0 },
    };
    for (player, amount) in [
        (you.clone(), Amount::fixed(0)),
        (you.clone(), Amount::fixed(2)),
        (you.clone(), Amount::announced_x()),
        (PlayerExpr::EachPlayer, Amount::fixed(1)),
    ] {
        let leaf = Node::Do(Verb::Draw { player, amount });
        assert!(check(&leaf, &env).is_ok());
        assert!(check(&Node::Seq(vec![leaf]), &env).is_ok());
    }
    for amount in [Amount::fixed(0), Amount::fixed(2), Amount::announced_x()] {
        let leaf = Node::Do(Verb::Draw {
            player: target.clone(),
            amount,
        });
        assert!(check(&leaf, &env).is_ok());
    }
    for player in [you, target] {
        let leaf = Node::Do(Verb::Draw {
            player,
            amount: Amount::fixed(1),
        });
        assert!(check(&Node::Seq(vec![leaf]), &env).is_ok());
    }
}

#[test]
fn graveyard_control_sets_reject_battlefield_predicates() {
    let you = PlayerExpr::you(Context::Spell);
    let child = || Box::new(gain(you.clone(), Amount::fixed(1)));
    for atom in [
        Atom::Tapped,
        Atom::Untapped,
        Atom::Attacking,
        Atom::Blocking,
        Atom::ControlledBy {
            player: you.clone(),
        },
    ] {
        let set = SetExpr::Matching {
            zone: ZoneExpr::Graveyards,
            filter: Pred(vec![Atom::AnyOf {
                alternatives: vec![Pred::creatures(), Pred(vec![atom.clone()])],
            }]),
        };
        let amount = Amount::Count { set: set.clone() };
        for node in [
            Node::If {
                condition: Cond::Exists { set: set.clone() },
                then: child(),
                otherwise: None,
            },
            Node::ForEach {
                var: 0,
                over: Domain::Objects { set: set.clone() },
                body: child(),
            },
            Node::Seq(vec![gain(you.clone(), amount.clone())]),
            Node::Choose {
                var: 0,
                chooser: ChoiceBy::decision(you.clone()),
                domain: ChoiceDomain::Objects {
                    set,
                    minimum: amount.clone(),
                    maximum: amount,
                },
                body: child(),
            },
        ] {
            assert!(
                matches!(check(&node, &spell(&[])), Err(KirError::Unaudited(reason))
                    if reason == "battlefield predicate outside the battlefield"),
                "{atom:?} in {node:?}"
            );
        }
    }
}

#[test]
fn a_filtered_count_of_a_hidden_zone_is_rejected() {
    let you = PlayerExpr::you(Context::Spell);
    let count = |zone, filter| {
        gain(
            you.clone(),
            Amount::Count {
                set: SetExpr::Matching { zone, filter },
            },
        )
    };
    let creatures = || {
        Pred(vec![Atom::Type {
            kind: CardKind::Creature,
        }])
    };
    // CR 400.2: which cards a hand or library holds is hidden.
    for hidden in [
        ZoneExpr::Hand { of: you.clone() },
        ZoneExpr::Library { of: you.clone() },
    ] {
        assert_eq!(
            check(&count(hidden.clone(), creatures()), &spell(&[])),
            Err(KirError::HiddenCount)
        );
    }
    // CR 402.3, 401.2: zone sizes are public. The life evaluator reads hand size.
    let hand_size = count(ZoneExpr::Hand { of: you.clone() }, Pred::default());
    assert_eq!(
        check(&hand_size, &spell(&[])).unwrap().tiers,
        Tiers::EXECUTES
    );
    let library_size = count(ZoneExpr::Library { of: you.clone() }, Pred::default());
    assert!(matches!(
        check(&library_size, &spell(&[])),
        Err(KirError::Unaudited(_))
    ));
    for public in [
        ZoneExpr::Battlefield,
        ZoneExpr::Graveyard { of: you.clone() },
        ZoneExpr::Graveyards,
    ] {
        assert_eq!(
            check(&count(public, creatures()), &spell(&[]))
                .unwrap()
                .tiers,
            Tiers::EXECUTES
        );
    }
    assert!(matches!(
        check(&count(ZoneExpr::Exile, creatures()), &spell(&[])),
        Err(KirError::Unaudited(_))
    ));
}

#[test]
fn a_continuous_effect_is_complete_changes_of_distinct_kinds() {
    let effect = |changes| {
        Node::Do(Verb::Continuous {
            what: SetExpr::target(0),
            changes,
            until: Until::EndOfTurn,
        })
    };
    let pump = |n| Change::PowerToughness {
        power: Amount::fixed(n),
        toughness: Amount::fixed(n),
    };
    let targets = creature_target();
    let env = spell(&targets);
    check(&effect(vec![pump(2)]), &env).unwrap();
    assert_eq!(
        check(&effect(vec![]), &env),
        Err(KirError::Type("empty continuous effect".into()))
    );
    assert_eq!(
        check(&effect(vec![pump(2), pump(1)]), &env),
        Err(KirError::Unaudited("repeated continuous change".into()))
    );
    // CR 613.4b: a setter that sets neither characteristic is no change.
    assert_eq!(
        check(
            &effect(vec![Change::SetPowerToughness {
                power: None,
                toughness: None,
            }]),
            &env
        ),
        Err(KirError::Type("empty base power/toughness change".into()))
    );
    for (change, layer) in [
        (
            Change::AddKeywords {
                keywords: vec![KeywordAbility::Flying],
            },
            Layer::Ability,
        ),
        (
            Change::SetColors {
                colors: ColorsValue::Listed { colors: vec![] },
            },
            Layer::Color,
        ),
        (
            Change::AddTypes {
                kinds: vec![CardKind::Artifact],
            },
            Layer::Type,
        ),
        (
            Change::Controller {
                player: PlayerExpr::opponents(Context::Spell),
            },
            Layer::Control,
        ),
    ] {
        assert_eq!(change.layer(), layer);
    }
}

#[test]
fn life_cells_admit_exactly_the_audited_recipients_and_amounts() {
    let targets = player_target();
    let env = spell(&targets);
    for player in [
        PlayerExpr::you(Context::Spell),
        PlayerExpr::opponents(Context::Spell),
        PlayerExpr::target(0),
    ] {
        for node in [
            gain(player.clone(), Amount::fixed(0)),
            Node::Do(Verb::LoseLife {
                player: player.clone(),
                amount: Amount::fixed(4),
            }),
        ] {
            check(&node, &env).unwrap();
        }
        assert!(matches!(
            check(&gain(player, Amount::fixed(-1)), &env),
            Err(KirError::Type(_))
        ));
    }
    // New recipient domains are admitted by the same slots at Executes.
    let opponent = [TargetSpec::new(0, "line:0:1", TargetDomain::OpponentPlayer)];
    for (player, env) in [
        (PlayerExpr::target(0), spell(&opponent)),
        (PlayerExpr::EachPlayer, env),
    ] {
        assert_eq!(
            check(&gain(player, Amount::fixed(1)), &env).unwrap().tiers,
            Tiers::EXECUTES
        );
    }
}

#[test]
fn board_wide_checks_cover_the_zone_destination_and_every_filter_atom() {
    let creatures = Pred(vec![Atom::Type {
        kind: CardKind::Creature,
    }]);
    let destroy = |filter: Pred, regeneration_forbidden| {
        Node::Do(Verb::Destroy {
            what: SetExpr::battlefield(filter),
            regeneration_forbidden,
        })
    };
    let moved = |what, to| Node::Do(Verb::Move { what, to });
    let env = spell(&[]);
    // CR 701.8: destroying every creature names the creature
    // destruction surface; every other board-wide set, the wipe surface.
    let requirements = check(&destroy(creatures.clone(), false), &env).unwrap();
    assert_eq!(
        requirements.capabilities,
        BTreeSet::from([Capability::DestroyCreatureV1])
    );
    let artifacts = Pred(vec![Atom::Type {
        kind: CardKind::Artifact,
    }]);
    assert_eq!(
        check(&destroy(artifacts, false), &env)
            .unwrap()
            .capabilities,
        BTreeSet::from([Capability::BoardWipesV1])
    );
    for to in [Destination::Exile, Destination::OwnerHand] {
        check(&moved(SetExpr::battlefield(creatures.clone()), to), &env).unwrap();
    }
    check(&moved(SetExpr::graveyards(), Destination::Exile), &env).unwrap();
    check(
        &moved(
            SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                filter: creatures.clone(),
            },
            Destination::Exile,
        ),
        &env,
    )
    .unwrap();
    // CR 701.19c: the prohibition is audited for the nonland wave only.
    check(&destroy(Pred::nonland_permanents(), true), &env).unwrap();
    for node in [
        destroy(creatures.clone(), true),
        moved(
            SetExpr::battlefield(creatures.clone()),
            Destination::OwnerLibraryTop,
        ),
        moved(SetExpr::graveyards(), Destination::OwnerHand),
        moved(
            SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                filter: Pred(vec![Atom::Tapped]),
            },
            Destination::Exile,
        ),
        moved(
            SetExpr::Matching {
                zone: ZoneExpr::Exile,
                filter: Pred::default(),
            },
            Destination::OwnerHand,
        ),
        // Atoms the board evaluator does not read.
        destroy(Pred(vec![Atom::Blocking]), false),
        destroy(
            Pred(vec![Atom::IsNot {
                object: Ref::Source,
            }]),
            false,
        ),
        destroy(
            Pred(vec![Atom::ControlledBy {
                player: PlayerExpr::EachPlayer,
            }]),
            false,
        ),
        destroy(
            Pred(vec![Atom::AnyOf {
                alternatives: vec![Pred(vec![Atom::Blocking])],
            }]),
            false,
        ),
    ] {
        assert!(
            matches!(check(&node, &env), Err(KirError::Unaudited(_))),
            "{node:?}"
        );
    }
    // CR 107.3, 202.3, 608.2h: the mana value bound reads announced X
    // only when the invocation supplies it. Power bounds stay fixed.
    let by_x = destroy(
        Pred(vec![Atom::ManaValue {
            cmp: Cmp::AtMost,
            value: Amount::Var {
                of: Ref::AnnouncedX,
            },
        }]),
        false,
    );
    assert!(matches!(check(&by_x, &env), Err(KirError::Scope(_))));
    let mut with_x = spell(&[]);
    with_x.announced_x = true;
    assert!(check(&by_x, &with_x).unwrap().announced_x);
    let power_by_x = destroy(
        Pred(vec![Atom::Power {
            cmp: Cmp::AtMost,
            value: Amount::announced_x(),
        }]),
        false,
    );
    assert!(matches!(
        check(&power_by_x, &with_x),
        Err(KirError::Unaudited(_))
    ));
    // "You control" in a filter obeys the same controller-role rule.
    let yours = |context| {
        destroy(
            Pred(vec![Atom::ControlledBy {
                player: PlayerExpr::you(context),
            }]),
            false,
        )
    };
    check(&yours(Context::Spell), &env).unwrap();
    assert!(matches!(
        check(&yours(Context::Triggered), &env),
        Err(KirError::Scope(_))
    ));
    // Creature pump sets admit creature predicates regardless of conjunct order.
    let reordered_pump = Node::Do(Verb::Continuous {
        what: SetExpr::battlefield(Pred(vec![
            Atom::Color { color: Color::B },
            Atom::Type {
                kind: CardKind::Creature,
            },
        ])),
        changes: vec![Change::PowerToughness {
            power: Amount::fixed(1),
            toughness: Amount::fixed(1),
        }],
        until: Until::EndOfTurn,
    });
    check(&reordered_pump, &env).unwrap();
    assert!(
        Pred(vec![Atom::ControlledBy {
            player: PlayerExpr::you(Context::Spell)
        }])
        .names_you()
    );
    assert!(!creatures.names_you());
}

#[test]
fn capabilities_include_the_continuation_and_its_leaves() {
    let caps = |node: &Node| node_capabilities(node);
    assert_eq!(
        caps(&gain(PlayerExpr::you(Context::Spell), Amount::fixed(1))),
        BTreeSet::from([Capability::LifeGainV1])
    );
    assert_eq!(
        caps(&Node::Do(Verb::LoseLife {
            player: PlayerExpr::opponents(Context::Spell),
            amount: Amount::fixed(1)
        })),
        BTreeSet::from([Capability::LifeLossV1, Capability::SacrificeV1])
    );
    // The walker reaches verbs under every control node.
    let nested = Node::Optional {
        chooser: PlayerExpr::you(Context::Spell),
        node: Box::new(Node::Seq(vec![
            gain(PlayerExpr::target(0), Amount::fixed(1)),
            Node::If {
                condition: HistoryQuery::paid_cost("kicker").compare(Cmp::AtLeast, 1.into()),
                then: Box::new(Node::Do(Verb::LoseLife {
                    player: PlayerExpr::target(0),
                    amount: Amount::fixed(1),
                })),
                otherwise: None,
            },
        ])),
    };
    assert_eq!(
        caps(&nested),
        BTreeSet::from([
            Capability::KernelControlV1,
            Capability::LifeGainV1,
            Capability::LifeLossV1,
        ])
    );
}

#[test]
fn unit_operands_reject_unknown_fields() {
    // A unit operand's only field is its tag.
    assert!(serde_json::from_value::<Destination>(serde_json::json!({"to":"exile"})).is_ok());
    assert!(
        serde_json::from_value::<Destination>(serde_json::json!({"to":"exile","x":1})).is_err()
    );
    assert!(serde_json::from_value::<Ref>(serde_json::json!({"ref":"source","x":1})).is_err());
    assert!(
        serde_json::from_value::<PlayerExpr>(serde_json::json!({"player":"each_opponent","x":1}))
            .is_err()
    );
    assert!(
        serde_json::from_value::<ZoneExpr>(serde_json::json!({"zone":"battlefield","x":1}))
            .is_err()
    );
    assert!(serde_json::from_value::<Atom>(serde_json::json!({"atom":"tapped","x":1})).is_err());
    assert!(
        serde_json::from_value::<CounterKind>(
            serde_json::json!({"counter":"plus_one_plus_one","x":1})
        )
        .is_err()
    );
    assert!(
        serde_json::from_value::<DelayedEvent>(serde_json::json!({"at":"next_end_step","x":1}))
            .is_err()
    );
    assert_eq!(
        serde_json::from_value::<Ref>(serde_json::json!({"ref":"announced_x"})).unwrap(),
        Ref::AnnouncedX
    );
}

#[test]
fn nodes_round_trip_and_reject_unknown_fields() {
    let node = Node::Seq(vec![
        gain(PlayerExpr::target(0), Amount::fixed(3)),
        Node::Do(Verb::Destroy {
            what: SetExpr::battlefield(Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::Power {
                    cmp: Cmp::AtLeast,
                    value: Amount::fixed(4),
                },
                Atom::ControlledBy {
                    player: PlayerExpr::opponents(Context::Spell),
                },
            ])),
            regeneration_forbidden: false,
        }),
    ]);
    let json = serde_json::to_value(&node).unwrap();
    assert_eq!(
        json["seq"][0],
        serde_json::json!({"do":{"verb":"gain_life",
            "player":{"player":"is","who":{"ref":"target","slot":0}},
            "amount":{"amount":"fixed","value":"3"}}})
    );
    assert_eq!(serde_json::from_value::<Node>(json.clone()).unwrap(), node);
    let mut unknown = json;
    unknown["seq"][0]["do"]["extra"] = serde_json::json!(1);
    assert!(serde_json::from_value::<Node>(unknown).is_err());
    assert!(serde_json::from_value::<Node>(serde_json::json!({"do":{"verb":"levitate"}})).is_err());
}

#[test]
fn one_operand_checks_against_both_player_amount_signatures() {
    let targets = player_target();
    let env = Env {
        announced_x: true,
        ..spell(&targets)
    };
    let player = PlayerExpr::target(0);
    let amount = Amount::announced_x();
    let draw = Verb::Draw {
        player: player.clone(),
        amount: amount.clone(),
    };
    let gain = Verb::GainLife { player, amount };

    let (draw_signature, draw_operands) = draw.evaluated().unwrap();
    let (gain_signature, gain_operands) = gain.evaluated().unwrap();
    assert_eq!(draw_signature.verb, EvaluatedVerb::Draw);
    assert_eq!(gain_signature.verb, EvaluatedVerb::GainLife);
    assert!(std::ptr::eq(draw_signature.slots, gain_signature.slots));
    for (signature, operands) in [
        (draw_signature, draw_operands),
        (gain_signature, gain_operands),
    ] {
        let classes: Vec<_> = operands
            .classes(signature)
            .into_iter()
            .map(|(_, class)| class)
            .collect();
        assert_eq!(
            classes,
            [Some(OperandClass::Target), Some(OperandClass::AnnouncedX)]
        );
    }
    let creature = creature_target();
    for node in [Node::Do(draw), Node::Do(gain)] {
        let requirements = check(&node, &env).unwrap();
        assert_eq!(requirements.target_slots, BTreeSet::from([0]));
        assert!(requirements.announced_x);
        assert_eq!(requirements.tiers, Tiers::EXECUTES);
        assert!(matches!(
            check(&node, &spell(&targets)),
            Err(KirError::Scope(_))
        ));
        assert!(matches!(
            check(
                &node,
                &Env {
                    targets: &creature,
                    ..env
                }
            ),
            Err(KirError::Type(_))
        ));
    }
}

#[test]
fn tap_and_untap_check_the_same_live_permanent_operand() {
    let targets = player_target();
    let query = SetExpr::battlefield(Pred(vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::ControlledBy {
            player: PlayerExpr::target(0),
        },
    ]));
    for node in [
        Node::Do(Verb::Tap {
            what: query.clone(),
        }),
        Node::Do(Verb::Untap { what: query }),
    ] {
        let result = check(&node, &spell(&targets)).unwrap();
        assert_eq!(result.target_slots, BTreeSet::from([0]));
        assert_eq!(result.tiers, Tiers::EXECUTES);
        assert!(matches!(check(&node, &spell(&[])), Err(KirError::Scope(_))));
        assert!(matches!(
            check(&node, &spell(&creature_target())),
            Err(KirError::Type(_))
        ));
    }
}

#[test]
fn event_stack_counter_can_coexist_with_an_independent_announced_target() {
    let event = TriggerCondition::on(EventPattern::BecomesTarget {
        object: Pred::source(),
        by: PlayerExpr::opponents(Context::Triggered),
        kind: TargetingKind::SpellOrAbility,
    });
    let env = Env {
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        event: Some(&event),
        ..spell(&[])
    };
    let counter = Node::Do(Verb::Counter {
        what: Ref::EventStackObject,
    });
    assert!(check(&Node::Seq(vec![counter.clone()]), &env).is_ok());

    let node = Node::Seq(vec![counter, gain(PlayerExpr::target(0), Amount::fixed(1))]);
    let targets = player_target();
    let bound = Env {
        targets: &targets,
        ..env
    };
    let checked = check(&node, &bound).unwrap();
    assert_eq!(checked.target_slots, BTreeSet::from([0]));
    assert!(matches!(
        check(
            &node,
            &Env {
                event: None,
                ..bound
            }
        ),
        Err(KirError::Scope(_) | KirError::Unaudited(_))
    ));
}

#[test]
fn damage_recipients_read_only_a_step_results_player() {
    // CR 120.1, 608.2c: a step's acting player can be dealt damage; its
    // amount or object set names no recipient, so the check rejects them
    // instead of leaving the interpreter to fail at resolution.
    let you = PlayerExpr::you(Context::Spell);
    let to = |role| {
        Node::Seq(vec![
            Node::Do(Verb::Draw {
                player: you.clone(),
                amount: Amount::fixed(1),
            }),
            Node::Do(Verb::damage(
                Ref::Source,
                DamageTo::Ref {
                    who: Ref::StepResult { step: 0, role },
                },
                Amount::fixed(1),
            )),
        ])
    };
    assert!(check(&to(StepRole::Player), &spell(&[])).is_ok());
    for role in [StepRole::Objects, StepRole::Amount] {
        assert!(check(&to(role), &spell(&[])).is_err(), "{role:?}");
    }
}

#[test]
fn counter_parts_reject_empty_and_repeated_parts() {
    // CR 122.6, 608.2c: a placement has at least one part, and one clause
    // written twice is not two parts.
    let part = |counter| CounterPart {
        on: SetExpr::battlefield(Pred::creatures()),
        counter,
        amount: Amount::fixed(1),
    };
    let put = |parts| Node::Do(Verb::PutCounters { parts });
    check(
        &put(vec![
            part(CounterKind::PlusOnePlusOne),
            part(CounterKind::Lore),
        ]),
        &spell(&[]),
    )
    .unwrap();
    for (parts, detail) in [
        (vec![], "empty counter parts"),
        (
            vec![
                part(CounterKind::PlusOnePlusOne),
                part(CounterKind::PlusOnePlusOne),
            ],
            "repeated counter part",
        ),
    ] {
        match check(&put(parts), &spell(&[])) {
            Err(KirError::Type(found)) => assert_eq!(found, detail),
            other => panic!("{detail}: {other:?}"),
        }
    }
}

#[test]
fn damage_hits_reject_empty_and_same_kind_parts() {
    // CR 115.3, 120.2: each hit names at least one recipient part, and parts
    // of one kind fold into one set or player union, so one hit has one KIR
    // shape.
    let you = || DamageTo::Ref {
        who: Ref::controller(Context::Spell),
    };
    let each = || DamageTo::Objects {
        set: SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter: Pred::creatures(),
        },
    };
    let hit = |to| DamageHit {
        to,
        amount: Amount::fixed(1),
    };
    let damage = |hits| {
        Node::Do(Verb::Damage {
            source: Ref::Source,
            hits,
        })
    };
    check(&damage(vec![hit(vec![each(), you()])]), &spell(&[])).unwrap();
    for (hits, detail) in [
        (vec![], "empty damage hits"),
        (vec![hit(vec![])], "empty damage recipients"),
        (
            vec![hit(vec![each(), each()])],
            "same-kind damage recipient parts",
        ),
        (
            vec![hit(vec![you(), you()])],
            "same-kind damage recipient parts",
        ),
        // CR 120.1: one player is one recipient, written as a reference.
        (
            vec![hit(vec![DamageTo::Players {
                players: PlayerExpr::you(Context::Spell),
            }])],
            "one damaged player as a player set",
        ),
    ] {
        match check(&damage(hits), &spell(&[])) {
            Err(KirError::Type(found)) => assert_eq!(found, detail),
            other => panic!("{detail}: {other:?}"),
        }
    }
}

#[test]
fn one_and_two_fixed_draws_keep_the_reviewed_tiers_and_capabilities() {
    use crate::Capability;

    let mut definition = crate::Catalog::read(include_str!(
        "../../../tests/fixtures/expected-action-ir.json"
    ))
    .unwrap()
    .definitions
    .into_iter()
    .find(|definition| definition.name == "Cruel Edict")
    .unwrap();
    for (player, targets, tiers, capability) in [
        (
            PlayerExpr::you(Context::Spell),
            vec![],
            Tiers::ALL,
            Capability::ControllerDrawV1,
        ),
        (
            PlayerExpr::target(0),
            player_target(),
            Tiers::HOSTING,
            Capability::TargetPlayerDrawV1,
        ),
    ] {
        for count in [1, 2] {
            let verb = Verb::Draw {
                player: player.clone(),
                amount: Amount::fixed(count),
            };
            let program = definition.spell.as_mut().unwrap();
            program.targets = targets.clone();
            program.instructions = vec![crate::Instruction::act(verb.clone(), 0)];
            assert_eq!(
                check(&Node::Do(verb), &spell(&targets)).unwrap().tiers,
                tiers
            );
            let capabilities = definition.requirements();
            assert!(capabilities.contains(&capability));
            assert!(!capabilities.contains(&Capability::ControllerCountedDrawV1));
        }
    }
    let draw_three = Verb::Draw {
        player: PlayerExpr::you(Context::Spell),
        amount: Amount::fixed(3),
    };
    let program = definition.spell.as_mut().unwrap();
    program.targets.clear();
    program.instructions = vec![crate::Instruction::act(draw_three.clone(), 0)];
    assert_eq!(
        check(&Node::Do(draw_three), &spell(&[])).unwrap().tiers,
        Tiers::EXECUTES
    );
    assert!(
        definition
            .requirements()
            .contains(&Capability::ControllerCountedDrawV1)
    );
}

#[test]
fn tiers_are_independent_reviews_above_executes() {
    use ExecutionTier as T;
    for tiers in [
        Tiers::EXECUTES,
        Tiers::HOSTING,
        Tiers::SEARCH_HOSTING,
        Tiers::ALL,
    ] {
        assert!(tiers.admits(T::Executes));
        assert_eq!(tiers.meet(Tiers::ALL), tiers);
        assert_eq!(tiers.meet(Tiers::EXECUTES), Tiers::EXECUTES);
    }
    assert!(Tiers::HOSTING.admits(T::Hosting) && !Tiers::HOSTING.admits(T::Search));
    assert!(!Tiers::SEARCH_HOSTING.admits(T::HeadlessQualified));
    assert_eq!(Tiers::HOSTING.meet(Tiers::SEARCH_HOSTING), Tiers::HOSTING);
}

#[test]
fn a_definition_earns_the_meet_over_its_surfaces_and_execution() {
    use ExecutionTier as T;
    let mut bears = crate::Catalog::read(include_str!("../../../tests/fixtures/expected-ir.json"))
        .unwrap()
        .definitions
        .into_iter()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    assert_eq!(definition_tiers(&bears).unwrap(), Tiers::ALL);
    assert_eq!(unqualified(&bears, T::Hosting).unwrap(), (vec![], false));
    // A keyword reviewed for hosting only lowers the definition to hosting.
    bears.keywords.push(crate::KeywordAbility::Flying);
    assert_eq!(definition_tiers(&bears).unwrap(), Tiers::HOSTING);
    assert_eq!(
        unqualified(&bears, T::Search).unwrap().0,
        vec![Capability::FlyingV1]
    );
    // An execution path that has passed no further review keeps the
    // definition at executes, whatever its surfaces earned.
    bears.keywords.clear();
    bears.triggered.push(crate::TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: crate::FunctioningZone::Battlefield,
        condition: TriggerCondition::on(EventPattern::self_enters()),
        program: crate::SpellProgram {
            optional_additional_costs: vec![],
            additional_costs: vec![],
            timing: crate::SpellTiming::Instant,
            resolution: crate::SpellResolution::Instructions,
            functioning_zone: crate::FunctioningZone::Stack,
            variable_target_count: None,
            targets: vec![],
            instructions: vec![crate::Instruction::act(
                Verb::GainLife {
                    player: PlayerExpr::opponents(Context::Triggered),
                    amount: Amount::fixed(1),
                },
                0,
            )],
        },
    });
    assert!(
        !definition_tiers(&bears)
            .unwrap()
            .admits(T::HeadlessQualified)
    );
    assert!(definition_tiers(&bears).unwrap().admits(T::Executes));
    assert!(unqualified(&bears, T::HeadlessQualified).unwrap().1);
}

/// CR 111.1, 608.2c, 700.4: a self-dies trigger that creates creature tokens
/// carries the sacrifice capability wherever its recipe sits: bare, or first
/// in a sequence whose later members act on the created tokens. A later
/// sequence member is no recipe.
#[test]
fn a_self_dies_creature_creation_anywhere_needs_sacrifice() {
    let token = || crate::kir::TokenSpec::Creature {
        spec: crate::kir::CreatureToken {
            additional_types: vec![],
            colors: vec![],
            subtypes: vec!["Spirit".into()],
            all_creature_types: false,
            power: crate::Quantity::from(1),
            toughness: crate::Quantity::from(1),
            keywords: vec![],
        },
    };
    let create = || match crate::Instruction::create_tokens(Context::Triggered, 1, token(), 0) {
        crate::Instruction::Kernel { node, .. } => node,
    };
    let gain = || {
        Node::Do(Verb::GainLife {
            player: PlayerExpr::you(Context::Triggered),
            amount: Amount::fixed(1),
        })
    };
    let requirements = |node: Node| {
        let mut bears =
            crate::Catalog::read(include_str!("../../../tests/fixtures/expected-ir.json"))
                .unwrap()
                .definitions
                .into_iter()
                .find(|d| d.name == "Grizzly Bears")
                .unwrap();
        let mut program = crate::SpellProgram::instructions(crate::SpellTiming::Instant);
        program.functioning_zone = crate::FunctioningZone::Stack;
        program.instructions = vec![crate::Instruction::Kernel {
            node,
            source_block: 0,
        }];
        bears.triggered.push(crate::TriggeredAbility {
            chapter: None,
            modal: None,
            functioning_zone: crate::FunctioningZone::Battlefield,
            condition: TriggerCondition::on(EventPattern::self_dies()),
            program,
        });
        bears.requirements()
    };
    assert!(requirements(create()).contains(&Capability::SacrificeV1));
    assert!(requirements(Node::Seq(vec![create(), gain()])).contains(&Capability::SacrificeV1));
    // The capability reads the whole tree, not a position list: a creation
    // after another step still makes a creature the dying source can see.
    assert!(requirements(Node::Seq(vec![gain(), create()])).contains(&Capability::SacrificeV1));
    assert!(!requirements(gain()).contains(&Capability::SacrificeV1));
}

#[test]
fn tier_helpers_never_qualify_a_node_that_does_not_check() {
    use ExecutionTier as T;
    // CR 109.5: a spell's "you" is its controller, never an ability's; this
    // unvalidated spell's node does not check, so it earns no tier at all.
    let mut spell = crate::Catalog::read(include_str!("../../../tests/fixtures/expected-ir.json"))
        .unwrap()
        .definitions
        .into_iter()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    spell.spell.as_mut().unwrap().instructions = vec![crate::Instruction::act(
        Verb::GainLife {
            player: PlayerExpr::you(Context::Activated),
            amount: Amount::fixed(2),
        },
        0,
    )];
    assert!(matches!(definition_tiers(&spell), Err(KirError::Scope(_))));
    for tier in [T::Executes, T::HeadlessQualified, T::Search, T::Hosting] {
        assert!(unqualified(&spell, tier).is_err());
    }
}

/// One filtered "target creature" whose controller the frame captures.
fn filtered_creature_target() -> Vec<TargetSpec> {
    let mut target = TargetSpec::new(0, "line:0:1", TargetDomain::BattlefieldPermanent);
    target.filter = Some(PermanentFilter {
        types: vec![CardKind::Creature],
        non_types: vec![],
        non_colors: vec![],
        opponent: false,
        tapped: false,
        power: None,
        predicate: None,
    });
    vec![target]
}

fn search(player: PlayerExpr, filter: Pred, maximum: i64, to: Destination) -> Node {
    Node::Do(Verb::Search {
        player,
        search: SearchSpec {
            group: None,
            filter,
            maximum: Amount::fixed(maximum),
            to,
            reveal: false,
            from: crate::kir::SelectionZone::Library,
            optional: false,
        },
    })
}

/// CR 608.2c-d: hand cards go only onto your battlefield; graveyard cards
/// onto it or into hand; another player's zone, a reveal, a hand-to-hand
/// move and an optional library search reject.
#[test]
fn card_choice_checks_admit_only_own_zone_moves() {
    use crate::kir::SelectionZone::{Graveyard, Hand, Library};
    let you = PlayerExpr::you(Context::Spell);
    let land = Pred(vec![Atom::Type {
        kind: CardKind::Land,
    }]);
    let battlefield = Destination::Battlefield {
        controller: you.clone(),
        tapped: false,
    };
    let choice = |from, to: &Destination, reveal, optional| {
        let Node::Do(Verb::Search { player, mut search }) =
            search(you.clone(), land.clone(), 1, to.clone())
        else {
            unreachable!()
        };
        search.from = from;
        search.reveal = reveal;
        search.optional = optional;
        check(&Node::Do(Verb::Search { player, search }), &spell(&[])).map(|d| d.tiers)
    };
    for (from, to) in [
        (Hand, &battlefield),
        (Graveyard, &battlefield),
        (Graveyard, &Destination::OwnerHand),
    ] {
        for optional in [false, true] {
            assert_eq!(choice(from, to, false, optional), Ok(Tiers::EXECUTES));
        }
        assert!(choice(from, to, true, false).is_err());
    }
    assert!(choice(Hand, &Destination::OwnerHand, false, false).is_err());
    assert!(choice(Graveyard, &Destination::OwnerGraveyard, false, false).is_err());
    assert!(choice(Library, &Destination::OwnerHand, false, true).is_err());
}

#[test]
fn library_checks_admit_own_library_searches_shuffles_and_looks() {
    let tiers = |node: &Node, env: &Env<'_>| check(node, env).map(|d| d.tiers);
    let you = PlayerExpr::you(Context::Spell);
    let basic_land = Pred(vec![
        Atom::Type {
            kind: CardKind::Land,
        },
        Atom::Basic,
    ]);
    let battlefield = |controller: &PlayerExpr| Destination::Battlefield {
        controller: controller.clone(),
        tapped: true,
    };
    // CR 701.23a: your own library, into a public zone or your hand.
    for to in [
        battlefield(&you),
        Destination::OwnerHand,
        Destination::OwnerGraveyard,
    ] {
        assert_eq!(
            tiers(&search(you.clone(), basic_land.clone(), 1, to), &spell(&[])),
            Ok(Tiers::EXECUTES)
        );
    }
    // CR 701.24b: a singleton library-top search includes the shuffle.
    assert_eq!(
        tiers(
            &search(
                you.clone(),
                basic_land.clone(),
                1,
                Destination::OwnerLibraryTop
            ),
            &spell(&[])
        ),
        Ok(Tiers::EXECUTES)
    );
    // CR 608.2h: a filtered target's last-known controller searches theirs.
    let targets = filtered_creature_target();
    let theirs = PlayerExpr::ControllerOf {
        object: Ref::Target { slot: 0 },
    };
    assert_eq!(
        tiers(
            &search(theirs.clone(), basic_land.clone(), 1, battlefield(&theirs)),
            &spell(&targets)
        ),
        Ok(Tiers::EXECUTES)
    );
    assert_eq!(
        tiers(
            &Node::Do(Verb::Shuffle {
                player: theirs.clone()
            }),
            &spell(&targets)
        ),
        Ok(Tiers::EXECUTES)
    );
    // "Its controller may search": the chooser is that same player.
    let optional = Node::Optional {
        chooser: theirs.clone(),
        node: Box::new(Node::Seq(vec![
            search(theirs.clone(), basic_land.clone(), 1, battlefield(&theirs)),
            Node::Do(Verb::Shuffle {
                player: theirs.clone(),
            }),
        ])),
    };
    assert_eq!(tiers(&optional, &spell(&targets)), Ok(Tiers::EXECUTES));
    for (amount, destination) in [
        (1, LibraryPartitionDestination::Bottom),
        (2, LibraryPartitionDestination::Graveyard),
    ] {
        let node = Node::Do(Verb::PartitionLibraryTop {
            player: you.clone(),
            amount: Amount::fixed(amount),
            destination,
        });
        assert_eq!(tiers(&node, &spell(&[])), Ok(Tiers::EXECUTES));
    }
}

#[test]
fn library_checks_reject_other_libraries_destinations_and_filters() {
    let you = PlayerExpr::you(Context::Spell);
    let unaudited = |node: &Node, targets: &[TargetSpec]| {
        matches!(check(node, &spell(targets)), Err(KirError::Unaudited(_)))
    };
    // A bare permanent domain supplies no checked target filter.
    let unfiltered = vec![TargetSpec::new(
        0,
        "line:0:1",
        TargetDomain::BattlefieldPermanent,
    )];
    let theirs = PlayerExpr::ControllerOf {
        object: Ref::Target { slot: 0 },
    };
    assert!(unaudited(
        &Node::Do(Verb::Shuffle {
            player: theirs.clone()
        }),
        &unfiltered
    ));
    assert!(unaudited(
        &Node::Optional {
            chooser: theirs,
            node: Box::new(Node::Do(Verb::Draw {
                player: you.clone(),
                amount: Amount::fixed(1),
            })),
        },
        &unfiltered
    ));
    // CR 800.4g: a filtered target's controller may only choose to search
    // or shuffle their own library. Skipping any other choice after they
    // leave would deprive a live player of its effect.
    let filtered = filtered_creature_target();
    let theirs = PlayerExpr::ControllerOf {
        object: Ref::Target { slot: 0 },
    };
    for node in [
        Node::Do(Verb::Draw {
            player: you.clone(),
            amount: Amount::fixed(1),
        }),
        Node::Seq(vec![
            search(you.clone(), Pred(vec![]), 1, Destination::OwnerHand),
            Node::Do(Verb::Shuffle {
                player: theirs.clone(),
            }),
        ]),
    ] {
        assert!(unaudited(
            &Node::Optional {
                chooser: theirs.clone(),
                node: Box::new(node),
            },
            &filtered
        ));
    }
    // That player chooses nothing outside an optional library action.
    assert!(unaudited(
        &Node::ForEach {
            var: 0,
            over: Domain::Players {
                players: theirs.clone(),
            },
            body: Box::new(Node::Do(Verb::Draw {
                player: you.clone(),
                amount: Amount::fixed(1),
            })),
        },
        &filtered
    ));
    // Each player and an announced player have no library cell.
    for player in [PlayerExpr::EachPlayer, PlayerExpr::target(0)] {
        assert!(unaudited(
            &Node::Do(Verb::Shuffle { player }),
            &player_target()
        ));
    }
    assert!(unaudited(
        &Node::Do(Verb::PartitionLibraryTop {
            destination: LibraryPartitionDestination::Bottom,
            player: PlayerExpr::target(0),
            amount: Amount::fixed(1),
        }),
        &player_target()
    ));
    // Status, control and keyword atoms are not library-card qualities.
    for atom in [
        Atom::Tapped,
        Atom::Token,
        Atom::ControlledBy {
            player: you.clone(),
        },
        Atom::Keyword {
            keyword: KeywordAbility::Flying,
        },
    ] {
        assert!(unaudited(
            &search(you.clone(), Pred(vec![atom]), 1, Destination::OwnerHand),
            &[]
        ));
    }
    // Only the controller's singleton search may put its find on top.
    assert!(unaudited(
        &search(you.clone(), Pred(vec![]), 2, Destination::OwnerLibraryTop),
        &[]
    ));
    assert!(unaudited(
        &search(
            theirs.clone(),
            Pred(vec![]),
            1,
            Destination::OwnerLibraryTop
        ),
        &filtered
    ));
    for to in [
        Destination::Exile,
        Destination::Battlefield {
            controller: PlayerExpr::opponents(Context::Spell),
            tapped: false,
        },
    ] {
        assert!(unaudited(&search(you.clone(), Pred(vec![]), 1, to), &[]));
    }
    // CR 701.22b: no zero or negative look; a search finds at least one.
    for node in [
        search(you.clone(), Pred(vec![]), 0, Destination::OwnerHand),
        Node::Do(Verb::PartitionLibraryTop {
            destination: LibraryPartitionDestination::Bottom,
            player: you.clone(),
            amount: Amount::fixed(0),
        }),
        Node::Do(Verb::PartitionLibraryTop {
            destination: LibraryPartitionDestination::Graveyard,
            player: you,
            amount: Amount::fixed(-1),
        }),
    ] {
        assert!(matches!(check(&node, &spell(&[])), Err(KirError::Type(_))));
    }
}

/// Every admitted event pattern is one the collector and snapshot recovery
/// evaluate identically; the rest reject (CR 110.5d, 508.1f, 603.2, 701.26a).
#[test]
fn event_patterns_admit_only_what_collection_and_recovery_agree_on() {
    let creature = Atom::Type {
        kind: CardKind::Creature,
    };
    let unaudited = |pattern: EventPattern, attachment: bool| {
        assert!(
            matches!(
                check_event(&pattern, attachment),
                Err(KirError::Unaudited(_))
            ),
            "{pattern:?}"
        );
    };
    // Only the source's own tap is observed.
    check_event(
        &EventPattern::BecomesTapped {
            object: Pred::source(),
            activator: None,
        },
        false,
    )
    .unwrap();
    unaudited(
        EventPattern::BecomesTapped {
            object: Pred(vec![creature.clone()]),
            activator: None,
        },
        false,
    );
    // A spell has no tapped status; an attacker's is read before its tap.
    for status in [Atom::Tapped, Atom::Untapped] {
        unaudited(
            EventPattern::Cast {
                caster: PlayerExpr::EachPlayer,
                spell: Pred(vec![status.clone()]),
                targets_source: false,
                target: Pred::default(),
            },
            false,
        );
        unaudited(
            EventPattern::Attacks {
                attacker: Pred(vec![Atom::AnyOf {
                    alternatives: vec![Pred(vec![status.clone()])],
                }]),
                defender: None,
            },
            false,
        );
    }
    // Recovery cannot prove an object was not the host.
    unaudited(
        EventPattern::Dies {
            object: Pred(vec![
                creature.clone(),
                Atom::IsNot {
                    object: Ref::AttachedTo,
                },
            ]),
        },
        true,
    );
    check_event(
        &EventPattern::Dies {
            object: Pred(vec![
                Atom::Is {
                    object: Ref::AttachedTo,
                },
                creature.clone(),
            ]),
        },
        true,
    )
    .unwrap();
}

/// CR 603.4, 603.10a: every event alternative must supply the resolved
/// departure role, and the predicate reads only the captured characteristics.
#[test]
fn intervening_departures_require_a_shared_role_and_captured_characteristics() {
    let death = EventPattern::Dies {
        object: Pred::creatures(),
    };
    let leave = EventPattern::LeavesBattlefield {
        object: Pred::source(),
        without_dying: true,
    };
    let alternatives = EventPattern::AnyOf {
        first: Box::new(death.clone()),
        second: Box::new(leave.clone()),
    };
    let power = Atom::Power {
        cmp: Cmp::AtLeast,
        value: Amount::fixed(3),
    };
    let check = |pattern, role, atom| {
        check_cond(
            CondSite::Trigger { pattern },
            &Cond::Satisfies {
                object: Ref::EventObject { role },
                filter: Pred(vec![atom]),
            },
        )
    };
    assert_eq!(check(&death, EventObjectRole::Died, power.clone()), Ok(()));
    assert_eq!(
        check(&leave, EventObjectRole::LeftBattlefield, power.clone()),
        Ok(())
    );
    for role in [EventObjectRole::Died, EventObjectRole::LeftBattlefield] {
        assert!(check(&alternatives, role, power.clone()).is_err());
    }
    assert!(check(&death, EventObjectRole::ZoneChangeSuccessor, power.clone()).is_err());
    assert!(
        check(
            &death,
            EventObjectRole::Died,
            Atom::AnyOf {
                alternatives: vec![Pred(vec![power]), Pred(vec![Atom::Attacking])],
            },
        )
        .is_err()
    );
}

/// CR 122.2, 603.4, 608.2h: counter comparisons need a battlefield source
/// or the same departure role in every alternative, and can be absent.
#[test]
fn intervening_counter_amounts_require_a_battlefield_appearance() {
    let death = EventPattern::Dies {
        object: Pred::creatures(),
    };
    let leave = EventPattern::LeavesBattlefield {
        object: Pred::source(),
        without_dying: true,
    };
    let alternatives = EventPattern::AnyOf {
        first: Box::new(death.clone()),
        second: Box::new(leave.clone()),
    };
    let discard_source = EventPattern::Discards {
        player: PlayerExpr::you(Context::Triggered),
        card: Pred::source(),
        cycled: false,
    };
    let compare = |object| Cond::Compare {
        left: Amount::CountersOn {
            object,
            counter: Some(CounterKind::PlusOnePlusOne),
        },
        cmp: Cmp::Exactly,
        right: Amount::fixed(0),
    };
    let check =
        |pattern: &EventPattern, cond: &Cond| check_cond(CondSite::Trigger { pattern }, cond);
    let source = compare(Ref::Source);
    assert_eq!(check(&death, &source), Ok(()));
    assert!(check(&discard_source, &source).is_err());
    assert!(check_cond(CondSite::Activation { source: true }, &source).is_err());
    for (pattern, role) in [
        (&death, EventObjectRole::Died),
        (&leave, EventObjectRole::LeftBattlefield),
    ] {
        let condition = compare(Ref::EventObject { role });
        assert_eq!(check(pattern, &condition), Ok(()));
        assert!(check(&alternatives, &condition).is_err());
        assert!(
            check(
                pattern,
                &Cond::Not {
                    condition: Box::new(condition),
                },
            )
            .is_err()
        );
    }
    assert!(
        check(
            &death,
            &compare(Ref::EventObject {
                role: EventObjectRole::ZoneChangeSuccessor,
            }),
        )
        .is_err()
    );
}

/// CR 603.4: a battlefield-count clause never names the source itself, at
/// any depth of alternatives.
#[test]
fn intervening_counts_reject_nested_identity() {
    let you = Atom::ControlledBy {
        player: PlayerExpr::you(Context::Triggered),
    };
    let count = |inner: Atom| Cond::Exists {
        set: SetExpr::battlefield(Pred(vec![inner, you.clone()])),
    };
    let nested = Atom::AnyOf {
        alternatives: vec![
            Pred(vec![Atom::Token]),
            Pred(vec![Atom::AnyOf {
                alternatives: vec![
                    Pred(vec![Atom::Is {
                        object: Ref::Source,
                    }]),
                    Pred(vec![Atom::Tapped]),
                ],
            }]),
        ],
    };
    let site = CondSite::Trigger {
        pattern: &EventPattern::self_enters(),
    };
    assert!(matches!(
        check_cond(site, &count(nested)),
        Err(KirError::Unaudited(_))
    ));
    let other = Atom::IsNot {
        object: Ref::Source,
    };
    assert_eq!(check_cond(site, &count(other)), Ok(()));
}

/// CR 611.2a, 615.12: an installed rule executes for "this turn" with an
/// unqualified damage event, under the capability its static form uses.
/// Another duration, or a damage source or recipient, is unaudited.
#[test]
fn installed_rules_admit_only_this_turn_and_unqualified_damage() {
    let install = |rule: InstallableRule, until: Until| Node::Do(Verb::InstallRule { rule, until });
    let player = || {
        InstallableRule::Player(PlayerRestriction {
            player: PlayerExpr::EachPlayer,
            action: PlayerAction::GainLife,
        })
    };
    let damage = |by: Option<Scope>| InstallableRule::DamageCantBePrevented {
        event: DamageEvent {
            kind: DamageKindFilter::All,
            by,
            to: None,
            involving: None,
        },
    };
    for (rule, capability) in [
        (player(), Capability::PlayerRestrictionV1),
        (damage(None), Capability::UnpreventableDamageV1),
    ] {
        let requirements = check(&install(rule, Until::EndOfTurn), &spell(&[])).unwrap();
        assert!(requirements.capabilities.contains(&capability));
        assert_eq!(requirements.tiers, Tiers::EXECUTES);
    }
    for node in [
        install(player(), Until::ControllerNextTurn),
        install(damage(None), Until::EndOfCombat),
        install(damage(Some(Scope::Source)), Until::EndOfTurn),
    ] {
        assert!(
            matches!(check(&node, &spell(&[])), Err(KirError::Unaudited(_))),
            "{node:?}"
        );
    }
}

/// CR 615.1, 609.7a: a resolved prevention's damage-time source filter
/// admits characteristics, not the (departed) stack object's identity, at
/// any nesting depth.
#[test]
fn resolved_prevention_source_filters_reject_object_identity() {
    let prevent = |filter: Pred| {
        Node::Do(Verb::InstallReplacement {
            rule: ReplacementRule::Damage {
                prevention: ResolvedPrevention {
                    kind: DamageKindFilter::Combat,
                    shield: PreventionShield::All,
                    to: None,
                    by: Some(PreventionSources::Matching { filter }),
                },
            },
            until: Until::EndOfTurn,
        })
    };
    let creature = Atom::Type {
        kind: CardKind::Creature,
    };
    let other = Atom::IsNot {
        object: Ref::Source,
    };
    let requirements = check(&prevent(Pred(vec![creature.clone()])), &spell(&[])).unwrap();
    assert!(
        requirements
            .capabilities
            .contains(&Capability::DamagePreventionV1)
    );
    assert_eq!(requirements.tiers, Tiers::EXECUTES);
    for filter in [
        Pred(vec![creature.clone(), other.clone()]),
        Pred(vec![
            creature.clone(),
            Atom::AnyOf {
                alternatives: vec![
                    Pred(vec![Atom::Color { color: Color::R }]),
                    Pred(vec![Atom::AnyOf {
                        alternatives: vec![Pred(vec![other.clone()])],
                    }]),
                ],
            },
        ]),
    ] {
        assert!(
            matches!(
                check(&prevent(filter.clone()), &spell(&[])),
                Err(KirError::Unaudited(_))
            ),
            "{filter:?}"
        );
    }
}

/// CR 119.3, 603.4: one player's greatest settled life total is read only
/// by a trigger condition; every other reader and every other weight
/// refuses it by name. An unweighted maximum keeps its admissions.
#[test]
fn weighted_per_player_maximum_is_trigger_only_life() {
    let activation = CondSite::Activation { source: true };
    let trigger = CondSite::Trigger {
        pattern: &EventPattern::your_upkeep(),
    };
    let query = |event, field| HistoryQuery {
        window: HistoryWindow::Turn,
        player: HistoryPlayer::Any,
        event,
        aggregate: HistoryAggregate::MaxPerPlayer { field },
    };
    let lost = query(
        HistoryEvent::Life { gain: false },
        Some(HistoryField::Amount {}),
    );
    let cond = lost.clone().compare(Cmp::AtLeast, 4.into());
    assert_eq!(check_cond(trigger, &cond), Ok(()));
    let only_trigger = KirError::Unaudited(
        "history: weighted per-player maximum is read only by a trigger".into(),
    );
    assert_eq!(check_cond(activation, &cond), Err(only_trigger.clone()));
    assert_eq!(lost.check(), Err(only_trigger.clone()));
    assert_eq!(lost.check_at(HistoryReader::Candidate), Err(only_trigger));

    let life_only =
        KirError::Unaudited("history: per-player maximum weighs only life amounts".into());
    for weighted in [
        query(
            HistoryEvent::Damage {
                source: Pred::default(),
                combat: false,
            },
            Some(HistoryField::Amount {}),
        ),
        query(
            HistoryEvent::Cast {
                filter: HistoryCast::default(),
            },
            Some(HistoryField::ManaValue {}),
        ),
        query(
            HistoryEvent::Cast {
                filter: HistoryCast::default(),
            },
            Some(HistoryField::ManaSpent { color: Color::R }),
        ),
        query(
            HistoryEvent::Life { gain: false },
            Some(HistoryField::ManaValue {}),
        ),
    ] {
        let cond = weighted.compare(Cmp::AtLeast, 2.into());
        assert_eq!(
            check_cond(trigger, &cond),
            Err(life_only.clone()),
            "{cond:?}"
        );
    }

    let discards =
        query(HistoryEvent::Discard { cycled: false }, None).compare(Cmp::AtLeast, 2.into());
    assert_eq!(check_cond(trigger, &discards), Ok(()));
    assert_eq!(check_cond(activation, &discards), Ok(()));
}

/// CR 602.5, 603.4: a site admits only what its reader supplies. Evidence
/// records exact quantities, so any comparison of an admitted read is exact.
#[test]
fn condition_sites_admit_their_reads() {
    let activation = CondSite::Activation { source: true };
    let trigger = CondSite::Trigger {
        pattern: &EventPattern::your_upkeep(),
    };
    let life_gained = HistoryQuery {
        window: HistoryWindow::Turn,
        player: HistoryPlayer::Controller,
        event: HistoryEvent::Life { gain: true },
        aggregate: HistoryAggregate::Sum {
            field: HistoryField::Amount {},
        },
    };
    let beyond = i64::from(u32::MAX) + 1;
    for cond in [
        life_gained.clone().compare(Cmp::AtLeast, 1.into()),
        life_gained.compare(Cmp::Exactly, 4.into()),
        HistoryQuery::casts(
            HistoryWindow::Turn,
            HistoryPlayer::Controller,
            HistoryCast::default(),
        )
        .compare(Cmp::AtLeast, beyond.into()),
    ] {
        assert_eq!(check_cond(activation, &cond), Ok(()), "{cond:?}");
        assert_eq!(check_cond(trigger, &cond), Ok(()), "{cond:?}");
    }
    let measured = |value: i64| Cond::Measured {
        measure: Measure::LifeAboveStarting {},
        cmp: Cmp::AtLeast,
        value: value.into(),
    };
    assert_eq!(check_cond(activation, &measured(beyond)), Ok(()));
    assert!(check_cond(activation, &measured(0)).is_err());
    assert!(check_cond(trigger, &measured(7)).is_err());
    // CR 402.3: only a hand's size is public.
    let hand = |filter: Pred| Cond::Exists {
        set: SetExpr::Matching {
            zone: ZoneExpr::Hand {
                of: PlayerExpr::you(Context::Triggered),
            },
            filter,
        },
    };
    assert_eq!(check_cond(trigger, &hand(Pred::default())), Ok(()));
    assert!(check_cond(trigger, &hand(Pred(vec![Atom::Token]))).is_err());
    // A trigger's source may have left; its absent facts are never negated.
    let tapped = Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::Tapped]),
    };
    let untapped = Cond::Not {
        condition: Box::new(tapped.clone()),
    };
    assert_eq!(check_cond(trigger, &tapped), Ok(()));
    assert!(check_cond(trigger, &untapped).is_err());
    assert_eq!(check_cond(activation, &untapped), Ok(()));
    assert!(check_cond(CondSite::Activation { source: false }, &tapped).is_err());
}

/// CR 208.1, 208.3: only a creature has power, so a total-power read is
/// admitted only over a filter that admits only creatures.
#[test]
fn total_power_reads_only_creatures() {
    let you = Atom::ControlledBy {
        player: PlayerExpr::you(Context::Triggered),
    };
    let total = |filter: Vec<Atom>| Cond::Compare {
        left: Amount::Total {
            set: SetExpr::battlefield(Pred(filter)),
            stat: Stat::Power,
        },
        cmp: Cmp::AtLeast,
        right: Amount::fixed(8),
    };
    let site = CondSite::Trigger {
        pattern: &EventPattern::your_upkeep(),
    };
    let creatures = vec![
        Atom::Type {
            kind: CardKind::Creature,
        },
        you.clone(),
    ];
    assert_eq!(check_cond(site, &total(creatures)), Ok(()));
    assert_eq!(
        check_cond(site, &total(vec![you])),
        Err(KirError::Unaudited(
            "condition:total_power_of_noncreatures".into()
        ))
    );
}

#[test]
fn attachment_host_is_the_duration_recipient() {
    // CR 303.4b, 611.2b-c: "for as long as that creature is enchanted".
    let enchanted = |host: Ref| Cond::Exists {
        set: SetExpr::battlefield(Pred(vec![
            Atom::Subtype {
                subtype: "Aura".into(),
            },
            Atom::AttachedTo { host },
        ])),
    };
    let held = enchanted(Ref::Target { slot: 0 });
    let duration = |recipient| CondSite::Duration { recipient };
    assert_eq!(check_cond(duration(Some(0)), &held), Ok(()));
    let code = |site, cond: &Cond| check_cond(site, cond).unwrap_err().to_string();
    // Another slot, or a host that is not the recipient.
    for (recipient, cond) in [
        (Some(1), held.clone()),
        (None, held.clone()),
        (Some(0), enchanted(Ref::Source)),
        (Some(0), enchanted(Ref::AttachedTo)),
    ] {
        assert!(
            code(duration(recipient), &cond).contains("attached_to:host"),
            "{cond:?}"
        );
    }
    // Nested, or at a site whose reader has no recipient.
    let nested = Cond::Exists {
        set: SetExpr::battlefield(Pred(vec![Atom::AnyOf {
            alternatives: vec![
                Pred(vec![Atom::AttachedTo {
                    host: Ref::Target { slot: 0 },
                }]),
                Pred(vec![Atom::Tapped]),
            ],
        }])),
    };
    assert!(code(duration(Some(0)), &nested).contains("attached_to:site"));
    for site in [CondSite::Static, CondSite::Activation { source: true }] {
        assert!(check_cond(site, &held).is_err());
    }
    assert!(code(CondSite::Activation { source: true }, &held).contains("attached_to:site"));
    // The source's own facts never name a host.
    let own = Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::AttachedTo {
            host: Ref::Target { slot: 0 },
        }]),
    };
    assert!(check_cond(duration(Some(0)), &own).is_err());
    // CR 611.2b: the recipient names only an attachment host. Its own
    // facts ("for as long as it has a feather counter on it") stay unread.
    let counted = Cond::Satisfies {
        object: Ref::Target { slot: 0 },
        filter: Pred(vec![Atom::Counters {
            counter: None,
            cmp: Cmp::AtLeast,
            value: crate::Quantity::from(1),
        }]),
    };
    assert!(code(duration(Some(0)), &counted).contains("satisfies"));
}

#[test]
fn attachment_host_is_the_static_source() {
    // CR 301.5a, 303.4b, 604.1: "as long as this creature is equipped".
    let attached = |host: Ref| {
        Pred(vec![
            Atom::Subtype {
                subtype: "Equipment".into(),
            },
            Atom::AttachedTo { host },
        ])
    };
    let exists = |host| Cond::Exists {
        set: SetExpr::battlefield(attached(host)),
    };
    let equipped = exists(Ref::Source);
    assert_eq!(check_cond(CondSite::Static, &equipped), Ok(()));
    // "enchanted or equipped": each Exists is its own top level.
    let not = |cond: &Cond| Cond::Not {
        condition: Box::new(cond.clone()),
    };
    let either = not(&Cond::All {
        conditions: vec![not(&equipped), not(&equipped)],
    });
    assert_eq!(check_cond(CondSite::Static, &either), Ok(()));
    let code = |site, cond: &Cond| check_cond(site, cond).unwrap_err().to_string();
    // Another host, a second atom or a nested atom at the static site.
    let twice = Cond::Exists {
        set: SetExpr::battlefield(Pred(vec![
            Atom::AttachedTo { host: Ref::Source },
            Atom::AttachedTo { host: Ref::Source },
        ])),
    };
    let nested = Cond::Exists {
        set: SetExpr::battlefield(Pred(vec![Atom::AnyOf {
            alternatives: vec![attached(Ref::Source), Pred(vec![Atom::Tapped])],
        }])),
    };
    let counted = Cond::Compare {
        left: Amount::Count {
            set: SetExpr::battlefield(attached(Ref::Source)),
        },
        cmp: Cmp::AtLeast,
        right: Amount::Fixed { value: 2.into() },
    };
    for cond in [
        exists(Ref::Target { slot: 0 }),
        exists(Ref::AttachedTo),
        twice,
        nested,
    ] {
        assert!(
            code(CondSite::Static, &cond).contains("attached_to:site"),
            "{cond:?}"
        );
    }
    // A static amount reads no attachment ("enchanted by exactly one").
    assert!(code(CondSite::Static, &counted).contains("static_amount"));
    // The source's own facts never name a host.
    let own = Cond::Satisfies {
        object: Ref::Source,
        filter: attached(Ref::Source),
    };
    assert!(check_cond(CondSite::Static, &own).is_err());
    // Sites other than a static's condition keep rejecting the source host.
    let entry = EventPattern::self_enters();
    for site in [
        CondSite::Trigger { pattern: &entry },
        CondSite::Activation { source: true },
        CondSite::Entry,
        CondSite::Duration { recipient: Some(0) },
    ] {
        assert!(check_cond(site, &equipped).is_err());
    }
}

#[test]
fn a_static_count_names_one_attachment_host_at_top_level() {
    // CR 301.5, 303.4: "for each Aura attached to it" and "for each
    // Equipment attached to it" on an Equipment, whose "it" is the
    // equipped creature.
    let attached = |host: Ref| {
        Pred(vec![
            Atom::Subtype {
                subtype: "Aura".into(),
            },
            Atom::AttachedTo { host },
        ])
    };
    let count = |set| Amount::Count { set };
    let admitted = |amount: &Amount| super::statics::pt_modifier_amount(amount);
    for host in [Ref::Source, Ref::AttachedTo] {
        assert!(admitted(&count(SetExpr::battlefield(attached(host)))));
    }
    // CR 604.3: a characteristic-defining P/T may read the same count; the
    // attachments on the battlefield are public state.
    assert!(super::statics::cda_amount(&count(SetExpr::battlefield(
        attached(Ref::Source)
    ))));
    let nested = SetExpr::battlefield(Pred(vec![Atom::AnyOf {
        alternatives: vec![attached(Ref::Source), Pred(vec![Atom::Tapped])],
    }]));
    let twice = SetExpr::battlefield(Pred(vec![
        Atom::AttachedTo { host: Ref::Source },
        Atom::AttachedTo {
            host: Ref::AttachedTo,
        },
    ]));
    let graveyard = SetExpr::Matching {
        zone: ZoneExpr::Graveyards,
        filter: attached(Ref::Source),
    };
    for set in [
        SetExpr::battlefield(attached(Ref::Target { slot: 0 })),
        nested,
        twice,
        graveyard,
    ] {
        assert!(!admitted(&count(set.clone())), "{set:?}");
    }
    // The host is read only by a count: the greatest mana value among the
    // Auras attached to it stays unsupported.
    assert!(!admitted(&Amount::Greatest {
        set: SetExpr::battlefield(attached(Ref::Source)),
        stat: Stat::ManaValue,
    }));
}

/// CR 611.2b: a duration bound reads the source incarnation and the
/// battlefield, with the effect's controller as "you"; a spell, which is
/// never on the battlefield, has no such bound.
#[test]
fn duration_bounds_read_the_source_and_the_battlefield() {
    let you = PlayerExpr::you(Context::Triggered);
    let yours = Atom::ControlledBy {
        player: you.clone(),
    };
    let source = |filter: Vec<Atom>| Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(filter),
    };
    let board = |filter: Vec<Atom>| Cond::Exists {
        set: SetExpr::battlefield(Pred(filter)),
    };
    let present = board(vec![Atom::Is {
        object: Ref::Source,
    }]);
    for cond in [
        source(vec![yours.clone()]),
        present.clone(),
        board(vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            yours.clone(),
        ]),
    ] {
        assert_eq!(
            check_cond(CondSite::Duration { recipient: None }, &cond),
            Ok(()),
            "{cond:?}"
        );
    }
    for cond in [
        Cond::Satisfies {
            object: Ref::Target { slot: 0 },
            filter: Pred(vec![yours.clone()]),
        },
        Cond::Not {
            condition: Box::new(source(vec![yours.clone()])),
        },
        Cond::Compare {
            left: Amount::Count {
                set: SetExpr::battlefield(Pred(vec![yours.clone()])),
            },
            cmp: Cmp::AtLeast,
            right: Amount::fixed(1),
        },
        Cond::Exists {
            set: SetExpr::graveyard_of(you.clone()),
        },
    ] {
        assert!(
            check_cond(CondSite::Duration { recipient: None }, &cond).is_err(),
            "{cond:?}"
        );
    }
    // CR 603.4: the source's identity stays a duration-only read.
    assert!(check_cond(CondSite::Static, &present).is_err());

    let targets = vec![TargetSpec::new(
        0,
        "line:0:1",
        TargetDomain::BattlefieldPermanent,
    )];
    let steal = |context| {
        Node::Do(Verb::Continuous {
            what: SetExpr::target(0),
            changes: vec![Change::Controller {
                player: PlayerExpr::you(context),
            }],
            until: Until::AsLongAs {
                cond: Cond::Satisfies {
                    object: Ref::Source,
                    filter: Pred(vec![Atom::ControlledBy {
                        player: PlayerExpr::you(context),
                    }]),
                },
            },
        })
    };
    assert!(matches!(
        check(&steal(Context::Spell), &spell(&targets)),
        Err(KirError::Unaudited(_))
    ));
    let ability = Env {
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        ..spell(&targets)
    };
    check(&steal(Context::Triggered), &ability).unwrap();
}

/// CR 611.2a-b: each continuous kind admits its own durations. A keyword
/// grant's "as long as" bound may read the source or its controller; one
/// that reads only the captured recipient is refused by name. A pump lasts
/// until end of turn or until its controller's next turn, never "as long
/// as".
#[test]
fn continuous_kinds_admit_their_own_durations() {
    let targets = vec![TargetSpec::new(
        0,
        "line:0:1",
        TargetDomain::BattlefieldPermanent,
    )];
    let ability = Env {
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        ..spell(&targets)
    };
    let yours = Atom::ControlledBy {
        player: PlayerExpr::you(Context::Triggered),
    };
    let reads = |object| Cond::Satisfies {
        object,
        filter: Pred(vec![yours.clone()]),
    };
    let grant = |until| {
        Node::Do(Verb::Continuous {
            what: SetExpr::target(0),
            changes: vec![Change::AddKeywords {
                keywords: vec![KeywordAbility::Indestructible],
            }],
            until,
        })
    };
    // Aegis Angel: "for as long as you control this creature".
    check(
        &grant(Until::AsLongAs {
            cond: reads(Ref::Source),
        }),
        &ability,
    )
    .unwrap();
    check(&grant(Until::ControllerNextTurn), &ability).unwrap();
    // "for as long as this Aura remains attached to it": the bound reads
    // the captured recipient (CR 611.2c).
    let attached = Cond::Exists {
        set: SetExpr::battlefield(Pred(vec![
            Atom::Is {
                object: Ref::Source,
            },
            Atom::AttachedTo {
                host: Ref::Target { slot: 0 },
            },
        ])),
    };
    assert_eq!(
        check(&grant(Until::AsLongAs { cond: attached }), &ability),
        Err(KirError::Unaudited(
            "keyword grant bound reads its recipient".into()
        ))
    );
    assert_eq!(
        check(&grant(Until::EndOfCombat), &ability),
        Err(KirError::Unaudited("keyword grant duration".into()))
    );

    let pump = |until| {
        Node::Do(Verb::Continuous {
            what: SetExpr::target(0),
            changes: vec![Change::PowerToughness {
                power: Amount::fixed(-5),
                toughness: Amount::fixed(0),
            }],
            until,
        })
    };
    check(&pump(Until::ControllerNextTurn), &ability).unwrap();
    assert_eq!(
        check(
            &pump(Until::AsLongAs {
                cond: reads(Ref::Source),
            }),
            &ability,
        ),
        Err(KirError::Unaudited("pump duration".into()))
    );
    // CR 500.5a, 511.2: "until end of combat" (Murk Dwellers) is admitted
    // only from a program that runs inside a combat phase (CR 506.1).
    assert_eq!(
        check(&pump(Until::EndOfCombat), &ability),
        Err(KirError::Unaudited(
            "end of combat outside a combat phase".into()
        ))
    );
    let attacks = TriggerCondition::on(EventPattern::AttacksUnblocked {
        attacker: Pred::source(),
    });
    let in_combat = Env {
        event: Some(&attacks),
        in_combat: attacks.only_in_combat(),
        ..ability
    };
    check(&pump(Until::EndOfCombat), &in_combat).unwrap();
    assert_eq!(
        check(&grant(Until::EndOfCombat), &in_combat),
        Err(KirError::Unaudited("keyword grant duration".into()))
    );

    use ContinuousKind as K;
    let table = [
        (K::Control, [true, false, false, true, true]),
        (K::Pump, [true, true, true, false, false]),
        (K::Grant, [true, true, false, true, false]),
        (K::Setter, [true, true, true, true, true]),
        (K::PoolSubtypes, [false, false, false, false, true]),
    ];
    let untils = [
        Until::EndOfTurn,
        Until::ControllerNextTurn,
        Until::EndOfCombat,
        Until::AsLongAs {
            cond: reads(Ref::Source),
        },
        Until::Indefinite,
    ];
    for (kind, admitted) in table {
        for (until, admitted) in untils.iter().zip(admitted) {
            assert_eq!(kind.admits_until(until), admitted, "{kind:?} {until:?}");
        }
        assert!(
            !kind.admits_until(&Until::EndOfControllerNextTurn),
            "{kind:?}"
        );
    }

    // CR 611.2a, 400.7: an animation lasts indefinitely; creature subtypes
    // alone and the loss of all abilities keep their named refusals.
    let refusal = |changes: Vec<Change>| {
        ContinuousKind::duration_refusal(&SetExpr::target(0), &changes, &Until::Indefinite)
    };
    let animate = vec![
        Change::AddTypes {
            kinds: vec![CardKind::Creature],
        },
        Change::SetPowerToughness {
            power: Some(Amount::fixed(2)),
            toughness: Some(Amount::fixed(2)),
        },
    ];
    assert_eq!(refusal(animate.clone()), None);
    let vampire = Change::Subtypes {
        op: SubtypeOp::Add,
        family: SubtypeFamily::Creature,
        subtypes: vec!["Vampire".into()],
    };
    assert_eq!(
        refusal(vec![vampire.clone()]),
        Some("creature subtypes duration")
    );
    assert_eq!(
        refusal(vec![Change::AllCreatureTypes]),
        Some("creature subtypes duration")
    );
    let mut vampire_animation = animate.clone();
    vampire_animation.push(vampire);
    assert_eq!(refusal(vampire_animation), None);
    let loses = Change::RemoveAllAbilities {
        except_own_grants: false,
    };
    assert_eq!(refusal(vec![loses.clone()]), Some("ability loss duration"));
    let mut lossy_animation = animate;
    lossy_animation.push(loses.clone());
    assert_eq!(refusal(lossy_animation), Some("ability loss duration"));
    assert_eq!(
        ContinuousKind::duration_refusal(&SetExpr::target(0), &[loses], &Until::EndOfTurn),
        None
    );
}

/// CR 506.1: combat declarations, combat damage and the combat steps
/// happen only in a combat phase, as do the combat activation windows.
#[test]
fn combat_events_and_windows_prove_a_combat_phase() {
    let you = PlayerExpr::you(Context::Triggered);
    let attacks = EventPattern::Attacks {
        attacker: Pred::source(),
        defender: None,
    };
    let step = |step| EventPattern::StepBegins {
        step,
        active: you.clone(),
    };
    let damage = |combat| EventPattern::DealsDamage {
        source: Pred::source(),
        combat,
        recipient: None,
        permanent_recipient: None,
    };
    let either = |first: &EventPattern, second: &EventPattern| EventPattern::AnyOf {
        first: Box::new(first.clone()),
        second: Box::new(second.clone()),
    };
    let blocks = EventPattern::Blocks {
        blocker: Pred::source(),
    };
    for event in [
        &attacks,
        &step(BeginningStep::BeginningOfCombat),
        &step(BeginningStep::EndOfCombat),
        &damage(true),
        &either(&attacks, &blocks),
    ] {
        assert!(event.only_in_combat(), "{event:?}");
    }
    for event in [
        &step(BeginningStep::End),
        &step(BeginningStep::PostcombatMain),
        &damage(false),
        &EventPattern::self_enters(),
        &either(&attacks, &EventPattern::self_enters()),
    ] {
        assert!(!event.only_in_combat(), "{event:?}");
    }
    assert!(crate::ActivationWindow::Combat.only_in_combat());
    assert!(crate::ActivationWindow::EndOfCombat.only_in_combat());
    assert!(!crate::ActivationWindow::YourTurnBeforeAttackers.only_in_combat());
}

/// CR 122.1, 601.2f: a cost change or static condition counting counters of
/// all kinds on its source is rejected with its own reason; one named kind
/// (other than loyalty) is still read.
#[test]
fn counts_of_all_counter_kinds_are_rejected_in_cost_changes_and_static_conditions() {
    let counters = |counter| Amount::CountersOn {
        object: Ref::Source,
        counter,
    };
    let change = |multiplier, condition| crate::ActivationCostChange {
        change: SpellCostChange::Reduce {
            mana: crate::ManaCost {
                generic: 1.into(),
                colored: vec![],
            },
        },
        multiplier,
        condition,
    };
    let at_least_one = |counter| Cond::Compare {
        left: counters(counter),
        cmp: Cmp::AtLeast,
        right: Amount::Fixed { value: 1.into() },
    };

    let charge_kind = || {
        Some(CounterKind::Named {
            name: "charge".into(),
        })
    };
    let charge = charge_kind();
    assert!(activation_cost_change_supported(&change(
        Some(counters(charge.clone())),
        None
    )));
    assert!(activation_cost_change_supported(&change(
        None,
        Some(at_least_one(charge.clone()))
    )));
    assert!(!counts_all_counter_kinds(
        Some(&counters(charge.clone())),
        Some(&at_least_one(charge))
    ));
    assert!(!activation_cost_change_supported(&change(
        Some(counters(Some(CounterKind::Loyalty))),
        None
    )));

    for (multiplier, condition) in [
        (Some(counters(None)), None),
        (None, Some(at_least_one(None))),
        (
            None,
            Some(Cond::Not {
                condition: Box::new(at_least_one(None)),
            }),
        ),
        (
            None,
            Some(Cond::All {
                conditions: vec![at_least_one(charge_kind()), at_least_one(None)],
            }),
        ),
    ] {
        assert!(counts_all_counter_kinds(
            multiplier.as_ref(),
            condition.as_ref()
        ));
        assert!(!activation_cost_change_supported(&change(
            multiplier, condition
        )));
    }
}

/// CR 725.3, 725.1: a monarch read admits "you" and the existential
/// domains at the static, trigger and resolution sites, negated or not. An
/// event player is read only at a trigger and never negated, since that
/// player may have left the game (CR 800.4a). Activation, entry and a
/// duration have no reader.
#[test]
fn designation_reads_admit_their_players_per_site() {
    struct Scope;
    impl ResolutionScope for Scope {
        fn membership(&self, _: &PlayerExpr, _: &PlayerExpr, _: bool) -> Result<(), KirError> {
            Err(KirError::Unaudited("membership".into()))
        }
        fn amount(&self, _: &Amount, _: &[u32]) -> Result<(), KirError> {
            Ok(())
        }
        fn set(&self, _: &SetExpr) -> Result<(), KirError> {
            Ok(())
        }
        fn object(&self, _: &Ref, _: &Pred) -> Result<(), KirError> {
            Ok(())
        }
        fn decision(&self, _: u32) -> Result<bool, KirError> {
            Ok(false)
        }
    }
    let held = |players: PlayerExpr| Cond::Designated {
        designation: PlayerDesignation::Monarch,
        players,
    };
    let not = |cond: Cond| Cond::Not {
        condition: Box::new(cond),
    };
    let upkeep = EventPattern::your_upkeep();
    let trigger = CondSite::Trigger { pattern: &upkeep };
    let resolution = CondSite::Resolution { scope: &Scope };
    let refused = Err(KirError::Unaudited("condition:designation".into()));
    for (site, controller) in [
        (CondSite::Static, PlayerExpr::static_controller()),
        (trigger, PlayerExpr::you(Context::Triggered)),
        (resolution, PlayerExpr::you(Context::Spell)),
    ] {
        for players in [PlayerExpr::opponents_of(controller), PlayerExpr::EachPlayer] {
            assert_eq!(check_cond(site, &held(players.clone())), Ok(()));
            assert_eq!(check_cond(site, &not(held(players))), Ok(()));
        }
    }
    let you = PlayerExpr::you(Context::Triggered);
    for (site, you) in [
        (CondSite::Static, PlayerExpr::static_controller()),
        (trigger, you.clone()),
        (resolution, PlayerExpr::you(Context::Spell)),
    ] {
        assert_eq!(check_cond(site, &held(you.clone())), Ok(()));
        assert_eq!(check_cond(site, &not(held(you))), Ok(()));
    }
    let event = PlayerExpr::event(EventPlayerRole::ActivePlayer);
    assert_eq!(check_cond(trigger, &held(event.clone())), Ok(()));
    assert_eq!(
        check_cond(trigger, &not(held(event.clone()))),
        Err(KirError::Unaudited("condition:negated_absent".into()))
    );
    assert_eq!(check_cond(CondSite::Static, &held(event.clone())), refused);
    assert_eq!(check_cond(resolution, &held(event)), refused);
    for site in [
        CondSite::Activation { source: true },
        CondSite::Entry,
        CondSite::Duration { recipient: None },
    ] {
        assert_eq!(check_cond(site, &held(you.clone())), refused);
        assert_eq!(check_cond(site, &held(PlayerExpr::EachPlayer)), refused);
    }
}

/// CR 608.2c: the resolution site admits through its scope and rejects the
/// leaves it has no reader for.
#[test]
fn resolution_site_admits_through_its_scope() {
    struct Scope(bool);
    impl ResolutionScope for Scope {
        fn membership(&self, _: &PlayerExpr, _: &PlayerExpr, _: bool) -> Result<(), KirError> {
            Err(KirError::Unaudited("membership".into()))
        }
        fn amount(&self, _: &Amount, _: &[u32]) -> Result<(), KirError> {
            Ok(())
        }
        fn set(&self, _: &SetExpr) -> Result<(), KirError> {
            Ok(())
        }
        fn object(&self, _: &Ref, _: &Pred) -> Result<(), KirError> {
            if self.0 {
                Ok(())
            } else {
                Err(KirError::Unaudited("object".into()))
            }
        }
        fn decision(&self, _: u32) -> Result<bool, KirError> {
            self.object(&Ref::Source, &Pred::default()).map(|()| false)
        }
    }
    let (open, closed) = (Scope(true), Scope(false));
    let site = |scope| CondSite::Resolution { scope };
    let you = PlayerExpr::you(Context::Spell);
    let exists = Cond::Exists {
        set: SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter: Pred::default(),
        },
    };
    let creature = Cond::Satisfies {
        object: Ref::Target { slot: 0 },
        filter: Pred(vec![Atom::Type {
            kind: CardKind::Creature,
        }]),
    };
    let kicked = HistoryQuery::paid_cost("kicker").compare(Cmp::AtLeast, 1.into());
    for cond in [
        exists.clone(),
        Cond::Not {
            condition: Box::new(exists.clone()),
        },
        creature.clone(),
        kicked,
        Cond::All {
            conditions: vec![exists.clone(), creature.clone()],
        },
        Cond::AnyPlayer {
            var: 1,
            players: PlayerExpr::opponents(Context::Spell),
            condition: Box::new(exists.clone()),
        },
    ] {
        assert_eq!(check_cond(site(&open), &cond), Ok(()), "{cond:?}");
    }
    assert!(check_cond(site(&closed), &creature).is_err());
    // CR 118.12: a decision is read only through the scope that names an
    // earlier decision step, and at no other site.
    let decided = Cond::Decision {
        step: 0,
        is: StepDecision::Accepted,
    };
    assert_eq!(check_cond(site(&open), &decided), Ok(()));
    assert!(check_cond(site(&closed), &decided).is_err());
    for other in [
        CondSite::Static,
        CondSite::Entry,
        CondSite::Duration { recipient: None },
    ] {
        assert_eq!(
            check_cond(other, &decided),
            Err(KirError::Unaudited("condition:decision".into()))
        );
    }
    for cond in [
        Cond::Among {
            player: PlayerExpr::active(),
            players: you.clone(),
        },
        Cond::AnyPlayer {
            var: 1,
            players: you,
            condition: Box::new(exists),
        },
        Cond::Measured {
            measure: Measure::LifeAboveStarting {},
            cmp: Cmp::AtLeast,
            value: 7.into(),
        },
        Cond::All { conditions: vec![] },
    ] {
        assert!(check_cond(site(&open), &cond).is_err(), "{cond:?}");
    }
}

/// CR 608.2h, 400.7: the kernel admits a resolving read of a permanent or
/// graveyard-card target's facts, as it is now or as it last existed. Last-
/// known facts record no combat status (CR 506.4), and a player target has
/// no object facts, so both reject.
#[test]
fn resolving_object_reads_admit_permanent_and_graveyard_card_facts() {
    let program = |filter: Pred| Node::If {
        condition: Cond::Satisfies {
            object: Ref::Target { slot: 0 },
            filter,
        },
        then: Box::new(gain(PlayerExpr::you(Context::Spell), Amount::fixed(1))),
        otherwise: None,
    };
    let targets = |domain| [TargetSpec::new(0, "line:0:1", domain)];
    let creature = Pred(vec![Atom::Type {
        kind: CardKind::Creature,
    }]);
    let cheap = Pred(vec![Atom::ManaValue {
        cmp: Cmp::AtMost,
        value: Amount::fixed(3),
    }]);
    for (filter, domain) in [
        (creature.clone(), TargetDomain::OwnGraveyardCard),
        (creature.clone(), TargetDomain::BattlefieldPermanent),
        (cheap.clone(), TargetDomain::ControlledBattlefieldPermanent),
    ] {
        let requirements =
            check(&program(filter.clone()), &spell(&targets(domain.clone()))).unwrap();
        assert_eq!(requirements.tiers, Tiers::EXECUTES, "{filter:?} {domain:?}");
    }
    for (filter, domain) in [
        (
            Pred(vec![Atom::Attacking]),
            TargetDomain::BattlefieldPermanent,
        ),
        (
            Pred(vec![Atom::AnyOf {
                alternatives: vec![Pred(vec![Atom::Blocking]), cheap.clone()],
            }]),
            TargetDomain::BattlefieldPermanent,
        ),
        (Pred::default(), TargetDomain::BattlefieldPermanent),
        (creature.clone(), TargetDomain::AnyPlayer),
    ] {
        assert!(
            check(&program(filter.clone()), &spell(&targets(domain.clone()))).is_err(),
            "{filter:?} {domain:?}"
        );
    }
}

/// CR 608.2d, 118.12a: another player decides an optional instruction or a
/// required sacrifice only as one player. A target decider must be the
/// program's only target (CR 608.2b: otherwise an illegal one could leave
/// a live question with no legal chooser); a group never decides, and
/// another player's hidden hand is not offered as a payment.
#[test]
fn another_player_decides_only_as_one_player() {
    let opponent = [TargetSpec::new(0, "line:0:0", TargetDomain::OpponentPlayer)];
    let two = [
        TargetSpec::new(0, "line:0:0", TargetDomain::OpponentPlayer),
        TargetSpec::new(1, "line:0:1", TargetDomain::OpponentPlayer),
    ];
    let optional = |chooser: PlayerExpr| Node::Optional {
        node: Box::new(gain(chooser.clone(), Amount::fixed(1))),
        chooser,
    };
    let pays = |payer: PlayerExpr, payment: ResolutionCost, required: bool| Node::IfPays {
        payer,
        payment,
        required,
        node: Box::new(Node::Seq(vec![])),
    };
    let sacrifice = pays(
        PlayerExpr::target(0),
        ResolutionCost::chosen(crate::ChosenCostAction::Sacrifice, 1, Pred::creatures()),
        true,
    );
    let discard = |payer| {
        pays(
            payer,
            ResolutionCost::chosen(
                crate::ChosenCostAction::Discard,
                1,
                Pred(vec![Atom::Type {
                    kind: CardKind::Artifact,
                }]),
            ),
            false,
        )
    };
    let unaudited = |node: &Node, targets: &[TargetSpec]| {
        matches!(check(node, &spell(targets)), Err(KirError::Unaudited(_)))
    };
    check(&optional(PlayerExpr::target(0)), &spell(&opponent)).unwrap();
    check(&sacrifice, &spell(&opponent)).unwrap();
    assert!(unaudited(&optional(PlayerExpr::target(0)), &two));
    assert!(unaudited(&sacrifice, &two));
    assert!(unaudited(
        &optional(PlayerExpr::opponents(Context::Spell)),
        &opponent
    ));
    check(&discard(PlayerExpr::you(Context::Spell)), &spell(&opponent)).unwrap();
    assert!(unaudited(&discard(PlayerExpr::target(0)), &opponent));
}

#[test]
fn source_damage_groups_supply_the_dealer_and_amount() {
    let damage = |recipient| EventPattern::DealsDamage {
        source: Pred::source(),
        combat: true,
        recipient,
        permanent_recipient: None,
    };
    let grouped = |by, pattern| EventPattern::Grouped {
        by,
        pattern: Box::new(pattern),
    };
    let source = grouped(EventGroupBy::Source, damage(None));
    check_event(&source, false).unwrap();
    assert!(source.supplies_amount(EventAmountRole::Occurrence));
    assert!(!source.supplies_player(EventPlayerRole::DamagedPlayer));
    assert!(source.supplies_object(EventObjectRole::DealtDamage));
    assert!(!source.supplies_object(EventObjectRole::Damaged));

    assert!(check_event(&damage(None), false).is_err());
    for by in [EventGroupBy::Event, EventGroupBy::Recipient] {
        assert!(check_event(&grouped(by, damage(None)), false).is_err());
        let group = grouped(by, damage(Some(PlayerExpr::EachPlayer)));
        check_event(&group, false).unwrap();
        assert!(!group.supplies_object(EventObjectRole::DealtDamage));
    }
    assert!(
        check_event(
            &grouped(EventGroupBy::Source, damage(Some(PlayerExpr::EachPlayer))),
            false,
        )
        .is_err()
    );
}

#[test]
fn grouped_dealer_controller_reads_allow_a_spell_but_permanent_actions_need_a_proof() {
    use EventObjectRole as Role;
    let group = |source, combat| EventPattern::Grouped {
        by: EventGroupBy::Source,
        pattern: Box::new(EventPattern::DealsDamage {
            source,
            combat,
            recipient: None,
            permanent_recipient: None,
        }),
    };
    let dealer = Ref::EventObject {
        role: Role::DealtDamage,
    };
    let read = Node::Do(Verb::GainLife {
        player: PlayerExpr::ControllerOf { object: dealer },
        amount: Amount::Var {
            of: Ref::EventAmount,
        },
    });
    let damage = Node::Do(Verb::damage(
        Ref::Source,
        DamageTo::Ref { who: dealer },
        Amount::fixed(1),
    ));
    let move_to_hand = Node::Do(Verb::Move {
        what: SetExpr::One { object: dealer },
        to: Destination::OwnerHand,
    });
    let spells = Pred(vec![Atom::AnyType {
        kinds: vec![crate::CardKind::Instant, crate::CardKind::Sorcery],
    }]);
    for (source, combat) in [
        (Pred::default(), false),
        (spells, false),
        (Pred::default(), true),
    ] {
        let pattern = group(source, combat);
        check_event(&pattern, false).unwrap();
        let event = TriggerCondition::on(pattern);
        let env = Env {
            context: Context::Triggered,
            source_zone: crate::FunctioningZone::Battlefield,
            event: Some(&event),
            ..spell(&[])
        };
        check(&read, &env).unwrap();
        assert_eq!(check(&damage, &env).is_ok(), combat);
        assert_eq!(check(&move_to_hand, &env).is_ok(), combat);
    }
}

#[test]
fn grouped_members_require_a_battlefield_role_in_the_checked_event() {
    let hit = |combat, source| EventPattern::DealsDamage {
        source,
        combat,
        recipient: Some(PlayerExpr::EachPlayer),
        permanent_recipient: None,
    };
    let grouped = |by, pattern| EventPattern::Grouped {
        by,
        pattern: Box::new(pattern),
    };
    let counters = |on| {
        Node::Do(Verb::put_counters(
            on,
            CounterKind::PlusOnePlusOne,
            Amount::fixed(1),
        ))
    };
    let dealt = EventObjectRole::DealtDamage;
    let entries = grouped(EventGroupBy::Event, EventPattern::self_enters());
    let hits = grouped(EventGroupBy::Recipient, hit(true, Pred::default()));
    let noncombat_creature = grouped(
        EventGroupBy::Recipient,
        hit(
            false,
            Pred(vec![Atom::Type {
                kind: crate::CardKind::Creature,
            }]),
        ),
    );
    let member_set = SetExpr::EventMembers { role: dealt };
    assert!(check(&counters(member_set.clone()), &spell(&[])).is_err());
    for (pattern, role, scoped) in [
        (hits.clone(), dealt, true),
        (entries.clone(), EventObjectRole::Entered, true),
        (entries, EventObjectRole::ZoneChangeSuccessor, false),
        (hit(true, Pred::default()), dealt, false),
        (
            grouped(EventGroupBy::Recipient, hit(false, Pred::default())),
            dealt,
            false,
        ),
        (noncombat_creature, dealt, false),
        (hits.clone(), EventObjectRole::Damaged, false),
    ] {
        let event = TriggerCondition::on(pattern);
        let env = Env {
            context: Context::Triggered,
            source_zone: crate::FunctioningZone::Battlefield,
            event: Some(&event),
            ..spell(&[])
        };
        assert_eq!(
            check(&counters(SetExpr::EventMembers { role }), &env).is_ok(),
            scoped,
            "{event:?}, {role:?}"
        );
        if scoped {
            // The same genuine group cannot be read as a singleton.
            assert!(
                check(
                    &counters(SetExpr::One {
                        object: Ref::EventObject { role }
                    }),
                    &env
                )
                .is_err()
            );
        }
    }
}

#[test]
fn permanent_damage_roles_require_an_ordinary_hit_with_one_recipient_selector() {
    let hit = |recipient| EventPattern::DealsDamage {
        source: Pred::source(),
        combat: false,
        recipient,
        permanent_recipient: Some(Pred::default()),
    };
    let permanent = hit(None);
    check_event(&permanent, false).unwrap();
    assert!(permanent.supplies_object(EventObjectRole::DealtDamage));
    assert!(permanent.supplies_object(EventObjectRole::Damaged));
    assert!(!permanent.supplies_player(EventPlayerRole::DamagedPlayer));
    assert!(matches!(
        check_event(&hit(Some(PlayerExpr::EachPlayer)), false),
        Err(KirError::Scope(reason)) if reason == "competing damage recipient selectors"
    ));
    for by in [
        EventGroupBy::Event,
        EventGroupBy::Recipient,
        EventGroupBy::Source,
    ] {
        assert!(matches!(
            check_event(&EventPattern::Grouped { by, pattern: Box::new(permanent.clone()) }, false),
            Err(KirError::Scope(reason)) if reason == "grouped permanent damage recipient"
        ));
    }
}

/// CR 102.2–3, 608.2b,c,h: group membership is checked in its lexical
/// scope, with a singleton member and absence handled before negation.
#[test]
fn player_groups_require_scoped_members_and_audited_reads() {
    let you = PlayerExpr::you(Context::Spell);
    let var = |id| PlayerExpr::Is {
        who: Ref::BoundVar { id },
    };
    let others = |member, players| PlayerExpr::Where {
        players: Box::new(PlayerExpr::EachPlayer),
        var: 2,
        condition: Box::new(Cond::Not {
            condition: Box::new(Cond::Among {
                player: member,
                players,
            }),
        }),
    };
    let targets = player_target();
    let env = spell(&targets);
    let can_gain = |player| check(&gain(player, Amount::fixed(1)), &env);
    can_gain(others(var(2), you.clone())).unwrap();
    assert!(matches!(
        can_gain(others(var(3), you.clone())),
        Err(KirError::Scope(_))
    ));
    assert!(matches!(
        can_gain(others(var(2), PlayerExpr::target(0))),
        Err(KirError::Unaudited(reason)) if reason == "condition:negated_absent"
    ));
    let listed = |member| PlayerExpr::Union {
        members: vec![you.clone(), member],
    };
    can_gain(others(var(2), listed(var(2)))).unwrap();
    assert!(matches!(
        can_gain(others(var(2), listed(PlayerExpr::target(0)))),
        Err(KirError::Unaudited(reason)) if reason == "condition:negated_absent"
    ));
    assert!(can_gain(others(var(2), others(var(2), you.clone()))).is_err());
    assert!(can_gain(others(PlayerExpr::EachPlayer, you.clone())).is_err());
    assert!(can_gain(PlayerExpr::opponents_of(PlayerExpr::EachPlayer)).is_err());
    let when = |condition| Node::If {
        condition,
        then: Box::new(gain(you.clone(), Amount::fixed(1))),
        otherwise: None,
    };
    let not_active = |players| {
        when(Cond::Not {
            condition: Box::new(Cond::Among {
                player: PlayerExpr::active(),
                players,
            }),
        })
    };
    check(&not_active(you.clone()), &env).unwrap();
    assert!(matches!(
        check(&not_active(PlayerExpr::target(0)), &env),
        Err(KirError::Unaudited(reason)) if reason == "condition:negated_absent"
    ));
    assert!(
        check(
            &when(Cond::Among {
                player: you.clone(),
                players: PlayerExpr::active(),
            }),
            &env
        )
        .is_err()
    );
    assert!(
        check(
            &gain(
                you,
                Amount::LifeOf {
                    player: others(var(2), PlayerExpr::you(Context::Spell))
                }
            ),
            &env
        )
        .is_err()
    );
    for obsolete in [
        serde_json::json!({"cond":"active_player","player":{"player":"each_opponent"}}),
        serde_json::json!({"cond":"same_player","left":{"player":"each_player"},"right":{"player":"each_player"}}),
    ] {
        assert!(serde_json::from_value::<Cond>(obsolete).is_err());
    }
}

/// CR 119.1, 614.12: the life read requires a player in this condition's
/// lexical scope, and a local existential cannot rebind an outer member.
#[test]
fn quantified_life_requires_the_sites_lexical_player() {
    let life = Cond::Compare {
        left: Amount::LifeOf {
            player: PlayerExpr::Is {
                who: Ref::BoundVar { id: 0 },
            },
        },
        cmp: Cmp::AtMost,
        right: Amount::fixed(13),
    };
    let a_player = |var, condition| Cond::AnyPlayer {
        var,
        players: PlayerExpr::EachPlayer,
        condition: Box::new(condition),
    };
    for site in [CondSite::Static, CondSite::Entry] {
        assert!(check_cond(site, &life).is_err());
        assert!(check_cond(site, &a_player(1, life.clone())).is_err());
        assert!(check_cond(site, &a_player(0, a_player(0, life.clone()))).is_err());
        assert_eq!(
            check_cond(site, &a_player(0, a_player(1, life.clone()))),
            Ok(())
        );
    }
}

/// CR 608.2d: an instruction choice is its controller's, between two or
/// more single evaluated verbs whose feasibility the kernel can judge, and
/// binds nothing for a body to read.
#[test]
fn instruction_choices_need_their_controller_evaluated_options_and_no_body() {
    let you = PlayerExpr::you(Context::Spell);
    let option = |amount| gain(you.clone(), Amount::fixed(amount));
    let choice = |chooser: PlayerExpr, options: Vec<Node>, body: Node| Node::Choose {
        var: 0,
        chooser: ChoiceBy::decision(chooser),
        domain: ChoiceDomain::Instructions { options },
        body: Box::new(body),
    };
    let empty = || Node::Seq(vec![]);
    let targets = player_target();
    let env = spell(&targets);
    assert!(
        check(
            &choice(you.clone(), vec![option(1), option(2)], empty()),
            &env
        )
        .is_ok()
    );
    // One option is no choice.
    assert!(matches!(
        check(&choice(you.clone(), vec![option(1)], empty()), &env),
        Err(KirError::Type(_))
    ));
    // Nothing is bound for a body to read.
    assert!(matches!(
        check(
            &choice(you.clone(), vec![option(1), option(2)], option(3)),
            &env
        ),
        Err(KirError::Type(_))
    ));
    // An option the kernel cannot judge as one evaluated verb.
    assert!(matches!(
        check(
            &choice(
                you.clone(),
                vec![option(1), Node::Seq(vec![option(2)])],
                empty()
            ),
            &env
        ),
        Err(KirError::Unaudited(_))
    ));
    // Another player's choice.
    assert!(matches!(
        check(
            &choice(PlayerExpr::target(0), vec![option(1), option(2)], empty()),
            &env
        ),
        Err(KirError::Unaudited(_))
    ));
}

#[test]
fn object_choices_admit_token_copies_and_live_result_attachments() {
    let event = TriggerCondition::on(EventPattern::self_enters());
    let triggered = Env {
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        event: Some(&event),
        ..spell(&[])
    };
    let you = PlayerExpr::you(Context::Triggered);
    let choose = |set: SetExpr, body: Node| Node::Choose {
        var: 0,
        chooser: ChoiceBy::decision(you.clone()),
        domain: ChoiceDomain::Objects {
            set,
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
        },
        body: Box::new(body),
    };
    // CR 701.36a, 707.2: populate copies a chosen creature token.
    let copy = Node::Do(Verb::CreateTokens {
        controller: you.clone(),
        count: Amount::fixed(1),
        token: TokenSpec::Copy {
            original: Ref::BoundVar { id: 0 },
        },
        tapped: false,
    });
    let controlled = |token: bool| {
        let mut atoms = vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            Atom::ControlledBy {
                player: you.clone(),
            },
        ];
        if token {
            atoms.push(Atom::Token);
        }
        SetExpr::battlefield(Pred(atoms))
    };
    let populate = choose(controlled(true), copy.clone());
    let requirements = check(&populate, &triggered).unwrap();
    assert!(requirements.capabilities.contains(&Capability::PopulateV1));
    assert!(
        requirements
            .capabilities
            .contains(&Capability::ResolutionObjectChoiceV1)
    );
    assert_eq!(requirements.capabilities, node_capabilities(&populate));
    let copies = |node: &Node| {
        let mut out = BTreeSet::new();
        crate::kir::copy_capabilities(&[], node, &mut out);
        out
    };
    assert!(copies(&populate).is_empty());
    // CR 707.2: a chosen nontoken permanent is copied too, and needs the
    // wider capability beside populate's.
    let permanent = choose(controlled(false), copy.clone());
    check(&permanent, &triggered).unwrap();
    assert_eq!(
        copies(&permanent),
        BTreeSet::from([Capability::PermanentCopyTokensV1])
    );
    // An object chosen outside the battlefield is not a permanent.
    let graveyard = SetExpr::Matching {
        zone: ZoneExpr::Graveyard {
            of: PlayerExpr::you(Context::Triggered),
        },
        filter: Pred(vec![]),
    };
    assert!(matches!(
        check(&choose(graveyard, copy), &triggered),
        Err(KirError::Unaudited(_))
    ));

    // CR 701.3a, 608.2c: attach the source to the token the first step made.
    let germ = |context| {
        Node::Do(Verb::CreateTokens {
            controller: PlayerExpr::you(context),
            count: Amount::fixed(1),
            token: TokenSpec::Creature {
                spec: crate::CreatureToken {
                    additional_types: vec![],
                    colors: vec![],
                    subtypes: vec!["Germ".into()],
                    all_creature_types: false,
                    power: 0.into(),
                    toughness: 0.into(),
                    keywords: vec![],
                },
            },
            tapped: false,
        })
    };
    let attach = Node::Do(Verb::Attach {
        what: Ref::Source,
        to: Ref::BoundVar { id: 0 },
    });
    let live = SetExpr::LiveResult {
        step: 0,
        zone: ResultZone::Battlefield,
        filter: Pred::default(),
    };
    let living_weapon = Node::Seq(vec![
        germ(Context::Triggered),
        choose(live.clone(), attach.clone()),
    ]);
    let requirements = check(&living_weapon, &triggered).unwrap();
    assert!(
        requirements
            .capabilities
            .contains(&Capability::AttachmentsV1)
    );
    assert_eq!(requirements.capabilities, node_capabilities(&living_weapon));
    // A spell has no source permanent to attach.
    let in_spell = Node::Seq(vec![
        germ(Context::Spell),
        Node::Choose {
            var: 0,
            chooser: ChoiceBy::decision(PlayerExpr::you(Context::Spell)),
            domain: ChoiceDomain::Objects {
                set: live.clone(),
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
            },
            body: Box::new(attach.clone()),
        },
    ]);
    assert!(matches!(
        check(&in_spell, &spell(&[])),
        Err(KirError::Unaudited(_))
    ));
    // The live result names at most one host only through a single choice.
    let any_number = Node::Seq(vec![
        germ(Context::Triggered),
        Node::Choose {
            var: 0,
            chooser: ChoiceBy::decision(you.clone()),
            domain: ChoiceDomain::Objects {
                set: live,
                minimum: Amount::fixed(0),
                maximum: Amount::fixed(2),
            },
            body: Box::new(attach),
        },
    ]);
    assert!(check(&any_number, &triggered).is_err());
}

/// CR 111.1, 707.2, 608.2h: an activated or triggered ability that
/// functions on the battlefield may copy its own source, read as it last
/// existed once it has left, even as a trigger that looks back (CR
/// 603.10a), and needs `PermanentCopyTokensV1`. A spell, a quoted grant's
/// grantor and a source in another zone stay refused.
#[test]
fn token_copies_of_the_source_admit_battlefield_abilities_only() {
    let copy = |context, original| {
        Node::Do(Verb::CreateTokens {
            controller: PlayerExpr::you(context),
            count: Amount::fixed(1),
            token: TokenSpec::Copy { original },
            tapped: true,
        })
    };
    let ability = |context, source_zone, event| Env {
        context,
        source_zone,
        event,
        ..spell(&[])
    };
    let upkeep = TriggerCondition::on(EventPattern::your_upkeep());
    let dies = TriggerCondition::on(EventPattern::self_dies());
    let battlefield = crate::FunctioningZone::Battlefield;
    for env in [
        ability(Context::Activated, battlefield, None),
        ability(Context::Triggered, battlefield, Some(&upkeep)),
        ability(Context::Triggered, battlefield, Some(&dies)),
    ] {
        let node = copy(env.context, Ref::Source);
        let requirements = check(&node, &env).unwrap();
        assert!(requirements.capabilities.contains(&Capability::PopulateV1));
        assert_eq!(requirements.capabilities, node_capabilities(&node));
        let mut copies = BTreeSet::new();
        crate::kir::copy_capabilities(&[], &node, &mut copies);
        assert_eq!(copies, BTreeSet::from([Capability::PermanentCopyTokensV1]));
    }
    for (env, original, refusal) in [
        (spell(&[]), Ref::Source, "spell source as an object operand"),
        (
            ability(Context::Activated, crate::FunctioningZone::Graveyard, None),
            Ref::Source,
            "token copy of an object not proved a permanent",
        ),
        (
            Env {
                granted: true,
                ..ability(Context::Activated, battlefield, None)
            },
            Ref::Grantor,
            "token copy of an object not proved a permanent",
        ),
    ] {
        assert_eq!(
            check(&copy(env.context, original), &env),
            Err(KirError::Unaudited(refusal.into()))
        );
    }
}

/// CR 111.2, 115.1: an announced player, any player or an opponent,
/// creates tokens it owns and controls. A target slot that names an object
/// fails the type check, and a copy stays its ability controller's alone.
#[test]
fn an_announced_player_creates_tokens() {
    let treasures = |controller| {
        Node::Do(Verb::CreateTokens {
            controller,
            count: Amount::fixed(2),
            token: TokenSpec::Predefined {
                kind: serde_json::from_value(serde_json::json!("treasure")).unwrap(),
            },
            tapped: false,
        })
    };
    for domain in [TargetDomain::AnyPlayer, TargetDomain::OpponentPlayer] {
        let targets = [TargetSpec::new(0, "line:0:1", domain)];
        let requirements = check(&treasures(PlayerExpr::target(0)), &spell(&targets)).unwrap();
        assert!(
            requirements
                .capabilities
                .contains(&Capability::PredefinedArtifactTokensV1)
        );
    }
    let creature = creature_target();
    assert_eq!(
        check(&treasures(PlayerExpr::target(0)), &spell(&creature)),
        Err(KirError::Type("player is a Object".into()))
    );
    let opponent = [TargetSpec::new(0, "line:0:1", TargetDomain::OpponentPlayer)];
    let copy = Node::Do(Verb::CreateTokens {
        controller: PlayerExpr::target(0),
        count: Amount::fixed(1),
        token: TokenSpec::Copy {
            original: Ref::Source,
        },
        tapped: false,
    });
    let activated = Env {
        context: Context::Activated,
        source_zone: crate::FunctioningZone::Battlefield,
        ..spell(&opponent)
    };
    assert_eq!(
        check(&copy, &activated),
        Err(KirError::Unaudited("token copy controller".into()))
    );
}

/// CR 702.16a: a creature token recipe may carry fixed-colour protection,
/// which needs the printed keyword's capability; protection from each colour
/// and from everything stay outside the recipe.
#[test]
fn a_creature_token_carries_fixed_color_protection() {
    let centaur = |keywords| crate::CreatureToken {
        additional_types: vec![],
        colors: vec![Color::G],
        subtypes: vec!["Centaur".into()],
        all_creature_types: false,
        power: 3.into(),
        toughness: 3.into(),
        keywords,
    };
    let node = Node::Do(Verb::CreateTokens {
        controller: PlayerExpr::you(Context::Spell),
        count: Amount::fixed(2),
        token: TokenSpec::Creature {
            spec: centaur(vec![KeywordAbility::ProtectionFromBlack]),
        },
        tapped: false,
    });
    let requirements = check(&node, &spell(&[])).unwrap();
    assert!(
        requirements
            .capabilities
            .contains(&Capability::FixedColorProtectionV1)
    );
    assert_eq!(requirements.capabilities, node_capabilities(&node));
    for keyword in [
        KeywordAbility::ProtectionFromEachColor,
        KeywordAbility::ProtectionFromEverything,
    ] {
        assert!(centaur(vec![keyword]).validate().is_err());
    }
}

/// CR 608.2c, 111.1: a token recipe is read at its exact node address, and
/// only through nodes that perform their child at most once per resolution.
/// A noncreature Treasure under `Optional` or `If` is addressable; a path
/// through an object `ForEach`, to another leaf or past the end is not. A
/// player-distributing `ForEach` at the root performs its body once
/// (`distributes_player_actions`), so its body stays addressable.
#[test]
fn a_token_recipe_is_read_only_at_its_performed_once_address() {
    let node = |json: serde_json::Value| -> Node { serde_json::from_value(json).unwrap() };
    let you = serde_json::json!({"player": "is", "who": {"ref": "controller", "role": "ability_controller"}});
    let treasure = |controller: serde_json::Value| {
        node(serde_json::json!({"do": {
            "verb": "create_tokens",
            "controller": controller,
            "count": {"amount": "fixed", "value": "1"},
            "token": {"token": "predefined", "kind": "treasure"},
        }}))
    };
    let gain = node(serde_json::json!({"do": {
        "verb": "gain_life", "player": you, "amount": {"amount": "fixed", "value": "1"},
    }}));
    let artifacts = serde_json::json!({"set": "matching", "zone": {"zone": "battlefield"},
        "filter": [{"atom": "type", "kind": "artifact"}]});
    let three = serde_json::from_value::<Cond>(serde_json::json!({"cond": "compare",
        "left": {"amount": "count", "set": artifacts},
        "cmp": "at_least", "right": {"amount": "fixed", "value": "3"}}))
    .unwrap();
    let at = |node: Node, path: &[u32]| {
        crate::Instruction::Kernel {
            node,
            source_block: 0,
        }
        .token_recipe_at(path)
        .cloned()
    };
    let recipe = Some(TokenSpec::Predefined {
        kind: serde_json::from_value(serde_json::json!("treasure")).unwrap(),
    });
    let optional = Node::Seq(vec![
        gain.clone(),
        Node::Optional {
            chooser: serde_json::from_value(you.clone()).unwrap(),
            node: Box::new(treasure(you.clone())),
        },
    ]);
    assert_eq!(at(optional.clone(), &[1, 0]), recipe);
    for forged in [&[][..], &[1], &[0], &[1, 1], &[2, 0], &[1, 0, 0]] {
        assert_eq!(at(optional.clone(), forged), None, "{forged:?}");
    }
    let guarded = Node::If {
        condition: three,
        then: Box::new(treasure(you.clone())),
        otherwise: None,
    };
    assert_eq!(at(guarded.clone(), &[0]), recipe);
    assert_eq!(at(guarded, &[1]), None);
    let each_artifact = Node::ForEach {
        var: 1,
        over: Domain::Objects {
            set: serde_json::from_value(artifacts).unwrap(),
        },
        body: Box::new(treasure(you.clone())),
    };
    assert_eq!(at(each_artifact, &[0]), None);
    let member = serde_json::json!({"player": "is", "who": {"ref": "bound_var", "id": 1}});
    let each_opponent = Node::ForEach {
        var: 1,
        over: Domain::Players {
            players: PlayerExpr::opponents(Context::Triggered),
        },
        body: Box::new(treasure(member)),
    };
    assert_eq!(at(each_opponent.clone(), &[0]), recipe);
    let nested = Node::Optional {
        chooser: serde_json::from_value(you).unwrap(),
        node: Box::new(each_opponent),
    };
    assert_eq!(at(nested, &[0, 0]), None);
}

/// A durable result is admitted under non-iterating control, where its
/// origin address is exact, and rejected by name inside an iteration or
/// choice body, whose member the address does not record.
#[test]
fn durable_results_nest_only_under_non_iterating_control() {
    let you = PlayerExpr::you(Context::Spell);
    let treasure = || {
        Node::Do(
            serde_json::from_value(serde_json::json!({
                "verb": "create_tokens",
                "controller": you,
                "count": {"amount": "fixed", "value": "1"},
                "token": {"token": "predefined", "kind": "treasure"},
            }))
            .unwrap(),
        )
    };
    let optional = Node::Optional {
        chooser: you.clone(),
        node: Box::new(treasure()),
    };
    assert_eq!(check(&optional, &spell(&[])).map(|_| ()), Ok(()));
    let each = Node::ForEach {
        var: 1,
        over: Domain::Objects {
            set: serde_json::from_value(serde_json::json!({"set": "matching",
                "zone": {"zone": "battlefield"}, "filter": [{"atom": "type", "kind": "artifact"}]}))
            .unwrap(),
        },
        body: Box::new(optional),
    };
    assert_eq!(
        check(&each, &spell(&[])).map(|_| ()),
        Err(KirError::Unaudited(
            "durable result inside an iteration or choice body".into()
        ))
    );
}

/// CR 402.3, 608.2d, 701.9b: "reveal your hand. Choose a card from it. Discard
/// that card." A choice among inspected cards is exactly or up to a fixed
/// number. Core caps both bounds at the cards still present and passes over
/// one that has left the game, so it stays satisfiable (CR 800.4a); the
/// discard names those cards, with no count and no random selection.
#[test]
fn a_choice_among_a_revealed_hand_names_the_discarded_cards() {
    let you = PlayerExpr::you(Context::Spell);
    let revealed = |var| SetExpr::Revealed {
        var,
        filter: Pred::default(),
        except: None,
    };
    let program = |minimum, maximum, amount: Option<Amount>, random| Node::Inspect {
        var: 0,
        viewer: you.clone(),
        source: InspectSource::Hand {
            player: you.clone(),
        },
        visibility: InspectVisibility::Public,
        body: Box::new(Node::Choose {
            var: 1,
            chooser: ChoiceBy::decision(you.clone()),
            domain: ChoiceDomain::Objects {
                set: revealed(0),
                minimum: Amount::fixed(minimum),
                maximum: Amount::fixed(maximum),
            },
            body: Box::new(Node::Do(Verb::Discard {
                player: you.clone(),
                amount,
                random,
                what: Some(revealed(1)),
            })),
        }),
    };
    assert!(check(&program(1, 1, None, false), &spell(&[])).is_ok());
    assert!(check(&program(0, 2, None, false), &spell(&[])).is_ok());
    assert!(check(&program(2, 2, None, false), &spell(&[])).is_ok());
    // "At least one and up to two" is neither exactly nor up to a number.
    assert!(matches!(
        check(&program(1, 2, None, false), &spell(&[])),
        Err(KirError::Unaudited(message)) if message == "choice needs a current public object set"
    ));
    assert!(matches!(
        check(&program(1, 1, None, true), &spell(&[])),
        Err(KirError::Type(message)) if message == "discard of named cards is not random"
    ));
    assert!(matches!(
        check(&program(1, 1, Some(Amount::fixed(1)), false), &spell(&[])),
        Err(KirError::Type(message)) if message == "discard of named cards takes no count"
    ));
}

/// CR 201.2, 708.2a: a name is read where the reader has the object's
/// copiable values (a board or graveyard set, a library search, a static
/// count). A trigger's frozen facts, a damage source's damage-time facts
/// and a cost's characteristic check carry none, so those sites reject.
#[test]
fn name_atoms_are_admitted_only_where_a_name_is_read() {
    let named = || Atom::Named {
        name: "Clever Conjurer".into(),
    };
    let not_named = || Atom::NotNamed {
        name: "Clever Conjurer".into(),
    };
    let env = spell(&[]);
    for filter in [
        Pred(vec![named()]),
        Pred(vec![not_named()]),
        Pred(vec![Atom::AnyOf {
            alternatives: vec![
                Pred(vec![named()]),
                Pred(vec![Atom::Subtype {
                    subtype: "Equipment".into(),
                }]),
            ],
        }]),
    ] {
        let destroy = Node::Do(Verb::Destroy {
            what: SetExpr::battlefield(filter.clone()),
            regeneration_forbidden: false,
        });
        check(&destroy, &env).unwrap();
        let exile = Node::Do(Verb::Move {
            what: SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                filter: filter.clone(),
            },
            to: Destination::Exile,
        });
        check(&exile, &env).unwrap();
        let tutor = search(
            PlayerExpr::you(Context::Spell),
            filter.clone(),
            3,
            Destination::OwnerHand,
        );
        assert_eq!(check(&tutor, &env).map(|d| d.tiers), Ok(Tiers::EXECUTES));
        let count = Amount::Count {
            set: SetExpr::battlefield(filter.clone()),
        };
        assert!(super::statics::pt_modifier_amount(&count), "{filter:?}");
        assert!(super::statics::cda_amount(&count), "{filter:?}");
        assert!(!super::statics::damage_source_pred_valid(&filter));
        assert!(!cost_characteristic_predicate(&filter, true));
        assert!(!cost_characteristic_predicate(&filter, false));
        for pattern in [
            EventPattern::Dies {
                object: filter.clone(),
            },
            EventPattern::Cast {
                caster: PlayerExpr::EachPlayer,
                spell: filter.clone(),
                targets_source: false,
                target: Pred::default(),
            },
        ] {
            assert!(
                matches!(check_event(&pattern, false), Err(KirError::Unaudited(_))),
                "{pattern:?}"
            );
        }
        // CR 608.2h: a source or bound object may be gone, and its
        // last-known facts carry no names.
        assert!(!super::condition::object_facts_pred(&filter));
        let upkeep = EventPattern::your_upkeep();
        let source = Cond::Satisfies {
            object: Ref::Source,
            filter: filter.clone(),
        };
        for site in [
            CondSite::Trigger { pattern: &upkeep },
            CondSite::Duration { recipient: None },
            CondSite::Activation { source: true },
        ] {
            assert!(check_cond(site, &source).is_err(), "{filter:?}");
        }
    }
}

#[test]
fn delayed_programs_cannot_observe_mana_production() {
    let mut program = crate::SpellProgram::instructions(crate::SpellTiming::Instant);
    program.instructions.push(crate::Instruction::act(
        Verb::Draw {
            player: PlayerExpr::you(Context::Triggered),
            amount: Amount::fixed(1),
        },
        0,
    ));
    let node = Node::Delayed {
        event: DelayedEvent {
            pattern: EventPattern::BecomesTapped {
                object: Pred::default(),
                activator: Some(PlayerExpr::EachPlayer),
            },
            next_turn_only: false,
            this_turn: false,
        },
        capture_from: None,
        capture_event_object: None,
        program: Box::new(program),
    };
    assert_eq!(
        check(&node, &spell(&[])),
        Err(KirError::Unaudited("delayed trigger pattern".into()))
    );
}

#[test]
fn mana_quantity_rules_cannot_function_in_hidden_or_off_board_zones() {
    use crate::{Catalog, FunctioningZone, QuantityModification, StaticAbility};

    let catalog = Catalog::read(include_str!("../../../tests/fixtures/expected-ir.json")).unwrap();
    let mut permanent = catalog
        .definitions
        .into_iter()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    let mut ability = StaticAbility {
        functioning_zone: FunctioningZone::Battlefield,
        effect: StaticEffect::Rule {
            rule: StaticRule::ModifyQuantity {
                event: QuantityEvent::ProduceMana,
                change: QuantityModification::Multiply { factor: 2.into() },
            },
            condition: None,
        },
    };
    assert!(ability.validate_static(&permanent).is_ok());
    for zone in [
        FunctioningZone::Hand,
        FunctioningZone::Graveyard,
        FunctioningZone::Stack,
        FunctioningZone::Any,
    ] {
        ability.functioning_zone = zone;
        assert!(ability.validate_static(&permanent).is_err(), "{zone:?}");
    }
    ability.functioning_zone = FunctioningZone::Battlefield;
    permanent.characteristics.kind = CardKind::Instant;
    assert!(ability.validate_static(&permanent).is_err());
}

/// CR 104.2b, 101.2: `PlayerAction::WinGame` has no enforcement site because
/// no verb makes a player win the game; CR 104.2a's last-player win overrides
/// "can't win". A verb that adds a win must check `PlayerAction::WinGame`
/// before it lands, and then update this guard.
#[test]
fn no_verb_makes_a_player_win_the_game() {
    fn walk(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                if let Some(tag) = map.get("properties").and_then(|p| p.get("verb")) {
                    out.extend(tag.get("const").and_then(|c| c.as_str()).map(String::from));
                    out.extend(
                        tag.get("enum")
                            .and_then(|e| e.as_array())
                            .into_iter()
                            .flatten()
                            .filter_map(|e| e.as_str().map(String::from)),
                    );
                }
                map.values().for_each(|v| walk(v, out));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut verbs = vec![];
    walk(
        &serde_json::to_value(schemars::schema_for!(Verb)).unwrap(),
        &mut verbs,
    );
    assert!(verbs.len() > 20, "{verbs:?}");
    assert!(verbs.iter().any(|v| v == "gain_life"), "{verbs:?}");
    let wins: Vec<_> = verbs
        .iter()
        .filter(|v| v.split('_').any(|w| w == "win" || w == "wins"))
        .collect();
    assert!(wins.is_empty(), "{wins:?}");
}

/// CR 603.12: "When you do" reads the controller's own action immediately
/// before it, whose result amount counts it (`performed_producer`). Every
/// other producer, verb or actor rejects by name.
#[test]
fn performed_reflexive_triggers_read_only_the_adjacent_own_action() {
    use crate::{Instruction, ManaCost, SpellProgram, SpellTiming};

    let enters = TriggerCondition::on(EventPattern::self_enters());
    let env = Env {
        in_combat: false,
        granted: false,
        context: Context::Triggered,
        source_zone: crate::FunctioningZone::Battlefield,
        targets: &[],
        event: Some(&enters),
        announced_x: false,
        single_cost_object: false,
        chosen_counter_removal: false,
    };
    let you = || PlayerExpr::you(Context::Triggered);
    let reflexive = |step| {
        let mut program = SpellProgram::instructions(SpellTiming::Instant);
        program.instructions.push(Instruction::Kernel {
            node: gain(you(), Amount::fixed(1)),
            source_block: 0,
        });
        Node::Reflexive {
            when: ReflexiveWhen::Performed { step },
            program: Box::new(program),
        }
    };
    let mill = |player| {
        Node::Do(Verb::Mill {
            player,
            amount: Amount::fixed(4),
        })
    };
    let may = |chooser, node| Node::Optional {
        chooser,
        node: Box::new(node),
    };
    let rejected = |nodes: Vec<Node>, detail: &str| match check(&Node::Seq(nodes), &env) {
        Err(KirError::Unaudited(found)) => assert_eq!(found, detail),
        other => panic!("{detail}: {other:?}"),
    };
    check(&Node::Seq(vec![mill(you()), reflexive(0)]), &env).unwrap();
    check(
        &Node::Seq(vec![may(you(), mill(you())), reflexive(0)]),
        &env,
    )
    .unwrap();
    rejected(
        vec![mill(you()), gain(you(), Amount::fixed(1)), reflexive(0)],
        "reflexive trigger producer adjacency",
    );
    // A payment's reflexive trigger is `Paid`, inside its `IfPays`.
    rejected(
        vec![
            Node::IfPays {
                payer: you(),
                payment: ResolutionCost::mana(ManaCost {
                    generic: 1.into(),
                    colored: vec![],
                }),
                required: false,
                node: Box::new(mill(you())),
            },
            reflexive(0),
        ],
        "reflexive trigger producer",
    );
    // Damage's result amount is not yet checked as "you do" (CR 120.4b),
    // nor a move whose destination is not a result zone.
    for verb in [
        Verb::Draw {
            player: you(),
            amount: Amount::fixed(1),
        },
        Verb::damage(
            Ref::Source,
            DamageTo::Ref {
                who: Ref::controller(Context::Triggered),
            },
            Amount::fixed(2),
        ),
        Verb::Move {
            what: SetExpr::One {
                object: Ref::Source,
            },
            to: Destination::OwnerHand,
        },
    ] {
        rejected(
            vec![Node::Do(verb), reflexive(0)],
            "reflexive trigger performed verb",
        );
    }
    for actor in [
        mill(PlayerExpr::EachPlayer),
        mill(PlayerExpr::opponents(Context::Triggered)),
        may(
            PlayerExpr::event(EventPlayerRole::ControllerOfEventObject),
            mill(you()),
        ),
    ] {
        let label = format!("{actor:?}");
        match check(&Node::Seq(vec![actor, reflexive(0)]), &env) {
            Err(KirError::Unaudited(found)) => {
                assert_eq!(found, "reflexive trigger actor", "{label}")
            }
            other => panic!("{label}: {other:?}"),
        }
    }
}

/// CR 400.2, 608.2d: a random pick chooses among public objects only, a
/// fixed number of them. A hand, library or exile set is a hidden pool and
/// is rejected by name; the battlefield and the controller's graveyard are
/// admitted.
#[test]
fn random_picks_take_a_fixed_count_from_a_public_zone() {
    let you = PlayerExpr::you(Context::Spell);
    let pick = |zone: ZoneExpr, count: i64| Node::Choose {
        var: 0,
        chooser: ChoiceBy::Random {
            player: you.clone(),
        },
        domain: ChoiceDomain::Objects {
            set: SetExpr::Matching {
                zone,
                filter: Pred::creatures(),
            },
            minimum: Amount::fixed(count),
            maximum: Amount::fixed(count),
        },
        body: Box::new(gain(you.clone(), Amount::fixed(1))),
    };
    for zone in [
        ZoneExpr::Battlefield,
        ZoneExpr::Graveyard { of: you.clone() },
    ] {
        assert!(check(&pick(zone, 1), &spell(&[])).is_ok());
    }
    for zone in [
        ZoneExpr::Hand { of: you.clone() },
        ZoneExpr::Library { of: you.clone() },
        ZoneExpr::Exile,
    ] {
        assert_eq!(
            check(&pick(zone, 1), &spell(&[])).unwrap_err(),
            KirError::Unaudited("random pick from a hidden zone".into())
        );
    }
    assert_eq!(
        check(&pick(ZoneExpr::Battlefield, 0), &spell(&[])).unwrap_err(),
        KirError::Unaudited("random pick needs a fixed count".into())
    );
}

/// CR 701.38a-b: a vote between two distinct named words, started by its
/// controller, binds a tally its body reads only through `Amount::Votes`
/// for one of the two words, and derives the vote capability. Another
/// starting player, other word lists, a tally outside its vote or of a
/// third word, and a vote over objects are rejected by name.
#[test]
fn a_vote_binds_its_two_word_tally() {
    let you = PlayerExpr::you(Context::Spell);
    let vote = |starting: PlayerExpr, words: &[&str], body: Node| Node::Choose {
        var: 0,
        chooser: ChoiceBy::Vote { starting },
        domain: ChoiceDomain::Words {
            words: words.iter().map(|word| (*word).to_owned()).collect(),
        },
        body: Box::new(body),
    };
    let tally = |word| Amount::Votes { var: 0, word };
    let more = Node::If {
        condition: Cond::Compare {
            left: tally(0),
            cmp: Cmp::AtLeast,
            right: Amount::Sum {
                terms: vec![tally(1), Amount::fixed(1)],
            },
        },
        then: Box::new(gain(you.clone(), Amount::fixed(4))),
        otherwise: None,
    };
    let counted = gain(
        you.clone(),
        Amount::Times {
            factor: 3.into(),
            of: Box::new(tally(1)),
        },
    );
    let both = vote(
        you.clone(),
        &["death", "torture"],
        Node::Seq(vec![more, counted.clone()]),
    );
    check(&both, &spell(&[])).unwrap();
    assert!(node_capabilities(&both).contains(&Capability::VoteV1));

    let targets = player_target();
    assert_eq!(
        check(
            &vote(PlayerExpr::target(0), &["a", "b"], counted.clone()),
            &spell(&targets)
        )
        .unwrap_err(),
        KirError::Unaudited("a vote starts with its controller".into())
    );
    for words in [&["a"][..], &["a", "b", "c"], &["a", "a"], &["a", ""]] {
        assert_eq!(
            check(&vote(you.clone(), words, counted.clone()), &spell(&[])).unwrap_err(),
            KirError::Type("a vote is between two distinct named words".into()),
            "{words:?}"
        );
    }
    let third = gain(you.clone(), tally(2));
    assert_eq!(
        check(&vote(you.clone(), &["a", "b"], third), &spell(&[])).unwrap_err(),
        KirError::Type("a vote's tally names one of its two words".into())
    );
    assert!(check(&counted, &spell(&[])).is_err());
    let object_vote = Node::Choose {
        var: 0,
        chooser: ChoiceBy::Vote {
            starting: you.clone(),
        },
        domain: ChoiceDomain::Objects {
            set: SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter: Pred::creatures(),
            },
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
        },
        body: Box::new(gain(you.clone(), Amount::fixed(1))),
    };
    assert_eq!(
        check(&object_vote, &spell(&[])).unwrap_err(),
        KirError::Type("only a vote casts ballots over named words".into())
    );
}

/// The unscoped control-amount sum arm serves every unscoped amount, so it
/// admits a sum only when it reads a vote's tally (CR 701.38b); an all-fixed
/// sum is admitted only where the scoped arm audits its terms, as in "each
/// player with more than N cards in hand" (CR 608.2c).
#[test]
fn an_unscoped_sum_reads_a_tally() {
    let you = PlayerExpr::you(Context::Spell);
    let fixed_sum = || Amount::Sum {
        terms: vec![Amount::fixed(1), Amount::fixed(1)],
    };
    let refused = KirError::Unaudited("control amount".into());
    let more_than = |left: Amount, right: Amount| Cond::Compare {
        left,
        cmp: Cmp::AtLeast,
        right,
    };
    let when = |condition| Node::If {
        condition,
        then: Box::new(gain(you.clone(), Amount::fixed(1))),
        otherwise: None,
    };
    // Outside a vote: a condition operand and a choice's maximum.
    assert_eq!(
        check(&when(more_than(Amount::fixed(3), fixed_sum())), &spell(&[])).unwrap_err(),
        refused
    );
    let choose = Node::Choose {
        var: 0,
        chooser: ChoiceBy::decision(you.clone()),
        domain: ChoiceDomain::Objects {
            set: SetExpr::battlefield(Pred::creatures()),
            minimum: Amount::fixed(0),
            maximum: fixed_sum(),
        },
        body: Box::new(gain(you.clone(), Amount::fixed(1))),
    };
    assert_eq!(check(&choose, &spell(&[])).unwrap_err(), refused);
    // Inside a vote: a sum with a tally is admitted, an all-fixed one is not.
    let vote = |right: Amount| Node::Choose {
        var: 0,
        chooser: ChoiceBy::Vote {
            starting: you.clone(),
        },
        domain: ChoiceDomain::Words {
            words: vec!["death".into(), "torture".into()],
        },
        body: Box::new(when(more_than(Amount::Votes { var: 0, word: 0 }, right))),
    };
    let tally_sum = Amount::Sum {
        terms: vec![Amount::Votes { var: 0, word: 1 }, Amount::fixed(1)],
    };
    check(&vote(tally_sum), &spell(&[])).unwrap();
    assert_eq!(check(&vote(fixed_sum()), &spell(&[])).unwrap_err(), refused);
    // Scoped: "each player with more than three cards in hand" lowers its
    // bound to a fixed sum, which the scoped arm still admits.
    let crowded = PlayerExpr::Where {
        players: Box::new(PlayerExpr::EachPlayer),
        var: 2,
        condition: Box::new(more_than(
            Amount::Count {
                set: SetExpr::Matching {
                    zone: ZoneExpr::Hand {
                        of: PlayerExpr::Is {
                            who: Ref::BoundVar { id: 2 },
                        },
                    },
                    filter: Pred(vec![]),
                },
            },
            Amount::Sum {
                terms: vec![Amount::fixed(3), Amount::fixed(1)],
            },
        )),
    };
    check(&gain(crowded, Amount::fixed(1)), &spell(&[])).unwrap();
}

/// CR 122.1, 608.2i: a counter placement is read only by a trigger, only as
/// existence this turn, and only through the holder's retained appearance.
#[test]
fn counter_placement_is_trigger_existence_this_turn() {
    let trigger = CondSite::Trigger {
        pattern: &EventPattern::your_upkeep(),
    };
    let creature = Pred(vec![Atom::Type {
        kind: CardKind::Creature,
    }]);
    let query = |window, aggregate, holder: Pred| HistoryQuery {
        window,
        player: HistoryPlayer::Controller,
        event: HistoryEvent::CountersPlaced { holder },
        aggregate,
    };
    let placed = query(
        HistoryWindow::Turn,
        HistoryAggregate::Exists {},
        creature.clone(),
    );
    let cond = placed.clone().compare(Cmp::AtLeast, 1.into());
    assert_eq!(check_cond(trigger, &cond), Ok(()));
    assert_eq!(placed.check_at(HistoryReader::Trigger), Ok(()));

    let only_trigger =
        KirError::Unaudited("history: counter placement is read only by a trigger".into());
    assert_eq!(
        check_cond(CondSite::Activation { source: true }, &cond),
        Err(only_trigger.clone())
    );
    for reader in [
        HistoryReader::Shared,
        HistoryReader::Candidate,
        HistoryReader::Activation,
    ] {
        assert_eq!(
            placed.check_at(reader),
            Err(only_trigger.clone()),
            "{reader:?}"
        );
    }

    let only_exists = KirError::Unaudited(
        "history: counter placement is read only as existence this turn".into(),
    );
    for other in [
        query(
            HistoryWindow::PreviousTurn,
            HistoryAggregate::Exists {},
            creature.clone(),
        ),
        query(
            HistoryWindow::Combat,
            HistoryAggregate::Exists {},
            creature.clone(),
        ),
        query(
            HistoryWindow::Turn,
            HistoryAggregate::Count {},
            creature.clone(),
        ),
        query(
            HistoryWindow::Turn,
            HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
            creature.clone(),
        ),
        query(
            HistoryWindow::Turn,
            HistoryAggregate::MaxPerPlayer { field: None },
            creature.clone(),
        ),
    ] {
        let cond = other.clone().compare(Cmp::AtLeast, 1.into());
        assert_eq!(
            check_cond(trigger, &cond),
            Err(only_exists.clone()),
            "{other:?}"
        );
    }

    let tapped = query(
        HistoryWindow::Turn,
        HistoryAggregate::Exists {},
        Pred(vec![Atom::Tapped]),
    );
    assert_eq!(
        tapped.check_at(HistoryReader::Trigger),
        Err(KirError::Unaudited(
            "history: predicate needs facts absent from retained appearance: Tapped".into()
        ))
    );
}

/// CR 701.21a, 602.5, 603.4: a sacrifice is read by a trigger or an
/// activation, only as existence this turn, through the permanent's last
/// battlefield appearance. Search never reads it.
#[test]
fn sacrifice_is_trigger_or_activation_existence_this_turn() {
    let trigger = CondSite::Trigger {
        pattern: &EventPattern::your_upkeep(),
    };
    let artifact = Pred(vec![Atom::Type {
        kind: CardKind::Artifact,
    }]);
    let query = |window, aggregate, object: Pred| HistoryQuery {
        window,
        player: HistoryPlayer::Controller,
        event: HistoryEvent::Sacrifice { object },
        aggregate,
    };
    let sacrificed = query(
        HistoryWindow::Turn,
        HistoryAggregate::Exists {},
        artifact.clone(),
    );
    assert!(!sacrificed.event.sampled());
    let cond = sacrificed.clone().compare(Cmp::AtLeast, 1.into());
    for site in [trigger, CondSite::Activation { source: true }] {
        assert_eq!(check_cond(site, &cond), Ok(()), "{site:?}");
    }
    for reader in [HistoryReader::Trigger, HistoryReader::Activation] {
        assert_eq!(sacrificed.check_at(reader), Ok(()), "{reader:?}");
    }
    let unread =
        KirError::Unaudited("history: sacrifice is read only by a trigger or an activation".into());
    for reader in [HistoryReader::Shared, HistoryReader::Candidate] {
        assert_eq!(
            sacrificed.check_at(reader),
            Err(unread.clone()),
            "{reader:?}"
        );
    }

    let only_exists =
        KirError::Unaudited("history: sacrifice is read only as existence this turn".into());
    for other in [
        query(
            HistoryWindow::PreviousTurn,
            HistoryAggregate::Exists {},
            artifact.clone(),
        ),
        query(
            HistoryWindow::Combat,
            HistoryAggregate::Exists {},
            artifact.clone(),
        ),
        query(
            HistoryWindow::Turn,
            HistoryAggregate::Count {},
            artifact.clone(),
        ),
        query(
            HistoryWindow::Turn,
            HistoryAggregate::Sum {
                field: HistoryField::Amount {},
            },
            artifact.clone(),
        ),
        query(
            HistoryWindow::Turn,
            HistoryAggregate::MaxPerPlayer { field: None },
            artifact.clone(),
        ),
    ] {
        let cond = other.clone().compare(Cmp::AtLeast, 1.into());
        for site in [trigger, CondSite::Activation { source: true }] {
            assert_eq!(
                check_cond(site, &cond),
                Err(only_exists.clone()),
                "{site:?} {other:?}"
            );
        }
    }

    let tapped = query(
        HistoryWindow::Turn,
        HistoryAggregate::Exists {},
        Pred(vec![Atom::Tapped]),
    );
    assert_eq!(
        tapped.check_at(HistoryReader::Activation),
        Err(KirError::Unaudited(
            "history: predicate needs facts absent from retained appearance: Tapped".into()
        ))
    );
}

/// CR 608.2c, 608.2h: a resolving "if" reads its triggered source's counters
/// of one admitted kind. The read is the resolving site's alone; any other
/// kind, referent, context, zone or nested program is refused by name.
#[test]
fn a_resolving_if_reads_only_its_triggered_sources_admitted_counters() {
    use crate::FunctioningZone::{Battlefield, Graveyard};
    use crate::{Instruction, SpellProgram, SpellTiming};

    let targets = creature_target();
    let triggered = Env {
        context: Context::Triggered,
        source_zone: Battlefield,
        ..spell(&targets)
    };
    let you = || PlayerExpr::you(Context::Triggered);
    let read = |object, counter| Node::If {
        condition: Cond::Compare {
            left: Amount::CountersOn { object, counter },
            cmp: Cmp::AtLeast,
            right: Amount::fixed(2),
        },
        then: Box::new(gain(you(), Amount::fixed(1))),
        otherwise: None,
    };
    let velocity = || {
        Some(CounterKind::Named {
            name: "velocity".into(),
        })
    };
    let rejected = |node: &Node, env: &Env, detail: &str| match check(node, env) {
        Err(KirError::Unaudited(found)) => assert_eq!(found, detail),
        other => panic!("{detail}: {other:?}"),
    };
    check(
        &read(Ref::Source, velocity()),
        &Env {
            targets: &[],
            ..triggered
        },
    )
    .unwrap();
    check(
        &Node::If {
            condition: Cond::Not {
                condition: Box::new(Cond::Compare {
                    left: Amount::CountersOn {
                        object: Ref::Source,
                        counter: Some(CounterKind::PlusOnePlusOne),
                    },
                    cmp: Cmp::Exactly,
                    right: Amount::fixed(4),
                }),
            },
            then: Box::new(gain(you(), Amount::fixed(1))),
            otherwise: None,
        },
        &Env {
            targets: &[],
            ..triggered
        },
    )
    .unwrap();
    let bare = Env {
        targets: &[],
        ..triggered
    };
    for counter in [None, Some(CounterKind::Loyalty)] {
        rejected(&read(Ref::Source, counter), &bare, "condition:counter_kind");
    }
    rejected(
        &read(Ref::Target { slot: 0 }, velocity()),
        &triggered,
        "condition:counter_object",
    );
    for env in [
        Env {
            context: Context::Activated,
            ..bare
        },
        Env {
            source_zone: Graveyard,
            ..bare
        },
    ] {
        rejected(
            &read(Ref::Source, velocity()),
            &env,
            "condition:source_zone",
        );
    }
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    program.instructions.push(Instruction::Kernel {
        node: read(Ref::Source, velocity()),
        source_block: 0,
    });
    let reflexive = Node::Seq(vec![
        Node::Do(Verb::Mill {
            player: you(),
            amount: Amount::fixed(1),
        }),
        Node::Reflexive {
            when: ReflexiveWhen::Performed { step: 0 },
            program: Box::new(program),
        },
    ]);
    rejected(&reflexive, &bare, "condition:source_zone");
    // A choice bound shares the control-amount audit, which keeps refusing.
    let set = SetExpr::Matching {
        zone: ZoneExpr::Graveyards,
        filter: Pred::default(),
    };
    let size = Amount::Count { set: set.clone() };
    let bounded = |maximum| Node::Choose {
        var: 1,
        chooser: ChoiceBy::decision(you()),
        domain: ChoiceDomain::Objects {
            set: set.clone(),
            minimum: size.clone(),
            maximum,
        },
        body: Box::new(Node::ForEach {
            var: 2,
            over: Domain::Objects {
                set: SetExpr::Pool {
                    pool: Ref::BoundVar { id: 1 },
                },
            },
            body: Box::new(gain(
                PlayerExpr::OwnerOf {
                    object: Ref::BoundVar { id: 2 },
                },
                Amount::fixed(1),
            )),
        }),
    };
    check(&bounded(size.clone()), &bare).unwrap();
    let source_counters = Amount::CountersOn {
        object: Ref::Source,
        counter: velocity(),
    };
    rejected(&bounded(source_counters), &bare, "control amount");
}

/// CR 603.10a: a "one or more" group of deaths looks back like one death,
/// so a printed "while" on it is refused as on a single death.
#[test]
fn a_grouped_death_looks_back() {
    let death = EventPattern::Dies {
        object: Pred::creatures(),
    };
    let grouped = |pattern: EventPattern| EventPattern::Grouped {
        pattern: Box::new(pattern),
        by: EventGroupBy::Event,
    };
    let entry = EventPattern::Enters {
        object: Pred::creatures(),
    };
    assert!(death.looks_back());
    assert!(grouped(death.clone()).looks_back());
    assert!(
        EventPattern::AnyOf {
            first: Box::new(grouped(entry.clone())),
            second: Box::new(grouped(death.clone())),
        }
        .looks_back()
    );
    assert!(!grouped(entry).looks_back());
    let monarch = Cond::Designated {
        players: PlayerExpr::you(Context::Triggered),
        designation: PlayerDesignation::Monarch,
    };
    assert!(check_trigger_gate(&grouped(death), &monarch).is_err());
}

/// Reader test, not a card witness: a printed "while" admits what an
/// intervening "if" on the same event admits at its first read (CR 603.2,
/// 603.10). Encumbered Reejerey's and Reluctant Dounguard's -1/-1 counter on
/// the source is read after a tap and after another creature enters; a
/// targeting trigger reads no condition (CR 601.2c), and a cast has no gate
/// reader (CR 601.2i).
#[test]
fn a_gate_admits_what_an_intervening_if_first_reads() {
    let counter = Cond::Compare {
        left: Amount::CountersOn {
            object: Ref::Source,
            counter: Some(CounterKind::MinusOneMinusOne),
        },
        cmp: Cmp::AtLeast,
        right: Amount::fixed(1),
    };
    let tapped = EventPattern::BecomesTapped {
        object: Pred::source(),
        activator: None,
    };
    let enters = EventPattern::Enters {
        object: Pred::creatures(),
    };
    for pattern in [&tapped, &enters] {
        assert_eq!(check_trigger_gate(pattern, &counter), Ok(()), "{pattern:?}");
        assert_eq!(
            check_cond(CondSite::Trigger { pattern }, &counter),
            Ok(()),
            "{pattern:?}"
        );
    }
    let targeted = EventPattern::BecomesTarget {
        object: Pred::source(),
        by: PlayerExpr::opponents(Context::Triggered),
        kind: TargetingKind::SpellOrAbility,
    };
    assert!(check_trigger_gate(&targeted, &counter).is_err());
    let cast = EventPattern::Cast {
        caster: PlayerExpr::opponents(Context::Triggered),
        spell: Pred::default(),
        targets_source: false,
        target: Pred::default(),
    };
    let monarch = Cond::Designated {
        players: PlayerExpr::you(Context::Triggered),
        designation: PlayerDesignation::Monarch,
    };
    assert!(check_trigger_gate(&cast, &monarch).is_err());
}

/// The cast prohibition reader and its compile-time admission agree: an
/// admitted filter always reads, and an unadmitted one is the reader's
/// error, never a silent match (CR 601.3).
#[test]
fn cast_spell_filter_admission_is_what_the_reader_reads() {
    let spell = crate::Characteristics {
        kind: CardKind::Creature,
        additional_types: vec![],
        subtypes: vec!["Golem".into()],
        all_creature_types: false,
        basic: false,
        legendary: false,
        snow: false,
        hybrid_mana: vec![],
        mana_cost: crate::ManaCost {
            generic: Quantity::from(3),
            colored: vec![],
        },
        colors: vec![],
        color_identity: vec![],
        power: Some(Quantity::from(3)),
        toughness: Some(Quantity::from(4)),
        loyalty: None,
        front_face_mana_value: None,
    };
    let read = [
        Atom::Type {
            kind: CardKind::Creature,
        },
        Atom::NotType {
            kind: CardKind::Creature,
        },
        Atom::AnyType {
            kinds: vec![CardKind::Instant, CardKind::Sorcery],
        },
        Atom::Subtype {
            subtype: "Golem".into(),
        },
        Atom::NotSubtype {
            subtype: "Golem".into(),
        },
        Atom::Color {
            color: crate::Color::U,
        },
        Atom::NotColor {
            color: crate::Color::U,
        },
        Atom::Legendary,
        Atom::NotLegendary,
        Atom::Basic,
        Atom::NotBasic,
    ];
    let unread = [
        Atom::Tapped,
        Atom::Token,
        Atom::AnyOf {
            alternatives: vec![],
        },
        Atom::ManaValue {
            cmp: Cmp::AtMost,
            value: Amount::fixed(3),
        },
    ];
    let mut filters: Vec<Pred> = read
        .iter()
        .chain(&unread)
        .map(|atom| Pred(vec![atom.clone()]))
        .collect();
    filters.push(Pred(vec![]));
    filters.push(Pred(vec![read[0].clone(), read[5].clone()]));
    filters.push(Pred(vec![read[0].clone(), unread[0].clone()]));
    filters.push(Pred(vec![Atom::AnyOf {
        alternatives: vec![Pred(vec![read[5].clone()]), Pred(vec![read[2].clone()])],
    }]));
    filters.push(Pred(vec![Atom::AnyOf {
        alternatives: vec![Pred(vec![read[5].clone()]), Pred(vec![unread[1].clone()])],
    }]));
    for filter in &filters {
        assert_eq!(
            restriction_filter_admitted(filter),
            restriction_filter_matches(filter, &spell).is_some(),
            "{filter:?}"
        );
        let activate = PlayerAction::Activate {
            abilities: ActivationBan::All,
            sources: Some(filter.clone()),
        };
        assert_eq!(activate.admitted(), restriction_filter_admitted(filter));
    }
    // CR 602.5: a ban that describes no source reads no filter.
    assert!(
        PlayerAction::Activate {
            abilities: ActivationBan::NonMana,
            sources: None,
        }
        .admitted()
    );
}

/// CR 105.4, 608.2d, 608.2h: a decided colour choice whose one lasting
/// effect saves the named colours. A lasting effect inside the choice that
/// never reads it, a read outside the choice or of another kind of value,
/// a type atom reading colours, and bounds outside one to five all reject.
#[test]
fn a_colour_choice_admits_only_the_setter_that_reads_it() {
    let targets = creature_target();
    let env = spell(&targets);
    let you = PlayerExpr::you(Context::Spell);
    let set = |colors| {
        Node::Do(Verb::Continuous {
            what: SetExpr::target(0),
            changes: vec![Change::SetColors { colors }],
            until: Until::EndOfTurn,
        })
    };
    let choose = |kind, body| Node::Choose {
        var: 1,
        chooser: ChoiceBy::decision(you.clone()),
        domain: ChoiceDomain::Value { kind },
        body: Box::new(body),
    };
    let colors = |minimum, maximum| ValueDomain::Colors { minimum, maximum };
    let chosen = ColorsValue::Chosen { var: 1 };
    assert_eq!(
        check(&choose(colors(1, 1), set(chosen.clone())), &env).map(|_| ()),
        Ok(())
    );
    assert!(
        choose(colors(1, 1), set(chosen.clone()))
            .performed_once_at(&[0])
            .is_some()
    );
    let listed = ColorsValue::Listed {
        colors: vec![crate::Color::R],
    };
    assert_eq!(
        check(&choose(colors(1, 1), set(listed)), &env).map(|_| ()),
        Err(KirError::Unaudited(
            "durable result inside a value choice that does not read it".into()
        ))
    );
    assert_eq!(
        check(&set(chosen.clone()), &env).map(|_| ()),
        Err(KirError::Scope("chosen colors outside their choice".into()))
    );
    assert_eq!(
        check(
            &choose(ValueDomain::CreatureType, set(chosen.clone())),
            &env
        )
        .map(|_| ()),
        Err(KirError::Scope("chosen colors outside their choice".into()))
    );
    for (minimum, maximum) in [(0, 1), (2, 1), (1, 6)] {
        assert_eq!(
            check(&choose(colors(minimum, maximum), set(chosen.clone())), &env).map(|_| ()),
            Err(KirError::Type(
                "color choice needs one to five colors".into()
            ))
        );
    }
    // A type atom cannot read a colour choice.
    let destroy = Node::Do(Verb::Destroy {
        what: SetExpr::battlefield(Pred(vec![Atom::ChosenValue { var: 1 }])),
        regeneration_forbidden: false,
    });
    assert_eq!(
        check(&choose(colors(1, 1), destroy), &env).map(|_| ()),
        Err(KirError::Scope("chosen value outside its choice".into()))
    );
}
