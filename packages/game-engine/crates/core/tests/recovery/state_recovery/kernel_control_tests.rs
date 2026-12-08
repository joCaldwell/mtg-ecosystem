//! Exercise audited continuations and the interpreter's interactive choice path.
use super::*;
use mtg_contracts::kir::{
    Amount, ChoiceDomain, Cond, Context, Node, PlayerExpr, Pred, Ref, ResolutionCost, SetExpr,
    Verb, ZoneExpr,
};

fn controller() -> PlayerExpr {
    PlayerExpr::you(Context::Spell)
}

fn gain(player: PlayerExpr, amount: Amount) -> Node {
    Node::Do(Verb::GainLife { player, amount })
}

fn scenario() -> Prepared {
    let mut prepared = super::formats_tests::actions_scenario();
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let def = catalog
        .definitions
        .iter_mut()
        .find(|def| def.name == "Cruel Edict")
        .unwrap();
    // An optional action is one kir::optional_feasible admits (CR 118.3).
    let each = gain(
        PlayerExpr::opponents(mtg_contracts::kir::Context::Spell),
        Amount::fixed(2),
    );
    let chosen = SetExpr::Pool {
        pool: Ref::BoundVar { id: 3 },
    };
    let candidates = SetExpr::battlefield(Pred::creatures());
    let choose = Node::Choose {
        var: 3,
        chooser: mtg_contracts::kir::ChoiceBy::decision(controller()),
        domain: ChoiceDomain::Objects {
            set: candidates.clone(),
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
        },
        body: Box::new(gain(controller(), Amount::Count { set: chosen })),
    };
    let unless = |payment| Node::UnlessPays {
        payer: controller(),
        payment,
        node: Box::new(gain(controller(), Amount::fixed(10))),
    };
    let node = Node::Seq(vec![
        Node::If {
            condition: Cond::Exists { set: candidates },
            then: Box::new(Node::Optional {
                chooser: controller(),
                node: Box::new(each),
            }),
            otherwise: None,
        },
        choose,
        unless(ResolutionCost::PayLife {
            amount: Amount::fixed(3),
        }),
        unless(ResolutionCost::mana(mtg_contracts::ManaCost {
            generic: 0.into(),
            colored: vec![],
        })),
    ]);
    def.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    prepared
}

pub(crate) fn suspended_control() -> Game {
    let mut game = super::formats_tests::cast_edict(scenario());
    let request = game.advance(Budget::unlimited());
    assert!(
        matches!(
            request,
            Advance::AwaitingDecision(Decision {
                player: PlayerId(0),
                reason: Reason::OptionalEffect,
                ..
            })
        ),
        "{request:?}"
    );
    assert!(game.state.rules.frames.len() > 1);
    game.validate_state().unwrap();
    game
}

fn answer(game: &mut Game, response: Answer) {
    let next = game.advance(Budget::unlimited());
    let Advance::AwaitingDecision(request) = next else {
        panic!("expected a decision, got {next:?}")
    };
    game.respond(request.player, request.id, response).unwrap();
}

fn choose_creature(game: &mut Game) {
    let request = game.next_test_decision();
    assert_eq!(request.reason, Reason::ResolveObjectChoice);
    answer(game, request.pick_object(request.objects_offered()[0]));
}

#[test]
fn nested_controls_restore_and_replay_at_live_choices() {
    let mut original = suspended_control();
    let before = original
        .state
        .rules
        .players
        .iter()
        .map(|p| p.life.clone())
        .collect::<Vec<_>>();
    let prepared = original.prepared.as_ref().clone();
    let mut restored = Game::restore(prepared.clone(), &original.snapshot().unwrap()).unwrap();
    for game in [&mut original, &mut restored] {
        let accept = Candidate::Flag { flag: Flag::Accept };
        let optional = game.next_test_decision().select(accept.clone());
        answer(game, optional);
        choose_creature(game);
        game.validate_state().unwrap();
        for _ in 0..2 {
            let payment = game.next_test_decision().select(accept.clone());
            answer(game, payment);
            game.validate_state().unwrap();
        }
        assert!(matches!(
            game.advance(Budget::unlimited()),
            Advance::AwaitingDecision(Decision {
                reason: Reason::Mana { .. },
                ..
            })
        ));
        assert!(
            game.state
                .rules
                .frames
                .iter()
                .any(|f| matches!(f, Frame::Kernel { .. }))
        );
        let payment_charge = game
            .state
            .rules
            .frames
            .iter()
            .filter(|f| !matches!(f, Frame::Kernel { .. }))
            .chain(std::iter::once(&game.state.rules.frame))
            .map(stored_history::payload_charge)
            .sum::<usize>();
        assert_eq!(game.mana_continuation_charge(), payment_charge);
        answer(
            game,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: false,
                },
            },
        );
        answer(
            game,
            Answer::Pay {
                pay: PayAnswer::Spend {
                    unrestricted: BTreeMap::new(),
                },
            },
        );
        assert!(matches!(
            game.advance(Budget::unlimited()),
            Advance::AwaitingDecision(Decision {
                reason: Reason::Priority,
                ..
            })
        ));
        game.validate_state().unwrap();
        for (seat, player) in game.state.rules.players.iter().enumerate() {
            let delta = if seat == 0 { -2 } else { 2 };
            let mut expected = before[seat].clone();
            expected.add(&Quantity::from(delta));
            assert_eq!(player.life, expected);
        }
        assert!(game.state.rules.frames.is_empty());
    }
    assert_eq!(original.snapshot().unwrap(), restored.snapshot().unwrap());
    let mut replay = Game::replay(prepared, &original.replay_journal()).unwrap();
    replay.advance(Budget::unlimited());
    assert_eq!(
        original.state_digest().unwrap(),
        replay.state_digest().unwrap()
    );
}

#[test]
fn declining_optional_and_unless_payments_follows_only_selected_branches() {
    let mut g = suspended_control();
    let mut expected = g.state.rules.players[0].life.clone();
    let decline = Candidate::Flag {
        flag: Flag::Decline,
    };
    let optional = g.next_test_decision().select(decline.clone());
    answer(&mut g, optional);
    choose_creature(&mut g);
    for _ in 0..2 {
        let payment = g.next_test_decision().select(decline.clone());
        answer(&mut g, payment);
    }
    assert!(matches!(
        g.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            reason: Reason::Priority,
            ..
        })
    ));
    expected.add(&Quantity::from(21));
    assert_eq!(g.state.rules.players[0].life, expected);
    g.validate_state().unwrap();
}

#[test]
fn a_nested_verb_keeps_its_own_player_choice_and_returns_to_the_sequence() {
    let mut prepared = super::formats_tests::actions_scenario();
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let program = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Cruel Edict")
        .unwrap()
        .spell
        .as_mut()
        .unwrap();
    let Instruction::Kernel { node, .. } = &mut program.instructions[0];
    let candidates = SetExpr::battlefield(Pred::creatures());
    let size = Amount::Count {
        set: candidates.clone(),
    };
    *node = Node::Seq(vec![
        node.clone(),
        Node::Choose {
            var: 3,
            chooser: mtg_contracts::kir::ChoiceBy::decision(controller()),
            domain: ChoiceDomain::Objects {
                set: candidates,
                minimum: size.clone(),
                maximum: size,
            },
            body: Box::new(gain(
                controller(),
                Amount::Count {
                    set: SetExpr::Pool {
                        pool: Ref::BoundVar { id: 3 },
                    },
                },
            )),
        },
    ]);
    mtg_contracts::kir::check(
        node,
        &mtg_contracts::kir::Env {
            in_combat: false,
            granted: false,
            context: Context::Spell,
            source_zone: mtg_contracts::FunctioningZone::Stack,
            targets: &program.targets,
            event: None,
            announced_x: false,
            single_cost_object: false,
            chosen_counter_removal: false,
        },
    )
    .unwrap();
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    let mut game = super::formats_tests::cast_edict(prepared.clone());
    let next = game.advance(Budget::unlimited());
    let Advance::AwaitingDecision(
        found @ Decision {
            reason: Reason::Sacrifice,
            ..
        },
    ) = next
    else {
        panic!("expected nested sacrifice, got {next:?}")
    };
    let player = found.player;
    let candidates = found.objects_offered();
    assert_eq!(player, PlayerId(1));
    game.validate_state().unwrap();
    let before = game.state.rules.players[0].life.clone();
    let mut restored = Game::restore(prepared.clone(), &game.snapshot().unwrap()).unwrap();
    for g in [&mut game, &mut restored] {
        {
            let selected = g.next_test_decision().pick_object(candidates[0]);
            answer(g, selected)
        };
        // Inspect the instruction boundary before resolving the rest of the spell.
        // The moving object may be a commander whose owner must choose a zone.
        for _ in 0..64 {
            match g.advance(Budget::new(1)) {
                Advance::AwaitingDecision(Decision {
                    reason: Reason::CommanderReturn { .. },
                    ..
                }) => {
                    {
                        let selected = g.next_test_decision().select(Candidate::Flag {
                            flag: Flag::Destination,
                        });
                        answer(g, selected)
                    };
                }
                Advance::Suspended { .. } => {}
                other => panic!("missing completed control instruction: {other:?}"),
            }
            if let Frame::Resolve { frame } = &g.state.rules.frame
                && frame.cursor == 1
                && g.state.rules.frames.is_empty()
            {
                break;
            }
        }
        let Frame::Resolve { frame } = &g.state.rules.frame else {
            panic!("missing completed instruction")
        };
        let [InstructionOutcome::Kernel { outcomes }] = frame.outcomes.as_slice() else {
            panic!("lost control outcomes")
        };
        assert!(matches!(outcomes.as_slice(), [
            InstructionOutcome::Sacrificed { player: p, movement: Some(movement) },
            InstructionOutcome::Life { actual: Some(EventFacts { life: Some(change), .. }) }
        ] if *p == player && movement.previous == candidates[0]
            && change.player == PlayerId(0) && change.amount() == Quantity::from(2)));
        g.validate_state().unwrap();
        let roundtrip = Game::restore(prepared.clone(), &g.snapshot().unwrap()).unwrap();
        assert_eq!(roundtrip.state_digest().unwrap(), g.state_digest().unwrap());
        assert!(g.state.rules.frames.is_empty());
        let mut expected = before.clone();
        expected.add(&2.into());
        assert_eq!(g.state.rules.players[0].life, expected);
        g.validate_state().unwrap();
    }
    assert_eq!(
        game.state_digest().unwrap(),
        restored.state_digest().unwrap()
    );
}

fn optional_counted_draw_game() -> Game {
    use mtg_contracts::kir::StepRole;

    let player = PlayerExpr::target(0);
    let prepared = edict_with_kernel(
        Node::Seq(vec![
            Node::Optional {
                chooser: controller(),
                node: Box::new(Node::Do(Verb::Draw {
                    player: player.clone(),
                    amount: Amount::fixed(2),
                })),
            },
            Node::Do(Verb::Draw {
                player,
                amount: Amount::fixed(0),
            }),
            gain(controller(), Amount::fixed(0)),
            gain(
                controller(),
                Amount::Var {
                    of: Ref::StepResult {
                        step: 0,
                        role: StepRole::Amount,
                    },
                },
            ),
        ]),
        TargetDomain::AnyPlayer,
    );
    super::formats_tests::cast_edict(prepared)
}

pub(super) fn suspended_counted_draw() -> Game {
    let mut game = optional_counted_draw_game();
    let request = Driver::request(&mut game, 1);
    let accept = request
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    game.respond(request.player, request.id, accept).unwrap();
    let initial = game.state.rules.libraries[&PlayerId(1)].len();
    for _ in 0..16 {
        assert!(matches!(
            game.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
        if game.state.rules.libraries[&PlayerId(1)].len() + 1 == initial {
            return game;
        }
    }
    panic!("draw sequence did not commit its first attempt");
}

fn targeted_draw_scenario(node: Node, targets: u32, hidden_card: &str) -> Prepared {
    let mut catalog = FixtureCatalog::Action.get().clone();
    let mut config = ScenarioConfig::actions();
    for card in &mut config.cards {
        if card.zone == (Zone::Library { owner: PlayerId(1) }) {
            card.oracle_id = oracle_id(&catalog, hidden_card).into();
        }
    }
    let edict = catalog
        .definitions
        .iter_mut()
        .find(|definition| definition.name == "Cruel Edict")
        .unwrap();
    let program = edict.spell.as_mut().unwrap();
    program.targets = (0..targets)
        .map(|slot| TargetSpec {
            announcement: Default::default(),
            slot,
            selection_id: format!("line:0:{}", slot + 1),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain: TargetDomain::AnyPlayer,
            filter: None,
        })
        .collect();
    program.instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    edict.source_labels = None;
    edict.capabilities = edict.requirements();
    witness_scenario(catalog, config)
}

#[test]
fn partial_illegal_target_skips_its_draw_and_resolves_the_other() {
    // CR 608.2b: the spell resolves for its remaining legal target.
    let draw = |slot| {
        Node::Do(Verb::Draw {
            player: PlayerExpr::target(slot),
            amount: Amount::fixed(2),
        })
    };
    let prepared = targeted_draw_scenario(Node::Seq(vec![draw(0), draw(1)]), 2, "Plains");
    let mut game = super::formats_tests::cast_edict_at(prepared, vec![PlayerId(1), PlayerId(2)]);
    let legal = PlayerId(2);
    let library = game.state.rules.libraries[&legal].clone();
    game.concede(PlayerId(1)).unwrap();
    assert_recoverable((&game).into());

    for _ in 0..32 {
        assert!(matches!(
            game.advance(Budget::new(1)),
            Advance::Suspended { .. }
        ));
        if matches!(&game.state.rules.frame, Frame::Resolve { frame } if frame.cursor == 1) {
            break;
        }
    }
    let Frame::Resolve { frame } = &game.state.rules.frame else {
        panic!("expected the completed draw instruction");
    };
    assert_eq!(frame.legal_targets, [false, true]);
    let [InstructionOutcome::Kernel { outcomes }] = frame.outcomes.as_slice() else {
        panic!("expected both draw outcomes");
    };
    assert!(matches!(outcomes.as_slice(), [
        InstructionOutcome::Effect { actual: None },
        InstructionOutcome::DrawAttempts { player, attempted, failed }
    ] if *player == legal && *attempted == Quantity::from(2) && *failed == Quantity::zero()));
    assert_eq!(game.state.rules.libraries[&legal].as_slice(), &library[2..]);
    assert_recoverable((&game).into());

    assert_eq!(next_reason(&mut game), Reason::Priority);
    assert!(
        game.trace()
            .diagnostics()
            .any(|event| matches!(event, Event::SpellCompleted { resolved: true, .. }))
    );
    assert_recoverable((&game).into());
}

#[test]
fn suspended_draw_keeps_the_drawers_cards_private_across_worlds() {
    let world = |hidden_card| {
        let node = Node::Optional {
            chooser: controller(),
            node: Box::new(Node::Do(Verb::Draw {
                player: PlayerExpr::target(0),
                amount: Amount::fixed(2),
            })),
        };
        super::formats_tests::cast_edict(targeted_draw_scenario(node, 1, hidden_card))
    };
    let [mut a, mut b] = [world("Plains"), world("Forest")];
    let drawer = PlayerId(1);
    let viewer = PlayerId(0);
    let observe = |game: &Game, viewer| {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            game.observe(viewer, Budget::unlimited())
        else {
            panic!("expected a permitted observation");
        };
        view
    };
    let library = a.state.rules.libraries[&drawer].len();
    assert_eq!(library, 2);
    assert_eq!(library, b.state.rules.libraries[&drawer].len());
    assert_ne!(a.state_digest().unwrap(), b.state_digest().unwrap());
    for game in [&mut a, &mut b] {
        let request = Driver::request(game, 1);
        assert_eq!(request.reason, Reason::OptionalEffect);
    }
    let before = observe(&a, viewer);
    assert_eq!(before, observe(&b, viewer));
    assert!(before.decision.is_some());
    for game in [&mut a, &mut b] {
        assert_recoverable((&*game).into());
        let request = Driver::request(game, 1);
        let answer = request
            .pick_one(&Candidate::Flag { flag: Flag::Accept })
            .unwrap();
        game.respond(viewer, request.id, answer).unwrap();
    }

    for remaining in [1, 0] {
        for _ in 0..16 {
            for game in [&mut a, &mut b] {
                assert!(matches!(
                    game.advance(Budget::new(1)),
                    Advance::Suspended { .. }
                ));
            }
            assert_eq!(observe(&a, viewer), observe(&b, viewer));
            if a.state.rules.libraries[&drawer].len() == remaining {
                break;
            }
        }
        assert_eq!(a.state.rules.libraries[&drawer].len(), remaining);
        assert_eq!(b.state.rules.libraries[&drawer].len(), remaining);
        assert_ne!(observe(&a, drawer), observe(&b, drawer));
        for game in [&a, &b] {
            assert_recoverable(game.into());
        }
    }

    assert_eq!(next_reason(&mut a), Reason::Priority);
    assert_eq!(next_reason(&mut b), Reason::Priority);
    let after = observe(&a, viewer);
    assert_eq!(after, observe(&b, viewer));
    assert!(after.decision.is_some());
    for game in [&a, &b] {
        assert_recoverable(game.into());
    }
}

fn edict_with_kernel(node: Node, target_domain: TargetDomain) -> Prepared {
    let mut prepared = super::formats_tests::actions_scenario();
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let program = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Cruel Edict")
        .unwrap()
        .spell
        .as_mut()
        .unwrap();
    program.targets[0].filter = (target_domain == TargetDomain::BattlefieldPermanent)
        .then(|| PermanentFilter::any().with_types([CardKind::Creature]));
    program.targets[0].domain = target_domain;
    mtg_contracts::kir::check(
        &node,
        &mtg_contracts::kir::Env {
            in_combat: false,
            granted: false,
            context: Context::Spell,
            source_zone: mtg_contracts::FunctioningZone::Stack,
            targets: &program.targets,
            event: None,
            announced_x: false,
            single_cost_object: false,
            chosen_counter_removal: false,
        },
    )
    .unwrap();
    program.instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    prepared
}

/// CR 118.12, 608.2c: "you may pay N life. If you do, ..." and "you may pay
/// {0}. If you do, ...": the node runs only after the payer has paid.
fn if_pays_scenario() -> Prepared {
    let mut prepared = super::formats_tests::actions_scenario();
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let program = catalog
        .definitions
        .iter_mut()
        .find(|def| def.name == "Cruel Edict")
        .unwrap()
        .spell
        .as_mut()
        .unwrap();
    let if_pays = |payment, amount| Node::IfPays {
        payer: controller(),
        payment,
        required: false,
        node: Box::new(gain(controller(), Amount::fixed(amount))),
    };
    let node = Node::Seq(vec![
        if_pays(
            ResolutionCost::PayLife {
                amount: Amount::fixed(3),
            },
            10,
        ),
        if_pays(
            ResolutionCost::mana(mtg_contracts::ManaCost {
                generic: 0.into(),
                colored: vec![],
            }),
            5,
        ),
    ]);
    let derived = mtg_contracts::kir::check(
        &node,
        &mtg_contracts::kir::Env {
            in_combat: false,
            granted: false,
            context: Context::Spell,
            source_zone: mtg_contracts::FunctioningZone::Stack,
            targets: &program.targets,
            event: None,
            announced_x: false,
            single_cost_object: false,
            chosen_counter_removal: false,
        },
    )
    .unwrap();
    // A payment node is control: it earns no tier above Executes.
    assert_eq!(derived.tiers, mtg_contracts::kir::Tiers::EXECUTES);
    program.instructions = vec![Instruction::Kernel {
        node,
        source_block: 0,
    }];
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    prepared
}

fn pay_generic_zero(game: &mut Game) {
    answer(
        game,
        Answer::Pay {
            pay: PayAnswer::Finish {
                undo_on_failure: false,
            },
        },
    );
    answer(
        game,
        Answer::Pay {
            pay: PayAnswer::Spend {
                unrestricted: BTreeMap::new(),
            },
        },
    );
}

#[test]
fn if_pays_performs_only_once_paid_and_restores_at_the_offer() {
    let mut original = super::formats_tests::cast_edict(if_pays_scenario());
    assert!(matches!(
        original.advance(Budget::unlimited()),
        Advance::AwaitingDecision(Decision {
            player: PlayerId(0),
            reason: Reason::OptionalEffect,
            ..
        })
    ));
    original.validate_state().unwrap();
    let before = original.state.rules.players[0].life.clone();
    let prepared = original.prepared.as_ref().clone();
    let mut restored = Game::restore(prepared.clone(), &original.snapshot().unwrap()).unwrap();
    for game in [&mut original, &mut restored] {
        // Pay 3 life, then {0}: both nodes run.
        for _ in 0..2 {
            let accept = game
                .next_test_decision()
                .select(Candidate::Flag { flag: Flag::Accept });
            answer(game, accept);
            game.validate_state().unwrap();
        }
        pay_generic_zero(game);
        assert!(matches!(
            game.advance(Budget::unlimited()),
            Advance::AwaitingDecision(Decision {
                reason: Reason::Priority,
                ..
            })
        ));
        game.validate_state().unwrap();
        let mut expected = before.clone();
        expected.add(&Quantity::from(-3 + 10 + 5));
        assert_eq!(game.state.rules.players[0].life, expected);
        assert!(game.state.rules.frames.is_empty());
    }
    assert_eq!(original.snapshot().unwrap(), restored.snapshot().unwrap());
    let mut replay = Game::replay(prepared, &original.replay_journal()).unwrap();
    replay.advance(Budget::unlimited());
    assert_eq!(
        original.state_digest().unwrap(),
        replay.state_digest().unwrap()
    );
}

fn next_reason(game: &mut Game) -> Reason<Rules> {
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!("expected a decision")
    };
    request.reason
}

/// CR 608.2c, 800.4a, 903.9b: a suspended set move holds the members it
/// read as the step began. A departure can end the effects that kept a
/// permanent out of a battlefield set (an Aura making a creature a land),
/// read. Such progress decodes under the state invariants (the checks
/// restore runs before its replay proof, which a hand-built state cannot
/// pass), and only its own members move.
#[test]
fn a_suspended_set_move_restores_when_its_set_would_now_differ() {
    let node = Node::Do(Verb::Move {
        what: SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter: Pred::creatures(),
        },
        to: mtg_contracts::kir::Destination::OwnerHand,
    });
    let prepared = edict_with_kernel(node, TargetDomain::OpponentPlayer);
    let mut game = super::formats_tests::cast_edict(prepared);
    // Player 1's commander, Isamaru, waits on its owner's choice.
    assert!(matches!(
        next_reason(&mut game),
        Reason::CommanderReturn { .. }
    ));
    // Stand in for that departure: one Bears, still a creature, is not
    // among the frozen members.
    let mut snapshot: serde_json::Value = serde_json::from_str(&game.snapshot().unwrap()).unwrap();
    let resume = snapshot["state"]["frame"]["order"]["resume"]
        .as_u64()
        .expect("saved move frame") as usize;
    let stage = &mut snapshot["state"]["frames"][resume]["task"]["stage"];
    assert_eq!(stage["progress"], "moves");
    let bears = serde_json::to_value(game.object_id(CardId(1)).unwrap()).unwrap();
    let objects = stage["objects"].as_array_mut().unwrap();
    let read = objects.len();
    objects.retain(|object| *object != bears);
    assert_eq!(objects.len() + 1, read);
    snapshot["state_sha256"] = mtg_contracts::digest(&snapshot["state"]).unwrap().into();
    let (mut restored, _) = Game::read_snapshot(
        game.prepared.as_ref().clone(),
        &serde_json::to_string(&snapshot).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        next_reason(&mut restored),
        Reason::CommanderReturn { .. }
    ));
    let answer = restored.next_test_decision().select(Candidate::Flag {
        flag: Flag::CommandZone,
    });
    let Advance::AwaitingDecision(request) = restored.advance(Budget::unlimited()) else {
        panic!("expected the commander choice")
    };
    restored
        .respond(request.player, request.id, answer)
        .unwrap();
    assert_eq!(next_reason(&mut restored), Reason::Priority);
    restored.validate_state().unwrap();
    let zone = |card| restored.state.rules.objects[&CardId(card)].zone;
    assert_eq!(zone(0), Zone::Command { owner: PlayerId(1) });
    assert_eq!(zone(1), Zone::Battlefield);
    assert_eq!(zone(5), Zone::Hand { owner: PlayerId(1) });
}

/// Checked synthetic demand based on untapped lands the payer controls.
/// A mana activation can tap one of those lands after CR 608.2h locks the
/// amount. The pending payment and its restored copy must retain that price.
pub(crate) fn suspended_computed_payment() -> Game {
    use mtg_contracts::kir::{Atom, ManaRequirement};
    let node = Node::IfPays {
        payer: controller(),
        payment: ResolutionCost::mana(ManaRequirement {
            generic: Amount::Count {
                set: SetExpr::battlefield(Pred(vec![
                    Atom::Type {
                        kind: CardKind::Land,
                    },
                    Atom::Untapped,
                    Atom::ControlledBy {
                        player: controller(),
                    },
                ])),
            },
            colored: vec![],
            hybrid_mana: vec![],
        }),
        required: false,
        node: Box::new(gain(controller(), Amount::fixed(1))),
    };
    let mut game =
        super::formats_tests::cast_edict(edict_with_kernel(node, TargetDomain::OpponentPlayer));
    let offer = game.next_test_decision();
    assert_eq!(offer.reason, Reason::OptionalEffect);
    answer(
        &mut game,
        offer.select(Candidate::Flag { flag: Flag::Accept }),
    );
    let compare = |game: &mut Game| {
        let Advance::AwaitingDecision(decision) = game.advance(Budget::unlimited()) else {
            panic!("missing resolution payment");
        };
        let Shape::Pay { cost, .. } = decision.shape else {
            panic!("missing locked payment price");
        };
        cost
    };
    let original = compare(&mut game);
    assert!(original.generic > Quantity::zero());
    let land = Driver::object(&game, 7);
    let mana = game.next_test_decision().activate_mana(land);
    answer(&mut game, mana);
    assert_eq!(compare(&mut game), original);
    assert!(game.current(land).unwrap().tapped);
    game
}

fn creature_payment_game(has_creature: bool, required: bool) -> Game {
    let mut prepared = super::formats_tests::actions_scenario();
    if has_creature {
        prepared.config.cards[1].controller = PlayerId(0);
    }
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let program = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Cruel Edict")
        .unwrap()
        .spell
        .as_mut()
        .unwrap();
    program.instructions = vec![Instruction::Kernel {
        node: Node::IfPays {
            payer: controller(),
            payment: ResolutionCost::chosen(
                mtg_contracts::ChosenCostAction::Sacrifice,
                1,
                kir::Pred::creatures(),
            ),
            required,
            node: Box::new(gain(controller(), Amount::fixed(5))),
        },
        source_block: 0,
    }];
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    super::formats_tests::cast_edict(prepared)
}

pub(super) fn suspended_creature_payment(required: bool) -> Game {
    let mut game = creature_payment_game(true, required);
    let reason = if required {
        Reason::Sacrifice
    } else {
        Reason::OptionalEffect
    };
    assert_eq!(next_reason(&mut game), reason);
    game.validate_state().unwrap();
    game
}

#[test]
fn creature_payment_checks_feasibility_and_restores_the_exact_choice() {
    let mut unavailable = creature_payment_game(false, false);
    let starting_life = unavailable.state.rules.players[0].life.clone();
    assert_eq!(next_reason(&mut unavailable), Reason::Priority);
    assert_eq!(unavailable.state.rules.players[0].life, starting_life);

    for pay in [true, false] {
        let original = suspended_creature_payment(false);
        let mut game = Game::restore(
            original.prepared.as_ref().clone(),
            &original.snapshot().unwrap(),
        )
        .unwrap();
        let creature = game.object_id(CardId(1)).unwrap();
        let choice = if pay {
            Candidate::Object { object: creature }
        } else {
            Candidate::Flag {
                flag: Flag::Decline,
            }
        };
        let response = game.next_test_decision().select(choice);
        answer(&mut game, response);
        assert_eq!(next_reason(&mut game), Reason::Priority);
        game.validate_state().unwrap();
        let mut expected = starting_life.clone();
        if pay {
            expected.add(&Quantity::from(5));
        }
        assert_eq!(game.state.rules.players[0].life, expected);
    }
}

#[test]
fn sacrifice_siblings_read_actual_amount_objects_and_player() {
    use mtg_contracts::kir::StepRole;
    let result = |role| Ref::StepResult { step: 0, role };
    let node = Node::Seq(vec![
        Node::Do(Verb::Sacrifice {
            player: PlayerExpr::target(0),
            count: Some(Amount::fixed(1)),
            what: SetExpr::battlefield(Pred::creatures()),
            greatest_power: false,
        }),
        gain(
            PlayerExpr::Is {
                who: result(StepRole::Player),
            },
            Amount::Var {
                of: result(StepRole::Amount),
            },
        ),
        gain(
            controller(),
            Amount::Count {
                set: SetExpr::Pool {
                    pool: result(StepRole::Objects),
                },
            },
        ),
    ]);
    let prepared = edict_with_kernel(node, TargetDomain::OpponentPlayer);
    let mut game = super::formats_tests::cast_edict(prepared);
    let before = [0, 1].map(|seat| game.state.rules.players[seat].life.clone());
    let request = Driver::request(&mut game, 1);
    assert_eq!(request.reason, Reason::Sacrifice);
    assert_eq!(request.player, PlayerId(1));
    assert_recoverable((&game).into());
    let sacrificed = Driver::object(&game, 1);
    let answer = request.pick_object(sacrificed);
    game.respond(request.player, request.id, answer).unwrap();
    assert_eq!(next_reason(&mut game), Reason::Priority);
    for (seat, mut life) in before.into_iter().enumerate() {
        life.add(&1.into());
        assert_eq!(game.state.rules.players[seat].life, life);
    }
    assert!(game.current(sacrificed).is_err());
    assert_recoverable((&game).into());
}

/// `Count(Result{0, filter, exile}) >= 1` after the step at index 0.
fn exiled_result_at_least_one(filter: Pred) -> Cond {
    Cond::Compare {
        left: Amount::Count {
            set: SetExpr::Result {
                step: 0,
                filter,
                destination: Some(ZoneExpr::Exile),
            },
        },
        cmp: mtg_contracts::kir::Cmp::AtLeast,
        right: Amount::fixed(1),
    }
}

/// Clause-only: the checked condition alone, outside any printed card.
/// CR 608.2h: "exile the top card of target player's library; if it's a
/// [filter] card, gain 1 life" reads the card the step put in exile. The
/// target's library top is a Plains, so a land filter reads true and a
/// creature filter false. The same read made again after the card has left
/// exile for its owner's hand still names the step's member, read from what
/// was recorded when it was exiled; no printed read lowers to that shape.
#[test]
fn clause_only_exiled_result_reads_the_card_the_step_put_in_exile() {
    use mtg_contracts::kir::{Atom, Destination};
    for (kind, matches) in [(CardKind::Land, true), (CardKind::Creature, false)] {
        let filter = Pred(vec![Atom::Type { kind }]);
        let node = Node::Seq(vec![
            Node::Do(Verb::ExileLibraryTop {
                player: PlayerExpr::target(0),
                amount: Amount::fixed(1),
                until: None,
            }),
            Node::If {
                condition: exiled_result_at_least_one(filter.clone()),
                then: Box::new(gain(controller(), Amount::fixed(1))),
                otherwise: None,
            },
            Node::Do(Verb::Move {
                what: SetExpr::LiveResult {
                    step: 0,
                    zone: mtg_contracts::kir::ResultZone::Exile,
                    filter: Pred(vec![]),
                },
                to: Destination::OwnerHand,
            }),
            Node::If {
                condition: exiled_result_at_least_one(filter),
                then: Box::new(gain(controller(), Amount::fixed(10))),
                otherwise: None,
            },
        ]);
        let prepared = edict_with_kernel(node, TargetDomain::AnyPlayer);
        let mut digests = Vec::new();
        for quantum in [1, u64::MAX] {
            let mut game = super::formats_tests::cast_edict(prepared.clone());
            let top = game.state.rules.libraries[&PlayerId(1)][0];
            let life = game.state.rules.players[0].life.clone();
            let decision = Driver::request(&mut game, quantum);
            assert_eq!(decision.reason, Reason::Priority);
            let top = game.object_id(top).unwrap();
            assert_eq!(game.zone(top), Some(Zone::Hand { owner: PlayerId(1) }));
            let mut expected = life;
            if matches {
                expected.add(&11.into());
            }
            assert_eq!(game.state.rules.players[0].life, expected);
            assert_recoverable((&game).into());
            digests.push(game.state_digest().unwrap());
        }
        assert_eq!(digests[0], digests[1]);
    }
}

/// A spell that votes twice between the same words, then has its
/// controller choose a creature with both tallies bound, cast and answered
/// through `answered` ballots: every seat votes the first word each time.
fn twice_voted(answered: usize) -> Game {
    use mtg_contracts::kir::{ChoiceBy, ValueKind};
    let mut prepared = super::formats_tests::actions_scenario();
    let catalog = Arc::make_mut(&mut prepared.catalog);
    let def = catalog
        .definitions
        .iter_mut()
        .find(|def| def.name == "Cruel Edict")
        .unwrap();
    let vote = |var, body: Node| Node::Choose {
        var,
        chooser: ChoiceBy::Vote {
            starting: controller(),
        },
        domain: ChoiceDomain::Words {
            words: vec!["death".into(), "torture".into()],
        },
        body: Box::new(body),
    };
    let tallies = Amount::Sum {
        terms: vec![
            Amount::Votes { var: 0, word: 0 },
            Amount::Votes { var: 1, word: 0 },
        ],
    };
    let choose = Node::Choose {
        var: 3,
        chooser: ChoiceBy::decision(controller()),
        domain: ChoiceDomain::Objects {
            set: SetExpr::battlefield(Pred::creatures()),
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
        },
        body: Box::new(gain(controller(), tallies)),
    };
    def.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
        node: vote(0, vote(1, choose)),
        source_block: 0,
    }];
    prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
    let mut game = super::formats_tests::cast_edict(prepared);
    for _ in 0..answered {
        let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
            panic!("expected a decision");
        };
        assert_eq!(
            request.reason,
            Reason::ChooseValue {
                kind: ValueKind::Vote,
            }
        );
        let answer = Answer::Pick {
            picks: vec![vec![0]],
        };
        game.respond(request.player, request.id, answer).unwrap();
    }
    let Advance::AwaitingDecision(request) = game.advance(Budget::unlimited()) else {
        panic!("expected a decision");
    };
    let voting = request.reason
        == Reason::ChooseValue {
            kind: ValueKind::Vote,
        };
    assert_eq!(voting, answered < 8, "{:?}", request.reason);
    game.validate_state().unwrap();
    game
}

/// Suspended mid-vote, and at the choice that follows two finished votes,
/// for the snapshot shape pins.
pub(crate) fn suspended_votes() -> [Game; 2] {
    [twice_voted(1), twice_voted(8)]
}
