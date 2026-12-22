//! Quantity, damage and mana replacement lowering (CR 614.1a, 614.16, 616).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{EventChange, ReplacedEvent, Replacement};
use mtg_contracts::QuantityModification;

/// A replacement a permanent's static ability states (CR 604.1, 614.1).
pub(super) fn replacement_rule(event: ReplacedEvent, change: EventChange) -> StaticAbility {
    rule(
        FunctioningZone::Battlefield,
        StaticRule::Replacement {
            replacement: Replacement::each(event, change),
        },
        None,
    )
}

/// CR 107.1a: "half that much, rounded up/down".
fn half(x: &ast::ReplacementInstructionReplaceModifyQuantityChangeHalf) -> QuantityModification {
    QuantityModification::Half {
        round_up: x.round == ast::EffectTurnFaceFace::Up,
    }
}

/// CR 614.1a, 120.8: "If [a source] would deal damage to [recipients], it
/// deals double/triple/that much plus N damage instead."
pub(super) fn damage_replacement(
    r: &ast::ReplacementInstruction,
) -> Result<StaticAbility, Failure> {
    let ast::ReplacementEvent::Damage(event) = &*r.event else {
        return Err(gap("replacement"));
    };
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
        || event.quantity.is_some()
    {
        return Err(gap("replacement:damage:qualifier"));
    }
    let ast::ReplacementInstructionReplace::ModifyQuantity(modify) = &*r.replace else {
        return Err(gap("replacement:damage:replace"));
    };
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let change = match &*modify.change {
        M::Multiply(x) if x.factor >= 2 => QuantityModification::Multiply {
            factor: Quantity::from(x.factor),
        },
        M::Half(x) => half(x),
        M::Amount(x)
            if x.operation
                == ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation::Add =>
        {
            QuantityModification::Add {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        _ => return Err(gap("replacement:damage:change")),
    };
    Ok(replacement_rule(
        ReplacedEvent::Damage(damage_event(
            event.kind,
            event.source.as_deref(),
            event.to.as_deref(),
            None,
            false,
        )?),
        EventChange::Amount { change },
    ))
}

/// CR 614.1a, 701.19b: "If this creature would be destroyed, regenerate it."
pub(super) fn destruction_replacement(
    r: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventDestroy,
) -> Result<StaticAbility, Failure> {
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
    {
        return Err(gap("replacement:destroy:qualifier"));
    }
    if !crate::references::names_source(&event.what) {
        return Err(gap("replacement:destroy:subject"));
    }
    let regenerated = match &*r.replace {
        ast::ReplacementInstructionReplace::Effects(result) => match result.effects.as_slice() {
            [
                ast::Sentence {
                    steps,
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    otherwise: None,
                    bindings: None,
                    after_conditional: None,
                },
            ] => match steps.as_slice() {
                [ast::Effect::Regenerate(step)] => Some(&**step),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    let Some(ast::EffectRegenerate {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
    }) = regenerated
    else {
        return Err(gap("replacement:destroy:result"));
    };
    // The account resolves "it" only when it is the source's own
    // destruction.
    let affected = crate::references::object(what);
    if !matches!(
        affected,
        Some(crate::references::Resolved {
            entry: crate::resolution::RefEntry::Ref(row),
        }) if matches!(row.r#ref.as_ref(), crate::resolution::ResolvedRef::Source(_))
    ) {
        return Err(gap("replacement:destroy:affected"));
    }
    Ok(StaticAbility::static_regeneration())
}

/// CR 119.10, 121.6, 614.1a, 614.16: one source's gain, a loss, an
/// individual draw, a mill, or one nonzero group of counters.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn quantity_replacement(
    r: &ast::ReplacementInstruction,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    use ast::ReplacementEvent as E;
    use ast::ReplacementEventCreateTokenCause as Cause;
    use ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation as Op;
    let verb = match &*r.event {
        E::PutCounters(_) => "put-counters",
        E::Variant4(e) => e.event.as_str(),
        E::Variant9(e) if e.event == ast::ReplacementEventVariant9Event::Mill => "mill",
        E::Draw(_) => "draw",
        _ => return Err(gap("replacement")),
    };
    let reject = |what: &str| gap(&format!("replacement:{verb}:{what}"));
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each {
        return Err(reject("qualifier"));
    }
    // CR 616.1: "you may" is the affected player's, so only on your own event.
    let optional = match r.optional.as_deref() {
        None => false,
        Some(offer) if matches!(&*offer.who, ast::PlayerRef::You(_)) => true,
        Some(_) => return Err(reject("qualifier")),
    };
    let origin = |quantity: &ast::Comparison, cause| {
        if quantity.op != ast::ComparisonOp::Ge || !one(&quantity.value) {
            return Err(reject("quantity"));
        }
        Ok(match cause {
            Cause::Effect => kir::ReplacementOrigin::Effect,
            Cause::Any => kir::ReplacementOrigin::Any,
        })
    };
    use ast::ReplacementInstructionReplace as R;
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let amount = |change| EventChange::Amount { change };
    let whole = matches!(verb, "gain-life" | "draw");
    let mut body = None;
    let change = match &*r.replace {
        R::ModifyQuantity(modify) => match (&*r.event, &*modify.change) {
            // "Draw two instead" replaces exactly one draw. Multiplication
            // here applies to that singleton, never the instruction count.
            (E::Draw(_), M::Amount(x))
                if x.operation == Op::Set
                    && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 2) =>
            {
                amount(QuantityModification::Multiply { factor: 2.into() })
            }
            (E::Variant4(_), M::Amount(x))
                if whole
                    && x.operation == Op::Set
                    && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 0) =>
            {
                EventChange::Nothing
            }
            (E::PutCounters(_), M::Half(x)) => amount(half(x)),
            (E::Variant4(_) | E::Variant9(_) | E::PutCounters(_), M::Multiply(x))
                if x.factor >= 2 =>
            {
                amount(QuantityModification::Multiply {
                    factor: Quantity::from(x.factor),
                })
            }
            (E::Variant4(_) | E::Variant9(_) | E::PutCounters(_), M::Amount(x))
                if x.operation == Op::Add =>
            {
                amount(QuantityModification::Add {
                    amount: fixed_positive_amount(&x.amount)?,
                })
            }
            (E::PutCounters(_), M::Amount(x)) if x.operation == Op::Subtract => {
                amount(QuantityModification::Subtract {
                    amount: fixed_positive_amount(&x.amount).map_err(|_| reject("change"))?,
                })
            }
            _ => return Err(reject("change")),
        },
        // CR 614.10: skipping an event replaces it with nothing.
        R::Skip(_) if whole => EventChange::Nothing,
        // CR 614.6: the event never happens; the instructions do instead.
        R::Effects(result) if whole => {
            body = Some(&result.effects);
            EventChange::Nothing
        }
        _ => return Err(reject("replace")),
    };
    // The players whose event this watches.
    let watched = |who: &ast::PlayerRef| match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::static_controller()),
        ast::PlayerRef::AnOpponent(_) => {
            Ok(PlayerExpr::opponents_of(PlayerExpr::static_controller()))
        }
        ast::PlayerRef::APlayer(_) => Ok(PlayerExpr::EachPlayer),
        _ => Err(reject("who")),
    };
    let event = match &*r.event {
        E::Variant4(e) => {
            let player = watched(&e.who)?;
            match e.event {
                ast::ReplacementEventVariant4Event::GainLife => ReplacedEvent::GainLife { player },
                ast::ReplacementEventVariant4Event::LoseLife => ReplacedEvent::LoseLife { player },
            }
        }
        E::Variant9(e) => {
            // "One or more cards" is any mill.
            if !(e.quantity.as_deref())
                .is_none_or(|q| q.op == ast::ComparisonOp::Ge && one(&q.value))
            {
                return Err(reject("quantity"));
            }
            ReplacedEvent::Mill {
                player: watched(&e.who)?,
            }
        }
        E::Draw(e) => {
            if !e
                .quantity
                .as_deref()
                .is_some_and(|q| q.op == ast::ComparisonOp::Eq && one(&q.value))
            {
                return Err(reject("quantity"));
            }
            ReplacedEvent::DrawCard {
                player: watched(&e.who)?,
                except_first_in_draw_step: e.except.is_some(),
            }
        }
        E::PutCounters(e) => {
            let by = e.by.as_deref().map(watched).transpose();
            let by = by.map_err(|_: Failure| reject("by"))?;
            let on = event_recipients(&e.on, false).map_err(|_| reject("on"))?;
            // CR 614.12: a rule about its own source would also see that
            // source enter, which no entry reads.
            if matches!(&on.permanents, Some(scope) if scope.filter().is_none()) {
                return Err(reject("on"));
            }
            let counter = match &*e.counter {
                ast::ObjectFilterCounterConstraintsItemCounter::Any => None,
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
                    Some(object_counter_kind(&spec.r#type).map_err(|_| reject("counter_kind"))?)
                }
            };
            ReplacedEvent::PutCounters {
                counter,
                by,
                on,
                origin: origin(&e.quantity, e.cause)?,
            }
        }
        _ => return Err(gap("replacement")),
    };
    let mut replacement = Replacement {
        optional,
        ..Replacement::each(event, change)
    };
    if let Some(sentences) = body {
        plain_steps(sentences).ok_or_else(|| reject("replace"))?;
        replacement = with_body(replacement, sentences, site)?;
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::Replacement { replacement },
        r.condition.as_deref().map(condition).transpose()?,
    ))
}

/// CR 111.1, 614.1a, 614.6, 614.16: "If one or more [type] tokens would be
/// created under your control, [twice that many of those tokens / that many
/// [recipe] / those tokens plus [N or that many] [recipe]] are created
/// instead." The tokens filter names only card types and subtypes.
pub(super) fn token_replacement(
    r: &ast::ReplacementInstruction,
    e: &ast::ReplacementEventCreateToken,
) -> Result<StaticAbility, Failure> {
    use ast::ReplacementInstructionReplace as R;
    let reject = |what: &str| gap(&format!("replacement:create-token:{what}"));
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
    {
        return Err(reject("qualifier"));
    }
    if e.quantity.op != ast::ComparisonOp::Ge || !one(&e.quantity.value) {
        return Err(reject("quantity"));
    }
    let filter = e.tokens.as_deref().ok_or_else(|| reject("event"))?;
    if e.r#match != ast::ReplacementEventCreateTokenMatch::CreationEvent
        || !matches!(e.under.as_deref(), Some(ast::PlayerRef::You(_)))
        || filter.cls != Some(ast::ObjectFilterCls::Token)
        || present_fields(filter)
            .iter()
            .any(|field| !matches!(*field, "cls" | "types" | "subtypes"))
    {
        return Err(reject("event"));
    }
    let mut tokens = vec![];
    for kind in filter.types.iter().flatten() {
        tokens.push(kir::Atom::Type {
            kind: card_kind(kind, "token replacement").map_err(|_| reject("event"))?,
        });
    }
    for subtype in filter.subtypes.iter().flatten() {
        if subtype.is_empty() {
            return Err(reject("event"));
        }
        tokens.push(kir::Atom::Subtype {
            subtype: subtype.clone(),
        });
    }
    let that_many = |count: &ast::Amount| matches!(count, ast::Amount::ReplacementEventQuantity(_));
    let change = match &*r.replace {
        R::ModifyQuantity(modify) => match &*modify.change {
            ast::ReplacementInstructionReplaceModifyQuantityChange::Multiply(x)
                if x.factor >= 2 =>
            {
                kir::TokenChange::Multiply {
                    factor: Quantity::from(x.factor),
                }
            }
            _ => return Err(reject("change")),
        },
        R::ReplaceTokenSpec(x) if that_many(&x.count) => kir::TokenChange::Substitute {
            recipe: Box::new(replacing_recipe(&x.token).map_err(|_| reject("recipe"))?),
        },
        R::AugmentTokens(x) => kir::TokenChange::Augment {
            recipe: Box::new(replacing_recipe(&x.token).map_err(|_| reject("recipe"))?),
            count: if that_many(&x.count) {
                kir::TokenAugmentCount::ThatMany
            } else {
                kir::TokenAugmentCount::Fixed {
                    amount: fixed_positive_amount(&x.count).map_err(|_| reject("count"))?,
                }
            },
        },
        _ => return Err(reject("replace")),
    };
    Ok(replacement_rule(
        ReplacedEvent::CreateTokens {
            origin: match e.cause {
                ast::ReplacementEventCreateTokenCause::Effect => kir::ReplacementOrigin::Effect,
                ast::ReplacementEventCreateTokenCause::Any => kir::ReplacementOrigin::Any,
            },
            tokens,
        },
        EventChange::Tokens { change },
    ))
}

/// CR 111.3-111.4, 111.10: a replacing token's values, fixed as printed, or
/// a predefined token's row. How it enters is the replaced event's.
fn replacing_recipe(token: &ast::TokenSpec) -> Result<mtg_contracts::TokenRecipe, Failure> {
    match token {
        ast::TokenSpec::SpecifiedTokenSpec(spec)
            if spec.tapped.is_none()
                && spec.attacking.is_none()
                && spec.attacking_defender.is_none()
                && spec.or_planeswalker_they_control.is_none()
                && spec.blocking.is_none() =>
        {
            crate::operands::lower_token_recipe(spec, &mut |_| Err(gap("token:stat")))
        }
        ast::TokenSpec::Predefined(predefined)
            if predefined.tapped.is_none()
                && predefined.attacking.is_none()
                && predefined.attacking_defender.is_none()
                && predefined.or_planeswalker_they_control.is_none()
                && predefined.blocking.is_none() =>
        {
            mtg_contracts::PredefinedToken::from_name(predefined.predefined.as_str())
                .map(|kind| kind.recipe().clone())
                .ok_or_else(|| gap("token:predefined"))
        }
        _ => Err(gap("token")),
    }
}

/// CR 106.12a–b: the activator pays the permanent's own {T} cost. This
/// replacement watches each such activation by the static's controller.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn mana_replacement(
    r: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventTapForMana,
) -> Result<StaticAbility, Failure> {
    use ast::ReplacementInstructionReplace::ModifyQuantity;
    use ast::ReplacementInstructionReplaceModifyQuantityChange::Multiply;
    let factor = match &*r.replace {
        ModifyQuantity(modify) => match &*modify.change {
            Multiply(multiply) if multiply.factor >= 2 => Quantity::from(multiply.factor),
            _ => return Err(gap("replacement:mana-noncommuting")),
        },
        _ => return Err(gap("replacement:mana-noncommuting")),
    };
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
        || event.quantity.is_some()
        || !matches!(event.by.as_deref(), Some(ast::PlayerRef::You(_)))
        || !matches!(&*event.what, ast::ObjectRef::Filter(selection)
            if one(&selection.count)
                && selection.up_to.is_none()
                && selection.group_constraints.is_none()
                && selection.random.is_none()
                && selection.filter.cls == Some(ast::ObjectFilterCls::Permanent)
                && present_fields(&selection.filter) == ["cls"])
    {
        return Err(gap("replacement:mana-qualifier"));
    }
    Ok(replacement_rule(
        ReplacedEvent::ProduceMana,
        EventChange::Amount {
            change: QuantityModification::Multiply { factor },
        },
    ))
}
