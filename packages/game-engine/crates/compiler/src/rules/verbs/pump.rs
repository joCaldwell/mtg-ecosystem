//! "Gets +N/+N until end of turn" (CR 611.2c, 613.4c), or for another
//! duration the checker admits (CR 611.2a).
use super::*;

/// A signed P/T change, for the printed duration, of a checked board set, the exact
/// source, one announced permanent, the announced group a plural pronoun
/// names, or the object a pronoun names (CR 608.2c:
/// an announced target, the source, or the trigger's event object, such as
/// "whenever this creature attacks, it gets ..."): fixed, by announced X, or (CR 608.2h)
/// by a resolution count read once as the effect begins, either the
/// sentence's bound X or "+1/+1 for each [filter]".
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    power: &ast::SignedAmount,
    toughness: &ast::SignedAmount,
    duration: Option<&ast::Duration>,
    for_each: Option<&ast::ObjectFilter>,
) -> Result<Instruction, Failure> {
    let bound = cx.bound_x();
    // CR 611.2a: the one duration mapping reads the printed words; the
    // checker admits a pump's durations (`Until::admits`).
    let unread = || operand("duration", duration.map_or_else(|| "none".into(), variant));
    let early = continuous::early_until(cx, duration, &unread)?;
    let what = recipients(cx, what);
    let (set, until) = continuous::late_until(cx, duration, early, what, &unread)?;
    let (power, toughness) = match (for_each, &bound) {
        (Some(_), Some(_)) => return Err(operand("forEach", "bound_x")),
        (Some(for_each), None) => {
            // CR 608.2h: the count is read once, as the effect begins.
            let one = ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 }));
            let count = board_for_each(cx, for_each, &one)?;
            (per_object(power, &count)?, per_object(toughness, &count)?)
        }
        (None, bound) => (
            delta(cx, power, bound.as_ref())?,
            delta(cx, toughness, bound.as_ref())?,
        ),
    };
    Ok(cx.act(continuous::effect(
        set,
        vec![kir::Change::PowerToughness { power, toughness }],
        until,
    )))
}

/// The recipients of a P/T change: a checked board set, the exact source,
/// one announced permanent, the announced group a plural pronoun names, or
/// the object a pronoun names (CR 608.2c).
fn recipients(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    Ok(if is_set(what) {
        referent::board_set(cx, what)?
    } else if crate::references::names_source(what) && cx.context != Context::Spell {
        kir::SetExpr::source()
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some(set) = referent::event_members(what)? {
        set
    } else if let Some(set) = referent::pronoun(cx, what)? {
        set
    } else if let Some(set) = referent::target_group(cx, what)? {
        // CR 608.2b: "they each get" names the announced group.
        set
    } else {
        printed_set(cx, what, TargetRequirement::Permanent)?
    })
}

/// CR 701.10a-c, 701.11: doubling or tripling a creature's power or
/// toughness gives it more of its own value as the effect begins, sign kept
/// (CR 107.1b). "X times" is refused by name.
pub(super) fn multiply(
    cx: &mut StepCx<'_>,
    e: &ast::EffectMultiplyPt,
) -> Result<Instruction, Failure> {
    use ast::{EffectMultiplyPtFactor as Factor, EffectMultiplyPtStat as Which};
    if e.times.is_some() {
        return Err(operand("multiply-pt", "times"));
    }
    let times = match e.factor {
        Factor::Triple => 3,
        _ => 2,
    };
    let duration = required("multiply-pt", &e.duration)?;
    let until = continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    let set = recipients(cx, &e.what)?;
    let (power, toughness) = match e.stat {
        Which::Power => (times, 1),
        Which::Toughness => (1, times),
        Which::Both => (times, times),
    };
    Ok(cx.act(continuous::effect(
        set,
        vec![kir::Change::MultiplyPowerToughness { power, toughness }],
        until,
    )))
}

/// CR 613.4d: "switch its power and toughness", over a pump's recipients.
/// The checker admits only a duration until end of turn.
pub(super) fn switch(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let until = continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    let set = recipients(cx, what)?;
    Ok(cx.act(continuous::effect(
        set,
        vec![kir::Change::SwitchPowerToughness],
        until,
    )))
}

/// CR 608.2h: "+N/+N for each [filter]" changes by N times the count; a
/// zero part stays fixed.
fn per_object(value: &ast::SignedAmount, count: &Amount) -> Result<Amount, Failure> {
    let n = signed_fixed(value)?;
    if n == Quantity::zero() {
        return Ok(Amount::fixed(n));
    }
    let negative = n.is_negative();
    let mut factor = n;
    if negative {
        let mut positive = Quantity::zero();
        positive.subtract(&factor);
        factor = positive;
    }
    let magnitude = if factor == Quantity::from(1) {
        count.clone()
    } else {
        Amount::Times {
            factor,
            of: Box::new(count.clone()),
        }
    };
    Ok(signed(magnitude, negative))
}

/// CR 107.3: "+X" reads the announced or bound X; "-X" is its negative.
fn delta(
    cx: &mut StepCx<'_>,
    value: &ast::SignedAmount,
    bound: Option<&Amount>,
) -> Result<Amount, Failure> {
    let negative = *value.sign == ast::SignedAmountSign::Minus1;
    if let ast::Amount::Product(product) = &*value.amount
        && let [each @ ast::Amount::Fixed(_), of] = product.factors.as_slice()
    {
        let each = ast::SignedAmount {
            sign: value.sign.clone(),
            amount: Box::new(each.clone()),
        };
        return per_object(&each, &cx.number(of)?);
    }
    if matches!(*value.amount, ast::Amount::X(_)) {
        let magnitude = bound.cloned().unwrap_or_else(Amount::announced_x);
        Ok(signed(magnitude, negative))
    } else {
        Ok(Amount::fixed(signed_fixed(value)?))
    }
}

fn signed(magnitude: Amount, negative: bool) -> Amount {
    if negative {
        Amount::negated(magnitude)
    } else {
        magnitude
    }
}
