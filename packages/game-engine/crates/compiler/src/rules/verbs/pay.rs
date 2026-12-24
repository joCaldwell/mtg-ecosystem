//! CR 118.12: a step that asks a player to pay, and the amount paid this way
//! that later words read.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::control::{any_player, printed_price};
use crate::references::PrintedX;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    pay: &ast::EffectPayCost,
) -> Result<Instruction, Failure> {
    if let [ast::Cost::ManaAmount(_)] = pay.costs.as_slice() {
        return any_mana(cx, s, pay);
    }
    let refused = |detail| step("pay-cost", detail);
    reads_only(
        s,
        &[
            "who",
            "optional",
            "decidedBy",
            "costs",
            "variableConstraints",
            "times",
        ],
    )?;
    if pay.decided_by.as_ref().is_some_and(|by| *by != pay.who) {
        return Err(refused("decider"));
    }
    let who = payer(cx, &pay.who)?;
    // CR 107.3: the payment's X, and the name under which the sentence that
    // reads it finds it.
    let named = price_x(cx, s)?;
    let (id, x) = named.unzip();
    let mut times = None;
    let price = if pay.times.is_some() {
        // CR 107.3f: the payer's X is how often it is paid.
        let x = x.ok_or_else(|| refused("times"))?;
        times = Some(kir::CostN::X);
        let mut price = printed_price(&pay.costs, None)?;
        price.0.iter_mut().for_each(|cost| cost.x = Some(x.clone()));
        price
    } else if x.is_none()
        && let Some(bound) = cx.x.clone()
    {
        cx.x_consumed = true;
        printed_price(&pay.costs, Some(kir::CostX::Is(bound)))?
    } else {
        match pay.costs.as_slice() {
            [ast::Cost::Sacrifice(cost)] if names_one(&cost.what) => {
                source(cx, kir::Act::Sacrifice, &cost.what)?
            }
            costs => printed_price(costs, x)?,
        }
    };
    // CR 118.3c: no one is made to pay mana.
    let must = pay.optional.is_none() && price.0.iter().all(|cost| cost.mana.is_none());
    let node = kir::Node::Pay(kir::Pay {
        who,
        price,
        must,
        times,
        first: false,
    });
    Ok(Instruction::Kernel {
        node: match id {
            Some(id) => node.keep(id),
            None => node,
        },
        source_block: cx.source_block,
    })
}

/// CR 118.12: a sacrifice or an exile the next sentence asks about is a cost
/// ([`crate::compose::control::object_payment`]).
pub(super) fn object(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let (who, price, must) = match s {
        ast::Effect::Sacrifice(sacrifice) => {
            let who = payer(cx, &sacrifice.who)?;
            let price = if names_one(&sacrifice.what) {
                source(cx, kir::Act::Sacrifice, &sacrifice.what)?
            } else {
                let what = sacrifice.what.clone();
                printed_price(
                    &[ast::Cost::Sacrifice(Box::new(ast::CostSacrifice { what }))],
                    None,
                )?
            };
            (who, price, sacrifice.optional.is_none())
        }
        ast::Effect::Exile(exile) => (
            PlayerExpr::you(cx.context),
            source(cx, kir::Act::Exile, &exile.what)?,
            true,
        ),
        _ => return Err(step("payment", "effect")),
    };
    Ok(Instruction::Kernel {
        node: kir::Node::Pay(kir::Pay {
            must,
            ..kir::Pay::may(who, price)
        }),
        source_block: cx.source_block,
    })
}

fn payer(cx: &mut StepCx<'_>, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    match any_player(who, cx.context) {
        Some(group) => Ok(group),
        None => pilot_player(cx, who),
    }
}

fn names_one(what: &ast::ObjectRef) -> bool {
    use ast::ObjectRef as O;
    matches!(what, O::It(_) | O::That(_) | O::This(_) | O::SelfObject(_))
}

/// CR 400.7: the source itself, while it is on the battlefield.
fn source(
    cx: &mut StepCx<'_>,
    act: kir::Act,
    what: &ast::ObjectRef,
) -> Result<kir::Price, Failure> {
    let what = pilot_object(cx, what)?;
    if what != Ref::Source {
        return Err(step("pay-cost", "object"));
    }
    Ok(kir::CostTerm::Things {
        act,
        what: kir::What::The(what),
    }
    .into())
}

/// CR 107.3c, 107.3f, 608.2h: the X the payment `s` prints, for the sentence
/// after it. That operand announces no target and reads no earlier step.
fn price_x(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Option<(u32, kir::CostX)>, Failure> {
    let Some(printed) = crate::references::printed_x(s) else {
        return Ok(None);
    };
    let targets = cx.program.targets.len();
    let mut lower = |amount: &ast::Amount| {
        let lowered = pilot_amount(cx, amount)?;
        if kir::amount_reads_past(&lowered) {
            return Err(operand("price_x", "linked_result_lifetime"));
        }
        if contains_x(&lowered) || cx.program.targets.len() != targets {
            return Err(operand("price_x", variant(amount)));
        }
        Ok(lowered)
    };
    let value = match printed {
        PrintedX::Chosen(most) => kir::CostX::Chosen {
            most: most.map(|most| lower(&most)).transpose()?,
        },
        PrintedX::Is(amount) => kir::CostX::Is(lower(&amount)?),
    };
    let id = cx.vars.names.next();
    crate::references::keep_x(s, id);
    Ok(Some((id, value)))
}

/// CR 107.3f, 608.2c: "[Starting with you, each player | you] may pay any
/// amount of mana".
fn any_mana(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    pay: &ast::EffectPayCost,
) -> Result<Instruction, Failure> {
    let refused = |detail| step("pay-cost", detail);
    reads_only(
        s,
        &["who", "optional", "decidedBy", "startingWith", "costs"],
    )?;
    let [ast::Cost::ManaAmount(mana)] = pay.costs.as_slice() else {
        return Err(refused("cost"));
    };
    if mana.unit.is_some()
        || !matches!(&*mana.amount, ast::Amount::Chosen(any)
            if any.minimum == 0 && any.maximum.is_none())
    {
        return Err(refused("amount"));
    }
    if pay.decided_by.as_ref().is_some_and(|by| *by != pay.who) {
        return Err(refused("decider"));
    }
    let from_you = match pay.starting_with.as_deref() {
        None => false,
        Some(who) if pilot_player(cx, who)?.is_you() => true,
        Some(_) => return Err(refused("starting_with")),
    };
    let payment = |payer| kir::Node::Pay(kir::Pay::any_mana(payer));
    let node = match pilot_player(cx, &pay.who)? {
        you if you.is_you() && !from_you => payment(you),
        players @ PlayerExpr::EachPlayer => {
            let member = cx.vars.bind();
            let var = member.id();
            let payer = PlayerExpr::Is {
                who: Ref::BoundVar { id: var },
            };
            kir::Node::ForEach {
                var,
                over: kir::Domain::Players { players, from_you },
                body: Box::new(payment(payer)),
            }
        }
        _ => return Err(refused("payer")),
    };
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}

/// CR 608.2h: "the total amount of mana paid this way": the number of the
/// block's last such payment.
pub(super) fn paid(
    cx: &mut StepCx<'_>,
    paid: &ast::AmountVariantManaPaid,
) -> Result<Amount, Failure> {
    let refused = || operand("amount", "mana_paid");
    let from = cx.floor.instructions;
    let at = (cx.program.instructions.iter().enumerate().skip(from))
        .rfind(|(_, Instruction::Kernel { node, source_block })| {
            node.pays_any() && *source_block == cx.source_block
        })
        .map(|(at, _)| at)
        .ok_or_else(refused)?;
    // What each payer paid alone is not kept.
    if paid.who.is_some() || paid.scope != ast::AmountVariantLifeChangeScope::ThisWay {
        return Err(refused());
    }
    Ok(Amount::Var {
        of: Ref::kept(card_result::keep(cx, at), kir::StepRole::Amount),
    })
}
