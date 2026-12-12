//! "Tap" and "untap" (CR 701.26).
use super::*;

/// Tap the named or selected permanents (CR 701.26a).
pub(super) fn tap(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    // CR 115.1a, 608.2h: the player is targeted; the creatures they
    // control are determined when the instruction resolves.
    if let ast::ObjectRef::All(all) = what
        && let Some(player @ ast::PlayerRef::TargetPlayer(_)) = all.filter.controlled_by.as_deref()
        && present_fields(&all.filter) == ["types", "controlled_by"]
        && matches!(all.filter.types.as_deref(), Some([kind]) if kind == "creature")
    {
        let player = lower_player_ref(cx.program, cx.slots, player.clone(), cx.context)?;
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::battlefield(Pred(vec![
                Atom::Type {
                    kind: CardKind::Creature,
                },
                Atom::ControlledBy { player },
            ])),
        }));
    }
    if is_set(what) {
        return Ok(cx.act(Verb::Tap {
            what: lower_board_set(what, cx.context)?,
        }));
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
        return Ok(cx.act(Verb::Untap {
            what: lower_board_set(what, cx.context)?,
        }));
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
    Ok(cx.act(Verb::Untap {
        what: SetExpr::battlefield(Pred(vec![
            Atom::NotType {
                kind: CardKind::Land,
            },
            Atom::ControlledBy { player },
        ])),
    }))
}
