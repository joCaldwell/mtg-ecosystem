//! Turn-step statics (CR 502.3, 614.10).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 502.3: "[permanents] don't untap during [their controller's] untap
/// step". "Your untap step" is that step only when the rule keeps its own
/// source tapped; an Aura's "enchanted creature … your untap step" names
/// another player's step and is refused.
pub(super) fn untap_step_skip(
    x: &ast::StaticEffectUntapStepSuppression,
) -> Result<StaticAbility, Failure> {
    use ast::UntapStepWindowOwner as Owner;
    let affects = scope(&x.what, false)?;
    let controllers_step = match &*x.step.owner {
        Owner::EachAffectedObjectsController => true,
        Owner::PlayerRef(who) => {
            matches!(&**who, ast::PlayerRef::You(_)) && affects == Scope::Source
        }
    };
    if x.step.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each || !controllers_step {
        return Err(gap("untap-step-suppression:owner"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        cant(
            affects,
            Deed::UntapInStep {
                next: false,
                yours: false,
            },
        ),
        None,
    ))
}

/// CR 502.3: "You may choose not to untap [this permanent] during your
/// untap step".
pub(super) fn optional_untap(x: &ast::StaticEffectOptionalUntap) -> Result<StaticAbility, Failure> {
    let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    if !you(&x.who) || !you(&x.step.owner) || scope(&x.what, false)? != Scope::Source {
        return Err(gap("optional-untap:scope"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::UntapStep {
            step: UntapStepRule::Optional,
        },
        None,
    ))
}

/// CR 502.3: "[permanents] untap during each other player's untap step".
/// "Each other player" is every player but the static's controller.
pub(super) fn untap_step_join(
    x: &ast::StaticEffectUntapDuringStep,
) -> Result<StaticAbility, Failure> {
    let ast::PlayerRef::Filtered(owner) = &*x.step.owner else {
        return Err(gap("untap-during-step:owner"));
    };
    if owner.random.is_some()
        || !matches!(*owner.base, ast::PlayerRef::EachPlayer(_))
        || crate::operands::player_filter_fields(&owner.filter) != ["otherThan"]
        || !matches!(
            owner.filter.other_than.as_deref(),
            Some(ast::PlayerRef::You(_))
        )
    {
        return Err(gap("untap-during-step:owner"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::UntapStep {
            step: UntapStepRule::Join {
                affects: scope(&x.what, false)?,
                players: PlayerExpr::each_other_than(PlayerExpr::static_controller()),
            },
        },
        None,
    ))
}

/// CR 502.3, 101.2: "players can't untap more than N [permanents] during
/// their untap steps" binds each player's own step; "you can't" binds the
/// source's controller's.
pub(super) fn untap_step_limit(
    x: &ast::StaticEffectUntapStepLimit,
) -> Result<StaticAbility, Failure> {
    let players = match &*x.who {
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::You(_) => PlayerExpr::static_controller(),
        _ => return Err(gap("untap-step-limit:who")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::UntapStep {
            step: UntapStepRule::Limit {
                players,
                filter: Printed::rule().describe(&x.what, Thing::Permanent)?,
                maximum: fixed_nonnegative(&x.maximum)?,
            },
        },
        None,
    ))
}

/// CR 614.10, 109.5: "Skip your draw step", "Players skip their untap steps".
pub(super) fn step_skip(x: &ast::StaticEffectSkipTime) -> Result<StaticAbility, Failure> {
    let player = match &*x.who {
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::You(_) => PlayerExpr::static_controller(),
        _ => return Err(gap("skip-time:who")),
    };
    let what = crate::rules::verbs::skip::part(&x.what)
        .filter(|what| *what != kir::TurnPart::Turn)
        .ok_or_else(|| gap("skip-time:what"))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::Skip { player, what },
        None,
    ))
}

/// CR 614.10: "If a player would begin an extra turn, that player skips that
/// turn instead."
pub(super) fn extra_turn_skip(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventBeginTime,
) -> Result<StaticAbility, Failure> {
    let ast::ReplacementEventBeginTime { who, what, extra } = event;
    if !matches!(&**what, ast::SkippableTime::Turn(_)) || extra.is_none() {
        return Err(gap("replacement:begin-time:what"));
    }
    if replacement.optional.is_some()
        || replacement.condition.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || !matches!(
            &*replacement.replace,
            ast::ReplacementInstructionReplace::Skip(skip) if skip.after.is_none()
        )
    {
        return Err(gap("replacement:begin-time:qualifier"));
    }
    let player = match &**who {
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::You(_) => PlayerExpr::static_controller(),
        _ => return Err(gap("replacement:begin-time:who")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::Skip {
            player,
            what: kir::TurnPart::ExtraTurn,
        },
        None,
    ))
}

/// CR 106.4, 614.1a: "If you would lose unspent mana, that mana becomes
/// colorless instead."
pub(super) fn mana_kept_as(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventLoseUnspentMana,
) -> Result<StaticAbility, Failure> {
    let ast::ReplacementInstructionReplace::KeepMana(kept) = &*replacement.replace else {
        return Err(gap("replacement:lose-unspent-mana:replace"));
    };
    if replacement.optional.is_some()
        || replacement.condition.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
    {
        return Err(gap("replacement:lose-unspent-mana:qualifier"));
    }
    let becomes = serde_json::from_value(kept.r#as.symbol.as_str().into())
        .map_err(|_| gap("replacement:lose-unspent-mana:symbol"))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::UnspentMana {
            player: whom(&event.who)?,
            mana: ManaTest::ANY,
            becomes: Some(becomes),
        },
        None,
    ))
}

/// CR 609.4b: "You may spend mana as though it were mana of any color to
/// [purchase]", or on anything.
pub(super) fn mana_spending(
    spending: &ast::StaticEffectManaSpending,
) -> Result<StaticAbility, Failure> {
    let spend = match &*spending.r#as {
        _ if spending.mana.is_some() => return Err(gap("mana-spending:mana")),
        ast::StaticEffectManaSpendingAs::AnyColor => kir::SpendAs::AnyColor,
        ast::StaticEffectManaSpendingAs::AnyType => kir::SpendAs::AnyType,
        ast::StaticEffectManaSpendingAs::Color(_) => return Err(gap("mana-spending:as")),
    };
    let on = spending.uses.as_deref().unwrap_or_default();
    Ok(rule(
        FunctioningZone::Battlefield,
        Rule::SpendMana {
            player: whom(&spending.who)?,
            on: crate::rules::activations::spend_purchases(on)?,
            spend,
        },
        None,
    ))
}
