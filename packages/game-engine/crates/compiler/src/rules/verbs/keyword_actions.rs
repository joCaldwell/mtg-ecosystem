//! Resolving keyword actions (CR 701.14, 701.16, 701.34, 701.36).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::vars::BoundId;

/// CR 701.41a: support defines its targets at announcement.
pub(super) fn support(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Instruction, Failure> {
    let count = crate::operands::fixed_count(amount).ok_or_else(|| step("support", "amount"))?;
    let mut filter = Pred::creatures();
    if cx.context != Context::Spell && !cx.spell_source {
        filter.0.push(Atom::IsNot {
            object: Ref::Source,
        });
    }
    let slot = crate::operands::bind_target(
        cx.program,
        cx.slots,
        "support",
        vec![kir::TargetKind::permanent(filter)],
    )?;
    let target = &mut cx.program.targets[slot as usize];
    target.number = TargetNumber::up_to(count);
    let on = targets::announced_set(cx, slot);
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
    let count = cx.number(amount)?;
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
        base: false,
    });
    let set = SetExpr::Matching {
        zone: kir::ZoneExpr::Battlefield,
        filter,
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: chosen_one(cx, you, set, |on| {
            kir::Node::Do(Verb::put_counters(
                on,
                kir::CounterKind::PlusOnePlusOne,
                count,
            ))
        }),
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
    repeated(cx, action, times, None, once)
}

/// CR 701.16a, 701.34a, 701.36a: each printed performance, "for each" of what
/// it names. Another player only investigates.
pub(super) fn action(
    cx: &mut StepCx<'_>,
    e: &ast::EffectVariant52,
) -> Result<Instruction, Failure> {
    let name = e.action.as_str();
    let player = match &*e.who {
        who if e.action == ast::EffectVariant52Action::Investigate => cx.doer(who)?,
        ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
        _ => return Err(step("keyword-action", &format!("{name}:actor"))),
    };
    let (times, each) = (e.times.as_deref(), e.for_each.as_deref());
    repeated(cx, name, times, each, |cx| {
        once(cx, e.action, player.clone())
    })
}

/// CR 701.53a: "create an Incubator token that enters the battlefield with N
/// +1/+1 counters on it", N read as each is created.
pub(super) fn incubate(
    cx: &mut StepCx<'_>,
    e: &ast::EffectIncubate,
) -> Result<Instruction, Failure> {
    let controller = cx.doer(&e.who)?;
    let amount = cx.number(&e.amount)?;
    repeated(cx, "incubate", e.times.as_deref(), None, |_| {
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
                only: None,
            }],
            attached: None,
        })
    })
}

fn repeated(
    cx: &mut StepCx<'_>,
    action: &str,
    times: Option<&ast::Amount>,
    each: Option<&ast::ObjectFilter>,
    once: impl Fn(&mut StepCx<'_>) -> kir::Node,
) -> Result<Instruction, Failure> {
    // CR 608.2c: a printed fixed count ("investigate twice", "proliferate
    // twice") performs the action that many times in the printed order, each
    // its own whole performance: a sequence of that many separate lowerings,
    // each choice its own sibling binder scope and each creation its own node
    // address (core `TokenOrigin`). A later performance chooses anew and sees
    // what the earlier ones did; nothing is checked between them, since
    // state-based actions wait until the ability has resolved (CR 704.3).
    let computed = match (times, each) {
        (None, None) | (Some(ast::Amount::Fixed(_)), None) => None,
        (Some(n), None) => Some(cx.number(n)?),
        (n, Some(each)) => {
            let one = ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 }));
            Some(super::tokens::amount(cx, n.unwrap_or(&one), Some(each))?)
        }
    };
    // CR 608.2c, 608.2h, 107.1b: a computed count ("X times", "that many
    // times") is read once as the action begins; the repeat performs one
    // pass and then N - 1 more, each pass complete before the next, and
    // N <= 0 performs none.
    if let Some(n) = computed {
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
    let count = match times {
        Some(ast::Amount::Fixed(n)) if n.value >= 2 => usize::try_from(n.value)
            .map_err(|_| step("keyword-action", &format!("{action}:count")))?,
        Some(_) => return Err(step("keyword-action", &format!("{action}:count"))),
        None => 1,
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
            together: None,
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
                    may_be_impossible: false,
                    options: vec![
                        Node::Do(Verb::put_counters(
                            SetExpr::One { object },
                            CounterKind::Time,
                            Amount::fixed(1),
                        )),
                        Node::Do(Verb::RemoveCounters {
                            from: SetExpr::One { object },
                            counter: kir::CounterPick::Named(CounterKind::Time),
                            amount: Some(Amount::fixed(1)),
                        }),
                    ],
                },
                body: Box::new(Node::Seq(vec![])),
                keep: None,
            }),
        }),
        keep: None,
    }
}

/// One performance of a keyword action.
fn once(cx: &mut StepCx<'_>, action: ast::EffectVariant52Action, player: PlayerExpr) -> kir::Node {
    use ast::EffectVariant52Action as Action;
    match action {
        Action::Investigate => one_token(player, PredefinedToken::Clue.recipe().clone()),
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
                    together: None,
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
                    attached: None,
                })),
                keep: None,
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
                    together: None,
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
                        on: Some(SetExpr::Pool {
                            pool: Ref::BoundVar { id: objects.id() },
                        }),
                        players: Some(PlayerExpr::Is {
                            who: Ref::BoundVar { id: players.id() },
                        }),
                        number: kir::OfEachKind::Fixed { count: 1.into() },
                        proliferate: true,
                    })),
                    keep: None,
                }),
                keep: None,
            }
        }
    }
}

pub(super) fn fight(
    cx: &mut StepCx<'_>,
    a: &ast::ObjectRef,
    b: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let first = fighter(cx, a)?;
    let second = fighter(cx, b)?;
    Ok(cx.act(Verb::Fight { first, second }))
}

/// CR 701.14a, 701.14d: "those creatures fight each other": two targets, or
/// the two of one group.
pub(super) fn fight_each_other(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let set = match what {
        ast::ObjectRef::Target(_) => printed_set(cx, what, TargetRequirement::Permanent)?,
        _ => named::name(cx, what, named::Want::Act)?
            .ok_or_else(|| step("fight-each-other", "participants"))?
            .set(),
    };
    let one = |slot: u32, member| Ref::Target { slot, member };
    let number = |slot: u32| &cx.program.targets[slot as usize].number;
    let fighters = match &set {
        SetExpr::Targets { slots } => match *slots.as_slice() {
            [slot] if number(slot).fixed() == Some((2, 2)) => {
                Some((one(slot, Some(0)), one(slot, Some(1))))
            }
            [first, second] if number(first).is_one() && number(second).is_one() => {
                Some((one(first, None), one(second, None)))
            }
            _ => None,
        },
        _ => None,
    };
    let (first, second) = fighters.ok_or_else(|| step("fight-each-other", "participants"))?;
    Ok(cx.act(Verb::Fight { first, second }))
}

/// CR 701.14b: a fighter that is not a creature on the battlefield at
/// resolution deals and is dealt no damage; the runtime checks both.
fn fighter(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
    match object {
        ast::ObjectRef::Target(_) => Ok(kir::Ref::Target {
            slot: printed_target(cx, object, TargetRequirement::Permanent)?,
            member: None,
        }),
        // CR 608.2c: a creature named earlier.
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, object),
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
            if crate::references::names_source(object) && cx.context != Context::Spell =>
        {
            Ok(kir::Ref::Source)
        }
        _ => super::filters::attached_host(cx, object, TargetRequirement::Permanent)?
            .ok_or_else(|| step("fight", "participant")),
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

/// CR 701.44a: each named permanent explores, a group one at a time.
pub(super) fn explore(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    times: Option<&ast::Amount>,
) -> Result<Instruction, Failure> {
    use kir::Node;
    let (object, group) = performer(cx, what)?;
    let acting = cx.vars.bind();
    let actor = acting.id();
    let once = Node::explore(actor, cx.vars.bind().id(), object);
    if times.is_some() {
        if group.is_some() {
            return Err(step("explore", "times"));
        }
        return repeated(cx, "explore", times, None, |_| once.clone());
    }
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: each_in_turn(group, once),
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
        Some(n) => cx.number(n)?,
    };
    let discarded = cx.free_name();
    let body = Node::Seq(vec![
        Node::Do(Verb::Draw {
            player: player.clone(),
            amount: amount.clone(),
        }),
        Node::Do(Verb::Discard {
            player,
            amount: Some(amount.clone()),
            up_to: false,
            random: false,
            what: None,
        })
        .keep(discarded),
        Node::Do(Verb::put_counters(
            SetExpr::One { object },
            kir::CounterKind::PlusOnePlusOne,
            Amount::Count {
                set: SetExpr::Past {
                    of: kir::Past::Step { id: discarded },
                    reached: None,
                    filter: Pred(vec![Atom::isnt(Atom::Type {
                        kind: CardKind::Land,
                    })]),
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
            action: kir::EventAct::Connives,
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
    use kir::{Cond, MarkName, Node};
    let on = SetExpr::One {
        object: Ref::Source,
    };
    let amount = match amount {
        ast::Amount::X(_) => cx.bound_x()?.unwrap_or_else(Amount::announced_x),
        fixed => Amount::Fixed {
            value: fixed_positive_amount(fixed)?,
        },
    };
    let already = Cond::Satisfies {
        object: Ref::Source,
        filter: Pred(vec![Atom::Marked {
            name: MarkName::Monstrous,
            is: None,
        }]),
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
                Node::Do(Verb::give_mark(on, MarkName::Monstrous)),
            ])),
            otherwise: None,
        },
    })
}

/// CR 709.5f-g: unlock a locked half of a Room, or, where `lock` says so,
/// lock an unlocked one. The player chooses which as it resolves.
pub(super) fn turn_door(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    lock: bool,
) -> Result<Instruction, Failure> {
    use kir::{ChoiceBy, ChoiceDomain, MarkChange, MarkIs, MarkName, Node, SplitHalf};
    const HALVES: [SplitHalf; 2] = [SplitHalf::Left, SplitHalf::Right];
    let you = PlayerExpr::you(cx.context);
    let halves = |on: &SetExpr| {
        let change = |change| {
            Node::Do(Verb::Mark {
                on: kir::MarkHolder::Objects(on.clone()),
                name: MarkName::Unlocked,
                change,
            })
        };
        let locks = HALVES.iter().filter(|_| lock).copied();
        (HALVES.map(MarkChange::Unlock).into_iter())
            .chain(locks.map(MarkChange::Lock))
            .map(change)
            .collect()
    };
    let node = match what {
        ast::ObjectRef::Filter(room) if !lock => {
            let mut set = cx.set(&room.filter, None)?;
            let SetExpr::Matching { filter, .. } = &mut set else {
                return Err(operand("object", "unlock-door"));
            };
            let locked = |half| {
                Pred(vec![Atom::isnt(Atom::Marked {
                    name: MarkName::Unlocked,
                    is: Some(MarkIs::Half(half)),
                })])
            };
            filter.0.push(Atom::AnyOf {
                alternatives: HALVES.map(locked).to_vec(),
            });
            let chosen = cx.vars.bind();
            let var = chosen.id();
            let on = SetExpr::Pool {
                pool: Ref::BoundVar { id: var },
            };
            Node::Choose {
                var,
                chooser: ChoiceBy::decision(you.clone()),
                domain: ChoiceDomain::Objects {
                    set,
                    minimum: Amount::fixed(1),
                    maximum: Amount::fixed(1),
                    together: None,
                },
                body: Box::new(super::choices::either(cx, you, halves(&on))),
                keep: None,
            }
        }
        _ => {
            let on = super::named::acts_on(cx, what, TargetRequirement::Permanent)?;
            super::choices::either(cx, you, halves(&on))
        }
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

/// CR 701.71a: the token is created only where its player has none, and a
/// token is then chosen among all they have.
pub(super) fn empower(
    cx: &mut StepCx<'_>,
    e: &ast::EffectEmpowerJace,
) -> Result<Instruction, Failure> {
    let player = cx.doer(&e.who)?;
    let count = cx.number(&e.amount)?;
    let token = PredefinedToken::Jace.recipe();
    let mut filter = vec![Atom::Type { kind: token.kind }];
    filter.extend(token.subtypes.iter().map(|subtype| Atom::Subtype {
        subtype: subtype.clone(),
    }));
    filter.extend([
        Atom::Token,
        Atom::ControlledBy {
            player: player.clone(),
        },
    ]);
    let theirs = SetExpr::Matching {
        zone: kir::ZoneExpr::Battlefield,
        filter: Pred(filter),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Seq(vec![
            made_unless_any(player.clone(), theirs.clone(), token.clone()),
            chosen_one(cx, player, theirs, |on| {
                kir::Node::Do(Verb::put_counters(on, kir::CounterKind::Loyalty, count))
            }),
        ]),
    })
}

/// "If you don't control one, create one."
pub(super) fn made_unless_any(player: PlayerExpr, any: SetExpr, token: TokenRecipe) -> kir::Node {
    kir::Node::If {
        condition: kir::Cond::Not {
            condition: Box::new(kir::Cond::Exists { set: any }),
        },
        then: Box::new(one_token(player, token)),
        otherwise: None,
    }
}

/// CR 608.2d: `player` chooses one object of `set`, for `then` to act on.
pub(super) fn chosen_one(
    cx: &mut StepCx<'_>,
    player: PlayerExpr,
    set: SetExpr,
    then: impl FnOnce(SetExpr) -> kir::Node,
) -> kir::Node {
    let chosen = cx.vars.bind();
    kir::Node::Choose {
        var: chosen.id(),
        chooser: kir::ChoiceBy::decision(player),
        domain: kir::ChoiceDomain::Objects {
            set,
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
            together: None,
        },
        body: Box::new(then(SetExpr::Pool {
            pool: Ref::BoundVar { id: chosen.id() },
        })),
        keep: None,
    }
}

fn one_token(controller: PlayerExpr, token: TokenRecipe) -> kir::Node {
    kir::Node::Do(Verb::CreateTokens {
        controller,
        parts: vec![kir::TokenPart {
            count: Amount::fixed(1),
            token: kir::TokenSpec::Recipe(token),
        }],
        tapped: false,
        attacking: None,
        counters: vec![],
        attached: None,
    })
}

/// CR 701.46a: the counters are looked for as the ability resolves.
pub(super) fn adapt(cx: &mut StepCx<'_>, amount: &ast::Amount) -> Result<Instruction, Failure> {
    let has_none = kir::Cond::Compare {
        left: Amount::counters_on(Ref::Source, kir::CounterKind::PlusOnePlusOne),
        cmp: Cmp::AtMost,
        right: Amount::fixed(0),
    };
    let put = Verb::put_counters(
        SetExpr::source(),
        kir::CounterKind::PlusOnePlusOne,
        Amount::Fixed {
            value: fixed_positive_amount(amount)?,
        },
    );
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::If {
            condition: has_none,
            then: Box::new(kir::Node::Do(put)),
            otherwise: None,
        },
    })
}

/// CR 701.63a-b: the ability's own permanent. Its controller puts N +1/+1
/// counters on it, or else creates an N/N Spirit, also when it is gone.
pub(super) fn endure(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    amount: &ast::Amount,
) -> Result<Instruction, Failure> {
    let object = pilot_object(cx, what)?;
    if object != Ref::Source && !(cx.event_is_source && matches!(object, Ref::EventObject { .. })) {
        return Err(step("endure", "what"));
    }
    let count = crate::operands::fixed_count(amount).ok_or_else(|| step("endure", "amount"))?;
    let node = if count == 0 {
        kir::Node::Seq(vec![])
    } else {
        let you = PlayerExpr::you(cx.context);
        let counters = kir::Node::Do(Verb::put_counters(
            SetExpr::One { object },
            kir::CounterKind::PlusOnePlusOne,
            Amount::fixed(i64::from(count)),
        ));
        let spirit = TokenRecipe::creature(
            vec![Color::W],
            vec!["Spirit".into()],
            i64::from(count).into(),
            i64::from(count).into(),
        );
        let token = one_token(you.clone(), spirit);
        compose::control::optional_or(cx.free_name(), you, counters, token)?
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

/// CR 701.68a, 101.4: each named player chooses a creature they control and
/// puts N -1/-1 counters on it.
pub(super) fn blight(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    amount: &ast::Amount,
) -> Result<Instruction, Failure> {
    let players = cx.doer(who)?;
    let amount = cx.number(amount)?;
    let member = cx.vars.bind();
    let chosen = cx.vars.bind();
    let (chooser, player) = if players.is_group() {
        let player = PlayerExpr::Is {
            who: Ref::BoundVar { id: member.id() },
        };
        let each = kir::ChoiceBy::each(member.id(), players);
        (each, player)
    } else {
        (kir::ChoiceBy::decision(players.clone()), players)
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var: chosen.id(),
            chooser,
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::battlefield(Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::ControlledBy { player },
                ])),
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
                together: None,
            },
            body: Box::new(kir::Node::Do(Verb::put_counters(
                SetExpr::Pool {
                    pool: Ref::BoundVar { id: chosen.id() },
                },
                kir::CounterKind::MinusOneMinusOne,
                amount,
            ))),
            keep: None,
        },
    })
}

/// CR 701.70a: a Soldier only for a nonland card actually discarded.
pub(super) fn recruit(cx: &mut StepCx<'_>) -> kir::Node {
    let you = PlayerExpr::you(cx.context);
    let discarded = cx.free_name();
    let soldier = TokenRecipe::creature(
        vec![Color::W],
        vec!["Human".into(), "Soldier".into()],
        1.into(),
        1.into(),
    );
    kir::Node::Seq(vec![
        kir::Node::Do(Verb::Draw {
            player: you.clone(),
            amount: Amount::fixed(1),
        }),
        kir::Node::Do(Verb::Discard {
            player: you.clone(),
            amount: Some(Amount::fixed(1)),
            up_to: false,
            random: false,
            what: None,
        })
        .keep(discarded),
        kir::Node::If {
            condition: kir::Cond::Exists {
                set: SetExpr::Past {
                    of: kir::Past::Step { id: discarded },
                    reached: None,
                    filter: Pred(vec![Atom::isnt(Atom::Type {
                        kind: CardKind::Land,
                    })]),
                },
            },
            then: Box::new(one_token(you, soldier)),
            otherwise: None,
        },
    ])
}

/// CR 701.65a: exile them; each card's owner may cast it for {2} while it
/// stays exiled.
pub(super) fn airbend(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    let Instruction::Kernel { node, source_block } = exile::exile_object(cx, what, None)?;
    if !matches!(node.verb(), Some(Verb::Move { .. })) {
        return Err(step("airbend", "what"));
    }
    let exiled = cx.free_name();
    let cards = SetExpr::Past {
        of: kir::Past::Step { id: exiled },
        reached: Some(kir::ZoneExpr::Exile),
        filter: Pred::default(),
    };
    let you = PlayerExpr::you(cx.context);
    let cast = Verb::Permit {
        permit: kir::Permit {
            who: kir::PermitHolder::Owner,
            price: Some(kir::PlayPrice::instead(ManaCost::new(2, vec![]))),
            ..kir::Permit::new(cards, you, kir::PlayAction::Cast)
        },
        until: kir::Until::Indefinite,
    };
    Ok(Instruction::Kernel {
        node: kir::Node::Seq(vec![node.keep(exiled), kir::Node::Do(cast)]),
        source_block,
    })
}

/// CR 701.66a: "target land you control becomes a 0/0 land creature with
/// haste in addition to its other types. Put N +1/+1 counters on it. When
/// that land dies or is put into exile, return it to the battlefield tapped
/// under your control."
pub(super) fn earthbend(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    amount: &ast::Amount,
) -> Result<Instruction, Failure> {
    use kir::{Change, EventPattern, Node};
    let slot = printed_target(cx, what, TargetRequirement::Permanent)?;
    let land = || SetExpr::One {
        object: Ref::Target { slot, member: None },
    };
    let amount = cx.number(amount)?;
    let zero = || Some(Amount::fixed(0));
    let becomes = Verb::Continuous(kir::Lasting {
        hold: kir::Fixed {
            what: land(),
            until: kir::Until::Indefinite,
        },
        changes: vec![
            Change::AddTypes {
                kinds: vec![CardKind::Land, CardKind::Creature],
            },
            Change::AddKeywords {
                keywords: vec![KeywordAbility::Haste.into()],
            },
            Change::SetPowerToughness {
                power: zero(),
                toughness: zero(),
            },
        ],
    });
    let it = || {
        Pred(vec![Atom::Is {
            object: Ref::kept(0, kir::StepRole::Objects),
        }])
    };
    let gone = EventPattern::AnyOf {
        first: Box::new(kir::EventAct::Dies.of(it()).into()),
        second: Box::new((kir::EventAct::Leaves.of(it()).to(kir::HistoryZone::Exile)).into()),
    };
    let back = Verb::Move {
        what: SetExpr::One {
            object: Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor,
            },
        },
        to: kir::Destination::Battlefield {
            controller: PlayerExpr::you(Context::Triggered),
            tapped: true,
            counters: vec![],
            attacking: None,
            face: Default::default(),
            attached: None,
            changes: vec![],
        },
    };
    let returns =
        SpellProgram::instructions(SpellTiming::Instant).with_instructions([Instruction::Kernel {
            source_block: cx.source_block,
            node: Node::Do(back),
        }]);
    let watch = Node::Delayed {
        ability: Box::new(TriggeredAbility::created(gone, returns)),
        waits: kir::Waits::next(),
        take: vec![kir::Take {
            id: 0,
            from: kir::Past::Target { slot, member: None },
            is: Pred::default(),
        }],
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: Node::Seq(vec![
            Node::Do(becomes),
            Node::Do(Verb::put_counters(
                land(),
                kir::CounterKind::PlusOnePlusOne,
                amount,
            )),
            watch,
        ]),
    })
}
