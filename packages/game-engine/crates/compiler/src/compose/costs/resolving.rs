//! CR 118.12: what an effect asks a player to pay as it resolves.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::Place;

/// `costs` together, or one of the alternatives they name (CR 118.12b), all
/// of it `for_each` of something. `x` is its {X} (CR 107.3).
pub(crate) fn price(
    at: &mut impl Place,
    costs: &[ast::Cost],
    for_each: Option<&ast::Amount>,
    x: Option<kir::CostX>,
) -> Result<kir::Price, Failure> {
    match costs {
        [ast::Cost::Choice(any)] if x.is_none() && for_each.is_none() => {
            let costs = (any.options.iter()).map(|costs| one(at, costs, None, None));
            Ok(kir::Price(costs.collect::<Result<_, _>>()?))
        }
        [ast::Cost::Forage(_)] if for_each.is_none() => Ok(kir::Price(forage().into())),
        costs => Ok(kir::Price(vec![one(at, costs, for_each, x)?])),
    }
}

fn one(
    at: &mut impl Place,
    costs: &[ast::Cost],
    for_each: Option<&ast::Amount>,
    x: Option<kir::CostX>,
) -> Result<kir::Cost, Failure> {
    let unread_x = || unsupported("compose.cost", "payment:x_unread");
    let mut price = kir::Cost {
        x,
        ..kir::Cost::default()
    };
    let mut reads_x = false;
    for cost in costs {
        if for_each.is_some() && !matches!((cost, costs), (ast::Cost::Mana(_), [_])) {
            return Err(multiplied());
        }
        let term = match cost {
            ast::Cost::Mana(mana) => {
                let printed = activation_mana(&mana.symbols, "compose.cost")
                    .map_err(|_| unsupported("compose.cost", "payment:mana_symbol"))?;
                if printed.xs > 0 && price.x.is_none() {
                    return Err(unread_x());
                }
                reads_x |= printed.xs > 0;
                let printed = match for_each.or(mana.multiplier.as_deref()) {
                    Some(each) => counted(at, printed, each)?,
                    None => printed,
                };
                price.mana = Some(match price.mana.take() {
                    None => printed,
                    Some(base) => beside(base, printed)?,
                });
                continue;
            }
            // "Any amount of mana", or as much generic mana as the text counts.
            ast::Cost::ManaAmount(mana) if mana.unit.is_none() && price.mana.is_none() => {
                price.mana = Some(match number(at, &mana.amount, &mut price.x)? {
                    CostN::X => {
                        reads_x = true;
                        kir::ManaPrice {
                            xs: 1,
                            ..kir::ManaPrice::default()
                        }
                    }
                    CostN::Is(amount) => kir::ManaPrice {
                        plus: Some(amount),
                        ..kir::ManaPrice::default()
                    },
                    _ => return Err(unread(cost)),
                });
                continue;
            }
            ast::Cost::PayLife(life) if life.multiplier.is_some() => return Err(multiplied()),
            ast::Cost::PayLife(life) => CostTerm::Life(number(at, &life.amount, &mut price.x)?),
            ast::Cost::Energy(pay) => CostTerm::Player {
                kind: kir::PlayerCounterKind::Energy,
                n: number(at, &pay.amount, &mut price.x)?,
            },
            ast::Cost::Mill(mill) => mill_term(mill)?,
            ast::Cost::Sacrifice(sacrifice) if named(at, &sacrifice.what)? => {
                source(kir::Act::Sacrifice)
            }
            ast::Cost::RemoveCounters(remove)
                if remove.distributed.is_none() && named(at, &remove.from)? =>
            {
                crate::rules::lower_remove_counter_cost(remove)?
            }
            _ => {
                let things = chosen::lower(cost)?;
                if things.count().is_none() && things.total().is_none() && !things.takes_all() {
                    return Err(unread(cost));
                }
                CostTerm::Things(things)
            }
        };
        reads_x |= term.number() == Some(&CostN::X);
        price.terms.push(term);
    }
    if reads_x != price.x.is_some() || price.mana.is_none() && price.terms.is_empty() {
        return Err(unread_x());
    }
    Ok(price)
}

/// CR 107.1b-c, 107.3, 608.2h: how much of one thing is paid. A number the
/// payer picks, or one the text measures, is the X of the payment, which later
/// words read as "that much".
fn number(
    at: &mut impl Place,
    amount: &ast::Amount,
    x: &mut Option<kir::CostX>,
) -> Result<CostN, Failure> {
    let defines = match amount {
        ast::Amount::X(_) => {
            return match x {
                Some(_) => Ok(CostN::X),
                None => Err(unsupported("compose.cost", "payment:x_unread")),
            };
        }
        ast::Amount::Fixed(_) => return Ok(CostN::of(fixed_positive_amount(amount)?)),
        // CR 107.1a: "half your life, rounded up".
        ast::Amount::Half(_) => return Ok(CostN::Is(crate::operands::lower_number(at, amount)?)),
        ast::Amount::Chosen(any) => {
            let most = any.maximum.as_deref();
            kir::CostX::Chosen {
                least: u32::try_from(any.minimum).ok(),
                most: (most.map(|most| crate::operands::lower_number(at, most))).transpose()?,
            }
        }
        measured => kir::CostX::Is(crate::operands::lower_number(at, measured)?),
    };
    match x.replace(defines) {
        None => Ok(CostN::X),
        Some(_) => Err(duplicate()),
    }
}

/// Whether `what` is the source and no choice (CR 400.7).
fn named(at: &mut impl Place, what: &ast::ObjectRef) -> Result<bool, Failure> {
    use ast::ObjectRef as O;
    if !matches!(what, O::It(_) | O::That(_) | O::This(_) | O::SelfObject(_)) {
        return Ok(false);
    }
    match at.object(what)? {
        kir::Ref::Source => Ok(true),
        _ => Err(unsupported("compose.cost", "payment:object")),
    }
}

/// CR 107.4b, 608.2h: "{N} for each": as much generic mana, counted.
fn counted(
    at: &mut impl Place,
    mana: kir::ManaPrice,
    each: &ast::Amount,
) -> Result<kir::ManaPrice, Failure> {
    let factor = mana.base.generic.clone();
    if mana != kir::ManaPrice::from(generic(factor.clone())) {
        return Err(unsupported("compose.cost", "payment:mana_symbol"));
    }
    let count = crate::operands::lower_number(at, each)?;
    let plus = match factor == Quantity::from(1) {
        true => count,
        false => kir::Amount::Times {
            factor,
            of: Box::new(count),
        },
    };
    Ok(kir::ManaPrice {
        plus: Some(plus),
        ..kir::ManaPrice::default()
    })
}

/// "{1} plus an additional {1} for each".
fn beside(base: kir::ManaPrice, more: kir::ManaPrice) -> Result<kir::ManaPrice, Failure> {
    let fixed = kir::ManaPrice::from(generic(base.base.generic.clone()));
    if base != fixed || more.plus.is_none() {
        return Err(duplicate());
    }
    Ok(kir::ManaPrice {
        base: base.base,
        ..more
    })
}

fn generic(generic: Quantity) -> ManaCost {
    ManaCost {
        generic,
        ..ManaCost::default()
    }
}
