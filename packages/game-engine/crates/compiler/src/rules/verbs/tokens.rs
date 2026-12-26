//! "Create tokens" (CR 111).
use super::*;
use crate::compose::linked_exile;

/// CR 111.1-111.4, 111.10, 608.2f, 608.2h: the resolving controller, or the
/// players the step names, create tokens of one exact recipe: a
/// predefined artifact (Treasure, Gold, Food, Clue) or a creature token with
/// printed characteristics, entering tapped if printed. The number, and a
/// recipe's computed power and toughness, are fixed, the announced X, the
/// sentence's bound X or another shared amount, read once when the step is
/// performed (CR 608.2h). Copies lower in [`copy_of`].
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    count: &ast::Amount,
    token: &ast::TokenSpec,
    for_each: Option<&ast::ObjectFilter>,
) -> Result<Instruction, Failure> {
    if let ast::TokenSpec::CopyOf(copy) = token {
        return copy_of(cx, who, count, for_each, copy);
    }
    let count = amount(cx, count, for_each)?;
    let (token, tapped, attacking) = recipe(cx, token)?;
    let create = |controller| Verb::CreateTokens {
        controller,
        parts: vec![kir::TokenPart { count, token }],
        tapped,
        attacking,
        counters: vec![],
        attached: None,
    };
    let controller = match who {
        None | Some(ast::PlayerRef::You(_)) => PlayerExpr::you(cx.context),
        Some(who) if linked_exile::owner_is_read(who) => {
            return Ok(Instruction::Kernel {
                node: linked_exile::owner_acts(cx.vars, create),
                source_block: cx.source_block,
            });
        }
        Some(who) => cx.doer(who)?,
    };
    Ok(cx.act(create(controller)))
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

/// CR 111.1, 707.2, 608.2b: "you create a token that's a copy of target
/// [permanent]", "of this [permanent]", "of that card" or "of enchanted
/// creature": an object ([`copied_object`]) whose copiable values the engine
/// reads as the step is performed (CR
/// 707.2-707.3, 707.8a, 708.2), with the printed exceptions (CR 707.9,
/// [`copy_changes`]). Entering tapped or attacking is the token's
/// entry, not a copied value (CR 707.2, 508.4, 614.1c). Copies of any other
/// object reject by name.
fn copy_of(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    count: &ast::Amount,
    for_each: Option<&ast::ObjectFilter>,
    copy: &ast::TokenSpecCopyOf,
) -> Result<Instruction, Failure> {
    let ast::TokenSpecCopyOf {
        copy_of,
        copy_exceptions,
        entry_exceptions,
        tapped,
        attacking,
        attacking_defender,
        or_planeswalker_they_control,
        blocking,
    } = copy;
    let attacking = entry_attack(
        cx,
        *attacking,
        attacking_defender.as_deref(),
        or_planeswalker_they_control.is_some(),
        blocking.is_some(),
    )?;
    if !matches!(who, None | Some(ast::PlayerRef::You(_))) || for_each.is_some() {
        return Err(operand("token", "copy_of:creator"));
    }
    let exceptions = copy_changes(copy_exceptions.iter().flatten(), &|code| {
        operand("token", format!("copy_of:except:{code}"))
    })?;
    let counters = (entry_exceptions.iter().flatten())
        .map(|item| copy_entry_counter(item, &mut |count| amount(cx, count, None)))
        .collect::<Result<_, _>>()?;
    let count = amount(cx, count, None)?;
    let you = PlayerExpr::you(cx.context);
    let create = |original| Verb::CreateTokens {
        controller: you.clone(),
        parts: vec![kir::TokenPart {
            count,
            token: kir::TokenSpec::Copy {
                original,
                exceptions,
            },
        }],
        tapped: *tapped == Some(true),
        attacking,
        counters,
        attached: None,
    };
    // CR 607.2a, 607.3: "the exiled card" is each card exiled with this, "a
    // card exiled with this" one that you choose.
    if let Some(cards) = linked_exile::cards(copy_of) {
        let set = named::linked(cx, cards)?;
        let member = cx.vars.bind();
        return Ok(cx.act_node(kir::Node::ForEach {
            var: member.id(),
            over: kir::Domain::Objects { set },
            body: Box::new(kir::Node::Do(create(Ref::BoundVar { id: member.id() }))),
        }));
    }
    if let ast::ObjectRef::Filter(chosen) = &**copy_of
        && crate::operands::fixed_count(&chosen.count) == Some(1)
        && let Some(cards) = linked_exile::matching(&chosen.filter)
    {
        let set = named::linked(cx, cards)?;
        let picked = cx.vars.bind();
        return Ok(cx.act_node(kir::Node::Choose {
            var: picked.id(),
            chooser: kir::ChoiceBy::decision(you.clone()),
            domain: kir::ChoiceDomain::Objects {
                set,
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
                together: None,
            },
            body: Box::new(kir::Node::Do(create(Ref::BoundVar { id: picked.id() }))),
            keep: None,
        }));
    }
    copying(cx, copy_of, "token", |cx, original| {
        Ok(cx.act(create(original)))
    })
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
        let (printed, ..) = crate::operands::target_occurrence(what)?;
        let zone = crate::operands::target_zone(printed).map(|zone| zone.zone);
        let slot = if zone == Some(ast::Zone::Graveyard) {
            super::targets::graveyard_target(cx, what, false)?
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
        return board_for_each(cx, for_each, count);
    }
    match count {
        ast::Amount::Fixed(_) => Ok(Amount::Fixed {
            value: fixed_positive_amount(count)?,
        }),
        other => cx.number(other),
    }
}
