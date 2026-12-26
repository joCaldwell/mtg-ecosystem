//! Spell and activation cost modification statics (CR 601.2f, 602.2b).
use super::*;
use kir::{AbilitySort, TargetMeasure};

/// CR 118.7: one rule for each part of the scope.
pub(super) fn cost_modification(
    x: &ast::StaticEffectCostModification,
) -> Result<Vec<StaticAbility>, Failure> {
    use ast::CostModificationScopeVariant2Cost as Cost;
    let player = |who: Option<&ast::PlayerRef>| who.map_or(Ok(PlayerExpr::EachPlayer), whom);
    let action = |action, who| {
        let of = Priced::Action {
            action,
            player: player(who)?,
        };
        Ok(vec![changes(x, FunctioningZone::Battlefield, of, None)?])
    };
    match &*x.scope {
        ast::CostModificationScope::Cast(scope) => spell_cost(x, scope),
        ast::CostModificationScope::Activate(scope) => Ok(vec![activation_cost(x, scope)?]),
        ast::CostModificationScope::Variant2(paid) => match paid.cost {
            Cost::Morph => action(PricedAction::Morph, paid.payer.as_deref()),
            Cost::Unlock => action(PricedAction::Unlock, paid.payer.as_deref()),
            _ => Err(gap("cost-modification:pay-cost")),
        },
        // CR 702.170a: a card is plotted from its owner's hand only.
        ast::CostModificationScope::Plot(plot) if plot.from.zone == ast::Zone::Hand => {
            action(PricedAction::Plot, Some(&plot.payer))
        }
        ast::CostModificationScope::Plot(_) => Err(gap("cost-modification:from")),
    }
}

/// The rule that `of` costs what `x` says, for something with a target in
/// `targets`.
fn changes(
    x: &ast::StaticEffectCostModification,
    zone: FunctioningZone,
    of: Priced,
    targets: Option<Scope>,
) -> Result<StaticAbility, Failure> {
    if x.maximum_reduction.is_some() || x.only_color.is_some() {
        return Err(gap("cost-modification:qualifier"));
    }
    let mut change = match (x.bindings.as_deref(), x.multiplier.as_deref(), &of) {
        (None, Some(ast::Amount::TargetCount(count)), Priced::Spells { affects, .. }) => {
            let mut change = CostChange::of(cost_change(&x.change)?, None);
            change.targets.push(spell_targets(count, affects)?);
            change
        }
        (bindings, multiplier, _) => bound_cost_change(&x.change, bindings, multiplier)?,
    };
    change.targets.extend(targets.map(TargetMeasure::Any));
    // CR 601.2f: "This effect can't reduce the mana in that cost to less
    // than one mana."; CR 118.7b-c: "This effect reduces only the amount of
    // colored mana you pay."
    let least_one = match x.minimum_total_mana.as_deref() {
        None => false,
        Some(ast::Amount::Fixed(n)) if n.value == 1 => true,
        Some(_) => return Err(gap("cost-modification:qualifier")),
    };
    if least_one || x.colored_only.is_some() {
        let ManaChange::Reduce {
            floor,
            colored_only,
            ..
        } = &mut change.by
        else {
            return Err(gap("cost-modification:qualifier"));
        };
        (*floor, *colored_only) = (least_one, x.colored_only.is_some());
    }
    Ok(rule(
        zone,
        Rule::CostChange { of, change },
        x.condition.as_deref().map(condition).transpose()?,
    ))
}

/// CR 115.1: `filter` without its "that target [an object]", and that object.
fn targeting(
    filter: &ast::ObjectFilter,
) -> Result<(crate::references::Copied<ast::ObjectFilter>, Option<Scope>), Failure> {
    // The account knows the printed node, not a copy of it.
    let targets = match filter.targets.as_deref() {
        None => None,
        Some(ast::ObjectFilterAttachedTo::ObjectRef(target)) => Some(match target.as_ref() {
            ast::ObjectRef::Filter(one) => one_target(one)?,
            other => match scope(other, false)? {
                Scope::Source => Scope::Source,
                _ => return Err(gap("cost-modification:targets")),
            },
        }),
        Some(_) => return Err(gap("cost-modification:targets")),
    };
    let mut rest = filter.clone();
    rest.targets = None;
    Ok((crate::references::copied(filter, rest), targets))
}

/// "A [quality]" as a target: a permanent, a spell or a graveyard card.
fn one_target(f: &ast::ObjectRefFilter) -> Result<Scope, Failure> {
    let one = matches!(f.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1)
        || matches!(f.count.as_ref(), ast::Amount::Chosen(n) if n.minimum == 1 && n.maximum.is_none());
    if !one || f.up_to.is_some() || f.group_constraints.is_some() || f.random.is_some() {
        return Err(gap("cost-modification:targets"));
    }
    target_scope(&f.filter)
}

fn target_scope(filter: &ast::ObjectFilter) -> Result<Scope, Failure> {
    let (of, zone) = match filter.cls {
        _ if on_battlefield(filter) => (Thing::Permanent, ZoneExpr::Battlefield),
        Some(ast::ObjectFilterCls::Spell) => (Thing::Spell, ZoneExpr::Stack),
        // CR 109.2a: a card a spell targets with no zone named is in a
        // graveyard.
        Some(ast::ObjectFilterCls::Card) => (Thing::Card(None), ZoneExpr::Graveyards),
        _ => return Err(gap("cost-modification:targets")),
    };
    Ok(Scope::Matching {
        filter: Printed::rule().describe(filter, of)?,
        member: None,
        zone,
    })
}

fn spell_cost(
    x: &ast::StaticEffectCostModification,
    scope_data: &ast::CostModificationScopeCast,
) -> Result<Vec<StaticAbility>, Failure> {
    let mut paid = None;
    let (affects, targets) = match scope_data.spells.as_ref() {
        ast::ObjectRef::Each(each) => {
            let (filter, targets) = targeting(&each.filter)?;
            let mut spell = (*filter).clone();
            if spell.kicked.take().is_some() {
                paid = Some(mtg_contracts::CastKeyword::Kicker);
            }
            let spell = crate::references::copied(each.filter.as_ref(), spell);
            (matching(&spell, true)?, targets)
        }
        other => (scope(other, true)?, None),
    };
    let zone = if affects == Scope::Source {
        FunctioningZone::Stack
    } else {
        FunctioningZone::Battlefield
    };
    let caster = scope_data
        .caster
        .as_deref()
        .map(whom)
        .transpose()?
        .unwrap_or(PlayerExpr::EachPlayer);
    let casts = match scope_data.occurrence.as_deref() {
        None => SpellCasts::Every,
        Some(ast::CostModificationOccurrence::Ordinal(n)) if (1..=4).contains(&n.ordinal) => {
            SpellCasts::Nth(n.ordinal as u32)
        }
        _ => return Err(gap("cost-modification:occurrence")),
    };
    let origins = cast_origins(scope_data)?.into_iter();
    origins
        .map(|cast_from| {
            let of = Priced::Spells {
                affects: affects.clone(),
                caster: caster.clone(),
                cast_from,
                casts,
                paid,
            };
            changes(x, zone, of, targets.clone())
        })
        .collect()
}

/// "From your graveyard or from exile": one rule for each zone, since a
/// spell is cast from one.
fn cast_origins(
    scope: &ast::CostModificationScopeCast,
) -> Result<Vec<Option<kir::CastOrigin>>, Failure> {
    if let (Some(ast::CostModificationScopeCastFrom::AnyOf(from)), None) =
        (scope.from.as_deref(), &scope.not_from)
    {
        let zones = from.any_of.iter().map(|zone| {
            crate::rules::triggers::cast_origin(zone)
                .map(|zone| Some(kir::CastOrigin::From { zone }))
                .ok_or_else(|| gap("cost-modification:from"))
        });
        return zones.collect();
    }
    cast_origin(scope).map(|from| vec![from])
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

/// CR 601.2c, 601.2f, 602.2b: "if it targets [an object]": the spell or
/// ability whose total cost is being determined chose some object target
/// the filter matches. It reads the targets the announcement chose, so
/// only a reduction waits on them; a count, "up to" or a player rejects.
pub(super) fn own_targets(clause: &ast::Condition) -> Option<Result<Scope, Failure>> {
    let ast::Condition::Targets(t) = clause else {
        return None;
    };
    Some(match (t.what.as_ref(), t.target.as_ref()) {
        (ast::ObjectRef::It(_), ast::ConditionTargetsTarget::ObjectRef(target)) => {
            match target.as_ref() {
                ast::ObjectRef::Filter(f) => one_target(f),
                _ => Err(gap("cost-modification:targets")),
            }
        }
        _ => Err(gap("cost-modification:targets")),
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

/// CR 601.2f, 602.2b, 605.1a: "[Keyword] abilities [of permanents] [a player
/// activates] [that target ...] cost {N} more or less to activate [unless
/// they're mana abilities]". A scope that names no permanent reaches an
/// ability wherever it functions, a typecycling ability as a cycling one
/// (CR 702.29f).
fn activation_cost(
    x: &ast::StaticEffectCostModification,
    scope_data: &ast::CostModificationScopeActivate,
) -> Result<StaticAbility, Failure> {
    use ast::CostModificationScopeActivateKeyword as K;
    let reject = || gap("cost-modification:activation");
    let ast::CostModificationScopeActivate {
        source,
        activator,
        abilities,
        keyword,
        loyalty,
        occurrence: None,
    } = scope_data
    else {
        return Err(reject());
    };
    let mut targets = None;
    let affects = match source.as_deref() {
        Some(ast::ObjectRef::Each(each))
            if each.filter.targets.is_some() && abilities.is_none() =>
        {
            let (filter, wanted) = targeting(&each.filter)?;
            targets = wanted;
            matching(&filter, false)?
        }
        Some(source) => scope(source, false)?,
        None => Scope::Matching {
            filter: Pred(vec![]),
            member: None,
            zone: ZoneExpr::Anywhere,
        },
    };
    let keyword = match keyword {
        None => None,
        Some(K::Equip) => Some(KeywordAbility::Equip),
        Some(K::Cycling) => Some(KeywordAbility::Cycling),
        Some(K::Boast) => Some(KeywordAbility::Boast),
        Some(K::Exhaust) => Some(KeywordAbility::Exhaust),
        Some(K::PowerUp) => Some(KeywordAbility::PowerUp),
        Some(K::Ninjutsu) => Some(KeywordAbility::Ninjutsu),
    };
    let sort = match (keyword, loyalty) {
        (Some(_), Some(_)) => return Err(reject()),
        (None, Some(_)) => Some(AbilitySort::Loyalty),
        (name, None) => name.map(AbilitySort::Keyword),
    };
    let mut which = if sort.is_some() || targets.is_some() {
        ActivationBan::NonMana
    } else {
        ActivationBan::All
    };
    if let Some(abilities) = abilities {
        let ast::ObjectRef::Each(each) = abilities.as_ref() else {
            return Err(reject());
        };
        let (rest, wanted) = targeting(&each.filter)?;
        let mut filter = (*rest).clone();
        // CR 605.1a: an ability that targets is no mana ability.
        if filter.mana_ability.take().is_some_and(|mana| !mana) || wanted.is_some() {
            which = ActivationBan::NonMana;
        }
        if filter.cls != Some(ast::ObjectFilterCls::Ability)
            || crate::operands::present_fields(&filter) != ["cls"]
            || each.filter.mana_ability == Some(true)
        {
            return Err(reject());
        }
        targets = wanted;
    }
    let of = Priced::Abilities {
        affects,
        abilities: which,
        activator: (activator.as_deref()).map_or(Ok(PlayerExpr::EachPlayer), whom)?,
        sort,
    };
    changes(x, FunctioningZone::Battlefield, of, targets)
}

/// CR 601.2c, 601.2f, 115.3: "for each target [beyond the first]" of the
/// spell being cast. "This spell" names it when the rule changes the
/// source's own cost, the affected object when it changes other spells'
/// costs. A filtered count measures distinct objects instead.
fn spell_targets(
    count: &ast::AmountTargetCount,
    affects: &Scope,
) -> Result<TargetMeasure, Failure> {
    let reject = || gap("cost-modification:target-count");
    match count.of.as_ref() {
        ast::AmountTargetCountOf::ObjectRef(object)
            if *affects == Scope::Source
                && matches!(object.as_ref(), ast::ObjectRef::This(this) if this.noun == "spell") => {
        }
        ast::AmountTargetCountOf::AffectedObject(_) if *affects != Scope::Source => {}
        _ => return Err(reject()),
    }
    match (&count.matching, count.beyond) {
        (Some(filter), None) => Ok(TargetMeasure::Distinct(target_scope(filter)?)),
        (None, beyond) => Ok(TargetMeasure::Occurrences {
            beyond: u32::try_from(beyond.unwrap_or(0)).map_err(|_| reject())?,
        }),
        _ => Err(reject()),
    }
}

/// CR 601.2f, 602.2b: "This ability costs [symbols] more/less to activate
/// [for each ...] [if ...]". The multiplier and condition read the source as
/// its statics do; any other qualifier rejects the whole ability.
pub(crate) fn activation_cost_change(
    adjustment: &ast::CostModification,
) -> Result<CostChange, Failure> {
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
    let mut made = bound_cost_change(change, bindings.as_deref(), multiplier.as_deref())?;
    match clause.as_deref().and_then(own_targets) {
        Some(targets) => made.targets.push(TargetMeasure::Any(targets?)),
        None => made.when = clause.as_deref().map(condition).transpose()?,
    }
    Ok(made)
}

/// CR 601.2c, 602.2b: the power, colors or counters "of the creature it
/// targets". A static's checker refuses it.
fn target_amount(amount: &ast::Amount) -> Option<Amount> {
    let one = |object: &ast::ObjectRef| {
        matches!(object, ast::ObjectRef::TargetedBy(by)
            if matches!(by.source.as_ref(), ast::ObjectRefTargetedBySource::ObjectRef(source)
                if matches!(source.as_ref(), ast::ObjectRef::This(this) if this.noun == "ability")))
    };
    let set = SetExpr::One {
        object: Ref::Recipient,
    };
    match amount {
        ast::Amount::Attribute(x) if one(&x.of) => Some(Amount::Total {
            set,
            stat: match x.attribute {
                ast::PropertyConstraintProperty::Power => kir::Stat::Power,
                ast::PropertyConstraintProperty::Toughness => kir::Stat::Toughness,
                _ => return None,
            },
        }),
        ast::Amount::DistinctCount(x)
            if x.characteristic == ast::AmountDistinctCountCharacteristic::Color
                && one(&x.among) =>
        {
            Some(Amount::Distinct {
                set,
                characteristic: kir::DistinctCharacteristic::Color,
            })
        }
        ast::Amount::CounterCount(x) => match (x.counter.as_ref(), x.on.as_ref()) {
            (
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(counter),
                ast::ConditionTargetsTarget::ObjectRef(on),
            ) if one(on) => Some(Amount::CountersOn {
                object: Ref::Recipient,
                counter: Some(crate::operands::object_counter_kind(&counter.r#type).ok()?),
            }),
            _ => None,
        },
        _ => None,
    }
}

/// CR 107.3, 601.2f: "costs {X} less, where X is [amount]" is {1} less for
/// each of that amount; any other binding rejects as a qualifier.
fn bound_cost_change(
    change: &ast::CostModificationChange,
    bindings: Option<&[ast::CostModificationBindingsItem]>,
    multiplier: Option<&ast::Amount>,
) -> Result<CostChange, Failure> {
    let counted = |amount: &ast::Amount| match target_amount(amount) {
        Some(amount) => Ok(amount),
        None => number(amount),
    };
    match (bindings, multiplier) {
        (None, multiplier) => Ok(CostChange::of(
            cost_change(change)?,
            multiplier.map(counted).transpose()?,
        )),
        (Some([binding]), None) if change.symbols == ["X"] => Ok(CostChange::of(
            changed(change.direction, one_generic()),
            Some(counted(&binding.value)?),
        )),
        _ => Err(gap("cost-modification:qualifier")),
    }
}

pub(in crate::rules) fn cost_change(
    change: &ast::CostModificationChange,
) -> Result<ManaChange, Failure> {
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
) -> ManaChange {
    match direction {
        ast::CostModificationChangeDirection::Increase => ManaChange::Increase { mana },
        ast::CostModificationChangeDirection::Reduce => ManaChange::Reduce {
            mana,
            floor: false,
            colored_only: false,
        },
    }
}

/// The {1} a cost change by {X} multiplies.
pub(in crate::rules) fn one_generic() -> ManaCost {
    ManaCost::new(1, vec![])
}
