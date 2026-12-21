//! Spell grants: abilities statics give to spells as they are cast (CR 113.10, 601.2i, 611.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::SpellRuleGift;

/// "[Spells] [caster] cast": the spell filter and its cast clause of a
/// static that modifies spells as they are cast.
pub(super) fn cast_spells(
    what: &ast::ObjectRef,
) -> Option<(&ast::ObjectFilter, &ast::ObjectFilterCast)> {
    let filter = match what {
        ast::ObjectRef::Each(x) => &*x.filter,
        ast::ObjectRef::All(x) => &*x.filter,
        _ => return None,
    };
    (filter.cls == Some(ast::ObjectFilterCls::Spell))
        .then_some(())
        .and(filter.cast.as_deref())
        .map(|cast| (filter, cast))
}

/// CR 702.1: the keyword instances a static grants to permanents or to
/// spells as they are cast ([`spell_ability_grant`],
/// [`cast_spell_abilities`]), at any conditional depth, so a face's
/// printed triggered keywords account for them.
pub(crate) fn static_grant_keywords(effect: &ast::StaticEffect) -> Vec<&ast::KeywordInstance> {
    match effect {
        ast::StaticEffect::Modify(x) => x
            .modifiers
            .iter()
            .flat_map(|modifier| match modifier {
                ast::StaticModifier::Abilities(m) => m.abilities.as_slice(),
                _ => &[],
            })
            .filter_map(|grant| match grant {
                ast::GainedAbility::Keyword(g) => Some(&*g.keyword),
                _ => None,
            })
            .collect(),
        ast::StaticEffect::CastSpellAbilities(x) => x
            .abilities
            .iter()
            .filter_map(|grant| match grant {
                ast::GainedAbility::Keyword(g) => Some(&*g.keyword),
                _ => None,
            })
            .collect(),
        ast::StaticEffect::Conditional(x) => static_grant_keywords(&x.effect),
        _ => vec![],
    }
}

/// CR 113.10, 601.2i, 611.3a: "[spells] [caster] cast [from zone] have
/// [cast keyword]": one rule per granted keyword, each the keyword's own
/// cast trigger on every matching spell (CR 702.40a, 702.85a). Storm is
/// granted only when the filter keeps every permanent spell out, as a
/// printed storm is; any other granted ability, a condition and a filter
/// the cast reader can't read reject by name.
pub(super) fn spell_ability_grant(
    x: &ast::StaticEffectModify,
    filter: &ast::ObjectFilter,
    cast: &ast::ObjectFilterCast,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    if x.condition.is_some() {
        return Err(gap("spell-grant:condition"));
    }
    let [ast::StaticModifier::Abilities(m)] = x.modifiers.as_slice() else {
        return Err(gap("spell-grant:modifier"));
    };
    if m.for_each.is_some()
        || m.multiplier.is_some()
        || m.value_scope.is_some()
        || m.condition.is_some()
        || m.condition_scope.is_some()
    {
        return Err(gap("modifier:qualified"));
    }
    let caster = player(&cast.by)?;
    let from = cast
        .from
        .as_deref()
        .map(|zone| cast_zone(zone, &caster))
        .transpose()?;
    let mut filter = filter.clone();
    filter.cls = None;
    filter.cast = None;
    let spells = static_filter(&filter)?;
    if !kir::cast_spell_filter_admitted(&spells) {
        return Err(gap("spell-grant:spell-filter"));
    }
    let permanent = !instant_or_sorcery(&spells);
    let gifts = granted_cast_triggers(&m.abilities, permanent, site.block)?;
    // A tap payment is read before X is announced (a cast's hint), so its
    // filter reads characteristics alone.
    if gifts
        .iter()
        .any(|gift| matches!(gift, SpellRuleGift::TapPayment { .. }))
        && !spells.0.iter().all(kir::Atom::is_characteristic)
    {
        return Err(gap("spell-grant:tap-payment:mana-value"));
    }
    Ok(gifts
        .into_iter()
        .map(|gives| {
            rule(
                FunctioningZone::Battlefield,
                StaticRule::SpellAbility(SpellAbilityGrant {
                    caster: caster.clone(),
                    spells: spells.clone(),
                    from,
                    nth: None,
                    gives,
                }),
                None,
            )
        })
        .collect())
}

/// CR 113.10, 601.2i, 611.3a: "The first spell [caster] casts [from
/// zone] each turn has [cast keyword]" (Maelstrom Nexus, Wild-Magic
/// Sorcerer). The ordinal counts every cast of the turn by the caster from
/// that zone, including casts before this permanent arrived, since a
/// static applies to whatever its text indicates at each moment (CR
/// 611.3a). Any spell matches, so storm is never granted here (CR
/// 702.40a).
pub(super) fn cast_spell_abilities(
    x: &ast::StaticEffectCastSpellAbilities,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    let scope = &x.scope;
    // Only "spell" itself: a filter beside an ordinal would count casts
    // the filter skips.
    let ast::ObjectRef::Each(each) = &*scope.spells else {
        return Err(gap("cast-spell-abilities:spells"));
    };
    let mut rest = (*each.filter).clone();
    if rest.cls.take() != Some(ast::ObjectFilterCls::Spell) || !static_filter(&rest)?.is_empty() {
        return Err(gap("cast-spell-abilities:spells"));
    }
    if scope.not_from.is_some() {
        return Err(gap("cast-spell-abilities:not-from"));
    }
    let caster = scope
        .caster
        .as_deref()
        .map(player)
        .transpose()?
        .ok_or_else(|| gap("cast-spell-abilities:caster"))?;
    let from = match scope.from.as_deref() {
        None => None,
        Some(ast::CostModificationScopeCastFrom::ZoneRef(zone)) => Some(cast_zone(
            &ast::ZoneRef {
                zone: zone.zone,
                position: zone.position,
                depth: zone.depth,
                owner: zone.owner.clone(),
            },
            &caster,
        )?),
        Some(_) => return Err(gap("cast-spell-abilities:from")),
    };
    let nth = match scope.occurrence.as_deref() {
        Some(ast::CostModificationOccurrence::Ordinal(o)) => u32::try_from(o.ordinal)
            .ok()
            .filter(|nth| (1..=4).contains(nth))
            .ok_or_else(|| gap("cast-spell-abilities:ordinal"))?,
        _ => return Err(gap("cast-spell-abilities:occurrence")),
    };
    let gifts = granted_cast_triggers(&x.abilities, true, site.block)?;
    // An ordinal tap grant has no producer.
    if gifts
        .iter()
        .any(|gift| matches!(gift, SpellRuleGift::TapPayment { .. }))
    {
        return Err(gap("cast-spell-abilities:tap-payment"));
    }
    Ok(gifts
        .into_iter()
        .map(|gives| {
            rule(
                FunctioningZone::Battlefield,
                StaticRule::SpellAbility(SpellAbilityGrant {
                    caster: caster.clone(),
                    spells: Pred::default(),
                    from,
                    nth: Some(nth),
                    gives,
                }),
                None,
            )
        })
        .collect())
}

/// CR 702.40a, 702.85a, 702.51a, 702.126a: each gained ability as what it
/// gives a spell: a cast keyword's own cast trigger, or convoke or
/// improvise as a tap payment. Storm needs a filter no permanent spell
/// matches, as a printed storm does; any other gained ability rejects by
/// name.
pub(crate) fn granted_cast_triggers(
    abilities: &[ast::GainedAbility],
    permanent: bool,
    block: u32,
) -> Result<Vec<SpellRuleGift>, Failure> {
    abilities
        .iter()
        .map(|grant| {
            let ast::GainedAbility::Keyword(g) = grant else {
                return Err(gap(&format!("grant:spell:{}", variant(grant))));
            };
            let name = g.keyword.keyword.as_str();
            if !bare_keyword(&g.keyword, name) {
                return Err(gap("modifier:parameterized-keyword"));
            }
            let keyword = match name {
                "convoke" => Some(kir::TapKeyword::Convoke),
                "improvise" => Some(kir::TapKeyword::Improvise),
                _ => None,
            };
            if let Some(keyword) = keyword {
                return Ok(SpellRuleGift::TapPayment { keyword });
            }
            crate::compose::keywords::cast_keyword_trigger(name, permanent, block)
                .map(|ability| SpellRuleGift::Trigger { ability })
                .ok_or_else(|| match name {
                    "storm" => gap("grant:storm:permanent_spell"),
                    _ => gap(&format!("grant:keyword:{name}")),
                })
        })
        .collect()
}

/// CR 601.2a: the zone a granted spell was cast from. "Your hand" is the
/// caster's own hand, so it is read only for spells you cast.
fn cast_zone(zone: &ast::ZoneRef, caster: &PlayerExpr) -> Result<HistoryZone, Failure> {
    match super::triggers::cast_origin(zone) {
        Some(HistoryZone::OwnHand) if *caster == PlayerExpr::static_controller() => {
            Ok(HistoryZone::OwnHand)
        }
        Some(HistoryZone::OwnHand | HistoryZone::OwnGraveyard) | None => {
            Err(gap("spell-grant:from"))
        }
        Some(zone) => Ok(zone),
    }
}

/// CR 702.40a: whether `spells` admits only instant and sorcery spells.
pub(crate) fn instant_or_sorcery(spells: &Pred) -> bool {
    let spell = |kind: &CardKind| matches!(kind, CardKind::Instant | CardKind::Sorcery);
    spells.0.iter().any(|atom| match atom {
        kir::Atom::Type { kind } => spell(kind),
        kir::Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().all(spell),
        kir::Atom::AnyOf { alternatives } => {
            !alternatives.is_empty() && alternatives.iter().all(instant_or_sorcery)
        }
        _ => false,
    })
}
