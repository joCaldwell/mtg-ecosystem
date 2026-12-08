//! CR 707.10: one player copies a spell or a triggered ability on the stack,
//! or a spell in a cast event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

fn player(cx: &mut StepCx<'_>, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    if matches!(who, ast::PlayerRef::ThatPlayer(_) | ast::PlayerRef::They(_)) {
        return referent::player(cx, who)?.ok_or_else(|| operand("player", "unresolved"));
    }
    lower_player_ref(cx.program, cx.slots, who.clone(), cx.context)
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectCopyStackObject,
) -> Result<Instruction, Failure> {
    let what = counter::stack_reference(cx, &effect.what)?;
    if let Ref::Target { slot } = what
        && matches!(&cx.program.targets[slot as usize].domain,
            TargetDomain::Stack { classes, .. } if classes.contains(&mtg_contracts::StackTargetClass::ActivatedAbility))
    {
        return Err(step("copy-stack-object", "activated_ability_operand"));
    }
    let copier = player(cx, &effect.who)?;
    let may_retarget = match &effect.retarget {
        Some(retarget) if retarget.optional.is_some() && player(cx, &retarget.who)? == copier => {
            true
        }
        None => false,
        Some(_) => return Err(step("copy-stack-object", "retarget_chooser")),
    };
    let count = kir::Amount::fixed(i64::from(
        fixed_count(&effect.count)
            .filter(|count| *count > 0)
            .ok_or_else(|| step("copy-stack-object", "count"))?,
    ));
    let node = kir::Node::Do(Verb::CopyStackObject {
        what,
        copier: copier.clone(),
        count,
        may_retarget,
    });
    let node = match (&effect.optional, &effect.decided_by) {
        (None, None) => node,
        (Some(_), Some(chooser)) if player(cx, chooser)? == copier => kir::Node::Optional {
            chooser: copier,
            node: Box::new(node),
        },
        (Some(_), None) if copier.is_you() => kir::Node::Optional {
            chooser: copier,
            node: Box::new(node),
        },
        _ => return Err(step("copy-stack-object", "copy_chooser")),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}
