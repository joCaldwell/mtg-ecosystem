//! CR 406.3, 611.2a-b: "you may play/cast [cards] this turn", a permission
//! that lasts: on cards an instruction exiled face up, or face down once you
//! looked at them, whoever owns them (CR 108.3), or on cards in your
//! graveyard. A grant on an object ends when it changes zones (CR 400.7), so
//! "for as long as it remains exiled" is an indefinite permission on it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::rules::permits::{Place, permit};

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    grant: &ast::EffectGrantPlayPermission,
) -> Result<Instruction, Failure> {
    let ast::EffectGrantPlayPermission {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        permission,
        duration_scope,
    } = grant;
    for (field, present) in [
        ("optional", optional.is_some()),
        ("decided_by", decided_by.is_some()),
        ("starting_with", starting_with.is_some()),
        ("for_each", for_each.is_some()),
        ("for_each_beyond", for_each_beyond.is_some()),
        ("for_each_vote", for_each_vote.is_some()),
    ] {
        if present {
            return Err(operand("play_permission", field));
        }
    }
    let until = until(cx, duration)?;
    if permission.timing.is_some() {
        return install::flash(cx, permission, until)
            .unwrap_or_else(|| Err(operand("play_permission", "timing")));
    }
    // "For as long as each of them remains exiled" is one permission per
    // card, which an incarnation-bound grant already is (CR 400.7).
    if duration_scope.is_some() && until != kir::Until::Indefinite {
        return Err(operand("play_permission", "duration_scope"));
    }
    let permit = permit(Place::Lasting(cx), permission)?;
    if let ast::EffectGrantPlayPermissionDuration::AsLongAs(bound) = &**duration
        && let ast::Condition::Remains(remains) = &*bound.condition
        && card_result::movement_mention(&remains.what, &kir::ZoneExpr::Exile).is_none()
    {
        return Err(operand("play_permission_duration", "remains_subject"));
    }
    Ok(cx.act(Verb::Permit { permit, until }))
}

/// CR 406.3, 400.7: the exact cards earlier words name. Each was exiled face
/// up, or face down where you looked at it and may go on looking, or is the
/// announced card of your own graveyard.
pub(in crate::rules) fn lasting_cards(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<SetExpr, Failure> {
    let own_target = |cx: &StepCx<'_>, slot: u32| {
        (cx.program.targets.get(slot as usize)).is_some_and(TargetSpec::is_own_graveyard)
    };
    match named::live(cx, what)? {
        Some(SetExpr::One {
            object: Ref::BoundVar { id },
        }) if crate::operands::chosen_from().is_some_and(|from| from.exiled_by_step()) => {
            Ok(SetExpr::Pool {
                pool: Ref::BoundVar { id },
            })
        }
        // CR 608.2b-c: "that card" is the announced incarnation; never
        // choose a replacement on resolution.
        Some(
            set @ SetExpr::One {
                object: Ref::Target { slot, .. },
            },
        ) if own_target(cx, slot) => Ok(set),
        Some(set) if set.exiled_by_step() || matches!(set, SetExpr::Pool { .. }) => Ok(set),
        Some(_) => Err(operand("play_permission_subject", "not_exiled_in_view")),
        None => Err(operand("play_permission_subject", variant(what))),
    }
}

/// CR 601.2c: "target [card] in your graveyard".
pub(in crate::rules) fn permitted_target(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectRef,
) -> Result<SetExpr, Failure> {
    graveyard_target(cx, printed, true).map(SetExpr::target)
}

/// CR 514.2, 611.2a-b: the permission's end.
fn until(
    cx: &mut StepCx<'_>,
    duration: &ast::EffectGrantPlayPermissionDuration,
) -> Result<kir::Until, Failure> {
    use ast::EffectGrantPlayPermissionDuration as D;
    match duration {
        D::ThisTurn(_) | D::EndOfTurn(_) => Ok(kir::Until::EndOfTurn),
        D::EndOfYourNextTurn(_) => Ok(kir::Until::EndOfControllerNextTurn),
        // CR 500.4: "until your next end step", "until the beginning of your
        // next upkeep".
        D::YourNextEndStep(_) => Ok(kir::Until::ControllerNextStep {
            step: mtg_contracts::BeginningStep::End,
        }),
        D::YourNextUpkeep(_) => Ok(kir::Until::ControllerNextStep {
            step: mtg_contracts::BeginningStep::Upkeep,
        }),
        // CR 400.7: a new object in another zone has no permission.
        D::AsLongAs(condition) => match &*condition.condition {
            ast::Condition::Remains(remains)
                if remains.zone.zone == ast::Zone::Exile
                    && remains.zone.owner.is_none()
                    && remains.zone.position.is_none()
                    && remains.zone.depth.is_none() =>
            {
                Ok(kir::Until::Indefinite)
            }
            // CR 611.2b: a bound on the source or its controller ("for as
            // long as you control [this]"), never on the permitted card.
            other => continuous::as_long_as(cx, other, None)
                .map(|cond| kir::Until::AsLongAs { cond })
                .ok_or_else(|| operand("play_permission_duration", variant(other))),
        },
        other => Err(operand("play_permission_duration", variant(other))),
    }
}
