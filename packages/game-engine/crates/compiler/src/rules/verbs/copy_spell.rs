//! CR 707.10: one player copies a spell or ability on the stack, or a spell
//! in a cast event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
    // CR 113.7a, 707.10: "copy this spell" in the spell's own cast trigger
    // names the spell that event cast, even after it has left the stack.
    let own_cast = cx.event.source_object(kir::EventObjectRole::CastSpell)
        && crate::references::names_source(&effect.what);
    let what = if own_cast {
        Ref::EventStackObject
    } else {
        counter::stack_reference(cx, &effect.what)?
    };
    let copier = player(cx, &effect.who)?;
    let may_retarget = match &effect.retarget {
        Some(retarget) if retarget.optional.is_some() && player(cx, &retarget.who)? == copier => {
            true
        }
        None => false,
        Some(_) => return Err(step("copy-stack-object", "retarget_chooser")),
    };
    let count = cx.number(&effect.count)?;
    let node = kir::Node::Do(Verb::CopyStackObject {
        what,
        copier,
        count,
        may_retarget,
    });
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}
