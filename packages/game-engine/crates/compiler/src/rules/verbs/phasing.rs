//! "Phases out" (CR 702.26).
use super::*;

/// CR 702.26b, d, g, h: the named permanents phase out as one event, so
/// an attachment whose host is in the same set phases out indirectly
/// with it.
pub(super) fn phase_out(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let what = referent::acted_on(cx, what)?;
    Ok(cx.act(Verb::PhaseOut { what }))
}
