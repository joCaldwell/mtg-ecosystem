//! CR 707.10: one player copies a spell or ability on the stack, or a spell
//! in a cast event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectCopyStackObject,
) -> Result<Instruction, Failure> {
    // CR 113.7a, 707.10: "copy this spell" in the spell's own cast trigger
    // names the spell that event cast, even after it has left the stack.
    let own_cast = cx.event.source_object(kir::EventObjectRole::CastSpell)
        && crate::references::names_source(&effect.what);
    let what = if own_cast {
        Ref::EventStackObject
    } else {
        counter::stack_reference(cx, &effect.what)?
    };
    let copier = cx.doer(&effect.who)?;
    let may_retarget = match &effect.retarget {
        Some(retarget) if retarget.optional.is_some() && cx.doer(&retarget.who)? == copier => {
            true
        }
        None => false,
        Some(_) => return Err(step("copy-stack-object", "retarget_chooser")),
    };
    let count = cx.number(&effect.count)?;
    let node = kir::Node::Do(Verb::CopyStackObject {
        what,
        copier: copier.clone(),
        count,
        may_retarget,
    });
    let node = match (&effect.optional, &effect.decided_by) {
        (None, None) => node,
        (Some(_), Some(chooser)) if cx.doer(chooser)? == copier => kir::Node::Optional {
            chooser: copier,
            up_to: false,
            node: Box::new(node),
        },
        (Some(_), None) if copier.is_you() => kir::Node::Optional {
            chooser: copier,
            up_to: false,
            node: Box::new(node),
        },
        _ => return Err(step("copy-stack-object", "copy_chooser")),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}
