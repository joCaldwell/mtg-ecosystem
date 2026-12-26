//! CR 118.12: a step that asks a player to pay, and the amount paid this way
//! that later words read.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::control::asked;
use crate::compose::costs::{asks_chosen_amount, resolving};
use crate::references::PrintedX;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    pay: &ast::EffectPayCost,
) -> Result<Instruction, Failure> {
    let refused = |detail| step("pay-cost", detail);
    reads_besides_offer(
        s,
        &[
            "who",
            "startingWith",
            "costs",
            "variableConstraints",
            "times",
        ],
    )?;
    if pay.decided_by.as_ref().is_some_and(|by| *by != pay.who) {
        return Err(refused("decider"));
    }
    if asks_chosen_amount(pay) {
        return chosen_amount(cx, pay);
    }
    if pay.starting_with.is_some() {
        return Err(refused("starting_with"));
    }
    let who = payer(cx, &pay.who)?;
    let x = price_x(cx, s)?;
    let mut times = None;
    let price = if pay.times.is_some() {
        // CR 107.3f: the payer's X is how often it is paid.
        let x = x.ok_or_else(|| refused("times"))?;
        times = Some(kir::CostN::X);
        let mut price = resolving(&mut at(cx), &pay.costs, None, None)?;
        price.0.iter_mut().for_each(|cost| cost.x = Some(x.clone()));
        price
    } else if x.is_none()
        && let Some(bound) = cx.bound_x()?
    {
        resolving(&mut at(cx), &pay.costs, None, Some(kir::CostX::Is(bound)))?
    } else {
        resolving(&mut at(cx), &pay.costs, None, x)?
    };
    let must = pay.optional.is_none();
    let node = kir::Node::Pay(kir::Pay {
        who,
        price,
        must,
        times,
        first: false,
    });
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}

/// CR 118.12: a sacrifice or an exile the next sentence asks about is a cost
/// ([`crate::compose::control::object_payment`]).
pub(super) fn object(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let (who, price, must) = match s {
        ast::Effect::Sacrifice(sacrifice) => {
            let who = payer(cx, &sacrifice.who)?;
            let price = self::sacrifice(cx, &sacrifice.what)?;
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
    match asked(who, cx.context) {
        Some(group) => Ok(group),
        None => cx.doer(who),
    }
}

fn at<'a, 'b>(cx: &'a mut StepCx<'b>) -> super::amounts::Step<'a, 'b> {
    super::amounts::Step {
        cx,
        subject: None,
        mover: None,
    }
}

/// The source itself, or permanents of the payer's choice.
fn sacrifice(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<kir::Price, Failure> {
    use ast::ObjectRef as O;
    if matches!(what, O::It(_) | O::That(_) | O::This(_) | O::SelfObject(_)) {
        return source(cx, kir::Act::Sacrifice, what);
    }
    let what = Box::new(what.clone());
    let cost = ast::Cost::Sacrifice(Box::new(ast::CostSacrifice { what }));
    resolving(&mut at(cx), &[cost], None, None)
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
    Ok(kir::CostTerm::The { act, what }.into())
}

/// CR 107.3c, 107.3f, 608.2h: the X the payment `s` prints, for the sentence
/// after it. That operand announces no target.
fn price_x(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Option<kir::CostX>, Failure> {
    let Some(printed) = crate::references::printed_x(s) else {
        return Ok(None);
    };
    let targets = cx.program.targets.len();
    let mut lower = |amount: &ast::Amount| {
        let lowered = cx.number(amount)?;
        if contains_x(&lowered) || cx.program.targets.len() != targets {
            return Err(operand("price_x", variant(amount)));
        }
        Ok(lowered)
    };
    Ok(Some(match printed {
        PrintedX::Chosen(most) => kir::CostX::Chosen {
            least: None,
            most: most.map(|most| lower(&most)).transpose()?,
        },
        PrintedX::Is(amount) => kir::CostX::Is(lower(&amount)?),
    }))
}

/// CR 107.3f, 608.2c: "[Starting with you, each player | you] may pay any
/// amount of [mana]", or "one or more".
fn chosen_amount(cx: &mut StepCx<'_>, pay: &ast::EffectPayCost) -> Result<Instruction, Failure> {
    let refused = |detail| step("pay-cost", detail);
    // CR 107.3f: a payment nobody may decline has no 0 that means "no".
    if pay.optional.is_none() || pay.times.is_some() || pay.variable_constraints.is_some() {
        return Err(refused("amount"));
    }
    let price = resolving(&mut at(cx), &pay.costs, None, None)?;
    let from_you = match pay.starting_with.as_deref() {
        None => false,
        Some(who) if cx.doer(who)?.is_you() => true,
        Some(_) => return Err(refused("starting_with")),
    };
    let payment = |payer| kir::Node::Pay(kir::Pay::may(payer, price));
    let node = match cx.doer(&pay.who)? {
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

/// CR 608.2h: "the total amount of mana paid this way", "the amount of {E}
/// paid this way": the number of the block's last payment of `energy` or mana.
pub(super) fn paid(
    cx: &mut StepCx<'_>,
    scope: ast::ObjectRelationEventResultScope,
    energy: bool,
) -> Result<Amount, Failure> {
    let refused = || operand("amount", "amount_paid");
    let from = cx.floor.instructions;
    let at = (cx.program.instructions.iter().enumerate().skip(from))
        .rfind(|(_, Instruction::Kernel { node, source_block })| {
            pays_amount(node, energy) && *source_block == cx.source_block
        })
        .map(|(at, _)| at)
        .ok_or_else(refused)?;
    if scope != ast::ObjectRelationEventResultScope::ThisWay {
        return Err(refused());
    }
    Ok(Amount::Var {
        of: Ref::kept(card_result::keep(cx, at), kir::StepRole::Amount),
    })
}

/// CR 107.3f: `node` asks for an amount of energy, or else of mana.
pub(crate) fn pays_amount(node: &kir::Node, energy: bool) -> bool {
    let pay = match node.unnamed() {
        kir::Node::ForEach { body, .. } => body.unnamed(),
        node => node,
    };
    let kir::Node::Pay(pay) = pay else {
        return false;
    };
    let paid = match pay.price.sole_term() {
        Some(term) => matches!(term, kir::CostTerm::Player { .. }) && energy,
        None => !energy,
    };
    paid && node.pays_amount()
}
