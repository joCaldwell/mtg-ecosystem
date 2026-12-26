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
    let own_cast = cx.event.source_object(kir::EventObjectRole::Subject)
        && cx.event.names_spell(kir::EventObjectRole::Subject)
        && crate::references::names_source(&effect.what);
    let what = if own_cast {
        Ref::EventStackObject
    } else {
        counter::stack_reference(cx, &effect.what)?
    };
    let copier = cx.doer(&effect.who)?;
    let may_retarget = match &effect.retarget {
        Some(retarget) if retarget.optional.is_some() && cx.doer(&retarget.who)? == copier => true,
        None => false,
        Some(_) => return Err(step("copy-stack-object", "retarget_chooser")),
    };
    let exceptions =
        crate::rules::statics::copy_changes(effect.copy_exceptions.iter().flatten(), &|code| {
            step("copy-stack-object", &format!("except:{code}"))
        })?;
    let count = cx.number(&effect.count)?;
    let node = kir::Node::Do(Verb::CopyStackObject {
        what,
        copier,
        count,
        may_retarget,
        exceptions,
    });
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}
