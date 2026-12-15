//! "Put counters" (CR 122).
use super::*;

/// CR 701.10e: each recipient gets its own current balance again.
pub(super) fn double(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectDoubleCounters,
) -> Result<Instruction, Failure> {
    let on = if is_set(&effect.on) {
        pilot_board_set(cx, &effect.on, None)?
    } else {
        SetExpr::One {
            object: pilot_object(cx, &effect.on)?,
        }
    };
    let counter = match effect.counter.as_ref() {
        ast::EffectDoubleCountersCounter::CounterSpec(kind) => {
            Some(object_counter_kind(&kind.r#type)?)
        }
        ast::EffectDoubleCountersCounter::EachKind => None,
    };
    let amount = Amount::CountersOn {
        object: Ref::Recipient,
        counter: counter.clone(),
    };
    Ok(cx.act(match counter {
        Some(kind) => Verb::put_counters(on, kind, amount),
        None => Verb::AddExistingCounters {
            on,
            players: None,
            amount,
        },
    }))
}

/// CR 122.1, 122.6: a positive fixed number of +1/+1 counters, or a fixed
/// or announced-X number of -1/-1 counters (CR 122.1a), on the exact source,
/// one announced creature or a matching creature set.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    counters: &ast::EffectPutCounters,
) -> Result<Instruction, Failure> {
    let ast::EffectPutCounters {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        counter,
        count,
        on,
        who,
        up_to,
        max_total,
    } = counters;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
        || up_to.is_some()
        || max_total.is_some()
        || who
            .as_deref()
            .is_some_and(|who| !matches!(who, ast::PlayerRef::You(_)))
        || (decided_by.is_some()
            && !(optional.is_some()
                && matches!(decided_by.as_deref(), Some(ast::PlayerRef::You(_)))))
    {
        return Err(step("put-counters", "qualified"));
    }
    let counter = object_counter_kind(&counter.r#type)?;
    let amount = if let Some(filter) = for_each {
        pilot_each_filter(cx, filter, count, None)?
    } else {
        pilot_amount(cx, count)?
    };
    let on = on.as_ref();
    let on = if is_set(on) {
        pilot_board_set(cx, on, None)?
    } else if matches!(on, ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_))
        && crate::references::names_source(on)
        && cx.context != Context::Spell
    {
        kir::SetExpr::source()
    } else if matches!(on, ast::ObjectRef::SelfObject(_)) && crate::references::in_quoted() {
        // CR 201.5a: the card's name inside a quoted ability is its grantor,
        // which takes no counters here.
        return Err(operand("object", "quoted:self"));
    } else if let Some(set) = card_result::linked_capture(cx, crate::references::object(on)) {
        set
    } else if let Some(object) = attached_host(cx, on, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some((set, _)) = card_result::step_result(cx, on)? {
        set
    } else if let Some(set) = card_result::acted_selection(cx, on)? {
        set
    } else if let Some(set) = referent::target_group(cx, on)? {
        set
    } else if let Some(set) = referent::event_members(on)? {
        set
    } else if matches!(on, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        // CR 608.2c: the one permanent the pronoun names.
        match referent::permanent(cx, on)? {
            Ref::Target { slot } => SetExpr::target(slot),
            object => SetExpr::One { object },
        }
    } else {
        // CR 122.1: every kind goes on any permanent the target admits.
        printed_set(cx, on, TargetRequirement::Permanent)?
    };
    Ok(cx.act(Verb::put_counters(on, counter, amount)))
}

/// CR 107.14, 122.1f, 704.5c: a fixed award to you or to each opponent.
pub(super) fn player(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    counter: &ast::CounterSpec,
    count: &ast::Amount,
) -> Result<Instruction, Failure> {
    let player = match who {
        ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents(cx.context),
        _ => return Err(step("get-counters", "player")),
    };
    let counter = match counter.r#type.as_str() {
        "poison" => kir::PlayerCounterKind::Poison,
        "energy" => kir::PlayerCounterKind::Energy,
        _ => return Err(step("get-counters", "counter_kind")),
    };
    Ok(cx.act(Verb::GiveCounters {
        player,
        counter,
        amount: Amount::Fixed {
            value: fixed_positive_amount(count)?,
        },
    }))
}

/// CR 122.1, 609.3: remove a fixed number of counters from an announced
/// permanent, or of any kind from the exact source of an activated or
/// triggered ability that the account names (CR 113.7, 608.2c). Any other
/// recipient is refused.
pub(super) fn remove(
    cx: &mut StepCx<'_>,
    from: &ast::ObjectRef,
    counter: &ast::ObjectFilterCounterConstraintsItemCounter,
    count: &ast::CostRemoveCountersCount,
) -> Result<Instruction, Failure> {
    let reject = || step("remove-counters", "counter_kind_or_amount");
    if matches!(count, ast::CostRemoveCountersCount::All) {
        // CR 122.1, 608.2h: "remove all [kind] counters from" an object or
        // a battlefield set; "any" is every kind.
        let counter = match counter {
            ast::ObjectFilterCounterConstraintsItemCounter::Any => None,
            ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
                Some(object_counter_kind(&spec.r#type).map_err(|_| reject())?)
            }
        };
        let from = if is_set(from) {
            referent::board_set(cx, from)?
        } else if cx.context != Context::Spell && crate::references::names_source(from) {
            SetExpr::One {
                object: kir::Ref::Source,
            }
        } else if let Some(pronoun) = referent::pronoun(cx, from)? {
            pronoun
        } else if matches!(from, ast::ObjectRef::Target(_)) {
            let slot = printed_target(cx, from, TargetRequirement::Permanent)?;
            SetExpr::One {
                object: kir::Ref::Target { slot },
            }
        } else {
            return Err(reject());
        };
        return Ok(cx.act(Verb::RemoveCounters {
            from,
            counter,
            amount: None,
        }));
    }
    let ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter) = counter else {
        return Err(reject());
    };
    let ast::CostRemoveCountersCount::Amount(count) = count else {
        return Err(reject());
    };
    let amount = fixed_positive_amount(count)?;
    let counter = object_counter_kind(&counter.r#type).map_err(|_| reject())?;
    let from = if cx.context != Context::Spell && crate::references::names_source(from) {
        kir::Ref::Source
    } else if matches!(from, ast::ObjectRef::Target(_)) {
        let slot = printed_target(cx, from, TargetRequirement::Permanent)?;
        kir::Ref::Target { slot }
    } else {
        return Err(reject());
    };
    Ok(cx.act(Verb::RemoveCounters {
        from: SetExpr::One { object: from },
        counter: Some(counter),
        amount: Some(amount),
    }))
}

/// CR 122.5: a named kind transfers directly. An unspecified kind is
/// chosen from the first permanent's movable balances as this resolves.
pub(super) fn transfer(
    cx: &mut StepCx<'_>,
    e: &ast::EffectMoveCounters,
) -> Result<Instruction, Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    use kir::{CounterSelection, Node};
    let ast::CostRemoveCountersCount::Amount(count) = &*e.count else {
        return Err(step("move-counters", "count"));
    };
    if e.split.is_some() {
        return divided_transfer(cx, e, count);
    }
    let amount = fixed_positive_amount(count)?;
    let from = if cx.context != Context::Spell && crate::references::names_source(&e.from) {
        Ref::Source
    } else if matches!(&*e.from, ast::ObjectRef::Target(_)) {
        Ref::Target {
            slot: printed_target(cx, &e.from, TargetRequirement::Permanent)?,
        }
    } else {
        return Err(step("move-counters", "from"));
    };
    // CR 608.2c: "that creature" names the one permanent the pronoun
    // names, as a placement's recipient does.
    let to = if matches!(&*e.to, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        referent::permanent(cx, &e.to)?
    } else {
        Ref::Target {
            slot: printed_target(cx, &e.to, TargetRequirement::Permanent)?,
        }
    };
    match &*e.counter {
        Kind::CounterSpec(spec) => Ok(cx.act(Verb::TransferCounters {
            from,
            to: SetExpr::One { object: to },
            amount: Amount::Fixed { value: amount },
            counter: CounterSelection::Named(object_counter_kind(&spec.r#type)?),
        })),
        Kind::Any => {
            let var = cx.vars.bind().id();
            Ok(Instruction::Kernel {
                source_block: cx.source_block,
                node: Node::Choose {
                    var,
                    chooser: kir::ChoiceBy::Decision {
                        player: PlayerExpr::you(cx.context),
                    },
                    domain: kir::ChoiceDomain::Value {
                        kind: kir::ValueDomain::CounterKind,
                    },
                    body: Box::new(Node::Do(Verb::TransferCounters {
                        from,
                        to: SetExpr::One { object: to },
                        amount: Amount::Fixed { value: amount },
                        counter: CounterSelection::Chosen { var },
                    })),
                },
            })
        }
    }
}

/// CR 608.2d: "any number" with no printed maximum.
fn any_number(count: &ast::Amount) -> bool {
    matches!(count, ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none())
}

/// CR 608.2d: the controller divides `total` among any number of `among`
/// as the instruction resolves; `body` places each chosen member's share,
/// read as `Amount::Share` of the division's variable.
fn division(
    cx: &mut StepCx<'_>,
    among: SetExpr,
    total: Amount,
    up_to: bool,
    body: impl FnOnce(SetExpr, u32) -> Verb,
) -> Instruction {
    let var = cx.vars.bind().id();
    Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::Decision {
                player: PlayerExpr::you(cx.context),
            },
            domain: kir::ChoiceDomain::Division {
                among,
                total,
                up_to,
            },
            body: Box::new(kir::Node::Do(body(
                SetExpr::Pool {
                    pool: Ref::BoundVar { id: var },
                },
                var,
            ))),
        },
    }
}

/// CR 608.2d: "distribute N [kind] counters among any number of [filter]",
/// divided as it resolves. The announced, targeted form is a target group.
pub(super) fn distribute(
    cx: &mut StepCx<'_>,
    d: &ast::EffectDistributeCounters,
) -> Result<Instruction, Failure> {
    let ast::ObjectRef::Filter(among) = &*d.among else {
        return Err(step("distribute-counters", "among"));
    };
    if !crate::rules::plain_distribution(d)
        || !any_number(&among.count)
        || among.up_to.is_some()
        || among.group_constraints.is_some()
        || among.random.is_some()
    {
        return Err(step("distribute-counters", "qualified"));
    }
    let counter = object_counter_kind(&d.counter.r#type)?;
    let total = pilot_amount(cx, &d.count)?;
    let among = SetExpr::battlefield(pilot_filter_relative(cx, &among.filter, None)?);
    Ok(division(cx, among, total, false, |on, var| {
        Verb::put_counters(on, counter, Amount::Share { var })
    }))
}

/// CR 122.5, 608.2d: "move any number of [kind] counters from this onto
/// [each filter], divided as you choose": the source's count of the kind
/// bounds the total, which the controller names and then divides.
fn divided_transfer(
    cx: &mut StepCx<'_>,
    e: &ast::EffectMoveCounters,
    count: &ast::Amount,
) -> Result<Instruction, Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    let (Kind::CounterSpec(spec), ast::ObjectRef::Each(to)) = (&*e.counter, &*e.to) else {
        return Err(step("move-counters", "split"));
    };
    if !any_number(count)
        || cx.context == Context::Spell
        || !crate::references::names_source(&e.from)
    {
        return Err(step("move-counters", "split"));
    }
    let counter = object_counter_kind(&spec.r#type)?;
    let total = Amount::CountersOn {
        object: Ref::Source,
        counter: Some(counter.clone()),
    };
    let among = SetExpr::battlefield(pilot_filter_relative(cx, &to.filter, None)?);
    Ok(division(cx, among, total, true, |to, var| {
        Verb::TransferCounters {
            from: Ref::Source,
            to,
            counter: kir::CounterSelection::Named(counter),
            amount: Amount::Share { var },
        }
    }))
}
