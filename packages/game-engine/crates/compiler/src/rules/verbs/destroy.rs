//! "Destroy" (CR 701.8, 701.19c).
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    regeneration_forbidden: bool,
) -> Result<Instruction, Failure> {
    // CR 608.2h, 701.19c: the prohibition applies to the entire
    // destruction event, regardless of how its permanents are selected.
    let what = if is_set(what) {
        referent::board_set(cx, what)?
    } else {
        named::acts_on(cx, what, TargetRequirement::Permanent)?
    };
    Ok(match what {
        SetExpr::One {
            object: Ref::Target { slot, .. },
        } => Instruction::destroy_target(slot, regeneration_forbidden, cx.source_block),
        what => cx.act(Verb::Destroy {
            what,
            regeneration_forbidden,
        }),
    })
}
