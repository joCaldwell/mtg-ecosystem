//! What a description compares: power, toughness, mana value, counters,
//! and a value shared with something else (CR 107.1, 122.1, 208.1).
use super::*;

/// CR 702: a keyword a thing is said to have.
pub(crate) fn held_keyword(name: &str) -> Option<KeywordAbility> {
    spelled(match name {
        "first-strike" => "first strike",
        "double-strike" => "double strike",
        other => other,
    })
}

/// CR 208.1, 202.3, 608.2h: power, toughness or mana value compared with
/// a number read as the description is. Integers: "greater than N" is
/// "at least N+1" and "less than N" is "at most N-1" (CR 107.1).
pub(crate) fn bound(property: &ast::PropertyConstraint, value: Amount) -> Atom {
    use ast::PropertyConstraintProperty::{BasePower, BaseToughness, ManaValue, Power, Toughness};
    let (cmp, by) = match property.comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, 0),
        ast::ComparisonOp::Gt => (Cmp::AtLeast, 1),
        ast::ComparisonOp::Le => (Cmp::AtMost, 0),
        ast::ComparisonOp::Lt => (Cmp::AtMost, -1),
        ast::ComparisonOp::Eq => (Cmp::Exactly, 0),
    };
    let value = beyond(value, by);
    let base = matches!(property.property, BasePower | BaseToughness);
    match property.property {
        Power | BasePower => Atom::Power { cmp, value, base },
        Toughness | BaseToughness => Atom::Toughness { cmp, value, base },
        ManaValue => Atom::ManaValue { cmp, value },
    }
}

/// One more than `value`, or one less.
fn beyond(value: Amount, by: i64) -> Amount {
    match (value, by) {
        (value, 0) => value,
        (Amount::Fixed { mut value }, by) => {
            value.add(&Quantity::from(by));
            Amount::Fixed { value }
        }
        (value, 1) => Amount::Sum {
            terms: vec![value, Amount::fixed(1)],
        },
        (value, _) => Amount::Difference {
            minuend: Box::new(value),
            subtrahend: Box::new(Amount::fixed(1)),
        },
    }
}

/// CR 122.1: counters on the thing, as the description is read.
pub(crate) fn lower_counter_comparison(
    constraint: &ast::ObjectFilterCounterConstraintsItem,
    family: &str,
) -> Result<(Option<kir::CounterKind>, Cmp, Quantity), Failure> {
    use ast::ObjectFilterCounterConstraintsItemCounter as Kind;
    let counter = match &*constraint.counter {
        Kind::Any => None,
        Kind::CounterSpec(spec) => Some(
            object_counter_kind(&spec.r#type)
                .map_err(|_| operand(family, "counter_constraints:kind"))?,
        ),
    };
    let (cmp, bound) = fixed_comparison(&constraint.comparison, family, "counter_constraints")?;
    if bound < 0 {
        return Err(operand(family, "counter_constraints:negative"));
    }
    Ok((counter, cmp, bound.into()))
}

fn fixed_comparison(
    comparison: &ast::Comparison,
    family: &str,
    field: &str,
) -> Result<(Cmp, i64), Failure> {
    let ast::Amount::Fixed(bound) = &*comparison.value else {
        return Err(operand(
            family,
            format!("{field}:{}", variant(&*comparison.value)),
        ));
    };
    let bound = bound.value;
    let overflow = || operand(family, format!("{field}:bound"));
    // Integers: "less than N" is "at most N-1" (CR 107.1).
    Ok(match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, bound),
        ast::ComparisonOp::Gt => (Cmp::AtLeast, bound.checked_add(1).ok_or_else(overflow)?),
        ast::ComparisonOp::Le => (Cmp::AtMost, bound),
        ast::ComparisonOp::Lt => (Cmp::AtMost, bound.checked_sub(1).ok_or_else(overflow)?),
        ast::ComparisonOp::Eq => (Cmp::Exactly, bound),
    })
}

pub(crate) fn characteristic(
    printed: ast::SharedCharacteristic,
) -> Option<kir::SharedCharacteristic> {
    Some(match printed {
        ast::SharedCharacteristic::Name => kir::SharedCharacteristic::Name,
        ast::SharedCharacteristic::Color => kir::SharedCharacteristic::Color,
        ast::SharedCharacteristic::CreatureType => kir::SharedCharacteristic::CreatureType,
        ast::SharedCharacteristic::CardType => kir::SharedCharacteristic::CardType,
        _ => return None,
    })
}

/// CR 608.2h: "with lesser power", "with equal or lesser mana value": compared
/// with `than`, the one object the sentence is about.
pub(crate) fn implied_comparison(
    filter: &ast::ObjectFilter,
    than: Option<&Ref>,
) -> Result<Option<Atom>, Failure> {
    use ast::ObjectFilterImplicitComparisonAttribute as Attribute;
    use ast::ObjectFilterImplicitComparisonOp as Op;
    let Some(implied) = filter.implicit_comparison.as_deref() else {
        return Ok(None);
    };
    let object = than
        .cloned()
        .ok_or_else(|| operand("filter", "implicit_comparison"))?;
    let (cmp, by) = match implied.op {
        Op::Gt => (Cmp::AtLeast, 1),
        Op::Ge => (Cmp::AtLeast, 0),
        Op::Lt => (Cmp::AtMost, -1),
        Op::Le => (Cmp::AtMost, 0),
    };
    let stat = attribute_stat(implied.attribute);
    let value = beyond(Amount::StatOf { object, stat }, by);
    let base = false;
    Ok(Some(match implied.attribute {
        Attribute::Power => Atom::Power { cmp, value, base },
        Attribute::Toughness => Atom::Toughness { cmp, value, base },
        Attribute::ManaValue => Atom::ManaValue { cmp, value },
    }))
}
