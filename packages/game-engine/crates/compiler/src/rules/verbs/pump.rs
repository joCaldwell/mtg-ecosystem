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
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    power: &ast::SignedAmount,
    toughness: &ast::SignedAmount,
    duration: &ast::Duration,
    for_each: Option<&ast::ObjectFilter>,
) -> Result<Instruction, Failure> {
    let bound = cx.bound_x();
    // CR 611.2a: the one duration mapping reads the printed words; the
    // checker admits a pump's durations (`ContinuousKind::admits_until`).
    let until = continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    let set = recipients(cx, what)?;
    let (power, toughness) = match (for_each, &bound) {
        (Some(_), Some(_)) => return Err(operand("forEach", "bound_x")),
        (Some(for_each), None) => {
            let one = ast::Amount::Fixed(Box::new(ast::AmountFixed { value: 1 }));
            // CR 608.2h: the count is read once, as the effect begins.
            let count = lower_for_each(for_each, &one, cx.context)?;
            (per_object(power, &count)?, per_object(toughness, &count)?)
        }
        (None, bound) => (
            delta(power, bound.as_ref())?,
            delta(toughness, bound.as_ref())?,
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
        let mut set = lower_board_set(what, cx.context)?;
        if let SetExpr::Matching { filter, .. } = &mut set {
            // CR 205.3m, 308.2: a controlled creature subtype proves creature
            // membership here because the admitted engine has no Kindred type.
            // A trailing source exclusion narrows that same set (CR 109.1).
            let atoms = filter.0.as_slice();
            let recipient = atoms
                .strip_suffix(&[Atom::IsNot {
                    object: Ref::Source,
                }])
                .unwrap_or(atoms);
            if let [Atom::Subtype { subtype }, Atom::ControlledBy { player }] = recipient
                && kir::is_creature_subtype(subtype)
                && *player == PlayerExpr::you(cx.context)
            {
                filter.0.insert(
                    0,
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                );
            }
        }
        set
    } else if crate::references::names_source(what) && cx.context != Context::Spell {
        kir::SetExpr::source()
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some(set) = referent::pronoun(cx, what)? {
        set
    } else if let Some(set) = referent::target_group(cx, what)? {
        // CR 608.2b: "they each get" names the announced group.
        set
    } else {
        kir::SetExpr::target(bind_printed_target(
            cx.program,
            cx.slots,
            what,
            TargetRequirement::Permanent,
        )?)
    })
}

/// CR 701.10a-c: doubling a creature's power or toughness gives it +X,
/// where X is that creature's own value as the effect begins, sign kept
/// (CR 107.1b). One change over the set fixed as it begins (CR 611.2c)
/// reads each member's value before any member changes. Tripling
/// (CR 701.11) and "X times" are refused by name.
pub(super) fn multiply(
    cx: &mut StepCx<'_>,
    e: &ast::EffectMultiplyPt,
) -> Result<Instruction, Failure> {
    use ast::{EffectMultiplyPtFactor as Factor, EffectMultiplyPtStat as Which};
    if e.times.is_some() {
        return Err(operand("multiply-pt", "times"));
    }
    if matches!(e.factor, Factor::Triple) {
        return Err(operand("multiply-pt", "triple"));
    }
    let duration = required("multiply-pt", &e.duration)?;
    let until = continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    let set = recipients(cx, &e.what)?;
    let gain = |stat: kir::Stat, doubled: bool| {
        if doubled {
            Amount::SignedStatOf {
                object: Ref::Recipient,
                stat,
            }
        } else {
            Amount::fixed(0)
        }
    };
    let power = gain(
        kir::Stat::Power,
        matches!(e.stat, Which::Power | Which::Both),
    );
    let toughness = gain(
        kir::Stat::Toughness,
        matches!(e.stat, Which::Toughness | Which::Both),
    );
    Ok(cx.act(continuous::effect(
        set,
        vec![kir::Change::PowerToughness { power, toughness }],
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
fn delta(value: &ast::SignedAmount, bound: Option<&Amount>) -> Result<Amount, Failure> {
    let negative = *value.sign == ast::SignedAmountSign::Minus1;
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
