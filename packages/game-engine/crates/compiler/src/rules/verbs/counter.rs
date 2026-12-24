//! CR 115.1, 202.3, 601.2c, 701.6: counter one announced stack object.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    let what = stack_reference(cx, what)?;
    Ok(cx.act(Verb::Counter { what }))
}

/// CR 201.5, 112.1, 115.1: a spell's self reference names its own
/// invocation; a cast-event antecedent names the spell in the event.
pub(super) fn stack_reference(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Ref, Failure> {
    if matches!(what, ast::ObjectRef::Target(_)) {
        return Ok(Ref::Target {
            slot: bind_stack_target(cx, what)?,
            member: None,
        });
    }
    if matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
        && cx.context == Context::Spell
    {
        return Ok(Ref::Source);
    }
    match referent::resolve(cx, what)? {
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        }
        | Ref::EventStackObject => Ok(Ref::EventStackObject),
        reference @ Ref::Target { slot, .. }
            if cx
                .program
                .targets
                .get(slot as usize)
                .is_some_and(|target| target.stack().is_some()) =>
        {
            Ok(reference)
        }
        _ => Err(operand("stack-object", "unproved_reference")),
    }
}

pub(super) fn bind_stack_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<u32, Failure> {
    let occurrence = || step("counter", "target occurrence");
    let ast::ObjectRef::Target(target) = what else {
        return Err(occurrence());
    };
    let ast::ObjectRefTarget {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: None,
        chosen_by: None,
        selection_id: Some(selection_id),
    } = &**target
    else {
        return Err(occurrence());
    };
    if fixed_count(count) != Some(1) {
        return Err(occurrence());
    }
    let things =
        crate::operands::stack_kinds(filter, &super::targets::target_reads(cx, filter, None))?;
    bind_target(cx.program, cx.slots, selection_id, things)
}
