//! Look and cast/play static permissions (CR 116.2a, 401.5, 702.34a).
use super::*;
use crate::rules::permits::{Place, either, exile_after, permits, zones};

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
pub(super) fn play_rules(
    permission: &ast::CardPlayInstruction,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    let guard = (permission.condition.as_deref())
        .map(condition)
        .transpose()?;
    if permission.timing.is_some() {
        return flash(permission, guard).map(|flash| vec![flash]);
    }
    let mut place = Place::Static(site);
    let permits = permits(&mut place, permission)?;
    if permits.iter().any(|one| one.cards != SetExpr::source()) {
        return Ok(on_battlefield(permits, guard));
    }
    // CR 113.6m: a card's permission to be cast works where the card is.
    let from = permission.from.as_deref();
    let zones = from.map_or_else(|| Ok(vec![]), |from| zones(&mut place, from))?;
    permits
        .into_iter()
        .zip(zones)
        .map(|(permit, zone)| {
            let functioning = match zone {
                kir::ZoneExpr::Graveyard { .. } => FunctioningZone::Graveyard,
                kir::ZoneExpr::Exile => FunctioningZone::Exile,
                _ => return Err(gap("play-permission:zone")),
            };
            Ok(rule(functioning, StaticRule::Permit(permit), guard.clone()))
        })
        .collect()
}

/// CR 601.3, 116.2a: "you may play a land or cast [a spell]" with one limit.
pub(super) fn either_rules(
    choice: &ast::StaticEffectPlayPermissionChoice,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    either(&mut Place::Static(site), choice).map(|permits| on_battlefield(permits, None))
}

fn on_battlefield(permits: Vec<kir::Permit>, guard: Option<Cond>) -> Vec<StaticAbility> {
    (permits.into_iter())
        .map(|permit| {
            rule(
                FunctioningZone::Battlefield,
                StaticRule::Permit(permit),
                guard.clone(),
            )
        })
        .collect()
}

/// CR 601.3c: "[player] may cast [spells] as though they had flash".
fn flash(
    permission: &ast::CardPlayInstruction,
    guard: Option<Cond>,
) -> Result<StaticAbility, Failure> {
    let ast::CardPlayInstruction {
        who,
        action: ast::CardPlayInstructionAction::Cast,
        what,
        from: None,
        from_among: None,
        alternative_cost: None,
        optional_alternative_cost: None,
        required_if_able: None,
        additional_costs: None,
        spell_abilities: None,
        timing: Some(_),
        using_keyword: None,
        as_adventure: None,
        occurrence: None,
        condition: _,
        use_limit: None,
        mana_payment: None,
        riders: None,
    } = permission
    else {
        return Err(gap("play-permission:zone-qualifier"));
    };
    let flash = StaticRule::CastAsThoughFlash {
        affects: scope(what, true)?,
        caster: player(who)?,
    };
    Ok(rule(FunctioningZone::Battlefield, flash, guard))
}

/// CR 614.1a: "If a spell cast this way would be put into your graveyard,
/// exile it instead" is what the permission just before it does to its
/// spells. `None` for any other replacement.
pub(super) fn exile_cast_spells(
    replacement: &ast::ReplacementInstruction,
    before: &mut [StaticAbility],
) -> Option<Result<(), Failure>> {
    let cast_this_way = matches!(
        crate::rules::move_replaced(replacement, None),
        Ok(crate::rules::MoveExile::CastSpell)
    );
    cast_this_way.then_some(())?;
    let permit = match before.last_mut().map(|ability| &mut ability.effect) {
        Some(StaticEffect::Rule {
            rule: StaticRule::Permit(permit),
            ..
        }) if permit.action == kir::PlayAction::Cast => Some(permit),
        _ => None,
    };
    Some(match exile_after(permit) {
        true => Ok(()),
        false => Err(gap("play-permission:rider:exile-instead")),
    })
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
        StaticRule::Permit(kir::Permit {
            spell: static_filter(&filter)?,
            ..kir::Permit::flashback(
                SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard {
                        of: PlayerExpr::static_controller(),
                    },
                    filter: Pred::default(),
                },
                PlayerExpr::static_controller(),
            )
        }),
        x.condition.as_deref().map(condition).transpose()?,
    )))
}
