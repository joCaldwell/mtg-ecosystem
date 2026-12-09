//! "Transform" (CR 701.27).
use super::*;

/// CR 701.27a,f: "transform this [permanent]" in the permanent's own
/// activated or triggered ability. The control layer peels "you may"
/// (CR 608.2d). Transforming another object, a set, or from a spell rejects.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    who: &ast::PlayerRef,
    optional: bool,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    if !matches!(who, ast::PlayerRef::You(_)) {
        return Err(step("transform", "player"));
    }
    if !crate::references::names_source(what)
        || !matches!(cx.context, Context::Activated | Context::Triggered)
    {
        return Err(step("transform", "operand"));
    }
    if optional {
        return Err(step("transform", "optional"));
    }
    Ok(cx.act(Verb::ChangeFace {
        what: Ref::Source,
        change: kir::FaceChange::OtherPrintedFace,
    }))
}
