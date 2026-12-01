//! "Gets +N/+N until end of turn" (CR 611.2c, 613.4c).
use super::*;

/// A signed P/T change until end of turn of a checked board set, the exact
/// source, one announced creature or the object a pronoun names (CR 608.2c:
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
    until_end_of_turn(duration)?;
    let set = if is_set(what) {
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
    } else if is_this_creature(what) {
        kir::SetExpr::source()
    } else if let Some(object) = attached_host(cx, what, true)? {
        SetExpr::One { object }
    } else if matches!(what, ast::ObjectRef::It(_) | ast::ObjectRef::That(_)) {
        match antecedent::permanent(cx, what)? {
            Ref::Target { slot } => SetExpr::target(slot),
            Ref::Source if cx.context != Context::Spell => SetExpr::source(),
            object @ Ref::EventObject { .. } => SetExpr::One { object },
            _ => return Err(operand("object", "pump:antecedent")),
        }
    } else {
        kir::SetExpr::target(bind_creature_target(cx.program, cx.slots, what)?)
    };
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
    match (power, toughness) {
        (kir::PumpDelta::Fixed { value: power }, kir::PumpDelta::Fixed { value: toughness }) => {
            Ok(Instruction::pump(set, power, toughness, cx.source_block))
        }
        (power, toughness) => Ok(cx.act(Verb::ModifyUntil {
            what: set,
            layer: kir::Layer::PowerToughnessModify,
            change: kir::Change::PowerToughnessX { power, toughness },
            until: kir::Until::EndOfTurn,
        })),
    }
}

/// CR 608.2h: "+N/+N for each [filter]" changes by N times the count; a
/// zero part stays fixed.
fn per_object(value: &ast::SignedAmount, count: &Amount) -> Result<kir::PumpDelta, Failure> {
    let n = signed_fixed(value)?;
    if n == Quantity::zero() {
        return Ok(kir::PumpDelta::Fixed { value: n });
    }
    let negative = n.is_negative();
    let mut factor = n;
    if negative {
        let mut positive = Quantity::zero();
        positive.subtract(&factor);
        factor = positive;
    }
    Ok(kir::PumpDelta::Counted {
        amount: if factor == Quantity::from(1) {
            count.clone()
        } else {
            Amount::Times {
                factor,
                of: Box::new(count.clone()),
            }
        },
        negative,
    })
}

fn delta(value: &ast::SignedAmount, bound: Option<&Amount>) -> Result<kir::PumpDelta, Failure> {
    let negative = *value.sign == ast::SignedAmountSign::Minus1;
    if matches!(*value.amount, ast::Amount::X(_)) {
        Ok(match bound {
            Some(amount) => kir::PumpDelta::Counted {
                amount: amount.clone(),
                negative,
            },
            None => kir::PumpDelta::X { negative },
        })
    } else {
        Ok(kir::PumpDelta::Fixed {
            value: signed_fixed(value)?,
        })
    }
}
