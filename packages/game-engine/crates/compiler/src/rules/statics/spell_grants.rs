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
/// printed storm is. "Has conspire [casualty N, replicate]" gives the cost
/// with the keyword's trigger. Any other granted ability, a condition and a filter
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
    let (caster, spells, from) = spells_cast(filter, cast)?;
    grants(
        caster,
        spells,
        from,
        None,
        granted_cast_triggers(&m.abilities, site.block)?,
    )
}

/// The caster, the characteristics and the zone of "[spells] [caster] cast
/// [from zone]".
fn spells_cast(
    filter: &ast::ObjectFilter,
    cast: &ast::ObjectFilterCast,
) -> Result<(PlayerExpr, Pred, Option<HistoryZone>), Failure> {
    let caster = player(&cast.by)?;
    let from = cast
        .from
        .as_deref()
        .map(|zone| cast_zone(zone, &caster))
        .transpose()?;
    let mut filter = filter.clone();
    filter.cls = None;
    filter.cast = None;
    Ok((caster, static_filter(&filter)?, from))
}

/// One rule for each gift. A tap payment or a cost is read before X is
/// announced (a cast's hint), as is an ordinal's count, so their filters read
/// characteristics alone.
fn grants(
    caster: PlayerExpr,
    spells: Pred,
    from: Option<HistoryZone>,
    nth: Option<u32>,
    gifts: Vec<SpellRuleGift>,
) -> Result<Vec<StaticAbility>, Failure> {
    if !kir::cast_spell_filter_admitted(&spells) {
        return Err(gap("spell-grant:spell-filter"));
    }
    if (nth.is_some() || !(gifts.iter()).all(|gift| matches!(gift, SpellRuleGift::Trigger { .. })))
        && !spells.0.iter().all(kir::Atom::is_characteristic)
    {
        return Err(gap("spell-grant:mana-value"));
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
                    nth,
                    gives,
                }),
                None,
            )
        })
        .collect())
}

/// CR 118.9, 601.2b: "you may pay [mana] rather than pay the mana cost for
/// [spells] you cast [from zone]" (Fist of Suns), without a limit or "once
/// each turn".
pub(super) fn given_alternative(
    x: &ast::StaticEffectAlternativeCost,
) -> Result<Vec<StaticAbility>, Failure> {
    let refuse = |what: &str| gap(&format!("alternative-cost:{what}"));
    let ast::StaticEffectAlternativeCost {
        who,
        spells,
        costs,
        condition: None,
        bindings: None,
        use_limit,
        payment_restriction: None,
    } = x
    else {
        return Err(refuse("qualifier"));
    };
    if !matches!(**who, ast::PlayerRef::You(_)) {
        return Err(refuse("player"));
    }
    let filter = one_or_each(spells, use_limit.is_some()).ok_or_else(|| refuse("spells"))?;
    let cast = filter.cast.as_deref().ok_or_else(|| refuse("spells"))?;
    let (caster, spells, from) = spells_cast(filter, cast)?;
    if caster != PlayerExpr::static_controller() {
        return Err(refuse("player"));
    }
    let [ast::Cost::Mana(mana)] = costs.as_slice() else {
        return Err(refuse("cost"));
    };
    let mana = mana_cost(&crate::compose::keywords::printed_mana(&mana.symbols))
        .map_err(|_| refuse("cost"))?;
    let limit = (use_limit.as_deref())
        .map(|limit| turn_limit(limit.maximum, limit.during))
        .transpose()?;
    grants(caster, spells, from, None, vec![instead(mana, limit)])
}

/// CR 118.9, 601.2b: "[once during each of your turns,] you may cast [spells]
/// from your hand without paying their mana costs" (Omniscience). A card in
/// your hand needs no permission to be cast, so this is only a cost. `None`
/// for any other permission.
pub(super) fn free_from_hand(
    permission: &ast::CardPlayInstruction,
) -> Option<Result<Vec<StaticAbility>, Failure>> {
    let ast::CardPlayInstruction {
        who,
        action: ast::CardPlayInstructionAction::Cast,
        what,
        from: Some(from),
        from_among: None,
        alternative_cost: Some(cost),
        optional_alternative_cost: None,
        required_if_able: None,
        additional_costs: None,
        spell_abilities: None,
        timing: None,
        using_keyword: None,
        as_adventure: None,
        occurrence: None,
        condition: None,
        use_limit,
        mana_payment: None,
        riders: None,
    } = permission
    else {
        return None;
    };
    let ast::CardPlayInstructionFrom::ZoneRef(from) = &**from else {
        return None;
    };
    if !matches!(**who, ast::PlayerRef::You(_))
        || !matches!(
            **cost,
            ast::CardPlayInstructionAlternativeCost::WithoutManaCost(_)
        )
        || from.zone != ast::Zone::Hand
        || from.owner.as_deref() != Some(&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your)
        || from.position.is_some()
        || from.depth.is_some()
    {
        return None;
    }
    let limit = match use_limit.as_deref() {
        None => None,
        Some(ast::CardPlayInstructionUseLimit::Turn(limit)) => Some(limit),
        Some(_) => return None,
    };
    let filter = one_or_each(what, limit.is_some())?;
    let mut filter = filter.clone();
    if filter.cls.take() != Some(ast::ObjectFilterCls::Spell) {
        return None;
    }
    Some((|| {
        let limit = limit
            .map(|limit| turn_limit(limit.maximum, limit.during))
            .transpose()?;
        let free = instead(no_mana(), limit);
        let spells = static_filter(&filter)?;
        let caster = PlayerExpr::static_controller();
        grants(caster, spells, Some(HistoryZone::OwnHand), None, vec![free])
    })())
}

/// "Spells" or, with a use limit, "a spell".
pub(super) fn one_or_each(what: &ast::ObjectRef, limited: bool) -> Option<&ast::ObjectFilter> {
    match what {
        ast::ObjectRef::Each(each) if !limited => Some(&each.filter),
        ast::ObjectRef::Filter(one)
            if limited && matches!(&*one.count, ast::Amount::Fixed(n) if n.value == 1) =>
        {
            Some(&one.filter)
        }
        _ => None,
    }
}

pub(super) fn turn_limit(
    maximum: i64,
    during: ast::CardPlayInstructionUseLimitTurnDuring,
) -> Result<kir::TurnUseLimit, Failure> {
    Ok(kir::TurnUseLimit {
        maximum: u32::try_from(maximum)
            .ok()
            .filter(|maximum| *maximum > 0)
            .ok_or_else(|| gap("play-permission:turn-use-ledger"))?,
        only_your_turn: during == ast::CardPlayInstructionUseLimitTurnDuring::Your,
    })
}

fn no_mana() -> ManaCost {
    ManaCost {
        generic: Quantity::zero(),
        colored: vec![],
    }
}

/// CR 118.9: this mana in place of the mana cost.
fn instead(mana: ManaCost, limit: Option<kir::TurnUseLimit>) -> SpellRuleGift {
    let mut option = CastOption::new(None, CastRole::Instead);
    option.label = if mana == no_mana() {
        "Cast for free".into()
    } else {
        "Alternative cost".into()
    };
    option.mana = Some(mana);
    SpellRuleGift::Option(kir::SpellOptionGift {
        option: Box::new(option),
        own_mana: false,
        trigger: None,
        limit,
    })
}

/// CR 113.10, 601.2i, 611.3a: "The first [spell] [caster] casts [from
/// zone] each turn has [cast keyword]" (Maelstrom Nexus, Anhelo). The ordinal
/// counts every such cast of the turn by the caster from that zone, including
/// casts before this permanent arrived, since a static applies to whatever its
/// text indicates at each moment (CR 611.3a).
pub(super) fn cast_spell_abilities(
    x: &ast::StaticEffectCastSpellAbilities,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    let scope = &x.scope;
    let ast::ObjectRef::Each(each) = &*scope.spells else {
        return Err(gap("cast-spell-abilities:spells"));
    };
    let mut rest = (*each.filter).clone();
    if rest.cls.take() != Some(ast::ObjectFilterCls::Spell) {
        return Err(gap("cast-spell-abilities:spells"));
    }
    let spells = static_filter(&rest)?;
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
    let gifts = granted_cast_triggers(&x.abilities, site.block)?;
    grants(caster, spells, from, Some(nth), gifts)
}

/// CR 702.40a, 702.85a, 702.51a, 702.126a: each gained ability as what it
/// gives a spell: a cast keyword's own cast trigger, convoke or improvise as
/// a tap payment, or conspire, casualty or replicate as a cost with its
/// trigger; any other gained ability rejects by name.
pub(crate) fn granted_cast_triggers(
    abilities: &[ast::GainedAbility],
    block: u32,
) -> Result<Vec<SpellRuleGift>, Failure> {
    abilities
        .iter()
        .map(|grant| {
            let ast::GainedAbility::Keyword(g) = grant else {
                return Err(gap(&format!("grant:spell:{}", variant(grant))));
            };
            let name = g.keyword.keyword.as_str();
            let own_mana = match g.cost_definition.as_deref() {
                None => false,
                Some(ast::GrantedKeywordCost {
                    mana_cost_of: ast::LitEachRecipient::EachRecipient,
                    reduced_by: None,
                    additional: None,
                }) => true,
                Some(_) => return Err(gap("modifier:parameterized-keyword")),
            };
            if let Some(given) = crate::compose::keywords::given_option(&g.keyword, own_mana, block)
            {
                return given.map(SpellRuleGift::Option);
            }
            if own_mana {
                return Err(gap("modifier:parameterized-keyword"));
            }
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
            crate::compose::keywords::cast_keyword_trigger(name, block)
                .map(|ability| SpellRuleGift::Trigger { ability })
                .ok_or_else(|| gap(&format!("grant:keyword:{name}")))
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
