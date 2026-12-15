//! Quantity, damage and mana replacement lowering (CR 614.1a, 614.16, 616).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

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
        M::Multiply(x) if x.factor >= 2 => kir::DamageModification::Multiply {
            factor: Quantity::from(x.factor),
        },
        M::Amount(x)
            if x.operation
                == ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation::Add =>
        {
            kir::DamageModification::Add {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        _ => return Err(gap("replacement:damage:change")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::ModifyDamage {
            event: damage_event(
                event.kind,
                event.source.as_deref(),
                event.to.as_deref(),
                None,
                false,
            )?,
            change,
        },
        None,
    ))
}

/// CR 119.10, 121.6, 614.1a, 614.16: one source's gain, an individual
/// draw, or one nonzero group of counters or tokens.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn quantity_replacement(
    r: &ast::ReplacementInstruction,
) -> Result<StaticAbility, Failure> {
    use ast::ReplacementEvent as E;
    use ast::ReplacementEventCreateTokenCause as Cause;
    use ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation as Op;
    let verb = match &*r.event {
        E::CreateToken(_) => "create-token",
        E::PutCounters(_) => "put-counters",
        E::Variant4(e) if e.event == ast::ReplacementEventVariant4Event::GainLife => "gain-life",
        E::Draw(_) => "draw",
        _ => return Err(gap("replacement")),
    };
    let reject = |what: &str| gap(&format!("replacement:{verb}:{what}"));
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
    {
        return Err(reject("qualifier"));
    }
    let origin = |quantity: &ast::Comparison, cause| {
        if quantity.op != ast::ComparisonOp::Ge || !one(&quantity.value) {
            return Err(reject("quantity"));
        }
        Ok(match cause {
            Cause::Effect => kir::ReplacementOrigin::Effect,
            Cause::Any => kir::ReplacementOrigin::Any,
        })
    };
    let ast::ReplacementInstructionReplace::ModifyQuantity(modify) = &*r.replace else {
        return Err(reject("replace"));
    };
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let change = match (&*r.event, &*modify.change) {
        // "Draw two instead" replaces exactly one draw. Multiplication
        // here applies to that singleton, never the instruction count.
        (E::Draw(_), M::Amount(x))
            if x.operation == Op::Set
                && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 2) =>
        {
            mtg_contracts::QuantityModification::Multiply { factor: 2.into() }
        }
        (E::Variant4(_), M::Amount(x))
            if x.operation == Op::Set
                && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 0) =>
        {
            mtg_contracts::QuantityModification::Skip
        }
        (E::Variant4(_) | E::CreateToken(_) | E::PutCounters(_), M::Multiply(x))
            if x.factor >= 2 =>
        {
            mtg_contracts::QuantityModification::Multiply {
                factor: Quantity::from(x.factor),
            }
        }
        (E::Variant4(_) | E::PutCounters(_), M::Amount(x)) if x.operation == Op::Add => {
            mtg_contracts::QuantityModification::Add {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        (E::PutCounters(_), M::Amount(x)) if x.operation == Op::Subtract => {
            mtg_contracts::QuantityModification::Subtract {
                amount: fixed_positive_amount(&x.amount).map_err(|_| reject("change"))?,
            }
        }
        _ => return Err(reject("change")),
    };
    let event = match &*r.event {
        E::Variant4(e) => {
            let player = match (&*e.who, &change) {
                (ast::PlayerRef::APlayer(_), mtg_contracts::QuantityModification::Skip) => {
                    PlayerExpr::EachPlayer
                }
                (
                    ast::PlayerRef::You(_),
                    mtg_contracts::QuantityModification::Add { .. }
                    | mtg_contracts::QuantityModification::Multiply { .. },
                ) => PlayerExpr::static_controller(),
                _ => return Err(reject("who")),
            };
            kir::QuantityEvent::GainLife { player }
        }
        E::Draw(e) => {
            if !matches!(&*e.who, ast::PlayerRef::You(_)) {
                return Err(reject("who"));
            }
            if !e
                .quantity
                .as_deref()
                .is_some_and(|q| q.op == ast::ComparisonOp::Eq && one(&q.value))
            {
                return Err(reject("quantity"));
            }
            kir::QuantityEvent::DrawCard {
                except_first_in_draw_step: e.except.is_some(),
            }
        }
        E::CreateToken(e) => {
            let tokens_only = e.tokens.as_deref().is_some_and(|f| {
                present_fields(f) == ["cls"] && f.cls == Some(ast::ObjectFilterCls::Token)
            });
            if !tokens_only
                || e.r#match != ast::ReplacementEventCreateTokenMatch::CreationEvent
                || !matches!(e.under.as_deref(), Some(ast::PlayerRef::You(_)))
            {
                return Err(reject("event"));
            }
            kir::QuantityEvent::CreateTokens {
                origin: origin(&e.quantity, e.cause)?,
            }
        }
        E::PutCounters(e) => {
            if e.by.is_some() {
                return Err(reject("by"));
            }
            let [ast::AmountCounterCountOn::ObjectRef(on)] = e.on.as_slice() else {
                return Err(reject("on"));
            };
            let ast::ObjectRef::Filter(selection) = &**on else {
                return Err(reject("on"));
            };
            if selection.up_to.is_some()
                || selection.group_constraints.is_some()
                || selection.random.is_some()
                || !one(&selection.count)
            {
                return Err(reject("on"));
            }
            let filter = &*selection.filter;
            let recipients = match (present_fields(filter).as_slice(), filter) {
                (["cls", "control"], f) if f.cls == Some(ast::ObjectFilterCls::Permanent) => {
                    kir::CounterRecipients::Permanents
                }
                (["types", "control"], f) if matches!(f.types.as_deref(), Some([t]) if t == "creature") => {
                    kir::CounterRecipients::Creatures
                }
                _ => return Err(reject("on")),
            };
            if filter.control != Some(ast::ObjectFilterControl::You) {
                return Err(reject("on"));
            }
            let counter = match &*e.counter {
                ast::ObjectFilterCounterConstraintsItemCounter::Any => None,
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
                    Some(object_counter_kind(&spec.r#type).map_err(|_| reject("counter_kind"))?)
                }
            };
            kir::QuantityEvent::PutCounters {
                counter,
                recipients,
                origin: origin(&e.quantity, e.cause)?,
            }
        }
        _ => return Err(gap("replacement")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::ModifyQuantity { event, change },
        None,
    ))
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
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::ModifyQuantity {
            event: kir::QuantityEvent::ProduceMana,
            change: mtg_contracts::QuantityModification::Multiply { factor },
        },
        None,
    ))
}
