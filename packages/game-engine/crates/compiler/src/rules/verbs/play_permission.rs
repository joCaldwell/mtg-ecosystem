//! CR 406.3, 611.2a-b: "you may play/cast [the exiled card(s)] this turn"
//! after an instruction exiled them face up, or face down once you looked at
//! them, whoever owns them (CR 108.3), or a permission on cards in your
//! graveyard. Exiled cards may be played "without paying their mana costs"
//! (CR 118.9), or mana may be spent on them as though of any color or type
//! (CR 609.4b, 118.14).
//! A grant on an object ends when it changes zones
//! (CR 400.7), so "for as long as it remains exiled" is an indefinite
//! permission on that object.
//! Playing a land this way is still a land play and casting still follows
//! the card's timing and costs (CR 305.2, 601.2, 601.3).
//! Other permission holders than you or the cards' owners, other alternative or extra costs, timing riders,
//! use limits and other durations reject by name.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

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
    if permission.timing.is_some() {
        let until = until(cx, duration)?;
        return install::flash(cx, permission, until)
            .unwrap_or_else(|| Err(operand("play_permission", "timing")));
    }
    let ast::CardPlayInstruction {
        who,
        action,
        what,
        from,
        from_among,
        alternative_cost,
        optional_alternative_cost,
        required_if_able,
        additional_costs,
        spell_abilities,
        timing,
        using_keyword,
        as_adventure,
        occurrence,
        condition,
        use_limit,
        mana_payment,
        riders,
    } = &**permission;
    for (field, present) in [
        (
            "optional_alternative_cost",
            optional_alternative_cost.is_some(),
        ),
        ("required_if_able", required_if_able.is_some()),
        ("additional_costs", additional_costs.is_some()),
        ("spell_abilities", spell_abilities.is_some()),
        ("timing", timing.is_some()),
        ("using_keyword", using_keyword.is_some()),
        ("as_adventure", as_adventure.is_some()),
        ("occurrence", occurrence.is_some()),
        ("condition", condition.is_some()),
        ("use_limit", use_limit.is_some()),
        ("riders", riders.is_some()),
    ] {
        if present {
            return Err(operand("play_permission", field));
        }
    }
    let cost = match alternative_cost.as_deref() {
        None => None,
        Some(ast::CardPlayInstructionAlternativeCost::WithoutManaCost(_)) => {
            Some(kir::PlayPrice::free())
        }
        Some(_) => return Err(operand("play_permission", "alternative_cost")),
    };
    let until = until(cx, duration)?;
    // "For as long as each of them remains exiled" is one permission per
    // card, which an incarnation-bound grant already is (CR 400.7).
    if duration_scope.is_some() && until != kir::Until::Indefinite {
        return Err(operand("play_permission", "duration_scope"));
    }
    let spend = mana_payment.map(|payment| match payment {
        ast::CardPlayInstructionManaPayment::AnyColor => kir::SpendAs::AnyColor,
        ast::CardPlayInstructionManaPayment::AnyType => kir::SpendAs::AnyType,
    });
    let action = match action {
        ast::CardPlayInstructionAction::Play => kir::PlayAction::Play,
        ast::CardPlayInstructionAction::Cast => kir::PlayAction::Cast,
    };
    // CR 601.3: "spells from among those exiled cards" is every one of them,
    // since a land card can't be cast (CR 305.9).
    let subject = match from_among {
        Some(cards) if action == kir::PlayAction::Cast && from.is_none() && any_spell(what) => {
            &**cards
        }
        Some(_) => return Err(operand("play_permission", "from_among")),
        None => &**what,
    };
    let result = match from {
        Some(_) => None,
        None => named::live(cx, subject)?,
    };
    let announced = |set: &SetExpr| {
        matches!(
            set,
            SetExpr::One {
                object: Ref::Target { .. }
            }
        )
    };
    let Some(set) = result.filter(|set| !announced(set)) else {
        if !matches!(**who, ast::PlayerRef::You(_)) {
            return Err(operand("play_permission_holder", variant(&**who)));
        }
        if cost.is_some() {
            return Err(operand("play_permission", "alternative_cost"));
        }
        if from_among.is_some() || spend.is_some() {
            return Err(operand("play_permission_subject", variant(subject)));
        }
        return from_graveyard(cx, what, from.as_deref(), action, until);
    };
    // CR 406.3: each of these exiles face up, or face down only cards you
    // looked at, which you may go on looking at.
    let set = match set {
        SetExpr::One {
            object: Ref::BoundVar { id },
        } if crate::operands::chosen_from().is_some_and(|from| from.exiled_by_step()) => {
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            }
        }
        set => set,
    };
    if !set.exiled_by_step() && !matches!(set, SetExpr::Pool { .. }) {
        return Err(operand("play_permission_subject", "not_exiled_in_view"));
    }
    let holder = match &**who {
        ast::PlayerRef::You(_) => kir::PlayHolder::You,
        // CR 108.3, 611.2a: "its owner may cast it", each card by its owner.
        ast::PlayerRef::Owner(owner) if owner.of == *what => kir::PlayHolder::Owner,
        _ => return Err(operand("play_permission_holder", variant(&**who))),
    };
    if let ast::EffectGrantPlayPermissionDuration::AsLongAs(bound) = &**duration
        && let ast::Condition::Remains(remains) = &*bound.condition
        && card_result::movement_mention(&remains.what, &kir::ZoneExpr::Exile).is_none()
    {
        return Err(operand("play_permission_duration", "remains_subject"));
    }
    Ok(cx.act(Verb::GrantPlay {
        what: set,
        action,
        holder,
        cost,
        spend,
        until,
    }))
}

/// "Spells", with nothing else said about them.
fn any_spell(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::Each(each)
        if each.filter.cls == Some(ast::ObjectFilterCls::Spell)
            && crate::operands::present_fields(&each.filter) == ["cls"])
}

fn from_graveyard(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    from: Option<&ast::CardPlayInstructionFrom>,
    action: kir::PlayAction,
    until: kir::Until,
) -> Result<Instruction, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let invalid = || operand("play_permission", "graveyard_origin_or_duration");
    let from = match from {
        Some(ast::CardPlayInstructionFrom::ZoneRef(zone)) => {
            if zone.zone != ast::Zone::Graveyard
                || zone.owner.as_deref() != Some(&Owner::Your)
                || zone.position.is_some()
                || zone.depth.is_some()
            {
                return Err(invalid());
            }
            Some(zone)
        }
        Some(_) => return Err(operand("play_permission", "from")),
        None => None,
    };
    let what = match (from, what) {
        // CR 400.7, 608.2b-c: “that card” names the announced
        // incarnation. Never choose a replacement on resolution.
        (None, ast::ObjectRef::That(mention))
            if action == kir::PlayAction::Cast
                && mention.plural.is_none()
                && card_result::bare_card_filter(&mention.filter) =>
        {
            let named = named::live(cx, what)?;
            let own = |target: &TargetSpec| target.is_own_graveyard();
            match named {
                Some(
                    set @ SetExpr::One {
                        object: Ref::Target { slot, .. },
                    },
                ) if cx.program.targets.get(slot as usize).is_some_and(own) => set,
                _ => return Err(operand("play_permission_subject", variant(what))),
            }
        }
        (Some(from), ast::ObjectRef::Target(target)) if target.filter.zone.is_none() => {
            let mut target = target.clone();
            target.filter.zone = Some(Box::new(ast::ZoneRef {
                zone: from.zone,
                position: None,
                depth: None,
                owner: from.owner.clone(),
            }));
            let slot = graveyard_target(cx, &ast::ObjectRef::Target(target), true)?;
            SetExpr::target(slot)
        }
        (Some(_), ast::ObjectRef::Each(group))
            if match action {
                kir::PlayAction::Cast => group.filter.cls == Some(ast::ObjectFilterCls::Spell),
                // CR 305.1: "play lands".
                kir::PlayAction::Play => {
                    crate::operands::present_fields(&group.filter) == ["types"]
                        && matches!(group.filter.types.as_deref(), Some([kind]) if kind == "land")
                }
            } =>
        {
            let thing = match action {
                kir::PlayAction::Cast => Thing::Spell,
                kir::PlayAction::Play => Thing::Card(None),
            };
            SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyard {
                    of: PlayerExpr::you(cx.context),
                },
                filter: cx.describe(&group.filter, thing)?,
            }
        }
        _ => return Err(operand("play_permission_subject", variant(what))),
    };
    if until != kir::Until::EndOfTurn {
        return Err(invalid());
    }
    Ok(cx.act(Verb::GrantPlay {
        what,
        action,
        holder: kir::PlayHolder::You,
        cost: None,
        spend: None,
        until,
    }))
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
