//! "Create tokens" (CR 111).
use super::*;

/// CR 111.1-111.4, 111.10, 608.2h: the resolving controller, or the one
/// player the step names (a related player read from current or last known
/// information), creates tokens of one exact recipe: a
/// predefined artifact (Treasure, Gold, Food, Clue) or a creature token with
/// printed characteristics, entering tapped if printed. The number is fixed, the announced X, the
/// sentence's bound X or "for each [filter]", read when the step is
/// performed. Event results ("that many"), copies, printed names, abilities
/// and entry modifiers reject by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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
    let (token, tapped) = recipe(token)?;
    let count = amount(cx, count, for_each)?;
    let controller = match who {
        None | Some(ast::PlayerRef::You(_)) => PlayerExpr::you(cx.context),
        Some(who)
            if cx.event.player == Some(kir::EventPlayerRole::AttackingOpponent)
                && crate::compose::attached_player::attacking_opponent(who) =>
        {
            PlayerExpr::event(kir::EventPlayerRole::AttackingOpponent)
        }
        // CR 111.2: one player controls each token; a group of players
        // creating tokens each is not this step.
        Some(who) => match pilot_player(cx, who)? {
            PlayerExpr::EachOpponent | PlayerExpr::EachPlayer => {
                return Err(operand("token_controller", variant(who)));
            }
            player => player,
        },
    };
    Ok(cx.act(Verb::CreateTokens {
        controller,
        count,
        token,
        tapped,
    }))
}

/// CR 111.1, 707.2, 608.2b: "you create a token that's a copy of target
/// [token] you control". The announced original is proved a token by its
/// filter, so its definition is the whole set of copiable values. Copies of
/// a nontoken original, of an unannounced object, with "except"
/// modifications or entering tapped or in combat reject by name.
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
        blocking,
    } = copy;
    if modifications.is_some() {
        return Err(operand("token", "copy_of:except"));
    }
    if tapped.is_some() || attacking.is_some() || attacking_defender.is_some() || blocking.is_some()
    {
        return Err(operand("token", "copy_of:entry"));
    }
    if !matches!(who, None | Some(ast::PlayerRef::You(_))) || for_each.is_some() {
        return Err(operand("token", "copy_of:creator"));
    }
    let count = Amount::Fixed {
        value: fixed_positive_amount(count)?,
    };
    let what = copy_of.as_ref();
    if !matches!(what, ast::ObjectRef::Target(_)) {
        return Err(operand("token", "copy_of:original"));
    }
    let slot = bind_permanent_target(cx.program, cx.slots, what)?;
    let target = &cx.program.targets[slot as usize];
    let token_you_control = matches!(
        target.domain,
        TargetDomain::ControlledBattlefieldPermanent | TargetDomain::ControlledBattlefieldCreature
    ) && target
        .filter
        .as_ref()
        .and_then(|filter| filter.predicate.as_ref())
        .is_some_and(|predicate| predicate.0.contains(&Atom::Token));
    if !token_you_control {
        return Err(operand("token", "copy_of:nontoken"));
    }
    Ok(cx.act(Verb::CreateTokens {
        controller: PlayerExpr::you(cx.context),
        count,
        token: kir::TokenSpec::Copy {
            original: kir::Ref::Target { slot },
        },
        tapped: false,
    }))
}

/// CR 111.10: the predefined artifact tokens with standard templates; CR
/// 111.3-111.4: a creature token with exactly its printed characteristics.
/// Returns whether the tokens enter tapped (CR 614.1c).
fn recipe(token: &ast::TokenSpec) -> Result<(kir::TokenSpec, bool), Failure> {
    let predefined = match token {
        ast::TokenSpec::CopyOf(_) => return Err(operand("token", "copy_of")),
        ast::TokenSpec::SpecifiedTokenSpec(spec) => {
            return Ok((
                kir::TokenSpec::Creature {
                    spec: lower_creature_token(spec)?,
                },
                spec.tapped == Some(true),
            ));
        }
        ast::TokenSpec::Predefined(predefined) => predefined,
    };
    let ast::TokenSpecPredefined {
        predefined,
        tapped,
        attacking,
        attacking_defender,
        blocking,
    } = predefined.as_ref();
    if attacking.is_some() || attacking_defender.is_some() || blocking.is_some() {
        return Err(operand("token", "attacking"));
    }
    let kind = match predefined {
        ast::PredefinedTokenName::Treasure => PredefinedToken::Treasure,
        ast::PredefinedTokenName::Gold => PredefinedToken::Gold,
        ast::PredefinedTokenName::Food => PredefinedToken::Food,
        ast::PredefinedTokenName::Clue => PredefinedToken::Clue,
        other => return Err(operand("token", format!("predefined:{}", variant(other)))),
    };
    Ok((kir::TokenSpec::Predefined { kind }, *tapped == Some(true)))
}

/// CR 107.3, 608.2h: how many tokens, as an amount the executor reads when
/// the step is performed.
fn amount(
    cx: &mut StepCx<'_>,
    count: &ast::Amount,
    for_each: Option<&ast::ObjectFilter>,
) -> Result<Amount, Failure> {
    let bound = cx.bound_x();
    if let Some(for_each) = for_each {
        if bound.is_some() {
            return Err(operand("forEach", "per_object_amount"));
        }
        // CR 608.2h: "for each [card] [event] this way" counts the linked
        // step's actual cards.
        if let Some(linked) = card_result::linked_count(cx, for_each)? {
            let factor = fixed_positive_amount(count)?;
            return Ok(if factor == Quantity::from(1) {
                linked
            } else {
                Amount::Times {
                    factor,
                    of: Box::new(linked),
                }
            });
        }
        return lower_for_each(for_each, count, cx.context);
    }
    match count {
        ast::Amount::X(_) => Ok(bound.unwrap_or_else(Amount::announced_x)),
        _ if bound.is_some() => Err(unsupported("bindings", "unconsumed count binding")),
        ast::Amount::Count(counted) => lower_count(counted, cx.context),
        ast::Amount::CounterCount(_) | ast::Amount::Product(_) => source_counter_amount(count),
        ast::Amount::Fixed(_) => Ok(Amount::Fixed {
            value: fixed_positive_amount(count)?,
        }),
        // CR 608.2h: any other number the shared evaluator measures when
        // the step is performed ("that many", a life total, an object's
        // stat with last-known information).
        other => pilot_amount(cx, other),
    }
}
