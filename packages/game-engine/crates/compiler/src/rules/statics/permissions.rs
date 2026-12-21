//! Look and cast/play static permissions (CR 116.2a, 401.5, 702.34a).
use super::*;

/// CR 401.5: a continuing private look at exactly the controller's top card.
/// CR 406.3, 607.2a: "You may look at cards exiled with this [permanent]".
pub(super) fn look_permission(permission: &ast::LookPermission) -> Result<StaticAbility, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top;
    if matches!(&*permission.who, ast::PlayerRef::You(_))
        && permission.top_library_changes.is_none()
        && matches!(permission.what.as_slice(), [ast::ObjectRef::Related(cards)]
            if cards.filter.cls == Some(ast::ObjectFilterCls::Card)
                && crate::operands::present_fields(&cards.filter) == ["cls"]
                && matches!(cards.relation.as_ref(), ast::ObjectRelation::LinkedExile(linked)
                    if linked.period.is_none() && linked.who.is_none()
                        && matches!(linked.source.as_ref(), ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_))))
    {
        return Ok(rule(
            FunctioningZone::Battlefield,
            StaticRule::LinkedExileLook,
            None,
        ));
    }
    if !matches!(&*permission.who, ast::PlayerRef::You(_))
        || permission.top_library_changes.is_none()
        || !matches!(permission.what.as_slice(), [ast::ObjectRef::LibraryCards(cards)]
            if cards.position == Top && one(&cards.count)
                && cards.of.zone == ast::Zone::Library && cards.of.depth.is_none()
                && cards.of.owner.as_deref() == Some(&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your) && cards.of.position.is_none())
    {
        return Err(gap("look-permission:library-top"));
    }
    Ok(library_top_look(
        PlayerExpr::static_controller(),
        kir::LookAudience::Holder,
    ))
}

pub(super) fn library_top_look(player: PlayerExpr, audience: kir::LookAudience) -> StaticAbility {
    rule(
        FunctioningZone::Battlefield,
        StaticRule::LookPermission { player, audience },
        None,
    )
}

pub(super) fn cast_permission(
    permission: &ast::CardPlayInstruction,
) -> Result<StaticAbility, Failure> {
    // "from among cards in graveyards that were put there from libraries
    // this turn": no play-permission rule reads a pool of cards yet.
    if permission.from_among.is_some() {
        return Err(gap("play-permission:from-among"));
    }
    let ast::CardPlayInstruction {
        who,
        action,
        what,
        from,
        from_among: None,
        alternative_cost,
        optional_alternative_cost: None,
        required_if_able: None,
        additional_costs,
        spell_abilities: None,
        timing,
        using_keyword: None,
        as_adventure: None,
        occurrence: None,
        condition: guard,
        use_limit,
        mana_payment: None,
        riders: None,
    } = permission
    else {
        return Err(gap("play-permission:qualifier"));
    };
    // CR 118.9, 601.2f: only a card's own graveyard permission states a cost.
    let cost = permission_cost(alternative_cost.as_deref(), additional_costs.as_deref())?;
    if cost.is_some()
        && (use_limit.is_some()
            || !matches!(from.as_deref(), Some(ast::CardPlayInstructionFrom::ZoneRef(zone))
                if zone.zone == ast::Zone::Graveyard))
    {
        return Err(gap("play-permission:qualifier"));
    }
    // CR 116.2a, 611.3a: an unlimited, uncosted permission to play or cast
    // each matching card on top of your library, or to play each matching
    // card in your graveyard; its condition is read at each offer.
    if let Some(ast::CardPlayInstructionFrom::ZoneRef(origin)) = from.as_deref()
        && let Some(zone) = match (&origin.zone, &origin.position) {
            (
                ast::Zone::Library,
                Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top),
            ) => Some(kir::PlayZone::OwnLibraryTop),
            (ast::Zone::Graveyard, None) if *action == ast::CardPlayInstructionAction::Play => {
                Some(kir::PlayZone::OwnGraveyard)
            }
            _ => None,
        }
        && origin.depth.is_none()
        && origin.owner.as_deref()
            == Some(&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your)
        && matches!(&**who, ast::PlayerRef::You(_))
        && timing.is_none()
        && use_limit.is_none()
        && cost.is_none()
        && let ast::ObjectRef::Each(each) = &**what
    {
        let action = match action {
            ast::CardPlayInstructionAction::Cast => kir::PlayAction::Cast,
            ast::CardPlayInstructionAction::Play => kir::PlayAction::Play,
        };
        return Ok(rule(
            FunctioningZone::Battlefield,
            StaticRule::PlayPermission {
                zone,
                affects: matching(&each.filter, action == kir::PlayAction::Cast)?,
                action,
                use_limit: None,
                cost: None,
            },
            guard.as_deref().map(condition).transpose()?,
        ));
    }
    if matches!(from.as_deref(), Some(ast::CardPlayInstructionFrom::ZoneRef(zone)) if zone.zone == ast::Zone::Library)
    {
        return Err(gap("play-permission:library-scope"));
    }
    if *action != ast::CardPlayInstructionAction::Cast {
        return Err(gap("play-permission:action"));
    }
    if let Some(from) = from {
        use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
        let ast::CardPlayInstructionFrom::ZoneRef(from) = from.as_ref() else {
            return Err(gap("play-permission:origin"));
        };
        if from.zone != ast::Zone::Graveyard
            || from.owner.as_deref() != Some(&Owner::Your)
            || from.position.is_some()
            || from.depth.is_some()
            || timing.is_some()
            || !matches!(who.as_ref(), ast::PlayerRef::You(_))
        {
            return Err(gap("play-permission:graveyard-scope"));
        }
        if let Some(use_limit) = use_limit {
            let ast::CardPlayInstructionUseLimit::Turn(limit) = use_limit.as_ref() else {
                return Err(gap("play-permission:turn-use-ledger"));
            };
            let ast::ObjectRef::Filter(what) = what.as_ref() else {
                return Err(gap("play-permission:limited-scope"));
            };
            let maximum = u32::try_from(limit.maximum)
                .ok()
                .filter(|maximum| *maximum > 0)
                .ok_or_else(|| gap("play-permission:turn-use-ledger"))?;
            if !matches!(&*what.count, ast::Amount::Fixed(n) if n.value == 1)
                || what.filter.cls != Some(ast::ObjectFilterCls::Spell)
            {
                return Err(gap("play-permission:turn-use-ledger"));
            }
            let Scope::Matching { filter, .. } = matching(&what.filter, true)? else {
                unreachable!("matching gives a matching scope")
            };
            return Ok(rule(
                FunctioningZone::Battlefield,
                StaticRule::PlayPermission {
                    zone: kir::PlayZone::OwnGraveyard,
                    affects: Scope::matching(filter),
                    action: kir::PlayAction::Cast,
                    use_limit: Some(kir::TurnUseLimit {
                        maximum,
                        only_your_turn: limit.during
                            == ast::CardPlayInstructionUseLimitTurnDuring::Your,
                    }),
                    cost: None,
                },
                guard.as_deref().map(condition).transpose()?,
            ));
        }
        // CR 201.5, 108.2: "this card" or "this [face type]" (the account's
        // source nouns) names the card itself; a spell, token, emblem or
        // ability is not a graveyard card.
        if !(matches!(what.as_ref(), ast::ObjectRef::This(this)
            if !matches!(this.noun.as_str(), "spell" | "token" | "emblem" | "ability"))
            && crate::references::names_source(what))
        {
            return Err(gap("play-permission:graveyard-scope"));
        }
        return Ok(rule(
            FunctioningZone::Graveyard,
            StaticRule::PlayPermission {
                zone: kir::PlayZone::OwnGraveyard,
                affects: Scope::Source,
                action: kir::PlayAction::Cast,
                use_limit: None,
                cost,
            },
            guard.as_deref().map(condition).transpose()?,
        ));
    }
    if timing.is_none() || use_limit.is_some() {
        return Err(gap("play-permission:qualifier"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::CastAsThoughFlash {
            affects: scope(what, true)?,
            caster: player(who)?,
        },
        guard.as_deref().map(condition).transpose()?,
    ))
}

/// CR 118.9, 601.2f-h: "by [cost] rather than paying its mana cost" or "by
/// [cost] in addition to paying its other costs". An alternative's mana
/// replaces the mana cost ({0} when it names none); X and hybrid reject.
fn permission_cost(
    alternative: Option<&ast::CardPlayInstructionAlternativeCost>,
    additional: Option<&[ast::Cost]>,
) -> Result<Option<kir::PermissionCost>, Failure> {
    let (alternative, costs) = match (alternative, additional) {
        (None, None) => return Ok(None),
        (Some(ast::CardPlayInstructionAlternativeCost::Pay(pay)), None) => (true, &pay.costs[..]),
        (None, Some(costs)) => (false, costs),
        _ => return Err(gap("play-permission:qualifier")),
    };
    let (terms, hybrid, x) = crate::compose::costs::announced_terms(costs)?;
    let terms = crate::compose::costs::printed_life(terms)?;
    if !hybrid.is_empty() || x > 0 {
        return Err(gap("play-permission:cost-announcement"));
    }
    let mut cost = kir::PermissionCost {
        alternative: alternative.then(|| {
            kir::PermissionMana::Cost(mtg_contracts::ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            })
        }),
        terms: vec![],
        exile_on_leave: false,
    };
    for term in terms.0 {
        match (term, &mut cost.alternative) {
            (CostTerm::Mana { cost: mana }, Some(paid)) => *paid = kir::PermissionMana::Cost(mana),
            (CostTerm::Mana { .. }, None) => return Err(gap("play-permission:cost")),
            (term, _) => cost.terms.push(term),
        }
    }
    Ok(Some(cost))
}

/// CR 702.34a, 118.9, 611.3a: "[cards] in your graveyard have flashback. The
/// flashback cost is equal to [its] mana cost." Each matching card may be
/// cast from its owner's graveyard for its own mana cost as an alternative
/// cost, and is exiled whenever it would leave the stack. `None` for any
/// other grant.
pub(super) fn granted_graveyard_flashback(
    x: &ast::StaticEffectModify,
) -> Result<Option<StaticAbility>, Failure> {
    let ast::ObjectRef::Each(each) = x.what.as_ref() else {
        return Ok(None);
    };
    let [ast::StaticModifier::Abilities(m)] = x.modifiers.as_slice() else {
        return Ok(None);
    };
    let [ast::GainedAbility::Keyword(granted)] = m.abilities.as_slice() else {
        return Ok(None);
    };
    let Some(defined) = granted.cost_definition.as_deref() else {
        return Ok(None);
    };
    if granted.keyword.keyword != "flashback"
        || m.for_each.is_some()
        || m.multiplier.is_some()
        || m.value_scope.is_some()
        || m.condition.is_some()
        || m.condition_scope.is_some()
        || granted.keyword.cost.is_some()
        || granted.protection_attachment_exception.is_some()
        || defined.reduced_by.is_some()
        || defined.additional.is_some()
        || each.filter.cls != Some(ast::ObjectFilterCls::Card)
        || !each
            .filter
            .zone
            .as_deref()
            .is_some_and(crate::compose::costs::your_graveyard)
    {
        return Err(gap("modifier:grant:cost-definition"));
    }
    let mut filter = each.filter.clone();
    filter.cls = None;
    filter.zone = None;
    Ok(Some(rule(
        FunctioningZone::Battlefield,
        StaticRule::PlayPermission {
            zone: kir::PlayZone::OwnGraveyard,
            affects: Scope::matching(static_filter(&filter)?),
            action: kir::PlayAction::Cast,
            use_limit: None,
            cost: Some(kir::PermissionCost {
                alternative: Some(kir::PermissionMana::OwnManaCost),
                terms: vec![],
                exile_on_leave: true,
            }),
        },
        x.condition.as_deref().map(condition).transpose()?,
    )))
}
