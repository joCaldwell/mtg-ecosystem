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

/// CR 113.10, 601.2i, 611.3a: "[spells] [caster] cast [from zone] have
/// [cast keyword]": one rule per granted keyword, each the keyword's own
/// cast trigger on every matching spell (CR 702.40a, 702.85a). Storm is
/// granted only when the filter keeps every permanent spell out, as a
/// printed storm is. "Has conspire [casualty N, replicate]" gives the cost
/// with the keyword's trigger. Any other granted ability and a filter
/// the cast reader can't read reject by name.
pub(super) fn spell_ability_grant(
    x: &ast::StaticEffectModify,
    filter: &ast::ObjectFilter,
    cast: &ast::ObjectFilterCast,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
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
        SpellCasts::Every,
        granted_cast_triggers(&m.abilities, site.block)?,
        x.condition.as_deref().map(condition).transpose()?,
    )
}

/// The caster, the characteristics and the zone of "[spells] [caster] cast
/// [from zone]".
fn spells_cast(
    filter: &ast::ObjectFilter,
    cast: &ast::ObjectFilterCast,
) -> Result<(PlayerExpr, Pred, Option<HistoryZone>), Failure> {
    let caster = whom(&cast.by)?;
    let from = cast
        .from
        .as_deref()
        .map(|zone| cast_zone(zone, &caster))
        .transpose()?;
    let mut spells = filter.clone();
    spells.cast = None;
    let spells = crate::references::copied(filter, spells);
    Ok((
        caster,
        Printed::rule().describe(&spells, Thing::Spell)?,
        from,
    ))
}

/// One rule for each gift, while `when` holds. A tap payment is read before X
/// is announced (a cast's hint), as is an ordinal's count, so their filters
/// read characteristics alone.
fn grants(
    caster: PlayerExpr,
    spells: Pred,
    from: Option<HistoryZone>,
    casts: SpellCasts,
    gifts: Vec<SpellRuleGift>,
    when: Option<Cond>,
) -> Result<Vec<StaticAbility>, Failure> {
    let gives = |is: fn(&SpellRuleGift) -> bool| gifts.iter().any(is);
    if gives(|gift| matches!(gift, SpellRuleGift::Trigger { .. }))
        && !kir::Acting::Spell.reads(&spells)
    {
        return Err(gap("spell-grant:spell-filter"));
    }
    if (casts != SpellCasts::Every
        || gives(|gift| matches!(gift, SpellRuleGift::TapPayment { .. })))
        && !spells.0.iter().all(kir::Atom::is_characteristic)
    {
        return Err(gap("spell-grant:mana-value"));
    }
    if gives(|gift| matches!(gift, SpellRuleGift::Cost(_)))
        && (caster != PlayerExpr::static_controller()
            || casts != SpellCasts::Every
            || from.is_some())
    {
        return Err(gap("spell-grant:cost"));
    }
    Ok(gifts
        .into_iter()
        .map(|gives| {
            if let SpellRuleGift::Cost(change) = gives {
                return rule(
                    FunctioningZone::Battlefield,
                    Rule::CostChange {
                        of: kir::Priced::Spells {
                            affects: kir::Scope::matching(spells.clone()),
                            caster: caster.clone(),
                            cast_from: None,
                            casts: kir::SpellCasts::Every,
                            paid: None,
                        },
                        change,
                    },
                    when.clone(),
                );
            }
            rule(
                FunctioningZone::Battlefield,
                Rule::SpellAbility(SpellRule {
                    caster: caster.clone(),
                    spells: spells.clone(),
                    from,
                    casts,
                    gives,
                }),
                when.clone(),
            )
        })
        .collect())
}

/// CR 118.9, 601.2b: "you may pay [cost] rather than pay the mana cost for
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
        condition: when,
        bindings,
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
    let (filter, bound) = &bound(filter, bindings.as_deref())?;
    let cast = filter.cast.as_deref().ok_or_else(|| refuse("spells"))?;
    let (caster, mut spells, from) = spells_cast(filter, cast)?;
    spells.0.extend(bound.iter().cloned());
    if caster != PlayerExpr::static_controller() {
        return Err(refuse("player"));
    }
    let limit = (use_limit.as_deref())
        .map(|limit| turn_limit(limit.maximum, limit.during))
        .transpose()?;
    let gifts = vec![instead(in_place(costs)?, limit, None)];
    let when = when.as_deref().map(condition).transpose()?;
    grants(caster, spells, from, SpellCasts::Every, gifts, when)
}

/// CR 107.3: the filter without its "mana value X or less", and that bound
/// with "where X is [amount]" in place of the X.
fn bound(
    filter: &ast::ObjectFilter,
    bindings: Option<&[ast::VariableDefinition]>,
) -> Result<(ast::ObjectFilter, Vec<kir::Atom>), Failure> {
    let mut filter = filter.clone();
    let x = match bindings {
        None => return Ok((filter, vec![])),
        Some([binding]) => number(&binding.value)?,
        Some(_) => return Err(gap("alternative-cost:bindings")),
    };
    let (read, kept): (Vec<_>, Vec<_>) = (filter.properties.take().into_iter().flatten())
        .partition(|property| matches!(*property.comparison.value, ast::Amount::X(_)));
    if read.is_empty() {
        return Err(gap("alternative-cost:bindings"));
    }
    filter.properties = Some(kept).filter(|kept| !kept.is_empty());
    let bounds = (read.iter())
        .map(|property| crate::operands::bound(property, x.clone()))
        .collect();
    Ok((filter, bounds))
}

/// CR 118.9, 601.2f-h: the cost paid in place of a mana cost.
pub(in crate::rules) fn in_place(costs: &[ast::Cost]) -> Result<kir::Cost, Failure> {
    let paid = crate::rules::permits::instead_of_mana(costs)?;
    let source = |term: &kir::CostTerm| matches!(term, kir::CostTerm::The { .. });
    if paid.announces_mana() || paid.terms.iter().any(source) {
        return Err(gap("alternative-cost:cost"));
    }
    Ok(kir::Cost::of(Some(paid.base_mana().into()), paid.terms))
}

/// CR 118.9, 601.2b, 601.3b: "[once during each of your turns,] [player] may
/// cast [spells] [from your hand] [without paying their mana costs] [and] [as
/// though they had flash]" (Omniscience, Aluren). It opens no zone, so it only
/// changes what those casts cost and when they can begin. `None` for any other
/// permission.
pub(super) fn given_to_casts(
    permission: &ast::CardPlayInstruction,
) -> Option<Result<Vec<StaticAbility>, Failure>> {
    let ast::CardPlayInstruction {
        who,
        action: ast::CardPlayInstructionAction::Cast,
        what,
        from,
        from_among: None,
        alternative_cost,
        must: None,
        additional_costs: None,
        spell_abilities: None,
        timing,
        using_keyword: None,
        as_adventure: None,
        occurrence: None,
        condition: when,
        use_limit,
        mana_payment: None,
        riders: None,
    } = permission
    else {
        return None;
    };
    let hand = match from.as_deref() {
        None => false,
        Some(from) if own_hand(from) && matches!(**who, ast::PlayerRef::You(_)) => true,
        Some(_) => return None,
    };
    // CR 113.6e, 601.3b: the spell's own.
    if crate::references::names_source(what)
        && matches!(**who, ast::PlayerRef::You(_))
        && from.is_none()
        && alternative_cost.is_none()
        && timing.is_some()
        && use_limit.is_none()
    {
        return Some((|| {
            let (test, guard) = match when.as_deref().and_then(own_targets) {
                Some(scope) => (Some(kir::TargetMeasure::Any(scope?)), None),
                None => (None, when.as_deref().map(condition).transpose()?),
            };
            let flash = Rule::SpellAbility(SpellRule::own_flash(test));
            Ok(vec![rule(FunctioningZone::Stack, flash, guard)])
        })());
    }
    let limit = match use_limit.as_deref() {
        None => None,
        Some(ast::CardPlayInstructionUseLimit::Turn(limit)) => Some(limit),
        Some(_) => return None,
    };
    let filter = one_or_each(what, limit.is_some())?;
    let spells_only = |filter: &ast::ObjectFilter| filter.cls == Some(ast::ObjectFilterCls::Spell);
    if !spells_only(filter)
        && !(filter.any_of.as_ref()).is_some_and(|any| any.iter().all(spells_only))
        || alternative_cost.is_none() && (timing.is_none() || limit.is_some())
    {
        return None;
    }
    Some((|| {
        let limit = limit
            .map(|limit| turn_limit(limit.maximum, limit.during))
            .transpose()?;
        let flash = timing.map(|_| mtg_contracts::CastTiming::Flash);
        let gift = match alternative_cost.as_deref() {
            None => SpellRuleGift::AsThoughFlash { targets: None },
            Some(cost) => instead(play_cost(cost)?, limit, flash),
        };
        let from = hand.then_some(HistoryZone::OwnHand);
        let when = when.as_deref().map(condition).transpose()?;
        grants(
            whom(who)?,
            spells(filter, true)?,
            from,
            SpellCasts::Every,
            vec![gift],
            when,
        )
    })())
}

/// "From your hand", where a player may cast spells anyway.
pub(in crate::rules) fn own_hand(from: &ast::CardPlayInstructionFrom) -> bool {
    matches!(from, ast::CardPlayInstructionFrom::ZoneRef(from)
        if from.zone == ast::Zone::Hand
            && from.owner.as_deref()
                == Some(&ast::ZoneRefOwner::Your)
            && from.position.is_none()
            && from.depth.is_none())
}

/// CR 118.9: what a play permission's alternative cost pays.
pub(in crate::rules) fn play_cost(
    cost: &ast::CardPlayInstructionAlternativeCost,
) -> Result<kir::Cost, Failure> {
    use ast::CardPlayInstructionAlternativeCost as A;
    match cost {
        A::WithoutManaCost(_) => Ok(kir::Cost::of(Some(ManaCost::default().into()), vec![])),
        A::Pay(pay) => in_place(&pay.costs),
    }
}

/// CR 601.3b: "[the first] [spells] [caster] casts can be cast as though they
/// had flash".
pub(super) fn cast_timing(
    scope: &ast::EffectModifySpellsCastScope,
) -> Result<Vec<StaticAbility>, Failure> {
    let (caster, spells, from, which) = casts(scope, "cast-timing")?;
    let caster = caster.unwrap_or(PlayerExpr::EachPlayer);
    grants(
        caster,
        spells,
        from,
        which,
        vec![SpellRuleGift::AsThoughFlash { targets: None }],
        None,
    )
}

/// "Spells" or, with a use limit, "a spell".
pub(in crate::rules) fn one_or_each(
    what: &ast::ObjectRef,
    limited: bool,
) -> Option<&ast::ObjectFilter> {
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

pub(in crate::rules) fn turn_limit(
    maximum: i64,
    during: ast::CardPlayInstructionUseLimitTurnDuring,
) -> Result<kir::Uses, Failure> {
    let most = u32::try_from(maximum)
        .ok()
        .filter(|most| *most > 0)
        .ok_or_else(|| gap("play-permission:turn-use-ledger"))?;
    let yours = during == ast::CardPlayInstructionUseLimitTurnDuring::Your;
    Ok(kir::Uses::per_turn(most, yours))
}

/// CR 118.9: this cost in place of the mana cost.
pub(in crate::rules) fn instead(
    cost: kir::Cost,
    limit: Option<kir::Uses>,
    timing: Option<mtg_contracts::CastTiming>,
) -> SpellRuleGift {
    let mut option = CastOption::new(None, CastRole::Instead);
    option.label = match (cost.base_mana().is_zero(), cost.terms.is_empty()) {
        (true, true) => "Cast for free".into(),
        (false, true) => "Alternative cost".into(),
        _ => String::new(),
    };
    option.price = cost.into();
    option.timing = timing;
    SpellRuleGift::Option(kir::SpellOptionGift {
        option: Box::new(option),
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
    let (caster, spells, from, which) = casts(&x.scope, "cast-spell-abilities")?;
    let caster = caster.ok_or_else(|| gap("cast-spell-abilities:caster"))?;
    if which == SpellCasts::Every {
        return Err(gap("cast-spell-abilities:occurrence"));
    }
    let gifts = granted_cast_triggers(&x.abilities, site.block)?;
    grants(caster, spells, from, which, gifts, None)
}

type Casts = (Option<PlayerExpr>, Pred, Option<HistoryZone>, SpellCasts);

/// "[The first] [spells] [caster] casts [from zone] [each turn]".
fn casts(scope: &ast::EffectModifySpellsCastScope, name: &str) -> Result<Casts, Failure> {
    let refuse = |what: &str| gap(&format!("{name}:{what}"));
    let ast::ObjectRef::Each(each) = &*scope.spells else {
        return Err(refuse("spells"));
    };
    if scope.not_from.is_some() {
        return Err(refuse("not-from"));
    }
    let caster = scope.caster.as_deref().map(whom).transpose()?;
    let from = match scope.from.as_deref() {
        None => None,
        Some(ast::CostModificationScopeCastFrom::ZoneRef(zone)) => Some(cast_zone(
            &ast::ZoneRef {
                zone: zone.zone,
                position: zone.position,
                depth: zone.depth,
                owner: zone.owner.clone(),
            },
            caster.as_ref().unwrap_or(&PlayerExpr::EachPlayer),
        )?),
        Some(_) => return Err(refuse("from")),
    };
    let which = match scope.occurrence.as_deref() {
        None => SpellCasts::Every,
        Some(ast::CostModificationOccurrence::Ordinal(o)) => SpellCasts::Nth(
            (u32::try_from(o.ordinal).ok())
                .filter(|nth| (1..=4).contains(nth))
                .ok_or_else(|| refuse("ordinal"))?,
        ),
        Some(_) => return Err(refuse("occurrence")),
    };
    Ok((caster, spells(&each.filter, true)?, from, which))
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
            if name == "affinity"
                && crate::compose::keywords::parameters(&g.keyword) == ["filter"]
                && let Some(filter) = g.keyword.filter.as_deref()
            {
                use crate::compose::keywords::{affinity_count, generic_reduction};
                let pred = crate::operands::Printed::rule()
                    .describe(filter, crate::operands::Thing::Permanent)?;
                return Ok(SpellRuleGift::Cost(generic_reduction(affinity_count(pred))));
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
