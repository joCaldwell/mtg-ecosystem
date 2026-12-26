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

/// CR 613.4b: the base side reads layer 7b, the other the final value.
/// Put the base on the left so both come from the same candidate.
pub(super) fn property_bound(
    property: &ast::PropertyConstraint,
    at: &mut dyn Place,
) -> Result<Atom, Failure> {
    use ast::ComparisonOp::*;
    use ast::PropertyConstraintProperty::{BasePower, BaseToughness, Power, Toughness};
    if let ast::Amount::Attribute(own) = &*property.comparison.value
        && crate::references::describes(&own.of)
        && matches!(own.attribute, BasePower | BaseToughness)
        && matches!(property.property, Power | Toughness)
    {
        let mut reversed = property.clone();
        reversed.property = own.attribute;
        reversed.comparison.op = match property.comparison.op {
            Gt => Lt,
            Ge => Le,
            Lt => Gt,
            Le => Ge,
            Eq => Eq,
        };
        let stat = if property.property == Power {
            kir::Stat::Power
        } else {
            kir::Stat::Toughness
        };
        return Ok(bound(
            &reversed,
            Amount::StatOf {
                object: Ref::Described,
                stat,
            },
        ));
    }
    Ok(bound(
        property,
        lower_number(at, &property.comparison.value)?,
    ))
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
        // CR 608.2d: only the step that asks for the kind knows it.
        Kind::ThatKind => return Err(operand(family, "counter_constraints:that_kind")),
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

pub(crate) fn fixed_comparison(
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
    printed: ast::ComparedSharesCharacteristic,
) -> Option<kir::SharedCharacteristic> {
    use ast::ComparedSharesCharacteristic as Printed;
    Some(match printed {
        Printed::Name => kir::SharedCharacteristic::Name,
        Printed::Color => kir::SharedCharacteristic::Color,
        Printed::CreatureType => kir::SharedCharacteristic::CreatureType,
        Printed::CardType => kir::SharedCharacteristic::CardType,
        Printed::LandType | Printed::PermanentType | Printed::Controller => return None,
    })
}

/// CR 201.2a, 608.2h: what a described thing has in common with the others the
/// words name, or how it ranks against an implicit object, the one object the
/// sentence is about, where they name none ("with lesser power").
pub(crate) fn comparison<P: Place + ?Sized>(
    how: &ast::Compared,
    filter: &ast::ObjectFilter,
    index: usize,
    at: &mut P,
) -> Result<Atom, Failure> {
    use ast::{Compared, ComparedRanksAttribute as Attribute, ComparedRanksOp as Op};
    let refused = || operand("describe", "compared");
    let implied_object = |at: &mut P| {
        let named = crate::references::compared(filter, index).ok_or_else(refused)?;
        at.implicit(&named)
    };
    let set = |at: &mut P, with: &ast::CharacteristicOperand| match with {
        ast::CharacteristicOperand::Unstated(_) => Ok(SetExpr::One {
            object: implied_object(at)?,
        }),
        with => at.shared(with),
    };
    let implied = match how {
        Compared::Not(not) => {
            let Compared::Shares(shared) = &*not.of else {
                return Err(refused());
            };
            // Excluding the candidate from a comparison set needs a separate
            // binding. Do not let "another" exclude the source instead.
            if matches!(&*shared.with, ast::CharacteristicOperand::MatchingSet(set) if set.filter.other.is_some())
            {
                return Err(refused());
            }
            return Ok(Atom::isnt(comparison(&not.of, filter, index, at)?));
        }
        Compared::Shares(shared)
            if shared.among.is_none()
                && shared.characteristic == ast::ComparedSharesCharacteristic::Controller =>
        {
            let SetExpr::One { object } = set(at, &shared.with)? else {
                return Err(refused());
            };
            return Ok(Atom::ControlledBy {
                player: PlayerExpr::ControllerOf { object },
            });
        }
        Compared::Shares(shared) if shared.among.is_none() => {
            return Ok(Atom::SharesValue {
                characteristic: characteristic(shared.characteristic).ok_or_else(refused)?,
                set: set(at, &shared.with)?,
            });
        }
        Compared::Ranks(implied) => implied,
        _ => return Err(refused()),
    };
    let object = implied_object(at)?;
    let (cmp, by) = match implied.op {
        Op::Gt => (Cmp::AtLeast, 1),
        Op::Ge => (Cmp::AtLeast, 0),
        Op::Lt => (Cmp::AtMost, -1),
        Op::Le => (Cmp::AtMost, 0),
    };
    let stat = attribute_stat(implied.attribute);
    let value = beyond(Amount::StatOf { object, stat }, by);
    let base = false;
    Ok(match implied.attribute {
        Attribute::Power => Atom::Power { cmp, value, base },
        Attribute::Toughness => Atom::Toughness { cmp, value, base },
        Attribute::ManaValue => Atom::ManaValue { cmp, value },
    })
}
