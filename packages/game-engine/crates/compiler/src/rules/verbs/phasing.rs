//! "Phases out" and "remove from combat" (CR 702.26, 506.4).
use super::*;

/// CR 702.26b, d, g, h: the named permanents phase out as one event, so
/// an attachment whose host is in the same set phases out indirectly
/// with it.
pub(super) fn phase_out(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let what = named::acts_on(cx, what, TargetRequirement::Permanent)?;
    Ok(cx.act(Verb::PhaseOut { what }))
}
