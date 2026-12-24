//! Spell and activation cost modification statics (CR 601.2f, 602.2b).
use super::*;

/// CR 118.7: one rule for each part of the scope.
pub(super) fn cost_modification(
    x: &ast::StaticEffectCostModification,
) -> Result<Vec<StaticAbility>, Failure> {
    use ast::CostModificationScopeVariant2Cost as Cost;
    let player = |who: Option<&ast::PlayerRef>| who.map_or(Ok(PlayerExpr::EachPlayer), player);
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
            CostChange::of(
                cost_change(&x.change)?,
                Some(spell_targets(count, affects)?),
            )
        }
        (bindings, multiplier, _) => bound_cost_change(&x.change, bindings, multiplier)?,
    };
    change.targets = targets;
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
        StaticRule::CostChange { of, change },
        x.condition.as_deref().map(condition).transpose()?,
    ))
}

/// CR 115.1: `filter` without its "that target [an object]", and that object.
fn targeting(filter: &ast::ObjectFilter) -> Result<(ast::ObjectFilter, Option<Scope>), Failure> {
    // The account knows the printed node, not a copy of it.
    let targets = match filter.targets.as_deref() {
        None => None,
        Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(target)) => {
            Some(match target.as_ref() {
                ast::ObjectRef::Filter(one) => one_target(one)?,
                other => match scope(other, false)? {
                    Scope::Source => Scope::Source,
                    _ => return Err(gap("cost-modification:targets")),
                },
            })
        }
        Some(_) => return Err(gap("cost-modification:targets")),
    };
    let mut filter = filter.clone();
    filter.targets = None;
    Ok((filter, targets))
}

/// "A [quality]" as a target: a permanent, a spell or a graveyard card.
fn one_target(f: &ast::ObjectRefFilter) -> Result<Scope, Failure> {
    let one = matches!(f.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1);
    if !one || f.up_to.is_some() || f.group_constraints.is_some() || f.random.is_some() {
        return Err(gap("cost-modification:targets"));
    }
    let mut filter = (*f.filter).clone();
    let zone = match filter.cls {
        _ if on_battlefield(&filter) => {
            return static_filter(&filter).map(Scope::matching);
        }
        Some(ast::ObjectFilterCls::Spell) => ZoneExpr::Stack,
        // CR 109.2a: a card a spell targets with no zone named is in a
        // graveyard.
        Some(ast::ObjectFilterCls::Card) => ZoneExpr::Graveyards,
        _ => return Err(gap("cost-modification:targets")),
    };
    filter.cls = None;
    Ok(Scope::Matching {
        filter: crate::operands::lower_card_filter(&filter)?,
        member: None,
        zone,
    })
}

fn spell_cost(
    x: &ast::StaticEffectCostModification,
    scope_data: &ast::CostModificationScopeCast,
) -> Result<Vec<StaticAbility>, Failure> {
    let (affects, targets) = match scope_data.spells.as_ref() {
        ast::ObjectRef::Each(each) => {
            let (filter, targets) = targeting(&each.filter)?;
            (matching(&filter, true)?, targets)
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
        .map(player)
        .transpose()?
        .unwrap_or(PlayerExpr::EachPlayer);
    let cast_if = scope_data
        .occurrence
        .as_deref()
        .map(|occurrence| cast_ordinal(occurrence, &affects, &caster))
        .transpose()?;
    let origins = cast_origins(scope_data)?.into_iter();
    origins
        .map(|cast_from| {
            let of = Priced::Spells {
                affects: affects.clone(),
                caster: caster.clone(),
                cast_from,
                cast_if: cast_if.clone(),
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
    Some(match (t.what.as_ref(), t.target.as_ref()) {
        (ast::ObjectRef::It(_), ast::AmountCounterCountOn::ObjectRef(target)) => {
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
        loyalty: None,
        occurrence: None,
    } = scope_data
    else {
        return Err(reject());
    };
    let affects = match source {
        Some(source) => match scope(source, false)? {
            Scope::Source => return Err(reject()),
            affects => affects,
        },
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
    let mut targets = None;
    // Every keyword named here is on no mana ability.
    let mut which = match keyword {
        Some(_) => ActivationBan::NonMana,
        None => ActivationBan::All,
    };
    if let Some(abilities) = abilities {
        let ast::ObjectRef::Each(each) = abilities.as_ref() else {
            return Err(reject());
        };
        let (mut filter, wanted) = targeting(&each.filter)?;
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
        activator: (activator.as_deref()).map_or(Ok(PlayerExpr::EachPlayer), player)?,
        keyword,
    };
    changes(x, FunctioningZone::Battlefield, of, targets)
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
        Some(targets) => made.targets = Some(targets?),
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
                ast::AmountCounterCountOn::ObjectRef(on),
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
        None => cost_amount(amount),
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
