//! CR 107.3f, 608.2c: "[Starting with you, each player | you] may pay any
//! amount of mana", and the amount paid this way that later words read.
use super::*;

pub(super) fn lower(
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
    let payment = |cx: &StepCx<'_>, payer| {
        let x = cx.vars.bind();
        kir::Node::IfPays {
            payer,
            payment: kir::ResolutionCost::mana(kir::ManaRequirement {
                generic: Amount::Var {
                    of: Ref::BoundVar { id: x.id() },
                },
                colored: vec![],
                parts: vec![],
                hybrid_mana: vec![],
                contains_x: false,
            }),
            required: false,
            x: Some(kir::PaidX {
                var: x.id(),
                value: kir::PaidXValue::Chosen { maximum: None },
            }),
            times: None,
            node: Box::new(kir::Node::Seq(vec![])),
        }
    };
    let node = match pilot_player(cx, &pay.who)? {
        you if you.is_you() && !from_you => payment(cx, you),
        players @ PlayerExpr::EachPlayer => {
            let member = cx.vars.bind();
            let var = member.id();
            let payer = PlayerExpr::Is {
                who: Ref::BoundVar { id: var },
            };
            kir::Node::ForEach {
                var,
                over: kir::Domain::Players { players, from_you },
                body: Box::new(payment(cx, payer)),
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
