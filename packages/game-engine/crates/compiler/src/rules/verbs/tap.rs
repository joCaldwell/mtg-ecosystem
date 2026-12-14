//! "Tap" and "untap" (CR 701.26).
use super::*;

/// Tap the named or selected permanents (CR 701.26a).
pub(super) fn tap(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    if is_set(what) {
        let what = referent::board_set(cx, what)?;
        return Ok(cx.act(Verb::Tap { what }));
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::source(),
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::One { object },
        }));
    }
    if let Some(what) = referent::target_group(cx, what)? {
        return Ok(cx.act(Verb::Tap { what }));
    }
    if let Some(what) = card_result::continuous_result(cx, what)? {
        return Ok(cx.act(Verb::Tap { what }));
    }
    if let Some(what) = card_result::acted_selection(cx, what)? {
        return Ok(cx.act(Verb::Tap { what }));
    }
    if let Some(count) = bind_optional_target_group(cx.program, cx.slots, what)? {
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::Targets {
                slots: (0..count).collect(),
            },
        }));
    }
    let what = match referent::pronoun(cx, what)? {
        Some(set) => set,
        None => printed_set(cx, what, TargetRequirement::Permanent)?,
    };
    Ok(cx.act(Verb::Tap { what }))
}

/// Untap the named or selected permanents (CR 701.26b).
pub(super) fn untap(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    if is_set(what) {
        let what = referent::board_set(cx, what)?;
        return Ok(cx.act(Verb::Untap { what }));
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(cx.act(Verb::Untap {
            what: SetExpr::source(),
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Untap {
            what: SetExpr::One { object },
        }));
    }
    if let Some(what) = referent::target_group(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(what) = card_result::battlefield_result(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(what) = card_result::continuous_result(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(what) = card_result::acted_selection(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(count) = bind_optional_target_group(cx.program, cx.slots, what)? {
        return Ok(cx.act(Verb::Untap {
            what: SetExpr::Targets {
                slots: (0..count).collect(),
            },
        }));
    }
    let what = match referent::pronoun(cx, what)? {
        Some(set) => set,
        None => printed_set(cx, what, TargetRequirement::Permanent)?,
    };
    Ok(cx.act(Verb::Untap { what }))
}

/// CR 508.3a, 608.2h: tap status for the declaring opponent's live set.
pub(super) fn attacking_opponent_untap(
    cx: &mut StepCx<'_>,
    step: &ast::EffectVariant105,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let role = kir::EventPlayerRole::AttackingOpponent;
    let reject = || operand("untap_player", "attacking_opponent_nonland_set");
    let who = step.who.as_deref().ok_or_else(reject)?;
    let player = super::referent::player(cx, who)?.ok_or_else(reject)?;
    if player != PlayerExpr::event(role) {
        return Err(reject());
    }
    let ast::ObjectRef::All(group) = &*step.what else {
        return Err(reject());
    };
    let mut filter = (*group.filter).clone();
    if !matches!(
        filter.controlled_by.take().as_deref(),
        Some(ast::PlayerRef::They(_))
    ) || filter.cls != Some(ast::ObjectFilterCls::Permanent)
        || filter
            .non_types
            .as_deref()
            .is_none_or(|types| types != ["land"])
        || present_fields(&filter).len() != 2
    {
        return Err(reject());
    }
    let what = pilot_board_set(cx, &step.what, Some(&player))?;
    Ok(cx.act(Verb::Untap { what }))
}
