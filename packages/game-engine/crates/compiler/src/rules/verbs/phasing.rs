//! "Phases out" (CR 702.26).
use super::*;

/// CR 702.26b, d, g, h: the named permanents phase out as one event, so
/// an attachment whose host is in the same set phases out indirectly
/// with it. The set is a board set, the source, its host, "it", or one
/// announced permanent or group of them.
pub(super) fn phase_out(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let what = if is_set(what) {
        referent::board_set(cx, what)?
    } else if crate::references::names_source(what) && cx.context != Context::Spell {
        SetExpr::source()
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some(group) = referent::target_group(cx, what)? {
        group
    } else if let Some(count) = bind_optional_target_group(cx.program, cx.slots, what)? {
        SetExpr::Targets {
            slots: (0..count).collect(),
        }
    } else if let Some(pronoun) = referent::pronoun(cx, what)? {
        pronoun
    } else {
        SetExpr::target(bind_printed_target(
            cx.program,
            cx.slots,
            what,
            TargetRequirement::Permanent,
        )?)
    };
    Ok(cx.act(Verb::PhaseOut { what }))
}
