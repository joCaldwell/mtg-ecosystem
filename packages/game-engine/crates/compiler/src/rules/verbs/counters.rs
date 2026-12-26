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
    Ok(cx.act(match counter {
        Some(kind) => {
            let own = Amount::counters_on(Ref::Recipient, kind.clone());
            Verb::put_counters(on, kind, own)
        }
        None => Verb::AddExistingCounters {
            on: Some(on),
            players: None,
            number: kir::OfEachKind::AsHeld,
            proliferate: false,
        },
    }))
}

/// CR 122.8: "put its counters on [permanent]", "put those counters on
/// [permanent]": as many of each kind as the object last had.
pub(super) fn put_of(
    cx: &mut StepCx<'_>,
    e: &ast::EffectPutCountersOf,
) -> Result<Instruction, Failure> {
    use ast::EffectPutCountersOfCounters as Of;
    let held = match e.counters.as_ref() {
        Of::Variant0(its) => referent::resolve(cx, &its.of)?,
        // The ones the trigger's event says the object had.
        Of::ThoseCounters(_) if cx.program.instructions.is_empty() => {
            match kir::EventObjectRole::ALL
                .into_iter()
                .find(|role| role.departed() && cx.event.supplies_object(*role))
            {
                Some(role) => Ref::EventObject { role },
                None => return Err(step("put-counters-of", "those_counters")),
            }
        }
        Of::ThoseCounters(_) => return Err(step("put-counters-of", "those_counters")),
        Of::SameNumberAndKind(_) => return Err(step("put-counters-of", "event_counters")),
        Of::Select(_) => return Err(step("put-counters-of", "chosen_kind")),
    };
    let on = named::acts_on(cx, &e.on, TargetRequirement::Permanent)?;
    Ok(cx.act(Verb::AddExistingCounters {
        on: Some(on),
        players: None,
        number: kir::OfEachKind::HeldBy { object: held },
        proliferate: false,
    }))
}

/// What each member of a printed group chooses to put counters on.
pub(crate) fn member_placement(put: &ast::EffectPutCounters) -> Option<&ast::ObjectRefFilter> {
    let ast::ObjectRef::Filter(selection) = put.on.as_ref() else {
        return None;
    };
    matches!(
        put.who.as_deref(),
        Some(ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_))
    )
    .then_some(selection)
}

/// The counters one instruction puts on each object it names.
pub(super) type Placed = (kir::CounterKind, Amount);

/// CR 101.4, 122.6, 608.2d: "each player [may] put [counters] on a creature
/// they control": each player in APNAP order chooses among their own
/// permanents, then each puts the counters on what they chose; the steps
/// after it can name those objects and the rest. `None` for every other
/// placement, which is [`lower`]'s.
pub(super) fn member_choice(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    put: &ast::EffectPutCounters,
) -> Result<
    Option<(
        kir::ChoiceBy,
        kir::ChoiceDomain,
        crate::operands::ChosenObjects,
        Placed,
    )>,
    Failure,
> {
    let ast::EffectPutCounters {
        optional,
        decided_by,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        counter,
        count,
        on: _,
        who: Some(who),
        up_to: None,
        max_total: None,
    } = put
    else {
        return Ok(None);
    };
    let Some(selection) = member_placement(put) else {
        return Ok(None);
    };
    // CR 608.2d: "may" is each player's own; declining is choosing none.
    let may = match (optional, decided_by) {
        (None, None) => false,
        (Some(_), Some(decider)) if decider == who => true,
        _ => return Err(step("put-counters", "qualified")),
    };
    let one = matches!(selection.count.as_ref(), ast::Amount::Fixed(count) if count.value == 1);
    if selection.group_constraints.is_some() || selection.random.is_some() || (may && !one) {
        return Err(step("put-counters", "qualified"));
    }
    let counter = object_counter_kind(&counter.r#type)?;
    let amount = cx.number(count)?;
    let players = cx.doer(who)?;
    let path =
        crate::references::player_path(who).ok_or_else(|| step("put-counters", "qualified"))?;
    let member = cx.vars.bind_named(&path);
    let subject = PlayerExpr::Is {
        who: Ref::BoundVar { id: member.id() },
    };
    let (set, rest) = choose_object::member_pool(cx, &selection.filter, who, &players, &subject)?;
    let up_to = may || selection.up_to == Some(true);
    let domain = choose_object::selected(cx, set, Some((&selection.count, up_to)), None)?;
    Ok(Some((
        kir::ChoiceBy::each(member.hold(), players.clone()),
        domain,
        crate::operands::ChosenObjects {
            rest: rest.map(SetExpr::battlefield),
            pile: false,
            single: false,
            whose: (players != PlayerExpr::EachPlayer).then_some(players),
            step: crate::references::step_path(s),
            placed: None,
        },
        (counter, amount),
    )))
}

/// CR 122.1, 122.6: a positive fixed number of +1/+1 counters, or a fixed
/// or announced-X number of -1/-1 counters (CR 122.1a), on the exact source,
/// one announced creature or a matching creature set.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    counters: &ast::EffectPutCounters,
) -> Result<Instruction, Failure> {
    let ast::EffectPutCounters {
        optional: _,
        decided_by: _,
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
    {
        return Err(step("put-counters", "qualified"));
    }
    let counter = object_counter_kind(&counter.r#type)?;
    let recipient = |cx: &mut StepCx<'_>| {
        if let Some(set) = referent::tapped_for(cx, on) {
            Ok(set)
        } else if is_set(on) {
            pilot_board_set(cx, on, None)
        } else if matches!(**on, ast::ObjectRef::SelfObject(_)) && crate::references::in_quoted() {
            // CR 201.5a: the card's name inside a quoted ability is its
            // grantor, which takes no counters here.
            Err(operand("object", "quoted:self"))
        } else {
            // CR 122.1: every kind goes on any permanent.
            named::acts_on(cx, on, TargetRequirement::Permanent)
        }
    };
    let (on, amount) = cx.then_number(recipient, |cx| match for_each {
        Some(filter) => pilot_each_filter(cx, filter, count, None),
        None => cx.number(count),
    })?;
    Ok(cx.act(Verb::put_counters(on, counter, amount)))
}

/// CR 107.14, 122.1f, 608.2f/h: one award to the denoted players.
pub(super) fn player(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectGetCounters,
) -> Result<Instruction, Failure> {
    let counter = kir::PlayerCounterKind::named(&effect.counter.r#type)
        .ok_or_else(|| step("get-counters", "counter_kind"))?;
    let player = cx.doer(&effect.who)?;
    let amount = match &effect.for_each {
        Some(filter) => pilot_each_filter(cx, filter, &effect.count, Some(&player))?,
        None => cx.number_of(&effect.count, Some(&player))?,
    };
    Ok(cx.act(Verb::GiveCounters {
        player,
        counter,
        amount,
    }))
}

/// CR 122.1, 609.3: remove counters of a kind, or of whatever kinds, from
/// each object named. A total across kinds is divided as it resolves (CR
/// 608.2d): one counter by naming its kind.
pub(super) fn remove(
    cx: &mut StepCx<'_>,
    e: &ast::EffectRemoveCounters,
) -> Result<Instruction, Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    use kir::{CounterPick, Divided};
    let up_to = e.up_to.is_some();
    let from = named::acts_on(cx, &e.from, TargetRequirement::Permanent)?;
    let kind = match &*e.counter {
        Kind::Any => None,
        Kind::CounterSpec(spec) => Some(object_counter_kind(&spec.r#type)?),
    };
    let ast::CostRemoveCountersCount::Amount(count) = &*e.count else {
        if e.for_each.is_some() {
            return Err(step("remove-counters", "forEach"));
        }
        return Ok(cx.act(Verb::RemoveCounters {
            from,
            counter: kind.map_or(CounterPick::Each, CounterPick::Named),
            amount: None,
        }));
    };
    let amount = match &e.for_each {
        Some(filter) => pilot_each_filter(cx, filter, count, None)?,
        None => cx.number(count)?,
    };
    if let (Some(kind), false) = (&kind, up_to) {
        return Ok(cx.act(Verb::RemoveCounters {
            from,
            counter: CounterPick::Named(kind.clone()),
            amount: Some(amount),
        }));
    }
    let SetExpr::One { object } = from else {
        return Err(step("remove-counters", "several_kinds"));
    };
    if amount == Amount::fixed(1) && !up_to {
        let var = cx.vars.bind().id();
        return Ok(Instruction::Kernel {
            source_block: cx.source_block,
            node: kind_chosen(cx, var, object, |of| Verb::RemoveCounters {
                from,
                counter: CounterPick::Chosen { of },
                amount: Some(amount),
            }),
        });
    }
    let kinds = Divided::Kinds {
        of: object,
        only: kind,
    };
    Ok(division(cx, kinds, amount, up_to, |_, var| {
        Verb::RemoveCounters {
            from,
            counter: CounterPick::Each,
            amount: Some(Amount::Share { var }),
        }
    }))
}

/// CR 608.2d: `verb` with one kind of counter named as it is performed.
fn kind_chosen(cx: &StepCx<'_>, var: u32, on: Ref, verb: impl FnOnce(Ref) -> Verb) -> kir::Node {
    kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
        domain: kir::ChoiceDomain::Value {
            kind: kir::ValueDomain::CounterKind { on },
        },
        body: Box::new(kir::Node::Do(verb(Ref::answer(var)))),
        keep: None,
    }
}

/// CR 122.5: a named kind transfers directly. An unspecified kind is
/// chosen from the first permanent's movable balances as this resolves.
pub(super) fn transfer(
    cx: &mut StepCx<'_>,
    e: &ast::EffectMoveCounters,
) -> Result<Instruction, Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    use kir::CounterPick;
    let ast::CostRemoveCountersCount::Amount(count) = &*e.count else {
        return Err(step("move-counters", "count"));
    };
    if e.split.is_some() {
        return divided_transfer(cx, e, count);
    }
    let amount = fixed_positive_amount(count)?;
    // CR 122.5, 608.2c: each side is one permanent, however it is named.
    let mut one = |object: &ast::ObjectRef, side| match named::acts_on(
        cx,
        object,
        TargetRequirement::Permanent,
    )? {
        SetExpr::One { object } => Ok(object),
        _ => Err(step("move-counters", side)),
    };
    let from = one(&e.from, "from")?;
    let to = one(&e.to, "to")?;
    match &*e.counter {
        Kind::CounterSpec(spec) => Ok(cx.act(Verb::TransferCounters {
            from,
            to: SetExpr::One { object: to },
            amount: Amount::Fixed { value: amount },
            counter: CounterPick::Named(object_counter_kind(&spec.r#type)?),
        })),
        Kind::Any => {
            let var = cx.vars.bind().id();
            Ok(Instruction::Kernel {
                source_block: cx.source_block,
                node: kind_chosen(cx, var, from, |of| Verb::TransferCounters {
                    from,
                    to: SetExpr::One { object: to },
                    amount: Amount::Fixed { value: amount },
                    counter: CounterPick::Chosen { of },
                }),
            })
        }
    }
}

/// CR 608.2d: "any number" with no printed maximum.
pub(super) fn any_number(count: &ast::Amount) -> bool {
    matches!(count, ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none())
}

/// CR 608.2d: the controller divides `total` among any number of `among`
/// as the instruction resolves; `body` places each chosen member's share,
/// read as `Amount::Share` of the division's variable.
fn division(
    cx: &mut StepCx<'_>,
    among: kir::Divided,
    total: Amount,
    up_to: bool,
    body: impl FnOnce(SetExpr, u32) -> Verb,
) -> Instruction {
    let var = cx.vars.bind().id();
    Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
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
            keep: None,
        },
    }
}

/// CR 608.2d: "distribute N [kind] counters among any number of [filter]",
/// divided as it resolves. The announced, targeted form is a target group.
pub(super) fn distribute(
    cx: &mut StepCx<'_>,
    d: &ast::EffectDistributeCounters,
) -> Result<Instruction, Failure> {
    if cx.group.is_some() && plain_distribution(d) && matches!(*d.among, ast::ObjectRef::Target(_))
    {
        let slot = printed_target(cx, &d.among, TargetRequirement::Permanent)?;
        let counter = object_counter_kind(&d.counter.r#type)?;
        return Ok(cx.act(Verb::put_counters(
            SetExpr::target(slot),
            counter,
            Amount::fixed(1),
        )));
    }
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
    let total = cx.number(&d.count)?;
    let among = SetExpr::battlefield(cx.permanents(&among.filter, None)?);
    Ok(division(
        cx,
        kir::Divided::Objects(among),
        total,
        false,
        |on, var| Verb::put_counters(on, counter, Amount::Share { var }),
    ))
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
    let total = Amount::counters_on(Ref::Source, counter.clone());
    let among = SetExpr::battlefield(cx.permanents(&to.filter, None)?);
    Ok(division(
        cx,
        kir::Divided::Objects(among),
        total,
        true,
        |to, var| Verb::TransferCounters {
            from: Ref::Source,
            to,
            counter: kir::CounterPick::Named(counter),
            amount: Amount::Share { var },
        },
    ))
}
