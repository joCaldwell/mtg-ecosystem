//! "Create tokens" (CR 111).
use super::*;
use crate::compose::links;

/// CR 111.2, 608.2d, 707.2: bind the creator independently of the
/// recipe or copiable values. Entry modifiers belong to the creation.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    count: &ast::Amount,
    token: &ast::TokenSpec,
    for_each: Option<&ast::ObjectFilter>,
) -> Result<Instruction, Failure> {
    let count = amount(cx, count, for_each)?;
    let create =
        |cx: &mut StepCx<'_>, token, tapped, attacking, counters| -> Result<Instruction, Failure> {
            let make = |controller| Verb::CreateTokens {
                controller,
                parts: vec![kir::TokenPart { count, token }],
                tapped,
                attacking,
                counters,
                attached: None,
            };
            let node = match who {
                None => kir::Node::Do(make(PlayerExpr::you(cx.context))),
                // CR 108.3, 607.2a, 608.2f: each owner of an exiled card once,
                // whatever number of them they own.
                Some(ast::PlayerRef::Owner(owner))
                    if let Some(exiled) = links::linked(&owner.of) =>
                {
                    let var = cx.vars.bind().id();
                    kir::Node::BindObjects {
                        var,
                        set: cx.set(&exiled, None)?,
                        body: Box::new(kir::Node::Do(make(PlayerExpr::OwnerOf {
                            object: Ref::BoundVar { id: var },
                        }))),
                    }
                }
                Some(actor) => cx.acting(actor, None, |_, controller| {
                    Ok(kir::Node::Do(make(controller)))
                })?,
            };
            Ok(cx.act_node(node))
        };
    let ast::TokenSpec::CopyOf(copy) = token else {
        let (token, tapped, attacking) = recipe(cx, token)?;
        return create(cx, token, tapped, attacking, vec![]);
    };
    let ast::TokenSpecCopyOf {
        copy_of,
        copy_exceptions,
        entry_exceptions,
        tapped,
        attacking,
        attacking_defender,
        or_planeswalker_they_control,
        blocking,
    } = copy.as_ref();
    let attacking = entry_attack(
        cx,
        *attacking,
        attacking_defender.as_deref(),
        or_planeswalker_they_control.is_some(),
        blocking.is_some(),
    )?;
    let exceptions = copy_changes(copy_exceptions.iter().flatten(), &|code| {
        operand("token", format!("copy_of:except:{code}"))
    })?;
    let counters = (entry_exceptions.iter().flatten())
        .map(|item| copy_entry_counter(item, &mut |count| amount(cx, count, None)))
        .collect::<Result<_, _>>()?;
    let copy = |cx: &mut StepCx<'_>, original| {
        create(
            cx,
            kir::TokenSpec::Copy {
                original,
                exceptions,
            },
            *tapped == Some(true),
            attacking,
            counters,
        )
    };
    // CR 607.2a, 607.3: "the exiled card" reads each linked card.
    if let Some(exiled) = links::linked(copy_of) {
        let set = cx.set(&exiled, None)?;
        let member = cx.vars.bind();
        let Instruction::Kernel { node, .. } = copy(cx, Ref::BoundVar { id: member.id() })?;
        return Ok(cx.act_node(kir::Node::ForEach {
            var: member.id(),
            over: kir::Domain::Objects { set },
            body: Box::new(node),
        }));
    }
    if matches!(copy_of.as_ref(), ast::ObjectRef::Filter(_))
        && !matches!(who, None | Some(ast::PlayerRef::You(_)))
    {
        return Err(operand("token", "original chooser"));
    }
    copying(cx, copy_of, "token", copy)
}

/// CR 111.10j-r, 303.4i: "create a [name] Role token attached to [creature]".
pub(super) fn role(cx: &mut StepCx<'_>, e: &ast::EffectCreateRole) -> Result<Instruction, Failure> {
    let name = e.role.as_str();
    let kind =
        PredefinedToken::from_name(name).ok_or_else(|| operand("token", format!("role:{name}")))?;
    let count = amount(cx, &e.count, e.for_each.as_deref())?;
    let attached = Some(attach::entry_host(cx, &e.attached_to)?);
    let controller = match e.who.as_deref() {
        None => PlayerExpr::you(cx.context),
        Some(who) => cx.doer(who)?,
    };
    Ok(cx.act(Verb::CreateTokens {
        controller,
        parts: vec![kir::TokenPart {
            count,
            token: kir::TokenSpec::Recipe(kind.recipe().clone()),
        }],
        tapped: false,
        attacking: None,
        counters: vec![],
        attached,
    }))
}

/// CR 608.2d, 707.2: the copying of `what`: a permanent the text only
/// describes is one its controller chooses as they do it.
pub(super) fn copying(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    verb: &str,
    copy: impl FnOnce(&mut StepCx<'_>, Ref) -> Result<Instruction, Failure>,
) -> Result<Instruction, Failure> {
    let ast::ObjectRef::Filter(chosen) = what else {
        let original = copied_object(cx, what, verb)?;
        return copy(cx, original);
    };
    let (Some(1), None, None, None) = (
        crate::operands::fixed_count(&chosen.count),
        chosen.up_to,
        &chosen.group_constraints,
        &chosen.random,
    ) else {
        return Err(operand(verb, "copy_of:original"));
    };
    let set = choose_object::public_pool(cx, &chosen.filter)?
        .ok_or_else(|| operand(verb, "copy_of:original"))?;
    let picked = cx.vars.bind();
    let id = picked.id();
    let Instruction::Kernel { node, .. } = copy(cx, Ref::BoundVar { id })?;
    Ok(cx.act_node(kir::Node::Choose {
        var: id,
        chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
        domain: kir::ChoiceDomain::Objects {
            set,
            minimum: Amount::fixed(1),
            maximum: Amount::fixed(1),
            together: None,
        },
        body: Box::new(node),
        keep: None,
    }))
}

/// CR 707.2, 707.8a: the object a copy reads: an announced permanent or
/// graveyard card, the one object an earlier step or the cost acted on
/// (CR 608.2c), the ability's own source or its host, a trigger event's
/// object, or a bound member (the checker proves it one permanent or card).
/// A mention still names the object an earlier step moved, whose copiable
/// values are known (CR 608.2h). Any other referent rejects as `verb`'s
/// `copy_of:original`.
pub(super) fn copied_object(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    verb: &str,
) -> Result<kir::Ref, Failure> {
    if let ast::ObjectRef::Target(_) = what {
        let ast::ObjectRef::Target(t) = what else {
            unreachable!()
        };
        let printed = &t.filter;
        let zone = crate::operands::target_zone(printed).map(|zone| zone.zone);
        let slot = if zone == Some(ast::Zone::Graveyard) {
            super::targets::card_slot(cx, what, Cards::Graveyard, false, None)?
        } else {
            printed_target(cx, what, TargetRequirement::Permanent)?
        };
        return Ok(kir::Ref::Target { slot, member: None });
    }
    if let Some(earlier) = super::named::measured(cx, what)? {
        return Ok(earlier);
    }
    match super::referent::resolve(cx, what)? {
        kir::Ref::Source if cx.context == Context::Spell => {
            Err(operand("object", "pronoun:spell_source"))
        }
        original @ (kir::Ref::Source
        | kir::Ref::Target { .. }
        | kir::Ref::AttachedTo
        | kir::Ref::EventObject { .. }
        | kir::Ref::BoundVar { .. }) => Ok(original),
        _ => Err(operand(verb, "copy_of:original")),
    }
}

/// CR 111.3-111.4: a token with exactly its printed characteristics; CR
/// 111.10: a predefined token's row (no effect modifies one yet).
/// Returns whether the tokens enter tapped (CR 614.1c) and attacking
/// ([`entry_attack`]).
fn recipe(
    cx: &mut StepCx<'_>,
    token: &ast::TokenSpec,
) -> Result<(kir::TokenSpec, bool, Option<kir::AttackEntry>), Failure> {
    let predefined = match token {
        ast::TokenSpec::CopyOf(_) => return Err(operand("token", "copy_of")),
        ast::TokenSpec::SpecifiedTokenSpec(spec) => {
            let attacking = entry_attack(
                cx,
                spec.attacking,
                spec.attacking_defender.as_deref(),
                spec.or_planeswalker_they_control.is_some(),
                spec.blocking.is_some(),
            )?;
            return Ok((
                kir::TokenSpec::Recipe(lower_token_recipe(spec, &mut |stat| cx.number(stat))?),
                spec.tapped == Some(true),
                attacking,
            ));
        }
        ast::TokenSpec::Predefined(predefined) => predefined,
    };
    let ast::TokenSpecPredefined {
        predefined,
        tapped,
        attacking,
        attacking_defender,
        or_planeswalker_they_control,
        blocking,
    } = predefined.as_ref();
    let attacking = entry_attack(
        cx,
        *attacking,
        attacking_defender.as_deref(),
        or_planeswalker_they_control.is_some(),
        blocking.is_some(),
    )?;
    let kind = PredefinedToken::from_name(predefined.as_str())
        .ok_or_else(|| operand("token", format!("predefined:{}", variant(predefined))))?;
    Ok((
        kir::TokenSpec::Recipe(kind.recipe().clone()),
        *tapped == Some(true),
        attacking,
    ))
}

/// CR 508.4: without a printed defender the controller chooses freely.
/// Entering blocking (CR 509.4) is a separate, unsupported instruction.
fn entry_attack(
    cx: &mut StepCx<'_>,
    attacking: Option<bool>,
    defender: Option<&ast::ObjectFilterAttachedTo>,
    or_planeswalker: bool,
    blocking: bool,
) -> Result<Option<kir::AttackEntry>, Failure> {
    if blocking {
        return Err(operand("token", "blocking"));
    }
    match (attacking, defender) {
        (Some(true), Some(ast::ObjectFilterAttachedTo::PlayerRef(who))) => {
            combat::entry_defender(cx, who, or_planeswalker)
                .map(Some)
                .ok_or_else(|| operand("token", "attacking_defender"))
        }
        (_, None) if !or_planeswalker => {
            Ok((attacking == Some(true)).then_some(kir::AttackEntry::Chosen { player: None }))
        }
        _ => Err(operand("token", "attacking_defender")),
    }
}

/// CR 107.3, 608.2h: how many tokens, as an amount the executor reads when
/// the step is performed.
pub(super) fn amount(
    cx: &mut StepCx<'_>,
    count: &ast::Amount,
    for_each: Option<&ast::ObjectFilter>,
) -> Result<Amount, Failure> {
    // CR 107.3: a bound X the count does not print is the recipe's
    // ("X/X ... where X is ..."); the step's unconsumed check sees it.
    if let Some(for_each) = for_each {
        if cx.x.is_some() && matches!(count, ast::Amount::X(_)) {
            return Err(operand("forEach", "per_object_amount"));
        }
        return pilot_each_filter(cx, for_each, count, None);
    }
    match count {
        ast::Amount::Fixed(_) => Ok(Amount::Fixed {
            value: fixed_positive_amount(count)?,
        }),
        other => cx.number(other),
    }
}
