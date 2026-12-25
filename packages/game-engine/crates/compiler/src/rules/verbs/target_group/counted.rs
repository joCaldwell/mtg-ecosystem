//! Steps whose operand announces several targets, and acting on a whole group.

use super::super::targets::target_number;
use super::super::{Failure, StepCx, lower_step, operand, reads_only};
use super::{divided_total, field, one_member, paid_count, printed_count};
use crate::ast;
use mtg_contracts::{
    Instruction, TargetNumber, TargetRoute,
    kir::{self, Amount, Context, PlayerExpr, Verb},
};

/// Lower one step whose operand announces a group of several targets, or
/// `None` when it announces no such group.
pub(in super::super) fn lower(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    let Some(printed) = field(&mut step.clone()).cloned() else {
        return Ok(None);
    };
    let Some((_, _, Some(selection))) = printed_count(&printed) else {
        return Ok(None);
    };
    let announced = cx.slots.get(selection).copied();
    let mut number = match announced {
        // The declaration announced this group and read its count.
        Some(slot) if paid_count(&printed).is_some() => {
            cx.program.targets[slot as usize].number.clone()
        }
        _ => match target_number(cx, &printed) {
            Ok(number) => number,
            Err(_) => return Ok(None),
        },
    };
    if !number.is_several() {
        return Ok(None);
    }
    let code = if number.is_optional() {
        "up_to"
    } else {
        "count"
    };
    // CR 601.2d: each target receives at least one, so there are at most as
    // many as the total, which is known as the division is announced.
    let divided = match divided_total(step) {
        Some(total) => {
            let total = cx.number(total)?;
            number = at_most(number, &total).ok_or_else(|| operand("target", "divided:total"))?;
            Some(total)
        }
        None => None,
    };
    if let Some(slot) = announced {
        let target = &mut cx.program.targets[slot as usize];
        if target.number != number {
            return Err(operand("target", format!("{code}:shared_announcement")));
        }
        target.number = TargetNumber::default();
    }
    let member = one_member(step);
    // CR 701.35a: a detained permanent is under two effects.
    let leaves = match &*member {
        ast::Effect::Detain(detain) => {
            reads_only(&member, &["what"])?;
            super::super::combat::detain(cx, &detain.what)?
        }
        _ => vec![lower_step(cx, &member)?],
    };
    let slot =
        *(cx.slots.get(selection)).ok_or_else(|| operand("target", format!("{code}:shape")))?;
    let target = &mut cx.program.targets[slot as usize];
    target.number = number.clone();
    crate::operands::share_graveyard(target, &printed)?;
    // CR 608.2f, 603.2c, 120.3, 613.7b: one instruction over several targets
    // affects every legal one at once, as one event or one effect with one
    // timestamp.
    let whole: Option<Vec<Instruction>> = leaves
        .iter()
        .map(|leaf| over_group(cx, leaf, slot))
        .collect();
    if let Some(total) = divided {
        let verb = whole
            .and_then(|whole| divide(&whole, slot))
            .ok_or_else(|| operand("target", "divided:shape"))?;
        if cx.program.division.is_some() {
            return Err(operand("target", "divided:shared"));
        }
        // The division is announced for object and any-target groups only.
        if !matches!(
            cx.program.targets[slot as usize].route(),
            Some(TargetRoute::Entity | TargetRoute::Object)
        ) {
            return Err(operand("target", "divided:route"));
        }
        cx.program.division = Some(kir::Division { total });
        return Ok(Some(vec![cx.act(verb)]));
    }
    if matches!(step, ast::Effect::Destroy(action) if action.optional.is_some())
        || matches!(step, ast::Effect::ExchangeControl(action) if action.optional.is_some())
    {
        let Some([Instruction::Kernel { node, source_block }]) =
            whole.and_then(|actions| <[Instruction; 1]>::try_from(actions).ok())
        else {
            return Err(operand("target", "optional_group"));
        };
        return Ok(Some(vec![Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                up_to: false,
                node: Box::new(node),
            },
            source_block,
        }]));
    }
    if whole.is_some() {
        return Ok(whole);
    }
    // Counters put on the targets apart would be a placement each, and damage
    // an event each (CR 603.2c, 120.3). A number read for one target can't
    // be read again for the next (CR 608.2h).
    let joint = match step {
        ast::Effect::PutCounters(_) => true,
        ast::Effect::Damage(_) => cx.context != Context::Spell,
        _ => cx.x_consumed,
    };
    let most = match number.fixed() {
        Some((_, most)) if !joint => most,
        _ => return Err(operand("target", format!("{code}:leaf"))),
    };
    // Each effect is done to one target after the other.
    let apart = |leaf: &Instruction| {
        let Instruction::Kernel { node, source_block } = leaf;
        (0..most)
            .map(|member| Instruction::Kernel {
                node: node.of_member(slot, member),
                source_block: *source_block,
            })
            .collect::<Vec<_>>()
    };
    Ok(Some(leaves.iter().flat_map(apart).collect()))
}

/// CR 601.2d: `number`, but no more than the divided `total`.
fn at_most(number: TargetNumber, total: &Amount) -> Option<TargetNumber> {
    let Some(total) = total.as_fixed() else {
        return (number.max.is_none() && number.is_optional())
            .then(|| TargetNumber::computed(total.clone(), true));
    };
    let total = total.to_u32()?;
    let least = number.min.as_fixed()?.to_u32()?;
    let most = match &number.max {
        Some(most) => most.as_fixed()?.to_u32()?.min(total),
        None => total,
    };
    (least <= most).then(|| TargetNumber::between(least, most))
}

/// CR 601.2d, 608.2b, 608.2f: the one damage event or counter placement over
/// the group, each legal pick given the share announced for it.
fn divide(whole: &[Instruction], slot: u32) -> Option<Verb> {
    let [whole] = whole else {
        return None;
    };
    let mut verb = whole.verb()?.clone();
    let share = Amount::Var {
        of: kir::Ref::DividedShare { slot },
    };
    match &mut verb {
        Verb::Damage { hits, .. } => match hits.as_mut_slice() {
            [hit] => hit.amount = share,
            _ => return None,
        },
        Verb::PutCounters { parts } => match parts.as_mut_slice() {
            [part] if part.amount == Amount::fixed(1) => part.amount = share,
            _ => return None,
        },
        _ => return None,
    }
    Some(verb)
}

/// The action on one target, done to every legal pick of the group at once,
/// or `None` when each pick needs an action of its own.
pub(super) fn over_group(cx: &StepCx<'_>, leaf: &Instruction, slot: u32) -> Option<Instruction> {
    let Instruction::Kernel { node, source_block } = leaf;
    let mut node = node.over_group(slot)?;
    // CR 608.2g: the legal picks are cast one at a time, in any order.
    if let kir::Node::Do(Verb::Play { any_number, .. }) = &mut node {
        *any_number = true;
    }
    (cx.program.whole_target_set(&node)).then_some(Instruction::Kernel {
        node,
        source_block: *source_block,
    })
}
