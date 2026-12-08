//! KIR signatures, operand scope, and executor qualification.
use super::*;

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
        from: None,
        not_from: None,
    };
    assert!(check_event(&pair(entry, own_cast), false).is_err());
    // CR 601.2a: one cast-origin zone match, or its negation, never both.
    let zoned = |from, not_from| EventPattern::Cast {
        caster: PlayerExpr::you(Context::Triggered),
        spell: Pred::default(),
        targets_source: false,
        target: Pred::default(),
        from,
        not_from,
    };
    check_event(&zoned(None, Some(HistoryZone::OwnHand)), false).unwrap();
    let both = zoned(Some(HistoryZone::OwnGraveyard), Some(HistoryZone::OwnHand));
    assert!(check_event(&both, false).is_err());
}
use crate::{BeginningStep, PermanentFilter};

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
                    changes: vec![Change::Colors {
                        op: ChangeOp::Set,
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
                from: None,
                not_from: None,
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
        op: ChangeOp::Add,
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
                from: None,
                not_from: None,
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
            filter.characteristics_only(),
            filter.matches_characteristics(&spell).is_some(),
            "{filter:?}"
        );
        let activate = PlayerAction::Activate {
            abilities: ActivationBan::All,
            sources: Some(filter.clone()),
        };
        assert_eq!(activate.admitted(), filter.characteristics_only());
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
