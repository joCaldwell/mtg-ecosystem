//! Entry replacement statics: tapped, choices and entry counters (CR 614.1c, 614.12).
use super::*;

pub(crate) fn kicked_entry_counters(
    effect: &ast::StaticEffect,
) -> Option<&ast::StaticEffectEntersWithCounters> {
    let ast::StaticEffect::Conditional(clause) = effect else {
        return None;
    };
    let ast::Condition::Kicked(kicked) = &*clause.condition else {
        return None;
    };
    let ast::StaticEffect::EntersWithCounters(counters) = &*clause.effect else {
        return None;
    };
    (clause.otherwise.is_none()
        && crate::references::names_source(&kicked.what)
        && kicked.kicker_cost.is_none()
        && kicked.comparison.op == ast::ComparisonOp::Ge
        && matches!(&*kicked.comparison.value, ast::Amount::Fixed(n) if n.value == 1)
        && matches!(&*counters.what, ast::ObjectRef::It(_))
        && counters.multiplier.is_none()
        && counters.additional.is_none()
        && counters.condition.is_none()
        && counters.condition_kind.is_none()
        && counters.bindings.is_none())
    .then_some(counters)
}

/// CR 614.1c: "enters tapped [unless condition]".
pub(super) fn enters_tapped(x: &ast::StaticEffectEntersTapped) -> Result<StaticAbility, Failure> {
    let affects = entry_scope(&x.what, "enters-tapped:source")?;
    let condition = match (x.condition.as_deref(), x.condition_kind) {
        (None, None) => None,
        (Some(condition), Some(ast::SentenceConditionKind::Unless)) if affects == Scope::Source => {
            Some(entry_condition(condition)?)
        }
        _ => return Err(gap("enters-tapped:conditional")),
    };
    Ok(ability(
        FunctioningZone::Battlefield,
        StaticEffect::EntersTapped { affects, condition },
    ))
}

/// CR 614.1c: "as [this permanent] enters, choose ...".
pub(super) fn as_enters(x: &ast::StaticEffectAsEnters) -> Result<StaticAbility, Failure> {
    let ast::StaticEffectAsEnters {
        what,
        effects,
        enters_with: None,
    } = x
    else {
        return Err(gap("entry-choice:with-counters"));
    };
    if !crate::references::names_source(what) {
        return Err(gap("entry-choice:source"));
    }
    if day_if_neither(effects) {
        return Ok(ability(
            FunctioningZone::Battlefield,
            StaticEffect::DayOnEntry {},
        ));
    }
    let domain = chosen_on_entry(effects).ok_or_else(|| gap("entry-choice:as-enters"))?;
    let link = crate::operands::kept_link(&domain).ok_or_else(|| gap("entry-choice:link"))?;
    let choice = kir::EntryChoice::yours(link, domain);
    Ok(ability(
        FunctioningZone::Battlefield,
        StaticEffect::ChooseOnEntry { choice },
    ))
}

/// CR 614.1c, 607.2d: what each "as this enters, choose" of `abilities`
/// chooses from, in print order.
pub(crate) fn entry_domains(abilities: &[ast::Ability]) -> Vec<kir::ChoiceDomain> {
    fn read(effect: &ast::StaticEffect, domains: &mut Vec<kir::ChoiceDomain>) {
        match effect {
            ast::StaticEffect::AsEnters(entry) => domains.extend(chosen_on_entry(&entry.effects)),
            ast::StaticEffect::Group(group) => {
                (group.effects.iter()).for_each(|effect| read(effect, domains));
            }
            _ => {}
        }
    }
    let mut domains = vec![];
    for ability in abilities {
        if let ast::Ability::Static(ability) = ability {
            read(&ability.effect, &mut domains);
        }
    }
    domains
}

/// CR 732.1: "if it's neither day nor night, it becomes day".
fn day_if_neither(effects: &[ast::Sentence]) -> bool {
    let [
        ast::Sentence {
            condition: Some(condition),
            condition_kind: Some(ast::SentenceConditionKind::If),
            condition_position: None,
            steps,
            otherwise: None,
            bindings: None,
            after_conditional: None,
        },
    ] = effects
    else {
        return false;
    };
    matches!(&**condition, ast::Condition::DayNight(now)
        if now.state == ast::ConditionDayNightState::Neither)
        && matches!(steps.as_slice(), [effect @ ast::Effect::SetDayNight(set)]
            if set.to == ast::TriggerDayNightChangesTo::Day
                && effect.first_unread_field(&["to"]).is_none())
}

/// CR 614.1c: "as [this permanent] enters, you may [pay life / reveal] ...".
pub(super) fn entry_payment_choice(
    x: &ast::StaticEffectEntryChoice,
) -> Result<StaticAbility, Failure> {
    if !crate::references::names_source(&x.what) {
        return Err(gap("entry-choice:source"));
    }
    if !matches!(&*x.who, ast::PlayerRef::You(_)) {
        return Err(gap("entry-choice:payer"));
    }
    let cost = match x.costs.as_slice() {
        [ast::Cost::PayLife(cost)] => cost,
        [ast::Cost::Reveal(cost)] => {
            return Ok(ability(
                FunctioningZone::Battlefield,
                StaticEffect::RevealOrEnterTapped {
                    filter: entry_reveal_filter(cost)?,
                },
            ));
        }
        _ => return Err(gap("entry-choice:cost")),
    };
    if cost.multiplier.is_some() {
        return Err(gap("entry-choice:payer"));
    }
    let amount = fixed_nonnegative(&cost.amount)?;
    if amount == Quantity::zero() {
        return Err(gap("entry-choice:zero"));
    }
    Ok(ability(
        FunctioningZone::Battlefield,
        StaticEffect::PayLifeOrEnterTapped { amount },
    ))
}

/// CR 614.1c, 122.6: "[this permanent / permanents] enters with [N / X] counters".
pub(super) fn enters_with_counters(
    x: &ast::StaticEffectEntersWithCounters,
    only_if: Option<&ast::Condition>,
) -> Result<StaticAbility, Failure> {
    let affects = entry_scope(&x.what, "enters-with-counters:scope")?;
    let own = affects == Scope::Source;
    if own == x.additional.is_some() {
        return Err(gap("enters-with-counters:additional"));
    }
    // CR 400.7d, 601.2h: "for each mana from a Treasure spent to cast them"
    // is read from each entrant's own cast.
    let each = match x.multiplier.as_deref() {
        Some(ast::Amount::ManaSpent(spent)) if !own => {
            if !matches!(
                &*spent.what,
                ast::ObjectRef::It(_) | ast::ObjectRef::Them(_)
            ) || !one(&x.count)
            {
                return Err(gap("enters-with-counters:multiplier"));
            }
            Some(crate::compose::spent_amount(spent).map_err(gap)?.amount())
        }
        _ => None,
    };
    if !own
        && (x.bindings.is_some()
            || x.multiplier.is_some() != each.is_some()
            || x.condition.is_some()
            || x.condition_kind.is_some()
            || !matches!(*x.count, ast::Amount::Fixed(_)))
    {
        return Err(gap("enters-with-counters:additional-modifier"));
    }
    let printed = match only_if {
        Some(clause) if x.condition.is_none() => {
            (Some(clause), Some(ast::SentenceConditionKind::If))
        }
        Some(_) => return Err(gap("enters-with-counters:condition")),
        None => (x.condition.as_deref(), x.condition_kind),
    };
    let condition = match printed {
        (None, None) => None,
        (Some(clause), Some(ast::SentenceConditionKind::If))
            if x.multiplier.is_none() && matches!(&*x.count, ast::Amount::Fixed(_)) =>
        {
            // CR 702.33d, 702.138c: "escapes with" / "if it was kicked, it enters with".
            if let Some((what, query)) = crate::compose::turn_facts::paid_cost_read(clause)
                && what.is_none_or(crate::references::names_source)
            {
                Some(query.compare(kir::Cmp::AtLeast, 1.into()))
            } else if let Some(spent) = spent_on_entrant(clause) {
                Some(spent.map_err(gap)?)
            } else {
                let (test, negate) = match clause {
                    ast::Condition::Not(not) => (not.of.as_ref(), true),
                    _ => (clause, false),
                };
                if !matches!(test, ast::Condition::WasCast(cast) if crate::compose::condition::own_hand_cast(cast))
                {
                    return Err(gap("enters-with-counters:condition"));
                }
                let cast = kir::HistoryQuery::own_cast_from(HistoryZone::OwnHand)
                    .compare(kir::Cmp::AtLeast, 1.into());
                Some(if negate {
                    Cond::Not {
                        condition: Box::new(cast),
                    }
                } else {
                    cast
                })
            }
        }
        _ => return Err(gap("enters-with-counters:condition")),
    };
    let kind = match x.counter.r#type.as_str() {
        "loyalty" => kir::CounterKind::Loyalty,
        name => object_counter_kind(name).map_err(|_| gap("enters-with-counters:kind"))?,
    };
    if !kir::entry_counter_kind(&kind, &affects) {
        return Err(gap("enters-with-counters:kind"));
    }
    // CR 107.3: local definitions take precedence over an announced X.
    let amount = if let Some(bindings) = &x.bindings {
        let [binding] = bindings.as_slice() else {
            return Err(gap("enters-with-counters:bindings"));
        };
        if !matches!(*x.count, ast::Amount::X(_)) || condition.is_some() || x.multiplier.is_some() {
            return Err(gap("enters-with-counters:bindings"));
        }
        entry_amount(&binding.value)?
    } else if matches!(*x.count, ast::Amount::X(_)) && x.multiplier.is_none() {
        return Ok(ability(
            FunctioningZone::Battlefield,
            StaticEffect::EntersWithAnnouncedXCounters { kind },
        ));
    } else if let Some(each) = each {
        each
    } else {
        let count = entry_amount(&x.count)?;
        match x.multiplier.as_deref().map(entry_amount).transpose()? {
            None => count,
            Some(counted) => match count {
                Amount::Fixed { value } if value == Quantity::from(1) => counted,
                Amount::Fixed { value } => Amount::Times {
                    factor: value,
                    of: Box::new(counted),
                },
                _ => return Err(gap("enters-with-counters:multiplier")),
            },
        }
    };
    Ok(ability(
        FunctioningZone::Battlefield,
        StaticEffect::EntersWithCounters {
            affects,
            kind,
            amount,
            condition,
            otherwise: None,
        },
    ))
}

/// CR 400.7d, 601.2h: a test of the mana spent to cast the entrant itself.
/// An entry that wasn't cast spent none, so "it wasn't cast or no mana was
/// spent to cast it" is the second half alone.
fn spent_on_entrant(clause: &ast::Condition) -> Option<Result<Cond, &'static str>> {
    let clause = match clause {
        ast::Condition::Conditions(either)
            if either.condition == ast::ConditionConditionsCondition::AnyOf
                && let [
                    ast::Condition::Not(not),
                    spent @ ast::Condition::ManaSpentToCast(mana),
                ] = either.conditions.as_slice()
                && matches!(&*not.of, ast::Condition::WasCast(cast)
                    if (&cast.by, &cast.from, &cast.not_from, &cast.when)
                        == (&None, &None, &None, &None))
                && matches!(&*mana.comparison.value, ast::Amount::Fixed(n) if n.value == 0)
                && mana.comparison.op == ast::ComparisonOp::Eq =>
        {
            spent
        }
        _ => clause,
    };
    crate::compose::mana_spent(clause, "", &|_, what| {
        (matches!(what, ast::ObjectRef::This(_)) || crate::references::names_source(what))
            .then_some(None)
    })
}

/// CR 614.1c: what one "as [this permanent] enters, choose ..." chooses from.
fn chosen_on_entry(effects: &[ast::Sentence]) -> Option<kir::ChoiceDomain> {
    use kir::ChoiceDomain as Domain;
    let [
        ast::Sentence {
            condition: None,
            condition_kind: None,
            condition_position: None,
            steps,
            otherwise: None,
            bindings: None,
            after_conditional: None,
        },
    ] = effects
    else {
        return None;
    };
    let [effect] = steps.as_slice() else {
        return None;
    };
    let (who, choice) = match effect {
        ast::Effect::CreatureType(value) => {
            let ast::EffectCreatureType {
                effect: ast::LitChooseValue::ChooseValue,
                who,
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                excluding: None,
            } = value.as_ref()
            else {
                return None;
            };
            (who, Domain::value(kir::ValueDomain::CreatureType))
        }
        ast::Effect::Color(value) => {
            let ast::EffectColor {
                effect: ast::LitChooseValue::ChooseValue,
                who,
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                count: None,
                excluding,
                options: None,
                among: None,
            } = value.as_ref()
            else {
                return None;
            };
            // CR 105.1: "a color other than green" excludes named colors.
            let excluding: Vec<_> = excluding
                .iter()
                .flatten()
                .map(crate::operands::color)
                .collect();
            (who, Domain::color(excluding))
        }
        ast::Effect::ChooseObject(value) => {
            let ast::EffectChooseObject {
                who,
                what,
                optional: None,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                per_permanent_type: None,
                secret: None,
                r#for: None,
            } = value.as_ref()
            else {
                return None;
            };
            let ast::AmountCounterCountOn::PlayerRef(player) = what.as_ref() else {
                return None;
            };
            let players = match player.as_ref() {
                ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
                ast::PlayerRef::AnOpponent(_) => {
                    PlayerExpr::opponents_of(PlayerExpr::static_controller())
                }
                _ => return None,
            };
            (who, Domain::player(players))
        }
        _ => return None,
    };
    matches!(who.as_ref(), ast::PlayerRef::You(_)).then_some(choice)
}

/// CR 614.12: the entrant's own rule or an existing permanent's filter.
fn entry_scope(what: &ast::ObjectRef, reason: &str) -> Result<Scope, Failure> {
    if crate::references::names_source(what) {
        return Ok(Scope::Source);
    }
    if matches!(what, ast::ObjectRef::Each(_) | ast::ObjectRef::All(_))
        && let Ok(Scope::Matching {
            filter,
            member: None,
            zone: ZoneExpr::Battlefield,
        }) = scope(what, false)
        && kir::entry_tap_filter(&filter)
    {
        return Ok(Scope::matching(filter));
    }
    Err(gap(reason))
}

/// CR 107.3, 614.12: how many counters a permanent enters with, read once as
/// it enters: a printed count, what a printed count is multiplied by, and a
/// defined X alike.
fn entry_amount(value: &ast::Amount) -> Result<Amount, Failure> {
    match value {
        ast::Amount::Fixed(_) => {
            let value = fixed_nonnegative(value)?;
            if value == Quantity::zero() {
                return Err(gap("enters-with-counters:zero"));
            }
            Ok(Amount::Fixed { value })
        }
        ast::Amount::KickerCount(kicked) if crate::references::names_source(&kicked.of) => {
            Ok(Amount::CostPayments {
                options: crate::compose::cast_options::own(CastKeyword::Kicker),
            })
        }
        ast::Amount::ManaSpent(_) | ast::Amount::CastCount(_) => entry_history(value),
        ast::Amount::Count(count) => entry_count(&count.of),
        other => cost_amount(other),
    }
}

/// CR 614.1c, 105.1, 601.2h, 903.8: a cast history read as the permanent
/// enters: the mana or the colours of mana spent to cast it ("it" names the
/// entrant), or your commander casts from the command zone this game.
fn entry_history(amount: &ast::Amount) -> Result<Amount, Failure> {
    let refused = || gap("enters-with-counters:history");
    match crate::compose::history_amount(amount) {
        Ok(Some(query)) if query.cast_number() || query.command_zone_casts() => Ok(query.amount()),
        _ => Err(refused()),
    }
}

/// CR 400.7, 614.12: a count of objects as the permanent enters, "other"
/// than the entrant.
fn entry_count(filter: &ast::ObjectFilter) -> Result<Amount, Failure> {
    // The account answers for the printed node, not a copy.
    if let Some(exclusion) = filter.other_than.as_deref()
        && !matches!(exclusion, ast::ObjectFilterOtherThan::ObjectRef(source)
            if crate::references::names_source(source))
    {
        return Err(gap("enters-with-counters:count-exclusion"));
    }
    let mut terms = filter.clone();
    if terms.other_than.take().is_some() {
        terms.other = Some(true);
    }
    let other = terms.other == Some(true);
    let amount = cost_amount(&ast::Amount::Count(Box::new(ast::AmountCount {
        of: Box::new(terms),
    })))?;
    // CR 400.7: a card entering from the counted graveyard is
    // not the entrant, so "other" there cannot exclude it.
    if other
        && matches!(
            amount,
            Amount::Count {
                set: kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyards | kir::ZoneExpr::Graveyard { .. },
                    ..
                }
            }
        )
    {
        return Err(gap("enters-with-counters:graveyard-other"));
    }
    Ok(amount)
}

/// CR 614.12, 701.20a: "you may reveal a [filter] card from your hand":
/// exactly one card, from the entering controller's own hand, by printed
/// characteristics (the library-card filter vocabulary).
fn entry_reveal_filter(cost: &ast::CostReveal) -> Result<Pred, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let ast::ObjectRef::Filter(what) = &*cost.what else {
        return Err(gap("entry-choice:reveal:object"));
    };
    let one = matches!(&*what.count, ast::Amount::Fixed(n) if n.value == 1);
    if cost.from.is_some()
        || !one
        || what.up_to.is_some()
        || what.group_constraints.is_some()
        || what.random.is_some()
    {
        return Err(gap("entry-choice:reveal:count"));
    }
    let mut filter = (*what.filter).clone();
    match filter.zone.take().as_deref() {
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner,
            depth: None,
            position: None,
        }) if owner.as_deref() == Some(&Owner::Your) => {}
        _ => return Err(gap("entry-choice:reveal:zone")),
    }
    if filter.cls != Some(ast::ObjectFilterCls::Card) {
        return Err(gap("entry-choice:reveal:class"));
    }
    let pred = lower_card_filter(&filter)?;
    if pred.0.is_empty() {
        return Err(gap("entry-choice:reveal:unfiltered"));
    }
    Ok(pred)
}

/// CR 614.1d: "enters tapped unless [condition]": the condition read as the
/// permanent would enter ([`crate::compose::condition::lower`]); the entry
/// site admits it.
fn entry_condition(value: &ast::Condition) -> Result<Cond, Failure> {
    let site = crate::compose::condition::Site {
        you: PlayerExpr::static_controller(),
        resolved: None,
        event_pattern: None,
        set: &counted_set,
        amount: &|_, value| amount(value),
        reject: &|what| gap(&format!("enters-tapped:{what}")),
        object: None,
        at: crate::compose::condition::ReadAt::Source,
        leaf: None,
        vars: &crate::compose::vars::VarIds::default(),
    };
    Ok(Cond::Not {
        condition: Box::new(crate::compose::condition::lower(&site, "", value)?),
    })
}
