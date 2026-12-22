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
    };
    let controller = match who {
        None | Some(ast::PlayerRef::You(_)) => PlayerExpr::you(cx.context),
        Some(who) if linked_exile::owner_is_read(who) => {
            return Ok(Instruction::Kernel {
                node: linked_exile::owner_acts(cx.vars, create),
                source_block: cx.source_block,
            });
        }
        Some(who) => pilot_player(cx, who)?,
    };
    Ok(cx.act(create(controller)))
}

/// CR 111.1, 707.2, 608.2b: "you create a token that's a copy of target
/// [permanent]", "of this [permanent]", "of that creature" or "of enchanted
/// creature": an announced battlefield permanent of any controller, or the
/// object a reference names (the source, its host or a trigger event's
/// object, read as it last existed once it has left, CR 608.2h), whose
/// copiable values the engine reads as the step is performed (CR
/// 707.2-707.3, 707.8a, 708.2), with the printed exceptions (CR 707.9,
/// [`token_copy_change`]). Entering tapped is the token's entry, not a
/// copied value (CR 707.2, 614.1c). Copies of any other object or entering
/// in combat reject by name.
fn copy_of(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    count: &ast::Amount,
    for_each: Option<&ast::ObjectFilter>,
    copy: &ast::TokenSpecCopyOf,
) -> Result<Instruction, Failure> {
    let ast::TokenSpecCopyOf {
        copy_of,
        modifications,
        tapped,
        attacking,
        attacking_defender,
        or_planeswalker_they_control,
        blocking,
    } = copy;
    if attacking.is_some()
        || attacking_defender.is_some()
        || or_planeswalker_they_control.is_some()
        || blocking.is_some()
    {
        return Err(operand("token", "copy_of:entry"));
    }
    if !matches!(who, None | Some(ast::PlayerRef::You(_))) || for_each.is_some() {
        return Err(operand("token", "copy_of:creator"));
    }
    let exceptions = modifications
        .iter()
        .flatten()
        .map(|change| {
            token_copy_change(change, &|code| {
                operand("token", format!("copy_of:except:{code}"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?
        .concat();
    let count = Amount::Fixed {
        value: fixed_positive_amount(count)?,
    };
    let original = copied_permanent(cx, copy_of, "token", true)?;
    Ok(cx.act(Verb::CreateTokens {
        controller: PlayerExpr::you(cx.context),
        parts: vec![kir::TokenPart {
            count,
            token: kir::TokenSpec::Copy {
                original,
                exceptions,
            },
        }],
        tapped: *tapped == Some(true),
        attacking: None,
    }))
}

/// CR 707.2, 707.8a: the permanent a copy reads: an announced battlefield
/// permanent of any controller, or the ability's own source; with
/// `references`, also the source's host, a trigger event's object or a
/// bound member (the checker proves it one permanent). Any other referent
/// rejects as `verb`'s `copy_of:original`.
pub(super) fn copied_permanent(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    verb: &str,
    references: bool,
) -> Result<kir::Ref, Failure> {
    if matches!(what, ast::ObjectRef::Target(_)) {
        let slot = printed_target(cx, what, TargetRequirement::Permanent)?;
        if !cx.program.targets[slot as usize]
            .domain
            .is_battlefield_permanent()
        {
            return Err(operand(verb, "copy_of:original"));
        }
        Ok(kir::Ref::Target { slot })
    } else {
        match super::referent::permanent(cx, what)? {
            kir::Ref::Source => Ok(kir::Ref::Source),
            original @ (kir::Ref::AttachedTo
            | kir::Ref::EventObject { .. }
            | kir::Ref::BoundVar { .. })
                if references =>
            {
                Ok(original)
            }
            _ => Err(operand(verb, "copy_of:original")),
        }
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
                kir::TokenSpec::Recipe(lower_token_recipe(spec, &mut |stat| {
                    pilot_amount(cx, stat)
                })?),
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
    defender: Option<&ast::DamageHistoryPredicateSourceTo>,
    or_planeswalker: bool,
    blocking: bool,
) -> Result<Option<kir::AttackEntry>, Failure> {
    if blocking {
        return Err(operand("token", "blocking"));
    }
    match (attacking, defender) {
        (Some(true), Some(ast::DamageHistoryPredicateSourceTo::PlayerRef(who))) => {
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
fn amount(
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
        // CR 608.2h: "for each [card] [event] this way" counts the linked
        // step's actual cards.
        if let Some(linked) = card_result::linked_count(cx, for_each)? {
            return per_count(count, linked);
        }
        return board_for_each(cx, for_each, count);
    }
    // A player's counters go to the shared evaluator below.
    let on_object = |amount: &ast::Amount| {
        matches!(amount, ast::Amount::CounterCount(count)
            if matches!(*count.on, ast::AmountCounterCountOn::ObjectRef(_)))
    };
    match count {
        ast::Amount::Count(counted) if counted.of.controlled_by.is_some() => {
            named_board_count(cx, &counted.of)
        }
        ast::Amount::Count(counted) => lower_count(counted, cx.context),
        ast::Amount::CounterCount(_) if on_object(count) => {
            source_counter_amount(count, &PlayerExpr::you(cx.context))
        }
        // CR 122.1: "N for each counter on this" keeps the source's counter
        // read; any other product goes to the shared evaluator below.
        ast::Amount::Product(product) if product.factors.iter().any(on_object) => {
            source_counter_amount(count, &PlayerExpr::you(cx.context))
        }
        ast::Amount::Fixed(_) => Ok(Amount::Fixed {
            value: fixed_positive_amount(count)?,
        }),
        // CR 608.2h: any other number the shared evaluator measures when
        // the step is performed ("that many", a life total, an object's
        // stat with last-known information).
        other => pilot_amount(cx, other),
    }
}
