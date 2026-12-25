//! Entry replacement statics: tapped, choices and entry counters (CR 614.1c, 614.12).
use super::*;

/// CR 614.1c: "enters tapped [unless / if condition]", or "if [only_if], it
/// enters tapped".
pub(super) fn enters_tapped(
    x: &ast::StaticEffectEntersTapped,
    only_if: Option<&ast::Condition>,
) -> Result<StaticAbility, Failure> {
    use ast::SentenceConditionKind as Kind;
    let affects = scope(&x.what, false)?;
    let printed = match only_if {
        Some(condition) if x.condition.is_none() => (Some(condition), Some(Kind::If)),
        Some(_) => return Err(gap("enters-tapped:nested-conditional")),
        None => (x.condition.as_deref(), x.condition_kind),
    };
    let condition = match printed {
        (None, None) => None,
        (Some(condition), Some(kind @ (Kind::Unless | Kind::If))) if affects == Scope::Source => {
            Some(entry_condition(condition, kind == Kind::Unless)?)
        }
        _ => return Err(gap("enters-tapped:conditional")),
    };
    Ok(ability(
        FunctioningZone::Battlefield,
        StaticEffect::EntersTapped { affects, condition },
    ))
}

/// "[This permanent] enters with [N] counters", with what is counted among
/// the permanents of `who`, the player just chosen (CR 607.2d, 614.12a).
pub(super) struct EntryCounters<'a> {
    what: &'a ast::ObjectRef,
    counter: &'a ast::CounterSpec,
    count: &'a ast::Amount,
    multiplier: Option<&'a ast::Amount>,
    condition: Option<&'a ast::Condition>,
    condition_kind: Option<ast::SentenceConditionKind>,
    bindings: Option<&'a [ast::ManaSpendingRiderEntryEffectBindingsItem]>,
    who: Option<PlayerExpr>,
}

macro_rules! entry_counters {
    ($x:expr, $who:expr) => {
        EntryCounters {
            what: &$x.what,
            counter: &$x.counter,
            count: &$x.count,
            multiplier: $x.multiplier.as_deref(),
            condition: $x.condition.as_deref(),
            condition_kind: $x.condition_kind,
            bindings: $x.bindings.as_deref(),
            who: $who,
        }
    };
}

impl<'a> From<&'a ast::StaticEffectEntersWithCounters> for EntryCounters<'a> {
    fn from(x: &'a ast::StaticEffectEntersWithCounters) -> Self {
        entry_counters!(x, None)
    }
}

/// CR 614.1c: "as [this permanent] enters, choose ...", and the counters it
/// enters with for what was chosen.
pub(super) fn as_enters(x: &ast::StaticEffectAsEnters) -> Result<Vec<StaticAbility>, Failure> {
    let ast::StaticEffectAsEnters {
        what,
        effects,
        enters_with,
    } = x;
    if !crate::references::names_source(what) {
        return Err(gap("entry-choice:source"));
    }
    let own = |effect| ability(FunctioningZone::Battlefield, effect);
    if day_if_neither(effects) && enters_with.is_none() {
        return Ok(vec![own(StaticEffect::DayOnEntry {})]);
    }
    let domain = chosen_on_entry(effects, &PlayerExpr::static_controller())?;
    let link = crate::operands::kept_link(&domain).ok_or_else(|| gap("entry-choice:link"))?;
    let counters = (enters_with.as_deref())
        .map(|counters| {
            let who = matches!(domain, kir::ChoiceDomain::Players { .. })
                .then(|| PlayerExpr::chosen(link));
            enters_with_counters(entry_counters!(counters, who), None)
        })
        .transpose()?;
    let mut choice = kir::EntryChoice::yours(link, domain);
    if (effects.iter())
        .flat_map(|sentence| &sentence.steps)
        .any(crate::rules::chosen_in_secret)
    {
        choice.chooser = choice.chooser.secretly();
    }
    let chosen = own(StaticEffect::ChooseOnEntry { choice });
    Ok(std::iter::once(chosen).chain(counters).collect())
}

/// CR 614.1e, 708.11: "as [this permanent] is turned face up, put [N]
/// counters on it", and as it enters when that is printed too.
pub(super) fn as_turned_up(
    x: &ast::StaticEffectAsTurnedFaceUp,
) -> Result<Vec<StaticAbility>, Failure> {
    let refused = || gap("as-turned-face-up");
    let [
        ast::Sentence {
            condition: None,
            condition_kind: None,
            condition_position: None,
            steps,
            otherwise: None,
            bindings,
            after_conditional: None,
        },
    ] = &x.effects[..]
    else {
        return Err(refused());
    };
    let [step @ ast::Effect::PutCounters(put)] = &steps[..] else {
        return Err(refused());
    };
    if !crate::references::names_source(&x.what)
        || !matches!(&*put.on, ast::ObjectRef::It(_))
        || step
            .first_unread_field(&["counter", "count", "on"])
            .is_some()
    {
        return Err(refused());
    }
    let amount = match bindings.as_deref().unwrap_or_default() {
        [] => number(&put.count)?,
        [binding] if matches!(&*put.count, ast::Amount::X(_)) => number(&binding.value)?,
        _ => return Err(refused()),
    };
    let kind = object_counter_kind(&put.counter.r#type).map_err(|_| refused())?;
    let own = |effect| ability(FunctioningZone::Battlefield, effect);
    let mut abilities = vec![];
    if x.also_enters.is_some() {
        abilities.push(own(StaticEffect::EntersWithCounters {
            affects: Scope::Source,
            kind: kind.clone(),
            amount: amount.clone(),
            condition: None,
            keywords: vec![],
            instead: false,
        }));
    }
    abilities.push(own(StaticEffect::TurnsUpWithCounters { kind, amount }));
    Ok(abilities)
}

/// CR 607.2d, 614.1c: what each of `abilities` whose answer the permanent
/// keeps chooses from, in print order.
pub(crate) fn kept_domains(abilities: &[ast::Ability]) -> Vec<kir::ChoiceDomain> {
    fn read(effect: &ast::StaticEffect, domains: &mut Vec<kir::ChoiceDomain>) {
        match effect {
            ast::StaticEffect::AsEnters(entry) => {
                domains.extend(chosen_on_entry(
                    &entry.effects,
                    &PlayerExpr::static_controller(),
                ));
            }
            ast::StaticEffect::EntersWithCounterChoice(entry) => {
                domains.extend(counter_words(entry).map(|(domain, _)| domain));
            }
            ast::StaticEffect::Group(group) => {
                (group.effects.iter()).for_each(|effect| read(effect, domains));
            }
            _ => {}
        }
    }
    let mut domains = vec![];
    for ability in abilities {
        match ability {
            ast::Ability::Static(ability) => read(&ability.effect, &mut domains),
            ast::Ability::Triggered(ability) => domains.extend(kept_by_trigger(ability)),
            ast::Ability::Keywords(listed)
                if (listed.keywords.iter()).any(|keyword| keyword.keyword == "tribute") =>
            {
                domains.extend(crate::compose::keywords::tribute_choices());
            }
            _ => {}
        }
    }
    domains
}

type EntryOption = ast::StaticEffectEntersWithCounterChoiceOptionsItem;

/// CR 614.1c: "your choice of [a deathtouch counter] or [a lifelink counter]",
/// each way to choose `count` of them as one word, and what each word puts.
fn counter_words(
    x: &ast::StaticEffectEntersWithCounterChoice,
) -> Result<(kir::ChoiceDomain, Vec<Vec<&EntryOption>>), Failure> {
    if !x.options.iter().all(|option| one(&option.count)) {
        return Err(gap("enters-with-counter-choice:count"));
    }
    let mut ways: Vec<Vec<&EntryOption>> = vec![];
    for (at, first) in x.options.iter().enumerate() {
        match x.count {
            1 => ways.push(vec![first]),
            2 => ways.extend(x.options[at + 1..].iter().map(|second| vec![first, second])),
            _ => return Err(gap("enters-with-counter-choice:number")),
        }
    }
    let words = (ways.iter())
        .map(|way| {
            let names: Vec<_> = way.iter().map(|option| &*option.counter.r#type).collect();
            let noun = if way.len() == 1 {
                "counter"
            } else {
                "counters"
            };
            format!("{} {noun}", names.join(" and "))
        })
        .collect();
    Ok((kir::ChoiceDomain::Words { words }, ways))
}

/// CR 614.1c, 614.12a: "[this permanent] enters with your choice of ... on it".
pub(super) fn counters_chosen(
    x: &ast::StaticEffectEntersWithCounterChoice,
) -> Result<Vec<StaticAbility>, Failure> {
    if !crate::references::names_source(&x.what) || !matches!(&*x.who, ast::PlayerRef::You(_)) {
        return Err(gap("enters-with-counter-choice:source"));
    }
    // "Escapes with": only an escaped one asks at all.
    if x.condition.is_some() || x.condition_kind.is_some() {
        return Err(gap("enters-with-counter-choice:condition"));
    }
    let (domain, ways) = counter_words(x)?;
    let link = crate::operands::kept_link(&domain).ok_or_else(|| gap("entry-choice:link"))?;
    let own = |effect| ability(FunctioningZone::Battlefield, effect);
    let mut abilities = vec![];
    for (word, way) in domain.words().unwrap_or_default().iter().zip(ways) {
        for option in way {
            abilities.push(own(StaticEffect::EntersWithCounters {
                affects: Scope::Source,
                kind: object_counter_kind(&option.counter.r#type)?,
                amount: Amount::fixed(1),
                condition: crate::operands::kept_word(word),
                keywords: vec![],
                instead: false,
            }));
        }
    }
    let choice = kir::EntryChoice::yours(link, domain);
    abilities.insert(0, own(StaticEffect::ChooseOnEntry { choice }));
    Ok(abilities)
}

/// CR 607.2d: what a triggered ability that only chooses chooses from. Its
/// permanent keeps the answer, since nothing else could read it.
pub(crate) fn kept_by_trigger(ability: &ast::AbilityTriggered) -> Option<kir::ChoiceDomain> {
    chosen_on_entry(&ability.effects, &PlayerExpr::you(kir::Context::Triggered)).ok()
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

/// CR 614.1c: "it enters with two +1/+1 counters on it and with flying".
pub(super) fn enters_with(
    effects: &[ast::StaticEffect],
    only_if: Option<&ast::Condition>,
) -> Result<Vec<StaticAbility>, Failure> {
    let mut abilities: Vec<StaticAbility> = vec![];
    for effect in effects {
        match effect {
            ast::StaticEffect::EntersWithCounters(counters) => {
                abilities.push(enters_with_counters((&**counters).into(), only_if)?);
            }
            ast::StaticEffect::EntersWithAbilities(x) => {
                // The same sentence's counters carry them.
                let Some(StaticEffect::EntersWithCounters {
                    affects: Scope::Source,
                    keywords,
                    ..
                }) = abilities.last_mut().map(|ability| &mut ability.effect)
                else {
                    return Err(gap("enters-with-abilities:alone"));
                };
                if scope(&x.what, false)? != Scope::Source {
                    return Err(gap("enters-with-abilities:what"));
                }
                for ability in &x.abilities {
                    let ast::GainedAbility::Keyword(k) = ability else {
                        return Err(gap("enters-with-abilities:quoted"));
                    };
                    keywords.push(super::modify::bare_keyword_ability(&k.keyword)?.into());
                }
            }
            _ => return Err(gap("enters-with")),
        }
    }
    Ok(abilities)
}

/// CR 614.1c, 122.6: "[this permanent / permanents] enters with [N / X] counters".
pub(super) fn enters_with_counters(
    x: EntryCounters<'_>,
    only_if: Option<&ast::Condition>,
) -> Result<StaticAbility, Failure> {
    use ast::SentenceConditionKind as Kind;
    let affects = scope(x.what, false)?;
    let own = affects == Scope::Source;
    // CR 400.7d, 601.2h: "for each mana from a Treasure spent to cast them"
    // is read from each entrant's own cast.
    let each = match x.multiplier {
        Some(ast::Amount::ManaSpent(spent)) if !own => {
            if !matches!(
                &*spent.what,
                ast::ObjectRef::It(_) | ast::ObjectRef::Them(_)
            ) || !one(x.count)
            {
                return Err(gap("enters-with-counters:multiplier"));
            }
            Some(crate::compose::spent_amount(spent).map_err(gap)?.amount())
        }
        _ => None,
    };
    let condition = match only_if
        .map(|clause| (clause, Kind::If))
        .into_iter()
        .chain(x.condition.zip(x.condition_kind))
        .collect::<Vec<_>>()[..]
    {
        [] => None,
        [(clause, Kind::If)] if own => Some(match cast_condition(clause) {
            Some(cast) => cast?,
            None => entry_condition(clause, false)?,
        }),
        // CR 614.12: another permanent's rule asks it of that permanent.
        [(clause, kind @ (Kind::If | Kind::Unless))] => {
            Some(entry_condition(clause, kind == Kind::Unless)?)
        }
        _ => return Err(gap("enters-with-counters:two-clauses")),
    };
    let kind = object_counter_kind(&x.counter.r#type)?;
    // CR 107.3: local definitions take precedence over an announced X.
    let amount = if let Some(bindings) = x.bindings {
        let [binding] = bindings else {
            return Err(gap("enters-with-counters:bindings"));
        };
        if !matches!(x.count, ast::Amount::X(_)) || condition.is_some() || x.multiplier.is_some() {
            return Err(gap("enters-with-counters:bindings"));
        }
        number(&binding.value)?
    } else if matches!(x.count, ast::Amount::X(_)) && x.multiplier.is_none() {
        Amount::announced_x()
    } else if let Some(each) = each {
        each
    } else {
        let count = number(x.count)?;
        let counted = |of: &ast::Amount| match (of, &x.who) {
            (ast::Amount::Count(count), Some(who)) => of_the_chosen(&count.of, who),
            _ => number(of),
        };
        match x.multiplier.map(counted).transpose()? {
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
            keywords: vec![],
            instead: false,
        },
    ))
}

/// CR 400.7d, 702.33d, 702.138c: a test of how the entrant itself was cast:
/// "escapes with", "if it was kicked", "if you cast it from your hand".
fn cast_condition(clause: &ast::Condition) -> Option<Result<Cond, Failure>> {
    if let Some((what, query)) = crate::compose::turn_facts::paid_cost_read(clause)
        && what.is_none_or(crate::references::names_source)
    {
        return Some(Ok(query.compare(kir::Cmp::AtLeast, 1.into())));
    }
    if let Some(spent) = spent_on_entrant(clause) {
        return Some(spent.map_err(gap));
    }
    let (test, negate) = match clause {
        ast::Condition::Not(not) => (not.of.as_ref(), true),
        _ => (clause, false),
    };
    let own = matches!(test, ast::Condition::WasCast(cast) if crate::compose::condition::own_hand_cast(cast));
    own.then(|| {
        let cast = kir::HistoryQuery::own_cast_from(HistoryZone::OwnHand)
            .compare(kir::Cmp::AtLeast, 1.into());
        Ok(match negate {
            true => Cond::Not {
                condition: Box::new(cast),
            },
            false => cast,
        })
    })
}

/// CR 607.2d, 614.12a: a count where "that player" is `who`, just chosen.
fn of_the_chosen(filter: &ast::ObjectFilter, who: &PlayerExpr) -> Result<Amount, Failure> {
    Ok(Amount::Count {
        set: crate::operands::matching(filter, &mut Printed::rule().whose(Some(who.clone())))?,
    })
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
fn chosen_on_entry(
    effects: &[ast::Sentence],
    you: &PlayerExpr,
) -> Result<kir::ChoiceDomain, Failure> {
    let refused = || gap("entry-choice:as-enters");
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
        return Err(refused());
    };
    let [effect] = steps.as_slice() else {
        return Err(refused());
    };
    match crate::rules::chosen_domain(effect, you)? {
        Some((ast::PlayerRef::You(_), domain)) => Ok(domain),
        _ => Err(refused()),
    }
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
    let zone = what.filter.zone.as_deref();
    match zone {
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner,
            depth: None,
            position: None,
        }) if owner.as_deref() == Some(&Owner::Your) => {}
        _ => return Err(gap("entry-choice:reveal:zone")),
    }
    if what.filter.cls != Some(ast::ObjectFilterCls::Card) {
        return Err(gap("entry-choice:reveal:class"));
    }
    let pred = Printed::rule().describe(&what.filter, Thing::Card(zone))?;
    if pred.0.is_empty() {
        return Err(gap("entry-choice:reveal:unfiltered"));
    }
    Ok(pred)
}

/// CR 614.1c, 614.1d: "enters [tapped] unless / if [condition]": the condition read as the
/// permanent would enter ([`crate::compose::condition::lower`]); the entry
/// site admits it.
fn entry_condition(value: &ast::Condition, unless: bool) -> Result<Cond, Failure> {
    let condition = super::conditions::lowered(value, "entry", None)?;
    Ok(match unless {
        true => Cond::Not {
            condition: Box::new(condition),
        },
        false => condition,
    })
}
