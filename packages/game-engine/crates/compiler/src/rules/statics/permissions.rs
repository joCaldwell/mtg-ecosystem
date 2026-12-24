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

/// CR 601.3, 611.3a: "You may cast [spells] / play [cards] [from a zone]" as
/// one rule for each zone, or "you may cast [spells] as though they had
/// flash".
pub(super) fn cast_permission(
    permission: &ast::CardPlayInstruction,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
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
        riders,
    } = permission
    else {
        return Err(gap("play-permission:qualifier"));
    };
    let guard = guard.as_deref().map(condition).transpose()?;
    let cost = permission_cost(alternative_cost.as_deref(), additional_costs.as_deref())?;
    let action = match action {
        ast::CardPlayInstructionAction::Cast => kir::PlayAction::Cast,
        ast::CardPlayInstructionAction::Play => kir::PlayAction::Play,
    };
    let Some(from) = from.as_deref() else {
        if timing.is_none() || use_limit.is_some() || cost.is_some() || riders.is_some() {
            return Err(gap("play-permission:qualifier"));
        }
        if action != kir::PlayAction::Cast {
            return Err(gap("play-permission:action"));
        }
        let flash = StaticRule::CastAsThoughFlash {
            affects: scope(what, true)?,
            caster: player(who)?,
        };
        return Ok(vec![rule(FunctioningZone::Battlefield, flash, guard)]);
    };
    if timing.is_some() || !matches!(who.as_ref(), ast::PlayerRef::You(_)) {
        return Err(gap("play-permission:zone-qualifier"));
    }
    let riders = riders.as_deref().unwrap_or_default();
    let (functioning, affects, use_limit) = if own_card(what) {
        // CR 113.6m: a card's permission to be cast works where the card is.
        if use_limit.is_some() {
            return Err(gap("play-permission:limited-scope"));
        }
        (None, Scope::Source, None)
    } else {
        let limit = match use_limit.as_deref() {
            None => None,
            Some(ast::CardPlayInstructionUseLimit::Turn(limit)) => Some(limit),
            Some(_) => return Err(gap("play-permission:turn-use-ledger")),
        };
        let filter = one_or_each(what, limit.is_some())
            .ok_or_else(|| gap("play-permission:limited-scope"))?;
        (
            Some(FunctioningZone::Battlefield),
            matching(filter, action == kir::PlayAction::Cast)?,
            limit
                .map(|limit| turn_limit(limit.maximum, limit.during))
                .transpose()?,
        )
    };
    let riders = riders
        .iter()
        .map(|rider| permission_rider(rider, &affects, site))
        .collect::<Result<Vec<_>, _>>()?;
    play_zones(from)?
        .into_iter()
        .map(|zone| {
            let functioning = match (functioning, zone) {
                (Some(functioning), kir::PlayZone::OwnLibraryTop | kir::PlayZone::OwnGraveyard) => {
                    functioning
                }
                (None, kir::PlayZone::OwnGraveyard) => FunctioningZone::Graveyard,
                (None, kir::PlayZone::Exile) => FunctioningZone::Exile,
                _ => return Err(gap("play-permission:zone")),
            };
            let permission = StaticRule::PlayPermission {
                zone,
                affects: affects.clone(),
                action,
                use_limit,
                cost: cost.clone(),
                riders: riders.clone(),
            };
            Ok(rule(functioning, permission, guard.clone()))
        })
        .collect()
}

/// CR 201.5, 108.2: "this card" or "this [face type]" (the account's source
/// nouns) names the card itself; a spell, token, emblem or ability is no card
/// outside the battlefield.
fn own_card(what: &ast::ObjectRef) -> bool {
    matches!(what, ast::ObjectRef::This(this)
        if !matches!(this.noun.as_str(), "spell" | "token" | "emblem" | "ability"))
        && crate::references::names_source(what)
}

/// The zones "from your graveyard", "from the top of your library", "from
/// exile", or two of them, name.
fn play_zones(from: &ast::CardPlayInstructionFrom) -> Result<Vec<kir::PlayZone>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your;
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top;
    let read =
        |zone: ast::Zone, owner: Option<_>, position, depth: bool| match (zone, owner, position) {
            _ if depth => Err(gap("play-permission:zone")),
            (ast::Zone::Library, Some(&Your), Some(Top)) => Ok(kir::PlayZone::OwnLibraryTop),
            (ast::Zone::Graveyard, Some(&Your), None) => Ok(kir::PlayZone::OwnGraveyard),
            (ast::Zone::Exile, None, None) => Ok(kir::PlayZone::Exile),
            _ => Err(gap("play-permission:zone")),
        };
    match from {
        ast::CardPlayInstructionFrom::ZoneRef(x) => {
            read(x.zone, x.owner.as_deref(), x.position, x.depth.is_some()).map(|zone| vec![zone])
        }
        ast::CardPlayInstructionFrom::AnyOf(zones) => (zones.any_of.iter())
            .map(|x| read(x.zone, x.owner.as_deref(), x.position, x.depth.is_some()))
            .collect(),
    }
}

/// CR 601.3, 116.2a: "Once during each of your turns, you may play a land or
/// cast [a spell] from your graveyard." One rule and one use for both: a card
/// played as a land, or cast as a spell that is no land (CR 300.2a).
pub(super) fn play_or_cast(
    choice: &ast::StaticEffectPlayPermissionChoice,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    let refuse = |what: &str| gap(&format!("play-permission-choice:{what}"));
    let ast::StaticEffectPlayPermissionChoiceUseLimit::Variant(limit) = &*choice.use_limit else {
        return Err(refuse("use-limit"));
    };
    let ast::StaticEffectPlayPermissionChoiceUseLimitVariant::Turn(limit) = &**limit else {
        return Err(refuse("use-limit"));
    };
    let [land, spell] = choice.permissions.as_slice() else {
        return Err(refuse("members"));
    };
    if land.who != spell.who || land.from != spell.from || land.riders != spell.riders {
        return Err(refuse("members"));
    }
    let member = |permission: &ast::CardPlayInstruction, action, spell| {
        let ast::CardPlayInstruction {
            who,
            action: printed,
            what,
            from: Some(from),
            from_among: None,
            alternative_cost: None,
            optional_alternative_cost: None,
            required_if_able: None,
            additional_costs: None,
            spell_abilities: None,
            timing: None,
            using_keyword: None,
            as_adventure: None,
            occurrence: None,
            condition: None,
            use_limit: None,
            mana_payment: None,
            riders: _,
        } = permission
        else {
            return Err(refuse("qualifier"));
        };
        let filter = one_or_each(what, true).ok_or_else(|| refuse("scope"))?;
        if *printed != action
            || !matches!(**who, ast::PlayerRef::You(_))
            || play_zones(from)? != [kir::PlayZone::OwnGraveyard]
        {
            return Err(refuse("scope"));
        }
        let Scope::Matching { filter, .. } = matching(filter, spell)? else {
            unreachable!("matching gives a matching scope")
        };
        Ok(filter)
    };
    let kind = kir::Atom::Type {
        kind: CardKind::Land,
    };
    let lands = member(land, ast::CardPlayInstructionAction::Play, false)?;
    if !lands.0.contains(&kind) {
        return Err(refuse("land"));
    }
    let mut spells = member(spell, ast::CardPlayInstructionAction::Cast, true)?;
    spells.0.push(kir::Atom::NotType {
        kind: CardKind::Land,
    });
    let affects = Scope::matching(Pred(vec![kir::Atom::AnyOf {
        alternatives: vec![lands, spells],
    }]));
    let riders = (land.riders.iter().flatten())
        .map(|rider| permission_rider(rider, &affects, site))
        .collect::<Result<Vec<_>, _>>()?;
    let permission = StaticRule::PlayPermission {
        zone: kir::PlayZone::OwnGraveyard,
        affects,
        action: kir::PlayAction::Play,
        use_limit: Some(turn_limit(limit.maximum, limit.during)?),
        cost: None,
        riders,
    };
    Ok(rule(FunctioningZone::Battlefield, permission, None))
}

/// CR 611.3: "If you do, it enters with [counters] / gains [ability]": what a
/// play under the permission does to the card it plays.
fn permission_rider(
    rider: &ast::PermissionRider,
    affects: &Scope,
    site: &StaticSite<'_>,
) -> Result<kir::PermissionRider, Failure> {
    let refuse = |what: &str| gap(&format!("play-permission:rider:{what}"));
    let spell = |filter: Option<&ast::ObjectFilter>| -> Result<Pred, Failure> {
        let Some(filter) = filter else {
            return Ok(Pred::default());
        };
        let Scope::Matching { mut filter, .. } = matching(filter, true)? else {
            unreachable!("matching gives a matching scope")
        };
        // The printed noun may only repeat what the permission says.
        if let Scope::Matching { filter: played, .. } = affects {
            filter.0.retain(|atom| !played.0.contains(atom));
        }
        Ok(filter)
    };
    match rider {
        ast::PermissionRider::Entry(entry) => {
            let ast::PermissionRiderEntry {
                applies_to,
                tapped: None,
                counters: Some(counters),
            } = &**entry
            else {
                return Err(refuse("entry"));
            };
            let [one] = counters.as_slice() else {
                return Err(refuse("counters"));
            };
            let counter =
                object_counter_kind(&one.counter.r#type).map_err(|_| refuse("counter-kind"))?;
            let count = u32::try_from(fixed_value(&one.count)?).map_err(|_| refuse("counters"))?;
            if one.entrant_type.is_some() {
                return Err(refuse("counters"));
            }
            Ok(kir::PermissionRider::EntryCounters {
                counter,
                count,
                spell: spell(applies_to.as_deref())?,
            })
        }
        ast::PermissionRider::GainAbilities(gains) => {
            if !spell(gains.applies_to.as_deref())?.is_empty() {
                return Err(refuse("applies-to"));
            }
            let until = match gains.duration.as_deref() {
                None => kir::Until::Indefinite,
                Some(ast::Duration::EndOfTurn(_)) => kir::Until::EndOfTurn,
                Some(_) => return Err(refuse("duration")),
            };
            let [grant] = gains.abilities.as_slice() else {
                return Err(refuse("abilities"));
            };
            let change = match grant {
                // CR 611.2a: the effect of the play grants it, as a
                // resolving effect would, not the permission itself.
                ast::GainedAbility::Quoted(quote) => {
                    match crate::references::resolving_quoted(|| (site.quoted)(&quote.ability))? {
                        QuotedAbility::Triggered(ability) => Change::GrantAbility {
                            ability: GrantedAbility::Triggered(ability),
                        },
                        _ => return Err(refuse("abilities")),
                    }
                }
                other => Change::AddKeywords {
                    keywords: vec![keyword(other)?.into()],
                },
            };
            Ok(kir::PermissionRider::gains(change, until, site.block))
        }
        other => Err(refuse(&variant(other))),
    }
}

/// CR 614.1a: "If a spell cast this way would be put into your graveyard,
/// exile it instead" is what the permission just before it does to its
/// spells. `None` for any other replacement.
pub(super) fn exiled_instead(
    replacement: &ast::ReplacementInstruction,
    before: &mut [StaticAbility],
) -> Option<Result<(), Failure>> {
    let cast_this_way = matches!(
        crate::rules::move_replaced(replacement, None),
        Ok(crate::rules::MoveExile::CastSpell)
    );
    cast_this_way.then_some(())?;
    Some(match before.last_mut().map(|ability| &mut ability.effect) {
        Some(StaticEffect::Rule {
            rule:
                StaticRule::PlayPermission {
                    action: kir::PlayAction::Cast,
                    riders,
                    ..
                },
            ..
        }) if !riders.contains(&kir::PermissionRider::ExileInstead) => {
            riders.push(kir::PermissionRider::ExileInstead);
            Ok(())
        }
        _ => Err(gap("play-permission:rider:exile-instead")),
    })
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
    if each.filter.cast.is_some() {
        return Ok(None);
    }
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
            cost: Some(kir::PermissionCost::granted_flashback()),
            riders: vec![],
        },
        x.condition.as_deref().map(condition).transpose()?,
    )))
}
