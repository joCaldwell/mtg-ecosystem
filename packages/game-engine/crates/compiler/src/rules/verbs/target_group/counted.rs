//! Steps whose operand announces several targets, and acting on a whole group.

use super::super::targets::target_number;
use super::super::{Failure, StepCx, operand, reads_only, sentences::lower_leaf};
use super::{divided_total, field, paid_count, printed_count};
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
    // Lower the original operand under the complete announced quantity.
    // Never rewrite the AST count or temporarily narrow a shared slot.
    let outer = cx.group.replace((selection.clone(), number.clone()));
    let bare = step
        .modifiers()
        .optional
        .then(|| crate::references::copied(step, step.take_offer().1));
    let action = bare.as_deref().unwrap_or(step);
    let leaves = match action {
        ast::Effect::Detain(detain) => {
            reads_only(action, &["what"])?;
            super::super::combat::detain(cx, &detain.what)
        }
        _ => lower_leaf(cx, action).map(|leaf| vec![leaf]),
    };
    cx.group = outer;
    let leaves = leaves?;
    let slot = *cx
        .slots
        .get(selection)
        .ok_or_else(|| operand("target", "missing group"))?;
    if cx.program.targets[slot as usize].number != number {
        return Err(operand("target", "shared_announcement"));
    }
    apply(cx, step, slot, leaves, divided)
}

fn apply(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
    slot: u32,
    leaves: Vec<Instruction>,
    divided: Option<Amount>,
) -> Result<Option<Vec<Instruction>>, Failure> {
    let number = &cx.program.targets[slot as usize].number;
    let code = if number.is_optional() {
        "up_to"
    } else {
        "count"
    };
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
    if step.modifiers().optional {
        let Some([Instruction::Kernel { node, source_block }]) =
            whole.and_then(|actions| <[Instruction; 1]>::try_from(actions).ok())
        else {
            return Err(operand("target", "optional_group"));
        };
        let decider = match step.modifiers().decided_by {
            Some(who) => cx.doer(who)?,
            None => PlayerExpr::you(cx.context),
        };
        let node = crate::compose::control::offer(cx.vars, decider, node)?;
        return Ok(Some(vec![Instruction::Kernel { node, source_block }]));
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
    if let kir::Node::Do(Verb::Play { permit }) = &mut node {
        permit.uses = None;
    }
    (kir::group_action(cx.program, &node)).then_some(Instruction::Kernel {
        node,
        source_block: *source_block,
    })
}
