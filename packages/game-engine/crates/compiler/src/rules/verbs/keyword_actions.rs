//! Resolving keyword actions (CR 701.14, 701.16, 701.34, 701.36).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::vars::BoundId;

/// CR 701.41a: support defines its targets at announcement.
pub(super) fn support(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Instruction, Failure> {
    let count = crate::operands::fixed_count(amount).ok_or_else(|| step("support", "amount"))?;
    let mut filter = mtg_contracts::PermanentFilter::any().with_types([CardKind::Creature]);
    if cx.context != Context::Spell && !cx.spell_source {
        filter.predicate = Some(Pred(vec![Atom::IsNot {
            object: Ref::Source,
        }]));
    }
    crate::operands::optional_targets(
        cx.program,
        cx.slots,
        "support",
        count,
        TargetDomain::BattlefieldPermanent,
        filter,
    )?;
    let on = if count == 1 {
        SetExpr::target(0)
    } else {
        SetExpr::Targets {
            slots: (0..count).collect(),
        }
    };
    Ok(cx.act(Verb::put_counters(
        on,
        kir::CounterKind::PlusOnePlusOne,
        Amount::fixed(1),
    )))
}

/// CR 701.39a: bolster N chooses, as it resolves, one creature its
/// controller controls whose toughness is least or tied for least among
/// them, and puts N +1/+1 counters on it. Not targeted; a tie is the
/// controller's choice and with no creature nothing happens.
pub(super) fn bolster(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Instruction, Failure> {
    let count = crate::operands::fixed_positive_amount(amount)?;
    let you = PlayerExpr::you(cx.context);
    let yours = || {
        Pred(vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            Atom::ControlledBy {
                player: you.clone(),
            },
        ])
    };
    let chosen = cx.vars.bind();
    let member = cx.vars.bind();
    let least = Amount::Least {
        var: member.id(),
        over: kir::Domain::Objects {
            set: SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                filter: yours(),
            },
        },
        of: Box::new(Amount::StatOf {
            object: Ref::BoundVar { id: member.id() },
            stat: kir::Stat::Toughness,
        }),
    };
    let mut filter = yours();
    filter.0.push(Atom::Toughness {
        cmp: Cmp::AtMost,
        value: least,
    });
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var: chosen.id(),
            chooser: kir::ChoiceBy::decision(you.clone()),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::Matching {
                    zone: kir::ZoneExpr::Battlefield,
                    filter,
                },
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
            },
            body: Box::new(kir::Node::Do(Verb::put_counters(
                SetExpr::Pool {
                    pool: Ref::BoundVar { id: chosen.id() },
                },
                kir::CounterKind::PlusOnePlusOne,
                Amount::Fixed { value: count },
            ))),
        },
    })
}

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
    repeated(cx, action, times, once)
}

/// CR 701.53a: "create an Incubator token that enters the battlefield with N
/// +1/+1 counters on it", N read as each is created.
pub(super) fn incubate(
    cx: &mut StepCx<'_>,
    e: &ast::EffectIncubate,
) -> Result<Instruction, Failure> {
    let controller = pilot_player(cx, &e.who)?;
    let amount = pilot_amount(cx, &e.amount)?;
    repeated(cx, "incubate", e.times.as_deref(), |_| {
        kir::Node::Do(Verb::CreateTokens {
            controller: controller.clone(),
            parts: vec![kir::TokenPart {
                count: Amount::fixed(1),
                token: kir::TokenSpec::Recipe(PredefinedToken::Incubator.recipe().clone()),
            }],
            tapped: false,
            attacking: None,
            counters: vec![kir::EntryCounter {
                counter: kir::CounterKind::PlusOnePlusOne,
                amount: amount.clone(),
            }],
        })
    })
}

fn repeated(
    cx: &mut StepCx<'_>,
    action: &str,
    times: Option<&ast::Amount>,
    once: impl Fn(&mut StepCx<'_>) -> kir::Node,
) -> Result<Instruction, Failure> {
    // CR 608.2c: a printed fixed count ("investigate twice", "proliferate
    // twice") performs the action that many times in the printed order, each
    // its own whole performance: a sequence of that many separate lowerings,
    // each choice its own sibling binder scope and each creation its own node
    // address (core `TokenOrigin`). A later performance chooses anew and sees
    // what the earlier ones did; nothing is checked between them, since
    // state-based actions wait until the ability has resolved (CR 704.3).
    let count = match times {
        None => 1,
        Some(ast::Amount::Fixed(n)) if n.value >= 2 => usize::try_from(n.value)
            .map_err(|_| step("keyword-action", &format!("{action}:count")))?,
        Some(ast::Amount::Fixed(_)) => {
            return Err(step("keyword-action", &format!("{action}:count")));
        }
        // CR 608.2c, 608.2h, 107.1b: a computed count ("X times", "that many
        // times") is read once as the action begins; the repeat performs one
        // pass and then N - 1 more, each pass complete before the next, and
        // N <= 0 performs none.
        Some(n) => {
            let n = pilot_amount(cx, n)?;
            let body = once(cx);
            return Ok(Instruction::Kernel {
                source_block: cx.source_block,
                node: kir::Node::Repeat {
                    body: Box::new(kir::Node::Seq(vec![body])),
                    again: kir::Cond::All { conditions: vec![] },
                    more: Some(Amount::Difference {
                        minuend: Box::new(n),
                        subtrahend: Box::new(Amount::fixed(1)),
                    }),
                },
            });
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
                            from: SetExpr::One { object },
                            counter: Some(CounterKind::Time),
                            amount: Some(1.into()),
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
            parts: vec![kir::TokenPart {
                count: Amount::fixed(1),
                token: kir::TokenSpec::Recipe(PredefinedToken::Clue.recipe().clone()),
            }],
            tapped: false,
            attacking: None,
            counters: vec![],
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
                    parts: vec![kir::TokenPart {
                        count: Amount::fixed(1),
                        token: kir::TokenSpec::Copy {
                            original: kir::Ref::BoundVar { id: chosen.id() },
                            exceptions: vec![],
                        },
                    }],
                    tapped: false,
                    attacking: None,
                    counters: vec![],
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
                        players: Some(PlayerExpr::Is {
                            who: Ref::BoundVar { id: players.id() },
                        }),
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

/// The variable each member of a group is bound to, and the group.
type Group<'a> = Option<(BoundId<'a>, SetExpr)>;

/// The one permanent that performs a keyword action, or the variable bound
/// to each member of the group that does.
fn performer<'a>(cx: &mut StepCx<'a>, what: &ast::ObjectRef) -> Result<(Ref, Group<'a>), Failure> {
    let Some(set) = referent::tapped_for(cx, what) else {
        return Ok((pilot_object(cx, what)?, None));
    };
    let member = cx.vars.bind();
    Ok((Ref::BoundVar { id: member.id() }, Some((member, set))))
}

/// CR 701.44d, 701.50c: a group's members act one at a time.
fn each_in_turn(group: Group<'_>, once: kir::Node) -> kir::Node {
    match group {
        None => once,
        Some((member, set)) => kir::Node::ForEach {
            var: member.id(),
            over: kir::Domain::Objects { set },
            body: Box::new(once),
        },
    }
}

/// CR 701.44a–c: reveal in place. With no land (even an empty library)
/// the permanent gets its counter before the optional graveyard move.
pub(super) fn explore(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    times: Option<&ast::Amount>,
) -> Result<Instruction, Failure> {
    use kir::{Cond, Destination, InspectSource, InspectVisibility, Node};
    let (object, group) = performer(cx, what)?;
    let acting = cx.vars.bind();
    let actor = acting.id();
    let viewer = PlayerExpr::Is {
        who: Ref::BoundVar { id: actor },
    };
    let var = cx.vars.bind().id();
    let shown = |filter| SetExpr::Revealed {
        var,
        filter,
        except: None,
    };
    let land = shown(Pred(vec![Atom::Type {
        kind: CardKind::Land,
    }]));
    let other = shown(Pred::default());
    let body = Node::Inspect {
        var,
        viewer: viewer.clone(),
        visibility: InspectVisibility::Public,
        source: InspectSource::LibraryTop {
            player: viewer.clone(),
            count: Amount::fixed(1),
            until: None,
        },
        body: Box::new(Node::If {
            condition: Cond::Exists { set: land.clone() },
            then: Box::new(Node::Do(Verb::Move {
                what: land,
                to: Destination::OwnerHand,
            })),
            otherwise: Some(Box::new(Node::Seq(vec![
                Node::Do(Verb::put_counters(
                    SetExpr::One { object },
                    kir::CounterKind::PlusOnePlusOne,
                    Amount::fixed(1),
                )),
                Node::Optional {
                    chooser: viewer,
                    up_to: false,
                    node: Box::new(Node::Do(Verb::Move {
                        what: other,
                        to: Destination::OwnerGraveyard,
                    })),
                },
            ]))),
        }),
    };
    let once = Node::Perform {
        actor,
        participant: object,
        action: kir::KeywordAction::Explore,
        body: Box::new(body),
    };
    let node = match times {
        None => each_in_turn(group, once),
        Some(_) if group.is_some() => return Err(step("explore", "times")),
        Some(n) => {
            let n = crate::operands::fixed_count(n)
                .filter(|n| *n > 0)
                .ok_or_else(|| step("explore", "times"))?;
            Node::Seq(vec![once; n as usize])
        }
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

/// CR 701.50: count the nonlands actually discarded by this action.
pub(super) fn connive(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    count: Option<&ast::Amount>,
) -> Result<Instruction, Failure> {
    use kir::Node;
    let (object, group) = performer(cx, what)?;
    let acting = cx.vars.bind();
    let actor = acting.id();
    let player = PlayerExpr::Is {
        who: Ref::BoundVar { id: actor },
    };
    let amount = match count {
        None => Amount::fixed(1),
        Some(n) => Amount::fixed(
            crate::operands::fixed_count(n).ok_or_else(|| step("connive", "amount"))? as i64,
        ),
    };
    let body = Node::Seq(vec![
        Node::Do(Verb::Draw {
            player: player.clone(),
            amount: amount.clone(),
        }),
        Node::Do(Verb::Discard {
            player,
            amount: Some(amount.clone()),
            random: false,
            what: None,
        }),
        Node::Do(Verb::put_counters(
            SetExpr::One { object },
            kir::CounterKind::PlusOnePlusOne,
            Amount::Count {
                set: SetExpr::Result {
                    step: 1,
                    filter: Pred(vec![Atom::NotType {
                        kind: CardKind::Land,
                    }]),
                    destination: None,
                },
            },
        )),
    ]);
    let node = if amount == Amount::fixed(0) {
        Node::Seq(vec![])
    } else {
        let once = Node::Perform {
            actor,
            participant: object,
            action: kir::KeywordAction::Connive,
            body: Box::new(body),
        };
        each_in_turn(group, once)
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

/// CR 701.37a-b: the condition is read at resolution. Placement and
/// designation are separate steps, even when no counter can be placed.
pub(super) fn monstrosity(
    cx: &mut StepCx<'_>,
    amount: &ast::Amount,
) -> Result<Instruction, Failure> {
    use kir::{Cond, Node, ObjectDesignation};
    let on = SetExpr::One {
        object: Ref::Source,
    };
    let designation = ObjectDesignation::Monstrous;
    let amount = Amount::Fixed {
        value: fixed_positive_amount(amount)?,
    };
    let already = Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::Designated { designation }]),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: Node::If {
            condition: Cond::Not {
                condition: Box::new(already),
            },
            then: Box::new(Node::Seq(vec![
                Node::Do(Verb::put_counters(
                    on.clone(),
                    kir::CounterKind::PlusOnePlusOne,
                    amount,
                )),
                Node::Do(Verb::DesignateObjects { on, designation }),
            ])),
            otherwise: None,
        },
    })
}
