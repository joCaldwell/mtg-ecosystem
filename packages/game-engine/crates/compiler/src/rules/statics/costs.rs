//! Spell and activation cost modification statics (CR 601.2f, 602.2b).
use super::*;

pub(super) fn spell_cost(x: &ast::StaticEffectCostModification) -> Result<StaticAbility, Failure> {
    let scope_data = match &*x.scope {
        ast::CostModificationScope::Cast(scope_data) => scope_data,
        ast::CostModificationScope::Activate(scope_data) => return activation_cost(x, scope_data),
        _ => return Err(gap("cost-modification:activation")),
    };
    if x.minimum_total_mana.is_some() || x.maximum_reduction.is_some() || x.only_color.is_some() {
        return Err(gap("cost-modification:qualifier"));
    }
    let affects = scope(&scope_data.spells, true)?;
    let (mut change, multiplier) = match (x.bindings.as_deref(), x.multiplier.as_deref()) {
        (None, Some(ast::Amount::TargetCount(count))) => (
            cost_change(&x.change)?,
            Some(spell_targets(count, &affects)?),
        ),
        (bindings, multiplier) => bound_cost_change(&x.change, bindings, multiplier)?,
    };
    // CR 118.7b-c, 601.2f: "This effect reduces only the amount of colored
    // mana you pay."
    if x.colored_only.is_some() {
        match &mut change {
            SpellCostChange::Reduce { colored_only, .. } => *colored_only = true,
            SpellCostChange::Increase { .. } => {
                return Err(gap("cost-modification:colored-only"));
            }
        }
    }
    let zone = if affects == Scope::Source {
        FunctioningZone::Stack
    } else {
        FunctioningZone::Battlefield
    };
    let caster = scope_data
        .caster
        .as_deref()
        .map(player)
        .transpose()?
        .unwrap_or(PlayerExpr::EachPlayer);
    let cast_from = cast_origin(scope_data)?;
    let cast_if = scope_data
        .occurrence
        .as_deref()
        .map(|occurrence| cast_ordinal(occurrence, &affects, &caster))
        .transpose()?;
    Ok(rule(
        zone,
        StaticRule::SpellCost {
            affects,
            caster,
            change,
            multiplier,
            targets: None,
            cast_from,
            cast_if,
        },
        x.condition.as_deref().map(condition).transpose()?,
    ))
}

/// CR 601.2a: "[spells] you cast from [zone]" and "from anywhere other
/// than [zone]": the zone the cast began in, "your" zones the static
/// controller's.
fn cast_origin(scope: &ast::CostModificationScopeCast) -> Result<Option<kir::CastOrigin>, Failure> {
    let reject = || gap("cost-modification:from");
    let origin = |zone: &ast::ZoneRef| crate::rules::triggers::cast_origin(zone).ok_or_else(reject);
    match (scope.from.as_deref(), scope.not_from.as_deref()) {
        (None, None) => Ok(None),
        (Some(ast::CostModificationScopeCastFrom::ZoneRef(from)), None) => {
            let ast::CostModificationScopeCastFromZoneRef {
                zone,
                position,
                depth,
                owner,
            } = from.as_ref();
            let zone = origin(&ast::ZoneRef {
                zone: *zone,
                position: *position,
                depth: *depth,
                owner: owner.clone(),
            })?;
            Ok(Some(kir::CastOrigin::From { zone }))
        }
        (None, Some(not_from)) => Ok(Some(kir::CastOrigin::NotFrom {
            zone: origin(not_from)?,
        })),
        _ => Err(reject()),
    }
}

/// CR 601.2f: "the Nth [spell] you cast each turn": the caster's casts
/// this turn the scope matches number N-1, read as a trigger ordinal is.
/// The cast being determined is recorded only once it is paid for.
fn cast_ordinal(
    occurrence: &ast::CostModificationOccurrence,
    affects: &Scope,
    caster: &PlayerExpr,
) -> Result<Cond, Failure> {
    let reject = || gap("cost-modification:occurrence");
    let ast::CostModificationOccurrence::Ordinal(ordinal) = occurrence else {
        return Err(reject());
    };
    let ast::CostModificationOccurrenceOrdinal {
        ordinal,
        period: ast::LitTurn::Turn,
    } = ordinal.as_ref();
    let earlier = ordinal
        .checked_sub(1)
        .filter(|n| (0..=3).contains(n))
        .ok_or_else(reject)?;
    let Scope::Matching { filter, .. } = affects else {
        return Err(reject());
    };
    if *caster != PlayerExpr::static_controller() {
        return Err(gap("cost-modification:occurrence:caster"));
    }
    let query = kir::HistoryQuery::casts(
        kir::HistoryWindow::Turn,
        kir::HistoryPlayer::Controller,
        kir::HistoryCast {
            spell: filter.clone(),
            ..kir::HistoryCast::default()
        },
    );
    if !query.static_read() {
        return Err(gap("cost-modification:occurrence:filter"));
    }
    Ok(query.compare(kir::Cmp::Exactly, earlier.into()))
}

/// CR 601.2c, 601.2f, 602.2b: "if it targets [an object]": the spell or
/// ability whose total cost is being determined chose some object target
/// the filter matches. It reads the targets the announcement chose, so
/// only a reduction waits on them; a count, "up to" or a player rejects.
pub(super) fn own_targets(clause: &ast::Condition) -> Option<Result<Scope, Failure>> {
    let ast::Condition::Targets(t) = clause else {
        return None;
    };
    let reject = || gap("cost-modification:targets");
    Some(match (t.what.as_ref(), t.target.as_ref()) {
        (ast::ObjectRef::It(_), ast::AmountCounterCountOn::ObjectRef(target)) => {
            match target.as_ref() {
                ast::ObjectRef::Filter(f)
                    if matches!(f.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
                        && f.up_to.is_none()
                        && f.group_constraints.is_none()
                        && f.random.is_none()
                        && on_battlefield(&f.filter) =>
                {
                    static_filter(&f.filter).map(Scope::matching)
                }
                _ => Err(reject()),
            }
        }
        _ => Err(reject()),
    })
}

/// CR 110.1, 115.1: an object target the filter names is a permanent; a
/// spell, card or ability class at any depth reads another zone.
fn on_battlefield(filter: &ast::ObjectFilter) -> bool {
    use ast::ObjectFilterCls as C;
    !matches!(
        filter.cls,
        Some(C::Spell | C::Card | C::Ability | C::Source)
    ) && filter
        .any_of
        .iter()
        .chain(filter.all_of.iter())
        .flatten()
        .all(on_battlefield)
}

/// CR 601.2f, 602.2b, 605.1a: "Activated abilities of [permanents] cost
/// {N} less to activate", optionally "This effect can't reduce the mana in
/// that cost to less than one mana." Any player's activation, mana
/// abilities included; any other part of the scope rejects.
fn activation_cost(
    x: &ast::StaticEffectCostModification,
    scope_data: &ast::CostModificationScopeActivate,
) -> Result<StaticAbility, Failure> {
    let reject = || gap("cost-modification:activation");
    let ast::CostModificationScopeActivate {
        source,
        activator,
        abilities,
        keyword,
        loyalty: None,
        occurrence: None,
    } = scope_data
    else {
        return Err(reject());
    };
    if x.maximum_reduction.is_some()
        || x.colored_only.is_some()
        || x.only_color.is_some()
        || x.bindings.is_some()
        || x.multiplier.is_some()
        || x.condition.is_some()
    {
        return Err(gap("cost-modification:qualifier"));
    }
    let floor = match x.minimum_total_mana.as_deref() {
        None => false,
        Some(ast::Amount::Fixed(n)) if n.value == 1 => true,
        Some(_) => return Err(gap("cost-modification:qualifier")),
    };
    // Only a reduction may wait on chosen targets, so a quoted activation
    // total never understates a target-dependent increase.
    let SpellCostChange::Reduce { mana, .. } = cost_change(&x.change)? else {
        return Err(gap("cost-modification:activation:increase"));
    };
    if !mana.colored.is_empty() {
        return Err(gap("cost-modification:symbols"));
    }
    let rule_for = |affects, abilities, activator, keyword, targets| {
        rule(
            FunctioningZone::Battlefield,
            StaticRule::ActivationCost {
                affects,
                abilities,
                activator,
                change: SpellCostChange::Reduce {
                    mana,
                    floor,
                    colored_only: false,
                },
                keyword,
                targets,
            },
            None,
        )
    };
    match (source, activator, abilities, keyword) {
        // "Activated abilities of [permanents] cost {N} less to activate."
        (Some(source), None, None, None) => {
            let affects = scope(source, false)?;
            if affects == Scope::Source {
                return Err(reject());
            }
            Ok(rule_for(
                affects,
                ActivationBan::All,
                PlayerExpr::EachPlayer,
                None,
                None,
            ))
        }
        // CR 702.6a, 702.29f: "[Equip|Cycling] abilities you activate cost
        // {N} less to activate" names no permanent: the ability is reached
        // wherever it functions, a typecycling ability as a cycling one.
        // "...that target this creature" (CR 115.1) reads the targets the
        // activation chose, so its total locks after them (CR 601.2c, 601.2f).
        (None, Some(activator), Some(abilities), Some(keyword))
            if matches!(activator.as_ref(), ast::PlayerRef::You(_))
                && matches!(abilities.as_ref(), ast::ObjectRef::Each(each)
                    if matches!(crate::operands::present_fields(&each.filter)[..], ["cls"] | ["cls", "targets"])
                        && each.filter.cls == Some(ast::ObjectFilterCls::Ability)) =>
        {
            let ast::ObjectRef::Each(each) = abilities.as_ref() else {
                return Err(reject());
            };
            let targets = match each.filter.targets.as_deref() {
                None => None,
                Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(target))
                    if scope(target, false)? == Scope::Source =>
                {
                    Some(Scope::Source)
                }
                Some(_) => return Err(gap("cost-modification:activation:targets")),
            };
            let keyword = match keyword {
                ast::CostModificationScopeActivateKeyword::Equip => KeywordAbility::Equip,
                ast::CostModificationScopeActivateKeyword::Cycling => KeywordAbility::Cycling,
                ast::CostModificationScopeActivateKeyword::Boast => KeywordAbility::Boast,
                ast::CostModificationScopeActivateKeyword::Exhaust => KeywordAbility::Exhaust,
                ast::CostModificationScopeActivateKeyword::PowerUp => KeywordAbility::PowerUp,
                _ => return Err(gap("cost-modification:activation:keyword")),
            };
            Ok(rule_for(
                Scope::Matching {
                    filter: Pred(vec![]),
                    member: None,
                    zone: ZoneExpr::Anywhere,
                },
                ActivationBan::NonMana,
                PlayerExpr::static_controller(),
                Some(keyword),
                targets,
            ))
        }
        _ => Err(reject()),
    }
}

/// CR 601.2c, 601.2f, 115.3: "for each target [beyond the first]" of the
/// spell being cast. "This spell" names it when the rule changes the
/// source's own cost, the affected object when it changes other spells'
/// costs; a filtered count ("for each creature it targets")
/// counts objects, not target instances, and rejects.
pub(super) fn spell_targets(
    count: &ast::AmountTargetCount,
    affects: &Scope,
) -> Result<Amount, Failure> {
    let reject = || gap("cost-modification:target-count");
    if count.matching.is_some() {
        return Err(reject());
    }
    let beyond = u32::try_from(count.beyond.unwrap_or(0)).map_err(|_| reject())?;
    match count.of.as_ref() {
        ast::AmountTargetCountOf::ObjectRef(object)
            if *affects == Scope::Source
                && matches!(object.as_ref(), ast::ObjectRef::This(this) if this.noun == "spell") =>
        {
            Ok(Amount::SpellTargets { beyond })
        }
        // "For each target": each spell the rule adjusts.
        ast::AmountTargetCountOf::AffectedObject(_) if *affects != Scope::Source => {
            Ok(Amount::SpellTargets { beyond })
        }
        _ => Err(reject()),
    }
}

/// CR 601.2f, 602.2b: "This ability costs [symbols] more/less to activate
/// [for each ...] [if ...]". The multiplier and condition read the source as
/// its statics do; any other qualifier rejects the whole ability.
pub(crate) fn activation_cost_change(
    adjustment: &ast::CostModification,
) -> Result<mtg_contracts::ActivationCostChange, Failure> {
    let ast::CostModification {
        change,
        multiplier,
        bindings,
        condition: clause,
        minimum_total_mana: None,
        maximum_reduction: None,
        colored_only: None,
        only_color: None,
    } = adjustment
    else {
        return Err(gap("cost-modification:activation-qualifier"));
    };
    let (change, multiplier) =
        bound_cost_change(change, bindings.as_deref(), multiplier.as_deref())?;
    let (targets, clause) = match clause.as_deref().and_then(own_targets) {
        Some(targets) if matches!(change, SpellCostChange::Reduce { .. }) => (Some(targets?), None),
        Some(_) => return Err(gap("cost-modification:targets")),
        None => (None, clause.as_deref().map(condition).transpose()?),
    };
    Ok(mtg_contracts::ActivationCostChange {
        change,
        own_mana_cost: false,
        multiplier,
        condition: clause,
        targets,
    })
}

/// CR 107.3, 601.2f: "costs {X} less, where X is [amount]" is {1} less for
/// each of that amount; any other binding rejects as a qualifier.
fn bound_cost_change(
    change: &ast::CostModificationChange,
    bindings: Option<&[ast::CostModificationBindingsItem]>,
    multiplier: Option<&ast::Amount>,
) -> Result<(SpellCostChange, Option<Amount>), Failure> {
    match (bindings, multiplier) {
        (None, multiplier) => Ok((
            cost_change(change)?,
            multiplier.map(cost_amount).transpose()?,
        )),
        (Some([binding]), None) if change.symbols == ["X"] => Ok((
            changed(change.direction, one_generic()),
            Some(cost_amount(&binding.value)?),
        )),
        _ => Err(gap("cost-modification:qualifier")),
    }
}

/// CR 601.2f, 614.12: an amount read once, as a cost is determined or a
/// permanent enters: a static amount, the permanents that died this turn,
/// life gained or lost this turn, the cards in all players' hands, the
/// greatest or total power or toughness among battlefield permanents, or a
/// total mana value.
pub(super) fn cost_amount(value: &ast::Amount) -> Result<Amount, Failure> {
    use ast::ObjectFilterImplicitComparisonAttribute as A;
    let stat = |attribute: &A| match attribute {
        A::Power => kir::Stat::Power,
        A::Toughness => kir::Stat::Toughness,
        A::ManaValue => kir::Stat::ManaValue,
    };
    match value {
        ast::Amount::AttributeExtremum(x) if x.attribute == A::ManaValue => {
            Err(gap("cost-modification:amount:mana-value"))
        }
        ast::Amount::AttributeExtremum(x)
            if x.extremum == ast::AmountAttributeExtremumExtremum::Maximum =>
        {
            // A static ability's own allocator: no enclosing binder.
            Ok(Amount::greatest_stat_of(
                0,
                counted_set(&x.among, None)?,
                stat(&x.attribute),
            ))
        }
        ast::Amount::AttributeSum(x) => {
            let filter = match &*x.among {
                ast::ObjectRef::Each(each) => &each.filter,
                ast::ObjectRef::All(all) => &all.filter,
                _ => return Err(gap("cost-modification:amount:among")),
            };
            Ok(Amount::Total {
                set: counted_set(filter, None)?,
                stat: stat(&x.attribute),
            })
        }
        ast::Amount::Count(count) => {
            if let Some(moves) = crate::compose::moves_this_turn(&count.of)? {
                return Ok(moves);
            }
            if all_hands(&count.of) {
                return Ok(Amount::Count {
                    set: SetExpr::Matching {
                        zone: ZoneExpr::Hand {
                            of: PlayerExpr::EachPlayer,
                        },
                        filter: Pred::default(),
                    },
                });
            }
            amount(value)
        }
        // CR 119.3: only your own change; the checker takes no opponents'.
        ast::Amount::LifeChange(_) => match crate::compose::history_amount(value) {
            Ok(Some(query)) if query.read_once() => Ok(query.amount()),
            _ => Err(gap("amount:life-change")),
        },
        ast::Amount::AttackedPlayerCount(_) | ast::Amount::CombatHistoryCount(_) => {
            match crate::compose::history_amount(value) {
                Ok(Some(query)) if query.read_once() => Ok(query.amount()),
                _ => Err(gap("amount:attackers")),
            }
        }
        other => amount(other),
    }
}

/// CR 402.3: "cards in all players' hands", which no filter narrows.
fn all_hands(filter: &ast::ObjectFilter) -> bool {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    filter.cls == Some(ast::ObjectFilterCls::Card)
        && present_fields(filter) == ["cls", "zone"]
        && matches!(filter.zone.as_deref(), Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            depth: None,
            position: None,
            owner: Some(owner),
        }) if matches!(**owner, Owner::AllPlayers | Owner::EachPlayer))
}

pub(in crate::rules) fn cost_change(
    change: &ast::CostModificationChange,
) -> Result<SpellCostChange, Failure> {
    if change.symbols.is_empty() || change.symbols.iter().any(|s| s.contains(['{', '}'])) {
        return Err(gap("cost-modification:symbols"));
    }
    let text = change
        .symbols
        .iter()
        .map(|symbol| format!("{{{symbol}}}"))
        .collect::<String>();
    let mana = mana_cost(&text).map_err(|_| gap("cost-modification:symbols"))?;
    Ok(changed(change.direction, mana))
}

pub(in crate::rules) fn changed(
    direction: ast::CostModificationChangeDirection,
    mana: ManaCost,
) -> SpellCostChange {
    match direction {
        ast::CostModificationChangeDirection::Increase => SpellCostChange::Increase { mana },
        ast::CostModificationChangeDirection::Reduce => SpellCostChange::Reduce {
            mana,
            floor: false,
            colored_only: false,
        },
    }
}

/// The {1} a cost change by {X} multiplies.
pub(in crate::rules) fn one_generic() -> ManaCost {
    ManaCost {
        generic: 1.into(),
        colored: vec![],
    }
}
