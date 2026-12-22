//! "Phases out" and "remove from combat" (CR 702.26, 506.4).
use super::*;

/// CR 702.26b, d, g, h: the named permanents phase out as one event, so
/// an attachment whose host is in the same set phases out indirectly
/// with it.
pub(super) fn phase_out(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let what = permanents(cx, what)?;
    Ok(cx.act(Verb::PhaseOut { what }))
}

/// CR 506.4: the named permanents leave combat together.
pub(super) fn remove_from_combat(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Instruction, Failure> {
    let what = permanents(cx, what)?;
    Ok(cx.act(Verb::RemoveFromCombat { what }))
}

/// A board set, the source, its host, "it", or one announced permanent or
/// group of them.
fn permanents(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    Ok(if is_set(what) {
        referent::board_set(cx, what)?
    } else if crate::references::names_source(what) && cx.context != Context::Spell {
        SetExpr::source()
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        SetExpr::One { object }
    } else if let Some(group) = referent::target_group(cx, what)? {
        group
    } else if let Some(count) = cx.bind_optional_target_group(what)? {
        SetExpr::Targets {
            slots: (0..count).collect(),
        }
    } else if let Some(pronoun) = referent::pronoun(cx, what)? {
        pronoun
    } else {
        printed_set(cx, what, TargetRequirement::Permanent)?
    })
}
