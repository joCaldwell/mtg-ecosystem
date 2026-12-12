//! Resolving keyword actions (CR 701.14, 701.16, 701.34, 701.36).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    action: &str,
    who: &ast::PlayerRef,
    times: Option<&ast::Amount>,
    once: impl Fn(&mut StepCx<'_>) -> kir::Node,
) -> Result<Instruction, Failure> {
    if !matches!(who, ast::PlayerRef::You(_)) {
        return Err(step("keyword-action", &format!("{action}:actor")));
    }
    // CR 608.2c: a printed fixed count ("investigate twice", "proliferate
    // twice") performs the action that many times in the printed order, each
    // its own whole performance: a sequence of that many separate lowerings,
    // each choice its own sibling binder scope and each creation its own node
    // address (core `TokenOrigin`). A later performance chooses anew and sees
    // what the earlier ones did; nothing is checked between them, since
    // state-based actions wait until the ability has resolved (CR 704.3).
    // "X times", "that many times" and a computed count stay refused by name.
    let count = match times {
        None => 1,
        Some(ast::Amount::Fixed(n)) if n.value >= 2 => usize::try_from(n.value)
            .map_err(|_| step("keyword-action", &format!("{action}:count")))?,
        Some(ast::Amount::Fixed(_)) => {
            return Err(step("keyword-action", &format!("{action}:count")));
        }
        Some(_) => {
            return Err(step("keyword-action", &format!("{action}:count_not_fixed")));
        }
    };
    let mut nodes: Vec<kir::Node> = (0..count).map(|_| once(cx)).collect();
    let node = if count == 1 {
        nodes.pop().expect("one lowering")
    } else {
        kir::Node::Seq(nodes)
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

/// CR 701.56a: choose the objects together, then decide separately
/// whether to put or remove a time counter on each chosen incarnation.
pub(super) fn time_travel(cx: &mut StepCx<'_>) -> kir::Node {
    use kir::{ChoiceBy, ChoiceDomain, CounterKind, Domain, Node, ZoneExpr};
    let player = PlayerExpr::you(cx.context);
    let objects = cx.vars.bind();
    let member = cx.vars.bind();
    let object = Ref::BoundVar { id: member.id() };
    let mut suspended = Pred::suspended();
    suspended.0.push(Atom::OwnedBy {
        player: player.clone(),
    });
    let eligible = SetExpr::Union {
        parts: vec![
            SetExpr::battlefield(Pred(vec![
                Atom::ControlledBy {
                    player: player.clone(),
                },
                Atom::Counters {
                    counter: Some(CounterKind::Time),
                    cmp: Cmp::AtLeast,
                    value: 1.into(),
                },
            ])),
            SetExpr::Matching {
                zone: ZoneExpr::Exile,
                filter: suspended,
            },
        ],
    };
    let chooser = ChoiceBy::decision(player);
    Node::Choose {
        var: objects.id(),
        chooser: chooser.clone(),
        domain: ChoiceDomain::Objects {
            set: eligible.clone(),
            minimum: Amount::fixed(0),
            maximum: Amount::Count { set: eligible },
        },
        body: Box::new(Node::ForEach {
            var: member.id(),
            over: Domain::Objects {
                set: SetExpr::Pool {
                    pool: Ref::BoundVar { id: objects.id() },
                },
            },
            body: Box::new(Node::Choose {
                var: cx.vars.bind().id(),
                chooser,
                domain: ChoiceDomain::Instructions {
                    options: vec![
                        Node::Do(Verb::put_counters(
                            SetExpr::One { object },
                            CounterKind::Time,
                            Amount::fixed(1),
                        )),
                        Node::Do(Verb::RemoveCounters {
                            from: object,
                            counter: CounterKind::Time,
                            amount: 1.into(),
                        }),
                    ],
                },
                body: Box::new(Node::Seq(vec![])),
            }),
        }),
    }
}

/// One performance of a keyword action by its controller.
pub(super) fn once(cx: &mut StepCx<'_>, action: ast::EffectVariant52Action) -> kir::Node {
    use ast::EffectVariant52Action as Action;
    let player = PlayerExpr::you(cx.context);
    match action {
        Action::Investigate => kir::Node::Do(Verb::CreateTokens {
            controller: player,
            count: Amount::fixed(1),
            token: kir::TokenSpec::Predefined {
                kind: PredefinedToken::Clue,
            },
            tapped: false,
        }),
        // CR 701.36a-b, 608.2d: choose a creature token you control, then
        // create a token that's a copy of it; with none, nothing happens.
        Action::Populate => {
            let chosen = cx.vars.bind();
            kir::Node::Choose {
                var: chosen.id(),
                chooser: kir::ChoiceBy::decision(player.clone()),
                domain: kir::ChoiceDomain::Objects {
                    set: SetExpr::battlefield(Pred(vec![
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                        Atom::ControlledBy {
                            player: player.clone(),
                        },
                        Atom::Token,
                    ])),
                    minimum: Amount::fixed(1),
                    maximum: Amount::fixed(1),
                },
                body: Box::new(kir::Node::Do(Verb::CreateTokens {
                    controller: player,
                    count: Amount::fixed(1),
                    token: kir::TokenSpec::Copy {
                        original: kir::Ref::BoundVar { id: chosen.id() },
                    },
                    tapped: false,
                })),
            }
        }
        // CR 701.34a: choose any number of permanents and/or players with
        // a counter, then give each another of each kind it has.
        //
        // Departure from the rule's single choice: the permanents and the
        // players are chosen in two nested picks, permanents first. The
        // kernel's choice domains are per kind (`ChoiceDomain::Objects`,
        // `ChoiceDomain::Players`), and one mixed domain would be a second
        // binder for this one verb. The result is the same choice: the second
        // pick follows the first with nothing run between them (no
        // instruction, trigger or priority), the player sees both before
        // anything is placed, and the counters go on in one simultaneous
        // placement (CR 701.34a).
        Action::Proliferate => {
            let objects = cx.vars.bind();
            let players = cx.vars.bind();
            let member = cx.vars.bind();
            let has_counters = |var: u32| kir::Cond::Compare {
                left: Amount::PlayerCounters {
                    player: PlayerExpr::Is {
                        who: Ref::BoundVar { id: var },
                    },
                    counter: None,
                },
                cmp: Cmp::AtLeast,
                right: Amount::fixed(1),
            };
            let holders = SetExpr::battlefield(Pred(vec![Atom::Counters {
                counter: None,
                cmp: Cmp::AtLeast,
                value: 1.into(),
            }]));
            let holding_players = PlayerExpr::Where {
                players: Box::new(PlayerExpr::EachPlayer),
                var: member.id(),
                condition: Box::new(has_counters(member.id())),
            };
            kir::Node::Choose {
                var: objects.id(),
                chooser: kir::ChoiceBy::decision(player.clone()),
                domain: kir::ChoiceDomain::Objects {
                    set: holders.clone(),
                    minimum: Amount::fixed(0),
                    maximum: Amount::Count { set: holders },
                },
                body: Box::new(kir::Node::Choose {
                    var: players.id(),
                    chooser: kir::ChoiceBy::decision(player),
                    domain: kir::ChoiceDomain::Players {
                        players: holding_players.clone(),
                        minimum: Amount::fixed(0),
                        maximum: Amount::CountPlayers {
                            players: holding_players,
                        },
                    },
                    body: Box::new(kir::Node::Do(Verb::AddExistingCounters {
                        on: SetExpr::Pool {
                            pool: Ref::BoundVar { id: objects.id() },
                        },
                        players: PlayerExpr::Is {
                            who: Ref::BoundVar { id: players.id() },
                        },
                        amount: Amount::fixed(1),
                    })),
                }),
            }
        }
    }
}

pub(super) fn fight(
    cx: &mut StepCx<'_>,
    a: &ast::ObjectRef,
    b: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let first = if matches!(a, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        // CR 608.2c, 701.14a: the announced creature the pronoun names.
        let object = match referent::permanent(cx, a) {
            Ok(object @ kir::Ref::Target { .. }) => object,
            _ => return Err(step("fight", "ambiguous first participant")),
        };
        let previous = cx
            .program
            .instructions
            .last()
            .filter(|i| i.source_block() == cx.source_block)
            .and_then(Instruction::verb);
        let prior = previous.and_then(|verb| match verb.sole_counter_part() {
            Some(part) => Some(&part.on),
            None => verb.temporary_modification().map(|(what, _)| what),
        });
        if !matches!(prior, Some(SetExpr::One { object: prior }) if *prior == object) {
            return Err(step(
                "fight",
                "first participant has no preceding creature effect",
            ));
        }
        object
    } else {
        fighter(cx, a)?
    };
    let second = fighter(cx, b)?;
    Ok(cx.act(Verb::Fight { first, second }))
}

fn fighter(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
    match object {
        // CR 701.14a: an announced fighter must be a creature.
        ast::ObjectRef::Target(_) => Ok(kir::Ref::Target {
            slot: printed_target(cx, object, TargetRequirement::Creature)?,
        }),
        // CR 701.14b: a fighter that is not a creature on the battlefield at
        // resolution deals and is dealt no damage; the runtime checks both.
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
            if crate::references::names_source(object) && cx.context != Context::Spell =>
        {
            Ok(kir::Ref::Source)
        }
        _ => Err(step("fight", "participant")),
    }
}
