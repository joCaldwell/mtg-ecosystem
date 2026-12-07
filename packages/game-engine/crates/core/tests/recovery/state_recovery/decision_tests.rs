//! CR 118.12: "if you do / don't / can't" reads its decision step's record,
//! whichever node made the decision.
use super::*;
use mtg_contracts::ChosenCostAction;
use mtg_contracts::kir::{
    Amount, Cond, Context, Node, PlayerExpr, Pred, ResolutionCost, StepDecision, Verb,
};

fn you() -> PlayerExpr {
    PlayerExpr::you(Context::Spell)
}

fn gain(amount: i64) -> Node {
    Node::Do(Verb::GainLife {
        player: you(),
        amount: Amount::fixed(amount),
    })
}

fn decided(step: u32, is: StepDecision) -> Cond {
    Cond::Decision { step, is }
}

fn when(condition: Cond, then: Node) -> Node {
    Node::If {
        condition,
        then: Box::new(then),
        otherwise: None,
    }
}

/// The decision, then "if you do" (+1), "if you don't" (+10) and "if you
/// can't" (+100). A player who can't also doesn't (CR 118.12).
fn branches(decision: Node) -> Node {
    branches_in(Context::Spell, decision)
}

fn branches_in(context: Context, decision: Node) -> Node {
    let gain = |amount| {
        Node::Do(Verb::GainLife {
            player: PlayerExpr::you(context),
            amount: Amount::fixed(amount),
        })
    };
    Node::Seq(vec![
        decision,
        when(decided(0, StepDecision::Accepted), gain(1)),
        when(
            Cond::Not {
                condition: Box::new(decided(0, StepDecision::Accepted)),
            },
            gain(10),
        ),
        when(decided(0, StepDecision::Unable), gain(100)),
    ])
}

fn gained(decision: StepDecision) -> i64 {
    match decision {
        StepDecision::Accepted => 1,
        StepDecision::Declined => 10,
        StepDecision::Unable => 110,
    }
}

/// "You may discard a card", as an action and as a resolution payment. The
/// payment admits only an artifact card, so every hand here holds artifacts.
fn optional_discard(count: i64) -> Node {
    Node::Optional {
        chooser: you(),
        node: Box::new(Node::Do(Verb::Discard {
            player: you(),
            amount: Some(Amount::fixed(count)),
            random: false,
            what: None,
        })),
    }
}

fn paid_discard() -> Node {
    Node::IfPays {
        payer: you(),
        payment: ResolutionCost::chosen(
            ChosenCostAction::Discard,
            1,
            Pred(vec![mtg_contracts::kir::Atom::Type {
                kind: mtg_contracts::CardKind::Artifact,
            }]),
        ),
        required: false,
        node: Box::new(Node::Seq(vec![])),
    }
}

fn required_sacrifice() -> Node {
    Node::IfPays {
        payer: you(),
        payment: ResolutionCost::chosen(ChosenCostAction::Sacrifice, 1, Pred::creatures()),
        required: true,
        node: Box::new(Node::Seq(vec![])),
    }
}

/// Unsummon, rewritten to `node`, cast by player 0 with `hand` and
/// `battlefield` beside it, and passed to resolution.
fn cast(node: Node, hand: &[&str], battlefield: &[&str]) -> Game {
    start(prepared(node, hand, battlefield))
}

fn prepared(node: Node, hand: &[&str], battlefield: &[&str]) -> Prepared {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    let spell = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Unsummon")
        .unwrap();
    spell.source_labels = None;
    let program = spell.spell.as_mut().unwrap();
    program.targets.clear();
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
    spell.capabilities = spell.requirements();
    let mut board = Board::new(catalog, "decision-witness")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false);
    for name in hand {
        board = board.permanent_or_hand(name, 0, 0, true);
    }
    for name in battlefield {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board.libraries("Forest", 4).prepare()
}

fn start(prepared: Prepared) -> Game {
    let mut game = Game::new(prepared);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    for _ in 0..game.live_players().len() {
        Driver::pass(&mut game);
    }
    game
}

/// Answer every resolution prompt until priority returns: `accept` each
/// optional question (or pay with the first object offered) and otherwise
/// pick the first object offered. Returns the number
/// of optional questions asked.
fn resolve(game: &mut Game, accept: bool) -> usize {
    let mut asked = 0;
    loop {
        let request = Driver::request(game, u64::MAX);
        let answer = match request.reason {
            Reason::Priority => return asked,
            Reason::OptionalEffect => {
                asked += 1;
                let flag = if accept { Flag::Accept } else { Flag::Decline };
                // An object payment is accepted by naming what is paid; a
                // private offer with nothing eligible can only be declined.
                let offered = request.objects_offered();
                match request.pick_one(&Candidate::Flag { flag }) {
                    Ok(answer) => answer,
                    Err(_) if accept && !offered.is_empty() => request.pick_object(offered[0]),
                    Err(_) => request
                        .pick_one(&Candidate::Flag {
                            flag: Flag::Decline,
                        })
                        .unwrap(),
                }
            }
            _ => request.pick_object(request.objects_offered()[0]),
        };
        game.respond(request.player, request.id, answer).unwrap();
        game.validate_state().unwrap();
    }
}

fn count(game: &Game, zone: Zone) -> usize {
    game.state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == zone)
        .count()
}

fn life(game: &Game) -> Quantity {
    game.state.rules.players[0].life.clone()
}

fn after(before: &Quantity, gained: i64) -> Quantity {
    let mut expected = before.clone();
    expected.add(&Quantity::from(gained));
    expected
}

/// The lead's parity condition: "you may discard a card. If you do / don't
/// / can't" records the same decision whether it lowers as an optional
/// action or as a resolution payment.
#[test]
fn an_optional_action_and_a_payment_record_the_same_decision() {
    for decision in [optional_discard(1), paid_discard()] {
        for (hand, accept, expected) in [
            (&["Sol Ring"][..], true, StepDecision::Accepted),
            (&["Sol Ring"][..], false, StepDecision::Declined),
            // CR 118.3: no card to discard; no question is asked.
            (&[][..], true, StepDecision::Unable),
        ] {
            let mut game = cast(branches(decision.clone()), hand, &[]);
            let before = life(&game);
            let asked = resolve(&mut game, accept);
            // A hand's contents are hidden, so a discard payment still asks
            // when no card is eligible (CR 402.3); its size is public, so the
            // action does not.
            let private = matches!(decision, Node::IfPays { .. });
            assert_eq!(asked, usize::from(private || !hand.is_empty()));
            assert_eq!(
                life(&game),
                after(&before, gained(expected)),
                "{decision:?} {expected:?}"
            );
            // The resolved spell, and the discarded card if accepted.
            let graveyard = count(&game, Zone::Graveyard { owner: PlayerId(0) });
            assert_eq!(
                graveyard,
                1 + usize::from(expected == StepDecision::Accepted)
            );
        }
    }
}

/// CR 118.3: "discard two cards" with one in hand can't be done, so it is
/// never offered and records "can't".
#[test]
fn a_partial_discard_is_a_decision_the_player_cannot_make() {
    let mut game = cast(branches(optional_discard(2)), &["Sol Ring"], &[]);
    let before = life(&game);
    assert_eq!(resolve(&mut game, true), 0);
    assert_eq!(life(&game), after(&before, gained(StepDecision::Unable)));
}

/// CR 118.12 (Standstill): a required sacrifice with nothing to sacrifice
/// records "can't"; with a creature it is paid, and "if you do" follows.
#[test]
fn a_required_payment_reads_do_and_cannot() {
    for (battlefield, expected) in [
        (&[][..], StepDecision::Unable),
        (&["Grizzly Bears"][..], StepDecision::Accepted),
    ] {
        let mut game = cast(branches(required_sacrifice()), &[], battlefield);
        let before = life(&game);
        assert_eq!(resolve(&mut game, true), 0);
        assert_eq!(life(&game), after(&before, gained(expected)));
    }
}

/// "You may draw a card. You may gain 1 life. If you drew, discard a card":
/// the first decision survives a snapshot at the second question, and the
/// restored reader takes the same branch. A record that names a node that
/// isn't a decision, or one not yet reached, is rejected at restore.
#[test]
fn a_decision_recovers_and_a_tampered_record_is_rejected() {
    let node = Node::Seq(vec![
        Node::Optional {
            chooser: you(),
            node: Box::new(Node::Do(Verb::Draw {
                player: you(),
                amount: Amount::fixed(1),
            })),
        },
        Node::Optional {
            chooser: you(),
            node: Box::new(gain(1)),
        },
        when(
            decided(0, StepDecision::Accepted),
            Node::Do(Verb::Discard {
                player: you(),
                amount: Some(Amount::fixed(1)),
                random: false,
                what: None,
            }),
        ),
    ]);
    let mut original = cast(node, &["Sol Ring", "Darksteel Relic"], &[]);
    let request = Driver::request(&mut original, u64::MAX);
    assert_eq!(request.reason, Reason::OptionalEffect);
    let accept = request
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    original
        .respond(request.player, request.id, accept)
        .unwrap();
    assert_eq!(
        Driver::request(&mut original, u64::MAX).reason,
        Reason::OptionalEffect
    );
    original.validate_state().unwrap();

    let frames = serde_json::to_value(&original.state.rules.frames).unwrap();
    fn decisions(value: &mut serde_json::Value) -> Option<&mut serde_json::Value> {
        match value {
            serde_json::Value::Object(fields) => {
                if fields.contains_key("decisions") {
                    return fields.get_mut("decisions");
                }
                fields.values_mut().find_map(decisions)
            }
            serde_json::Value::Array(items) => items.iter_mut().find_map(decisions),
            _ => None,
        }
    }
    let mut saved = frames.clone();
    assert_eq!(
        decisions(&mut saved).cloned(),
        Some(serde_json::json!([[[[0], []], "accepted"]]))
    );
    let tampered = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut changed = frames.clone();
        edit(decisions(&mut changed).unwrap());
        let mut game = original.fork();
        game.state.rules.frames = serde_json::from_value(changed).unwrap();
        game.validate_state().unwrap_err()
    };
    // The reader at step 2 is not a decision; the question at step 1 is still
    // being asked.
    let reader = tampered(&|rows| rows[0][0][0] = serde_json::json!([2]));
    assert!(reader.contains("not name a decision step"), "{reader}");
    let pending = tampered(&|rows| rows[0][0][0] = serde_json::json!([1]));
    assert!(
        pending.contains("does not precede current work"),
        "{pending}"
    );
    // Two rows for one step don't decode.
    let mut duplicate = frames.clone();
    let rows = decisions(&mut duplicate).unwrap();
    let row = rows[0].clone();
    rows.as_array_mut().unwrap().push(row);
    let mut game = original.fork();
    assert!(
        serde_json::from_value(duplicate)
            .map(|frames| game.state.rules.frames = frames)
            .is_err()
    );

    let prepared = original.prepared.as_ref().clone();
    let mut restored = Game::restore(prepared, &original.snapshot().unwrap()).unwrap();
    for game in [&mut original, &mut restored] {
        let hand = Zone::Hand { owner: PlayerId(0) };
        let held = count(game, hand);
        // Decline the life; the restored reader still discards.
        assert_eq!(resolve(game, false), 1);
        assert_eq!(count(game, hand), held - 1);
    }
    assert_eq!(original.snapshot().unwrap(), restored.snapshot().unwrap());
}

/// The opponent whose beginning of combat this is (CR 506.2): a player the
/// trigger names without targeting.
fn active_opponent() -> PlayerExpr {
    PlayerExpr::event(mtg_contracts::kir::EventPlayerRole::ActivePlayer)
}

/// Player 0's Grizzly Bears: "At the beginning of combat on each opponent's
/// turn, `node`". Player 1 controls `battlefield`. Priority passes until
/// the trigger is on the stack on player 1's turn.
fn opponent_combat_trigger(node: Node, battlefield: &[&str]) -> Game {
    use mtg_contracts::kir::EventPattern;
    let mut catalog = FixtureCatalog::Action.get().clone();
    let bears = catalog
        .definitions
        .iter_mut()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    let condition = TriggerCondition::on(EventPattern::StepBegins {
        step: BeginningStep::BeginningOfCombat,
        active: PlayerExpr::opponents(mtg_contracts::kir::Context::Triggered),
    });
    mtg_contracts::kir::check(
        &node,
        &mtg_contracts::kir::Env {
            in_combat: false,
            granted: false,
            context: Context::Triggered,
            source_zone: mtg_contracts::FunctioningZone::Battlefield,
            targets: &[],
            event: Some(&condition),
            announced_x: false,
            single_cost_object: false,
            chosen_counter_removal: false,
        },
    )
    .unwrap();
    bears.source_labels = None;
    bears.triggered.push(TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition,
        program: SpellProgram::instructions(SpellTiming::Instant).with_instructions([
            Instruction::Kernel {
                node,
                source_block: 0,
            },
        ]),
    });
    bears.capabilities = bears.requirements();
    let mut board = Board::new(catalog, "decision-event-player")
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    for name in battlefield {
        board = board.permanent_or_hand(name, 1, 1, false);
    }
    let mut game = Game::new(board.libraries("Forest", 4).prepare());
    for _ in 0..256 {
        if !game.state.rules.stack.is_empty() {
            assert_eq!(game.state.rules.active, Some(PlayerId(1)));
            return game;
        }
        let request = Driver::request(&mut game, u64::MAX);
        let answer = match request.reason {
            Reason::Attackers => request.attack(vec![]),
            Reason::Priority => request
                .pick_one(&Candidate::Action {
                    action: Action::Pass,
                })
                .unwrap(),
            reason => panic!("unexpected {reason:?} before the trigger"),
        };
        game.respond(request.player, request.id, answer).unwrap();
    }
    panic!("the opponent's combat trigger never reached the stack")
}

fn opponent_optional_gain() -> Node {
    Node::Optional {
        chooser: active_opponent(),
        node: Box::new(Node::Do(Verb::GainLife {
            player: active_opponent(),
            amount: Amount::fixed(1),
        })),
    }
}

fn opponent_required_sacrifice() -> Node {
    Node::IfPays {
        payer: active_opponent(),
        payment: ResolutionCost::chosen(ChosenCostAction::Sacrifice, 1, Pred::creatures()),
        required: true,
        node: Box::new(Node::Seq(vec![])),
    }
}

/// CR 608.2d, 118.12: a player the trigger names, not a target, decides;
/// "if that player does / doesn't" reads their record. Once they have left
/// the game (CR 800.4a), neither the optional question nor the required
/// sacrifice has a player to decide, and both record "can't".
#[test]
fn another_players_decision_and_their_departure_records_cannot() {
    let cases: [(Node, &[&str], bool, StepDecision); 6] = [
        (opponent_optional_gain(), &[], true, StepDecision::Accepted),
        (opponent_optional_gain(), &[], false, StepDecision::Declined),
        (opponent_optional_gain(), &[], true, StepDecision::Unable),
        (
            opponent_required_sacrifice(),
            &["Isamaru, Hound of Konda"],
            true,
            StepDecision::Accepted,
        ),
        (
            opponent_required_sacrifice(),
            &[],
            true,
            StepDecision::Unable,
        ),
        (
            opponent_required_sacrifice(),
            &["Isamaru, Hound of Konda"],
            true,
            StepDecision::Unable,
        ),
    ];
    for (index, (decision, battlefield, accept, expected)) in cases.into_iter().enumerate() {
        let optional = matches!(decision, Node::Optional { .. });
        let mut game =
            opponent_combat_trigger(branches_in(Context::Triggered, decision), battlefield);
        let departs = expected == StepDecision::Unable && (optional || !battlefield.is_empty());
        if departs {
            game.concede(PlayerId(1)).unwrap();
            game.validate_state().unwrap();
        }
        let before = life(&game);
        // Resolve the trigger, answering only player 1's question.
        loop {
            let request = Driver::request(&mut game, u64::MAX);
            let answer = match request.reason {
                Reason::Priority if game.state.rules.stack.is_empty() => break,
                Reason::Priority => request
                    .pick_one(&Candidate::Action {
                        action: Action::Pass,
                    })
                    .unwrap(),
                Reason::OptionalEffect => {
                    assert_eq!(request.player, PlayerId(1), "case {index}");
                    let flag = if accept { Flag::Accept } else { Flag::Decline };
                    request.pick_one(&Candidate::Flag { flag }).unwrap()
                }
                _ => request.pick_object(request.objects_offered()[0]),
            };
            game.respond(request.player, request.id, answer).unwrap();
            game.validate_state().unwrap();
        }
        assert_eq!(
            life(&game),
            after(&before, gained(expected)),
            "case {index}: {expected:?}"
        );
        if !departs && !optional {
            let graveyard = count(&game, Zone::Graveyard { owner: PlayerId(1) });
            assert_eq!(graveyard, battlefield.len(), "case {index}");
        }
        assert_recoverable((&game).into());
    }
}

fn draw_one() -> Node {
    Node::Optional {
        chooser: you(),
        node: Box::new(Node::Do(Verb::Draw {
            player: you(),
            amount: Amount::fixed(1),
        })),
    }
}

fn gain_drawn(step: u32) -> Node {
    Node::Do(Verb::GainLife {
        player: you(),
        amount: Amount::Var {
            of: mtg_contracts::kir::Ref::StepResult {
                step,
                role: mtg_contracts::kir::StepRole::Amount,
            },
        },
    })
}

/// CR 608.2c, 118.12: "You may draw a card. If you do, gain 10 and 100
/// life; if you do, you may gain life equal to the cards drawn; if you do,
/// if you do, gain 1000 life." A wrap over two members leaves step 0 where
/// the later members read it, and each reader reads it through `If` and
/// `Optional` bodies. A snapshot at the nested question restores to the
/// same reads.
#[test]
fn nested_readers_read_their_enclosing_sequence_and_recover() {
    let accepted = || decided(0, StepDecision::Accepted);
    let node = Node::Seq(vec![
        draw_one(),
        when(accepted(), Node::Seq(vec![gain(10), gain(100)])),
        when(
            accepted(),
            Node::Optional {
                chooser: you(),
                node: Box::new(gain_drawn(0)),
            },
        ),
        when(accepted(), when(accepted(), gain(1000))),
    ]);
    let mut game = cast(node.clone(), &[], &[]);
    let before = life(&game);
    let request = Driver::request(&mut game, u64::MAX);
    assert_eq!(request.reason, Reason::OptionalEffect);
    let accept = request
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    game.respond(request.player, request.id, accept).unwrap();
    // The nested question, after the two-member wrap resolved.
    assert_eq!(
        Driver::request(&mut game, u64::MAX).reason,
        Reason::OptionalEffect
    );
    assert_eq!(life(&game), after(&before, 110));
    game.validate_state().unwrap();
    assert_recoverable((&game).into());
    assert_eq!(resolve(&mut game, true), 1);
    assert_eq!(life(&game), after(&before, 1111));

    let mut declined = cast(node, &[], &[]);
    assert_eq!(resolve(&mut declined, false), 1);
    assert_eq!(life(&declined), before);
}

/// The shapes the compiler rejects (`wrap_renumbers_reads`) and catalog
/// admission rejects (a read of a wrapped step, a read across a loop) also
/// fault in core's reader with a located reason; neither reads some other
/// step.
#[test]
fn reads_of_a_wrapped_step_or_across_a_loop_fault() {
    let accepted = || decided(0, StepDecision::Accepted);
    for (node, reason) in [
        (
            Node::Seq(vec![
                draw_one(),
                when(accepted(), Node::Seq(vec![gain(10), gain(100)])),
                gain_drawn(1),
            ]),
            "missing step producer",
        ),
        (
            Node::Seq(vec![
                draw_one(),
                Node::ForEach {
                    var: 0,
                    over: mtg_contracts::kir::Domain::Players { players: you() },
                    body: Box::new(gain_drawn(0)),
                },
            ]),
            "step result outside sequence",
        ),
    ] {
        // Catalog admission rejects the shape (`kir::check`); swap it in
        // after admission to reach the runtime reader.
        let mut prepared = prepared(Node::Seq(vec![draw_one(), gain(1)]), &[], &[]);
        let catalog = Arc::make_mut(&mut prepared.catalog);
        let spell = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Unsummon")
            .unwrap();
        let admitted = mtg_contracts::kir::check(
            &node,
            &mtg_contracts::kir::Env {
                in_combat: false,
                granted: false,
                context: Context::Spell,
                source_zone: mtg_contracts::FunctioningZone::Stack,
                targets: &[],
                event: None,
                announced_x: false,
                single_cost_object: false,
                chosen_counter_removal: false,
            },
        );
        assert!(
            matches!(admitted, Err(mtg_contracts::kir::KirError::Scope(_))),
            "{admitted:?}"
        );
        spell.spell.as_mut().unwrap().instructions = vec![Instruction::Kernel {
            node,
            source_block: 0,
        }];
        prepared.catalog_digest = mtg_contracts::digest(catalog).unwrap();
        let mut game = start(prepared);
        let request = Driver::request(&mut game, u64::MAX);
        let accept = request
            .pick_one(&Candidate::Flag { flag: Flag::Accept })
            .unwrap();
        game.respond(request.player, request.id, accept).unwrap();
        let fault = (0..256).find_map(|_| match game.advance(Budget::new(1)) {
            Advance::Fault(fault) => Some(fault),
            Advance::Suspended { .. } => None,
            other => panic!("{other:?}"),
        });
        assert!(
            fault.as_deref().is_some_and(|fault| fault.contains(reason)),
            "{fault:?}"
        );
    }
}
