//! Static source lowering (CR 604, 611.3, 613, 118.7 and 601.2f).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{
    ActivationBan, ActivationProhibition, Allowance, Change, CombatRequirement, Cond,
    GrantedAbility, HandSizeChange, HistoryZone, PlayerAction, PlayerRestriction, Scope,
    SpellAbilityGrant, SpellCostChange, StaticRule, UntapStepRule, ZoneExpr,
};

fn gap(code: &str) -> Failure {
    unsupported("static", format!("static:{code}"))
}

/// The printed ability a quoted grant adds to each recipient (CR 113.10a).
#[derive(Clone)]
pub(crate) enum QuotedAbility {
    Mana(ManaAbility),
    Activated(mtg_contracts::ActivatedAbility),
    Triggered(mtg_contracts::TriggeredAbility),
    /// Only an emblem's creation admits it (CR 114.4).
    Static(Vec<StaticAbility>),
}

/// Lowers a granted keyword for the recipients of a scope.
type KeywordHook<'a> =
    &'a dyn Fn(&ast::GainedAbility, &Scope) -> Result<Option<GrantedAbility>, Failure>;

/// The block-level lowerers a static's leaves need. The shared static
/// dispatcher calls these hooks for leaves whose source semantics belong
/// to another lowerer; a new leaf (for example an entry choice) adds a hook
/// here rather than a branch in the composer.
pub(crate) struct StaticSite<'a> {
    /// Lowers the quoted ability at a grant leaf.
    pub quoted: &'a dyn Fn(&ast::Ability) -> Result<QuotedAbility, Failure>,
    /// Lowers a granted keyword that is a triggered or activated ability for the
    /// recipients of a scope, as its printed instance lowers (CR 113.10);
    /// `None` when the keyword is no such ability.
    pub keyword: KeywordHook<'a>,
    /// The printed block a granted keyword's program is labelled with.
    pub block: u32,
    /// Lowers the event an additional-triggers static names (CR 603.2d),
    /// through the one trigger-event lowering.
    pub cause: &'a dyn Fn(&ast::Trigger) -> Result<kir::EventPattern, Failure>,
}

/// CR 205.3m: "is every creature type" (archived as setting or adding all
/// creature subtypes) and nothing else.
fn every_creature_type(change: &ast::TypeChange) -> bool {
    use ast::TypeChangeCardTypesOperation::{Add, Set};
    matches!(change, ast::TypeChange {
        card_types: None,
        subtypes: Some(items),
        chosen_subtype: None,
        supertypes: None,
    } if matches!(items.as_slice(), [item] if item.family == ast::SubtypeFamily::Creature
        && matches!(item.operation, Set | Add)
        && matches!(&*item.types, ast::TypeChangeSubtypesItemTypes::All(all) if all.basic.is_none())))
}

/// CR 604.3, 702.73a: "This object is every creature type" as a
/// characteristic-defining ability of the object itself. It functions in
/// every zone, so it is a printed characteristic rather than a static
/// ability. `None` means the block is some other static.
pub(crate) fn every_creature_type_cda(effect: &ast::StaticEffect) -> Option<Result<(), Failure>> {
    let ast::StaticEffect::CdaTypes(x) = effect else {
        return None;
    };
    Some(
        if crate::references::names_source(&x.what) && every_creature_type(&x.change) {
            Ok(())
        } else {
            Err(gap("cda-types"))
        },
    )
}

/// CR 604.3, 208.2a, 613.4a: "[This creature's] power [and/or toughness]
/// is equal to ..." (or a group of such sentences) as one
/// characteristic-defining ability of the source itself, functioning in
/// every zone. `None` means the block is some other static.
pub(crate) fn characteristic_pt(
    effect: &ast::StaticEffect,
) -> Option<Result<StaticAbility, Failure>> {
    let parts: Vec<&ast::StaticEffectCdaPt> = match effect {
        ast::StaticEffect::CdaPt(x) => vec![&**x],
        ast::StaticEffect::Group(g)
            if !g.effects.is_empty()
                && g.effects
                    .iter()
                    .all(|e| matches!(e, ast::StaticEffect::CdaPt(_))) =>
        {
            g.effects
                .iter()
                .filter_map(|e| match e {
                    ast::StaticEffect::CdaPt(x) => Some(&**x),
                    _ => None,
                })
                .collect()
        }
        _ => return None,
    };
    Some((|| {
        let (mut power, mut toughness) = (None, None);
        for part in parts {
            if !crate::references::names_source(&part.what) {
                return Err(gap("cda-pt:source"));
            }
            let value = cda_value(&part.value)?;
            use ast::EffectMultiplyPtStat as Stat;
            for (defined, slot) in [
                (matches!(part.stat, Stat::Power | Stat::Both), &mut power),
                (
                    matches!(part.stat, Stat::Toughness | Stat::Both),
                    &mut toughness,
                ),
            ] {
                if defined {
                    if slot.is_some() {
                        return Err(gap("cda-pt:repeated-stat"));
                    }
                    *slot = Some(value.clone());
                }
            }
        }
        Ok(ability(
            FunctioningZone::Any,
            StaticEffect::DefinePowerToughness { power, toughness },
        ))
    })())
}

/// CR 208.2a: the values a characteristic-defining ability can define.
/// Each reads public facts continuously (CR 604.3); anything else rejects
/// by name under `static:cda-pt:*`.
pub(super) fn cda_value(value: &ast::Amount) -> Result<Amount, Failure> {
    use ast::Amount as A;
    Ok(match value {
        A::Fixed(n) if n.value >= 0 => Amount::fixed(n.value),
        A::Count(n) => Amount::Count {
            set: count_set(&n.of)?,
        },
        A::Plus(x) => {
            let mut terms = Vec::new();
            for term in [&x.a, &x.b] {
                match cda_value(term)? {
                    Amount::Sum { terms: inner } => terms.extend(inner),
                    other => terms.push(other),
                }
            }
            Amount::Sum { terms }
        }
        A::Twice(x) => Amount::Times {
            factor: Quantity::from(2),
            of: Box::new(cda_value(&x.of)?),
        },
        A::Devotion(_) => amount(value)?,
        // CR 700.5: the mana symbols of one color among the mana costs of
        // the permanents you control are your devotion to that color.
        A::ManaSymbols(x)
            if present_fields(&x.r#in) == ["cls", "control"]
                && x.r#in.cls == Some(ast::ObjectFilterCls::Permanent)
                && x.r#in.control == Some(ast::ObjectFilterControl::You) =>
        {
            Amount::Devotion {
                player: PlayerExpr::static_controller(),
                colors: vec![color(&x.color)],
            }
        }
        A::AttributeExtremum(x)
            if x.extremum == ast::AmountAttributeExtremumExtremum::Maximum
                && x.attribute == ast::ObjectFilterImplicitComparisonAttribute::ManaValue =>
        {
            let set = cda_set(&x.among)?;
            if matches!(
                set,
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { .. },
                    ..
                }
            ) {
                return Err(gap("cda-pt:greatest:zone"));
            }
            // A static ability's own allocator: no enclosing binder.
            Amount::greatest_stat_of(0, set, kir::Stat::ManaValue)
        }
        A::DistinctCount(x) => {
            use ast::AmountDistinctCountCharacteristic as C;
            let characteristic = match x.characteristic {
                C::CardType => kir::DistinctCharacteristic::CardType,
                C::BasicLandType => kir::DistinctCharacteristic::BasicLandType,
                C::Color => kir::DistinctCharacteristic::Color,
                other => return Err(gap(&format!("cda-pt:distinct:{}", variant(&other)))),
            };
            let ast::ObjectRef::Each(each) = &*x.among else {
                return Err(gap("cda-pt:distinct:among"));
            };
            Amount::Distinct {
                set: cda_set(&each.filter)?,
                characteristic,
            }
        }
        other => return Err(gap(&format!("cda-pt:amount:{}", variant(other)))),
    })
}

/// CR 301.5a, 303.4b: a count may name one attachment host at its top,
/// "each Aura attached to it": the source, or the permanent the source is
/// attached to, as the block account resolves the host. Any other host
/// (a player, a target, a recipient, an unresolved "it") keeps
/// `cda-pt:filter:attached_to`.
fn count_set(filter: &ast::ObjectFilter) -> Result<SetExpr, Failure> {
    // The account's table is keyed by the printed node, so the host is
    // read from `filter` itself, not from the copy without it.
    let Some(host) = filter.attached_to.as_deref() else {
        return cda_set(filter);
    };
    let mut terms = filter.clone();
    terms.attached_to = None;
    // A quoted static's source is its holder, a host no count binds.
    let host = match host {
        ast::DamageHistoryPredicateSourceTo::ObjectRef(node) if !crate::references::in_quoted() => {
            if crate::references::names_source(node) {
                kir::Ref::Source
            } else if crate::references::names_attached_host(node) {
                kir::Ref::AttachedTo
            } else {
                return Err(gap("cda-pt:filter:attached_to"));
            }
        }
        _ => return Err(gap("cda-pt:filter:attached_to")),
    };
    match cda_set(&terms)? {
        SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            mut filter,
        } => {
            filter.0.push(kir::Atom::AttachedTo { host });
            Ok(SetExpr::battlefield(filter))
        }
        _ => Err(gap("cda-pt:filter:attached_to")),
    }
}

/// CR 400.2, 404.2: the public objects a characteristic-defining count
/// reads: permanents, graveyard cards, or a whole hand (whose size is
/// public). "You" is the source's controller, or its owner outside the
/// battlefield and stack (CR 109.4, 109.5).
fn cda_set(filter: &ast::ObjectFilter) -> Result<SetExpr, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let mut terms = filter.clone();
    let zone = match terms.zone.take().as_deref() {
        None
        | Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            depth: None,
            position: None,
            owner: None,
        }) => ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: zone @ (ast::Zone::Graveyard | ast::Zone::Hand),
            depth: None,
            position: None,
            owner,
        }) => {
            let of = match owner.as_deref() {
                Some(Owner::Your) => PlayerExpr::static_controller(),
                Some(Owner::AllOpponents | Owner::EachOpponent) => {
                    PlayerExpr::opponents_of(PlayerExpr::static_controller())
                }
                Some(Owner::AllPlayers | Owner::EachPlayer | Owner::Any) => PlayerExpr::EachPlayer,
                _ => return Err(gap("cda-pt:zone-owner")),
            };
            match zone {
                ast::Zone::Hand => ZoneExpr::Hand { of },
                _ if of == PlayerExpr::EachPlayer => ZoneExpr::Graveyards,
                _ => ZoneExpr::Graveyard { of },
            }
        }
        Some(_) => return Err(gap("cda-pt:zone")),
    };
    if zone != ZoneExpr::Battlefield && terms.cls == Some(ast::ObjectFilterCls::Card) {
        terms.cls = None;
    }
    // A filter term outside the static tables (snow, face-down, ...)
    // rejects in the CDA family.
    let filter = lower_static_filter(&terms).map_err(|e| {
        let term = e
            .reason
            .strip_prefix("operand:filter:")
            .unwrap_or(&e.reason);
        gap(&format!("cda-pt:filter:{term}"))
    })?;
    if matches!(zone, ZoneExpr::Hand { .. }) && !filter.0.is_empty() {
        return Err(gap("cda-pt:filtered-hand"));
    }
    Ok(SetExpr::Matching { zone, filter })
}

fn ability(functioning_zone: FunctioningZone, effect: StaticEffect) -> StaticAbility {
    StaticAbility {
        functioning_zone,
        effect,
    }
}

fn rule(
    functioning_zone: FunctioningZone,
    rule: StaticRule,
    condition: Option<Cond>,
) -> StaticAbility {
    ability(functioning_zone, StaticEffect::Rule { rule, condition })
}

/// CR 400.7d, 702.33e: the condition and the entry placement refer to
/// the same arriving permanent and the cast that put it on the stack.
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

/// CR 609.4a, 702.122a. The quoted self is the created token (CR 111.3),
/// while a card's self-reference is supplied by the block account.
pub(crate) fn cost_contribution(
    x: &ast::StaticEffectCrewContribution,
    token: bool,
) -> Result<kir::CostContribution, Failure> {
    use ast::{
        StaticEffectCrewContributionActionsItem as Action,
        StaticEffectCrewContributionValue as Value,
    };
    use mtg_contracts::ActivationKeyword::{Crew, Saddle};
    let source = if token {
        matches!(&*x.what,ast::ObjectRef::This(this) if matches!(this.noun.as_str(),"token"|"creature"))
    } else {
        crate::references::names_source(&x.what)
    };
    if !source {
        return Err(gap("crew-contribution:source"));
    }
    let abilities = match x.actions.as_slice() {
        [Action::Crew] => vec![Crew],
        [Action::Crew, Action::Saddle] | [Action::Saddle, Action::Crew] => vec![Crew, Saddle],
        _ => return Err(gap("crew-contribution:actions")),
    };
    let value = match &*x.value {
        Value::Toughness(_) => kir::ContributionValue::Toughness,
        Value::PowerPlus(plus) if plus.amount > 0 => kir::ContributionValue::PowerPlus {
            amount: plus.amount.into(),
        },
        _ => return Err(gap("crew-contribution:value")),
    };
    Ok(kir::CostContribution { abilities, value })
}

pub(crate) fn lower_static(
    effect: &ast::StaticEffect,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    use FunctioningZone::{Battlefield, Stack};
    use ast::StaticEffect as S;
    let one = match effect {
        S::EntersTapped(x) => {
            let affects = entry_scope(&x.what, "enters-tapped:source")?;
            let condition = match (x.condition.as_deref(), x.condition_kind) {
                (None, None) => None,
                (Some(condition), Some(ast::SentenceConditionKind::Unless))
                    if affects == Scope::Source =>
                {
                    Some(entry_condition(condition)?)
                }
                _ => return Err(gap("enters-tapped:conditional")),
            };
            ability(
                Battlefield,
                StaticEffect::EntersTapped { affects, condition },
            )
        }
        S::Modify(x) => return modify(x, site),
        S::Conditional(x) => {
            if matches!(&*x.effect, S::LinkedCreatureCharacteristics(_)) {
                return Err(gap("linked-creature-characteristics:last-exiled"));
            }
            if x.otherwise.is_some() {
                return Err(gap("conditional:otherwise"));
            }
            // CR 400.7d, 702.33e: a fixed entry placement may depend on
            // the entrant's linked caster declaration. Compound entry riders
            // still require their own entry operations.
            if matches!(&*x.condition, ast::Condition::Kicked(_)) {
                let counters = kicked_entry_counters(effect).ok_or_else(|| {
                    if matches!(&*x.effect, S::EntersWithCounters(_)) {
                        gap("conditional:kicked-entry")
                    } else {
                        gap("conditional:kicked-entry-rider")
                    }
                })?;
                let kind = object_counter_kind(&counters.counter.r#type)
                    .map_err(|_| gap("enters-with-counters:kind"))?;
                return Ok(vec![ability(
                    Battlefield,
                    StaticEffect::EntersWithCounters {
                        affects: Scope::Source,
                        kind,
                        amount: Amount::Fixed {
                            value: fixed_nonnegative(&counters.count)?,
                        },
                        condition: Some(
                            kir::HistoryQuery::paid_cost(mtg_contracts::KICKER_COST)
                                .compare(kir::Cmp::AtLeast, 1.into()),
                        ),
                    },
                )]);
            }
            // A condition on the source itself is read as a guard
            // ([`source_counters`]).
            if let ast::Condition::IsFilter(is) = x.condition.as_ref()
                && !names_source_subject(&is.what)
            {
                return host_filter_fold(is, &x.effect, site);
            }
            if let S::Modify(modification) = &*x.effect
                && !crate::references::in_quoted()
            {
                let mut remaining = Vec::new();
                if take_graveyard_guard(&x.condition, &mut remaining) {
                    let mut guard = None;
                    for part in remaining {
                        guard = and(guard, Some(condition(part)?));
                    }
                    let mut abilities = modify(modification, site)?;
                    for ability in &mut abilities {
                        let StaticEffect::Continuous { condition, .. } = &mut ability.effect else {
                            return Err(gap("conditional:graveyard-grant"));
                        };
                        ability.functioning_zone = FunctioningZone::Graveyard;
                        *condition = and(condition.take(), guard.clone());
                    }
                    return Ok(abilities);
                }
            }
            // CR 601.2c, 601.2f: "[this spell] costs {N} less to cast if it
            // targets [a permanent]" waits on the spell's own targets.
            if let Some(wanted) = own_targets(&x.condition) {
                let wanted = wanted?;
                let mut abilities = lower_static(&x.effect, site)?;
                let [
                    StaticAbility {
                        effect:
                            StaticEffect::Rule {
                                rule:
                                    StaticRule::SpellCost {
                                        affects: Scope::Source,
                                        change: SpellCostChange::Reduce { .. },
                                        targets: targets @ None,
                                        ..
                                    },
                                condition: None,
                            },
                        ..
                    },
                ] = abilities.as_mut_slice()
                else {
                    return Err(gap("cost-modification:targets"));
                };
                *targets = Some(wanted);
                return Ok(abilities);
            }
            let guard = condition(&x.condition)?;
            let mut abilities = lower_static(&x.effect, site)?;
            for a in &mut abilities {
                let condition = match &mut a.effect {
                    // CR 613.8: a condition on a layer-4 creature-type change
                    // would need dependency ordering.
                    StaticEffect::Continuous { changes, .. }
                        if changes.contains(&Change::AllCreatureTypes) =>
                    {
                        return Err(gap("modifier:all-creature-types:condition"));
                    }
                    // A cast grant is read as the spell becomes cast; its
                    // checker admits no condition.
                    StaticEffect::Rule {
                        rule: StaticRule::SpellAbility(_),
                        ..
                    } => return Err(gap("spell-grant:condition")),
                    StaticEffect::Continuous { condition, .. }
                    | StaticEffect::Rule { condition, .. } => condition,
                    StaticEffect::EntersTapped {
                        condition: Some(_), ..
                    } => {
                        return Err(gap("enters-tapped:nested-conditional"));
                    }
                    StaticEffect::EntersTapped {
                        condition: None, ..
                    } => {
                        return Err(gap("enters-tapped:conditional"));
                    }
                    StaticEffect::PayLifeOrEnterTapped { .. }
                    | StaticEffect::RevealOrEnterTapped { .. }
                    | StaticEffect::ChooseOnEntry { .. }
                    | StaticEffect::EnterAsCopy { .. } => {
                        return Err(gap("entry-choice:conditional"));
                    }
                    StaticEffect::EntersWithCounters { .. }
                    | StaticEffect::EntersWithAnnouncedXCounters { .. } => {
                        return Err(gap("enters-with-counters:conditional"));
                    }
                    // CR 604.3a(5): a conditional value is not a CDA.
                    StaticEffect::DefinePowerToughness { .. } => {
                        return Err(gap("cda-pt:conditional"));
                    }
                };
                *condition = and(condition.take(), Some(guard.clone()));
            }
            return Ok(abilities);
        }
        S::Group(x) if !x.effects.is_empty() => {
            let mut abilities = Vec::new();
            for effect in &x.effects {
                abilities.extend(lower_static(effect, site)?);
            }
            return Ok(abilities);
        }
        S::Cant(x) => {
            let condition = qualified_condition(x.condition.as_deref(), x.condition_kind)?;
            if *x.action == ast::CantAction::BeCountered {
                let affects = scope(&x.what, true)?;
                let zone = if affects == Scope::Source {
                    Stack
                } else {
                    Battlefield
                };
                rule(zone, StaticRule::CantBeCountered { affects }, condition)
            } else {
                rule(
                    Battlefield,
                    StaticRule::Combat {
                        affects: scope(&x.what, false)?,
                        requirement: prohibition(&x.action)?,
                    },
                    condition,
                )
            }
        }
        S::CombatRule(x) => combat_rule(&x.what, &x.rule)?,
        S::AdditionalLandPlays(x) => {
            let allowance = match &*x.allowance.additional {
                ast::LandPlayAllowanceAdditional::Unlimited => Allowance::Unlimited,
                ast::LandPlayAllowanceAdditional::Amount(n) => Allowance::Additional {
                    count: fixed_nonnegative(n)?,
                },
            };
            rule(
                Battlefield,
                StaticRule::AdditionalLandPlays {
                    player: player(&x.allowance.who)?,
                    allowance,
                },
                None,
            )
        }
        S::PlayerRule(x) => player_rule(&x.rule)?,
        S::CostModification(x) => spell_cost(x)?,
        S::CastTiming(x) => {
            let x = &x.scope;
            if x.from.is_some() || x.not_from.is_some() || x.occurrence.is_some() {
                return Err(gap("cast-timing:qualifier"));
            }
            rule(
                Battlefield,
                StaticRule::CastAsThoughFlash {
                    affects: scope(&x.spells, true)?,
                    caster: x
                        .caster
                        .as_deref()
                        .map(player)
                        .transpose()?
                        .unwrap_or(PlayerExpr::EachPlayer),
                },
                None,
            )
        }
        S::LandwalkForBasicLandTypes(_) => return Err(gap("landwalk-for-basic-land-types")),
        S::KeywordActivationLimit(_) => return Err(gap("keyword-activation-limit")),
        S::Group(_) => return Err(gap("group")),
        S::AsCascade(_) => return Err(gap("as-cascade")),
        S::EntryCopy(x) => ability(Battlefield, entry_copy(x)?),
        S::SkipTime(_) => return Err(gap("skip-time")),
        S::LevelBand(_) => return Err(gap("level-band")),
        S::StationBand(_) => return Err(gap("station-band")),
        S::Replacement(x) => match &*x.replacement.event {
            ast::ReplacementEvent::CreateToken(_)
            | ast::ReplacementEvent::PutCounters(_)
            | ast::ReplacementEvent::Draw(_)
            | ast::ReplacementEvent::Variant4(_) => quantity_replacement(&x.replacement)?,
            ast::ReplacementEvent::TapForMana(event) => mana_replacement(&x.replacement, event)?,
            ast::ReplacementEvent::MoveZone(event) => move_replacement(&x.replacement, event)?,
            _ => damage_replacement(&x.replacement)?,
        },
        S::SpellAdditionalCost(_) => return Err(gap("spell-additional-cost")),
        S::AsEnters(x) => {
            let ast::StaticEffectAsEnters {
                what,
                effects,
                enters_with: None,
            } = &**x
            else {
                return Err(gap("entry-choice:with-counters"));
            };
            if !crate::references::names_source(what) {
                return Err(gap("entry-choice:source"));
            }
            let choice = entry_choice(effects).ok_or_else(|| gap("entry-choice:as-enters"))?;
            ability(Battlefield, StaticEffect::ChooseOnEntry { choice })
        }
        S::AsTurnedFaceUp(_) => return Err(gap("as-turned-face-up")),
        S::AsTransforms(_) => return Err(gap("as-transforms")),
        S::EntryChoice(x) => {
            if !crate::references::names_source(&x.what) {
                return Err(gap("entry-choice:source"));
            }
            if !matches!(&*x.who, ast::PlayerRef::You(_)) {
                return Err(gap("entry-choice:payer"));
            }
            let cost = match x.costs.as_slice() {
                [ast::Cost::PayLife(cost)] => cost,
                [ast::Cost::Reveal(cost)] => {
                    return Ok(vec![ability(
                        Battlefield,
                        StaticEffect::RevealOrEnterTapped {
                            filter: entry_reveal_filter(cost)?,
                        },
                    )]);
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
            ability(Battlefield, StaticEffect::PayLifeOrEnterTapped { amount })
        }
        S::PreventDamage(x) => static_prevention(&x.prevention)?,
        S::RedirectDamage(x) => static_redirect(&x.redirection)?,
        S::Prohibit(x) => game_prohibition(&x.prohibition)?,
        S::CastLimit(_) => return Err(gap("cast-limit")),
        S::LegendRuleExemption(_) => return Err(gap("legend-rule-exemption")),
        S::AdditionalTriggers(x) => additional_triggers(x, site)?,
        S::TriggerSuppression(_) => return Err(gap("trigger-suppression")),
        S::RetainDamageDuringCleanup(_) => return Err(gap("retain-damage-during-cleanup")),
        S::PlayPermission(x) => cast_permission(&x.permission)?,
        S::PlayPermissionChoice(_) => return Err(gap("play-permission-choice")),
        S::LookPermission(x) => look_permission(&x.permission)?,
        S::CastRestriction(_) => return Err(gap("cast-restriction")),
        S::TargetChoiceRequirement(_) => return Err(gap("target-choice-requirement")),
        S::ActivationAsThoughHaste(_) => return Err(gap("activation-as-though-haste")),
        S::LoyaltyActivationLimit(_) => return Err(gap("loyalty-activation-limit")),
        S::ActivationTiming(_) => return Err(gap("activation-timing")),
        S::TargetingAsThough(_) => return Err(gap("targeting-as-though")),
        S::ManaSpending(_) => return Err(gap("mana-spending")),
        S::PlayRevealed(x) => {
            if x.what == ast::StaticEffectPlayRevealedWhat::Hand {
                return Err(gap("play-revealed:hand"));
            }
            if !matches!(
                *x.who,
                ast::PlayerRef::You(_) | ast::PlayerRef::EachPlayer(_)
            ) {
                return Err(gap("play-revealed:player"));
            }
            library_top_look(player(&x.who)?, kir::LookAudience::AllPlayers)
        }
        S::RevealFirstDraw(_) => return Err(gap("reveal-first-draw")),
        // CR 903.3a, 113.6n: "[This card] can be your commander" modifies
        // deck construction and functions only before the game begins, so it
        // compiles to nothing in play; admission reads the printed line.
        S::CommanderEligibility(_) => return Ok(Vec::new()),
        S::CommanderPregameChoice(_) => return Err(gap("commander-pregame-choice")),
        S::BeginOnBattlefield(_) => return Err(gap("opening-hand:begin-on-battlefield")),
        S::Reveal(_) => return Err(gap("reveal")),
        S::PregameDeckReveal(_) => return Err(gap("pregame-deck-reveal")),
        S::DeckCopyLimit(_) => return Err(gap("deck-copy-limit")),
        S::OptionalUntap(_) => return Err(gap("optional-untap")),
        S::UntapDuringStep(x) => untap_step_join(x)?,
        S::UntapStepLimit(x) => untap_step_limit(x)?,
        S::CastSpellAbilities(x) => return cast_spell_abilities(x, site),
        S::AlternativeCost(_) => return Err(gap("alternative-cost")),
        S::DamageAsThough(_) => return Err(gap("damage-as-though")),
        S::AlternativeActivationCost(_) => return Err(gap("alternative-activation-cost")),
        S::PaymentRestriction(_) => return Err(gap("payment-restriction")),
        S::VariableConstraints(_) => return Err(gap("variable-constraints")),
        S::PlayerAbilities(x) => player_keywords(x)?,
        // CR 303.4, 613.1b: "You control enchanted …" is the Aura's
        // layer-2 effect; "you" is the Aura's controller.
        S::Control(x) => {
            if !matches!(&*x.who, ast::PlayerRef::You(_)) {
                return Err(gap("control:who"));
            }
            let affects = scope(&x.what, false)?;
            if !matches!(&*x.what, ast::ObjectRef::Variant29(host)
                if host.r#ref == ast::ObjectRefVariant29Ref::Enchanted)
            {
                return Err(gap("control:what"));
            }
            ability(
                Battlefield,
                StaticEffect::Continuous {
                    affects,
                    changes: vec![Change::Controller {
                        player: PlayerExpr::static_controller(),
                    }],
                    condition: None,
                },
            )
        }
        S::LinkedCreatureCharacteristics(_) => {
            return Err(gap("linked-creature-characteristics:last-exiled"));
        }
        S::CdaPt(_) => return Err(gap("cda-pt")),
        S::CdaColors(_) => return Err(gap("cda-colors")),
        S::CdaTypes(_) => return Err(gap("cda-types")),
        S::EntersUntapped(_) => return Err(gap("enters-untapped")),
        S::EntersPrepared(_) => return Err(gap("enters-prepared")),
        S::EntersUnderControl(_) => return Err(gap("enters-under-control")),
        S::EntersWithAbilities(_) => return Err(gap("enters-with-abilities")),
        S::UntapStepSuppression(x) => untap_step_skip(x)?,
        S::EntersWithCounters(x) => {
            let affects = entry_scope(&x.what, "enters-with-counters:scope")?;
            let own = affects == Scope::Source;
            if own == x.additional.is_some() {
                return Err(gap("enters-with-counters:additional"));
            }
            if !own
                && (x.bindings.is_some()
                    || x.multiplier.is_some()
                    || x.condition.is_some()
                    || x.condition_kind.is_some()
                    || !matches!(*x.count, ast::Amount::Fixed(_)))
            {
                return Err(gap("enters-with-counters:additional-modifier"));
            }
            let condition = match (x.condition.as_deref(), x.condition_kind) {
                (None, None) => None,
                (Some(clause), Some(ast::SentenceConditionKind::If))
                    if x.multiplier.is_none() && matches!(&*x.count, ast::Amount::Fixed(_)) =>
                {
                    // CR 702.33d, 702.138c: "escapes with" / "if it was kicked, it enters with".
                    if let Some((what, query)) = crate::compose::turn_facts::paid_cost_read(clause)
                        && what.is_none_or(crate::references::names_source)
                    {
                        Some(query.compare(kir::Cmp::AtLeast, 1.into()))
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
                if !matches!(*x.count, ast::Amount::X(_))
                    || condition.is_some()
                    || x.multiplier.is_some()
                {
                    return Err(gap("enters-with-counters:bindings"));
                }
                match binding.value.as_ref() {
                    ast::Amount::Count(count) => entry_count(&count.of)?,
                    stat @ (ast::Amount::AttributeExtremum(_) | ast::Amount::AttributeSum(_)) => {
                        cost_amount(stat).map_err(|_| gap("enters-with-counters:stat"))?
                    }
                    _ => return Err(gap("enters-with-counters:bound-amount")),
                }
            } else if matches!(*x.count, ast::Amount::X(_)) && x.multiplier.is_none() {
                return Ok(vec![ability(
                    Battlefield,
                    StaticEffect::EntersWithAnnouncedXCounters { kind },
                )]);
            } else {
                let count = fixed_nonnegative(&x.count)?;
                if count == Quantity::zero() {
                    return Err(gap("enters-with-counters:zero"));
                }
                match x.multiplier.as_deref() {
                    None => Amount::Fixed { value: count },
                    Some(multiplier) => {
                        let counted = match multiplier {
                            ast::Amount::Count(amount) => entry_count(&amount.of)?,
                            ast::Amount::KickerCount(amount)
                                if crate::references::names_source(&amount.of) =>
                            {
                                Amount::CostPayments {
                                    identity: mtg_contracts::KICKER_COST.into(),
                                }
                            }
                            _ => return Err(gap("enters-with-counters:multiplier")),
                        };
                        if count == Quantity::from(1) {
                            counted
                        } else {
                            Amount::Times {
                                factor: count,
                                of: Box::new(counted),
                            }
                        }
                    }
                }
            };
            ability(
                Battlefield,
                StaticEffect::EntersWithCounters {
                    affects,
                    kind,
                    amount,
                    condition,
                },
            )
        }
        S::EntersWithCounterChoice(_) => return Err(gap("enters-with-counter-choice")),
        S::AttachmentLimit(_) => return Err(gap("attachment-limit")),
        S::PlayerCombatRule(x) => rule(FunctioningZone::Battlefield, declaration_limit(x)?, None),
        S::CrewContribution(x) => rule(
            Battlefield,
            StaticRule::CostContribution {
                contribution: cost_contribution(x, false)?,
            },
            None,
        ),
    };
    Ok(vec![one])
}

/// CR 614.1c, 614.12a: the entering permanent's controller makes a
/// single, unqualified choice as part of the entry replacement. A color
/// choice may exclude named colors (CR 105.1).
fn entry_choice(effects: &[ast::Sentence]) -> Option<kir::EntryChoiceSpec> {
    use kir::EntryChoiceSpec as Choice;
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
            (who, Choice::CreatureType)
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
            (who, Choice::Color { excluding })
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
            let opponent = match player.as_ref() {
                ast::PlayerRef::APlayer(_) => false,
                ast::PlayerRef::AnOpponent(_) => true,
                _ => return None,
            };
            (who, Choice::Player { opponent })
        }
        _ => return None,
    };
    matches!(who.as_ref(), ast::PlayerRef::You(_)).then_some(choice)
}

/// CR 101.2: a static "can't". A window ("during ...") is read only by the
/// player rules (cast and activate); every other prohibition with one
/// rejects by name.
fn game_prohibition(x: &ast::GameProhibition) -> Result<StaticAbility, Failure> {
    Ok(match x {
        ast::GameProhibition::PreventDamage(x) if x.when.is_none() => rule(
            FunctioningZone::Battlefield,
            StaticRule::DamageCantBePrevented {
                event: damage_event(x.kind, x.by.as_deref(), x.to.as_deref(), None, false)?,
            },
            None,
        ),
        // CR 602.5: a ban that names who can't activate restricts players.
        ast::GameProhibition::Activate(x) if x.who.is_some() => {
            let (who, action) = activate_prohibition(x).map_err(|code| gap(&code))?;
            rule(
                FunctioningZone::Battlefield,
                StaticRule::PlayerRestriction(PlayerRestriction {
                    player: player(who)?,
                    action,
                }),
                your_turn_window(x.when.as_deref())?,
            )
        }
        ast::GameProhibition::Activate(x) => rule(
            FunctioningZone::Battlefield,
            StaticRule::ActivationProhibition(activation_prohibition(x)?),
            None,
        ),
        ast::GameProhibition::Variant0(x) => cast_prohibition_rule(x)?,
        _ => return Err(gap("prohibit")),
    })
}

/// CR 602.5, 605.1a, 109.2: "Activated abilities of [permanents] can't be
/// activated [unless they're mana abilities]." The rule restricts objects;
/// a ban that names who can't activate is a player rule
/// ([`activate_prohibition`]). A window without a player rejects by name.
fn activation_prohibition(
    x: &ast::GameProhibitionActivate,
) -> Result<ActivationProhibition<Scope>, Failure> {
    if x.when.is_some() {
        return Err(gap("prohibit:activate:window"));
    }
    let (abilities, source) = banned_abilities(x).map_err(|code| gap(&code))?;
    let source = source.ok_or_else(|| gap("prohibit:activate:unsourced"))?;
    Ok(ActivationProhibition {
        affects: scope(source, false)?,
        abilities,
    })
}

/// CR 602.5, 605.1a: the activated abilities a printed ban names, and the
/// description of their source if it prints one. The loyalty and {T}-cost
/// qualifiers, "only mana abilities" and a chosen name (an entry choice
/// this lowering does not make) reject by name.
fn banned_abilities(
    x: &ast::GameProhibitionActivate,
) -> Result<(ActivationBan, Option<&ast::ObjectRef>), String> {
    let ast::ObjectRef::Each(each) = &*x.abilities else {
        return Err("prohibit:activate:abilities".into());
    };
    let filter = &*each.filter;
    let fields = crate::operands::present_fields(filter);
    for (field, code) in [
        ("loyalty_ability", "prohibit:activate:loyalty"),
        ("tap_in_cost", "prohibit:activate:tap-in-cost"),
    ] {
        if fields.contains(&field) {
            return Err(code.into());
        }
    }
    if filter.cls != Some(ast::ObjectFilterCls::Ability)
        || filter.ability_kind != Some(ast::ObjectFilterAbilityKind::Activated)
        || fields.iter().any(|field| {
            !matches!(
                *field,
                "cls" | "ability_kind" | "ability_source" | "mana_ability"
            )
        })
    {
        return Err("prohibit:activate:abilities".into());
    }
    let abilities = match filter.mana_ability {
        None => ActivationBan::All,
        Some(false) => ActivationBan::NonMana,
        Some(true) => return Err("prohibit:activate:mana-only".into()),
    };
    let source = filter.ability_source.as_deref();
    if matches!(source, Some(ast::ObjectRef::Each(e)) if e.filter.chosen_name.is_some()) {
        return Err("prohibit:chosen-name".into());
    }
    Ok((abilities, source))
}

/// CR 602.5, 101.2: the player and action of "[players] can't activate
/// [abilities] [of sources]", shared by the static rule and the resolving
/// install, which each lower the player and its window and reject with
/// their own prefix. No source description is every zone; a type
/// description with no zone is a battlefield permanent (CR 109.2), read by
/// [`kir::Pred::matches_characteristics`]. "Cards" or a zone rejects by name.
pub(super) fn activate_prohibition(
    x: &ast::GameProhibitionActivate,
) -> Result<(&ast::PlayerRef, PlayerAction), String> {
    let who = x.who.as_deref().ok_or("prohibit:activate:activator")?;
    let (abilities, source) = banned_abilities(x)?;
    let sources = match source {
        None => None,
        Some(ast::ObjectRef::Each(each)) if each.filter.cls.is_none() => {
            let filter = lower_static_filter(&each.filter)
                .map_err(|e| format!("prohibit:activate:sources:{}", e.reason))?;
            if !filter.characteristics_only() {
                return Err("player_restriction:activate:sources".into());
            }
            Some(filter)
        }
        Some(other) => return Err(format!("prohibit:activate:sources:{}", variant(other))),
    };
    Ok((who, PlayerAction::Activate { abilities, sources }))
}

/// CR 603.2d: "If [event] causes a triggered ability of a permanent you
/// control to trigger, that ability triggers an additional time." The
/// count is read where the event's triggers are collected, from the
/// statics just after the event (CR 603.10). A printed static with no
/// cause reaches look-back triggers and targets chosen before costs
/// (CR 603.10a, 601.2c, 601.2h), and is refused.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn additional_triggers(
    effect: &ast::StaticEffectAdditionalTriggers,
    site: &StaticSite<'_>,
) -> Result<StaticAbility, Failure> {
    let ast::StaticEffectAdditionalTriggers {
        abilities,
        cause,
        additional,
        condition,
    } = effect;
    let Some(cause) = cause else {
        return Err(gap("additional-triggers:no-cause"));
    };
    if condition.is_some() {
        return Err(gap("additional-triggers:condition"));
    }
    if abilities.cls != Some(ast::ObjectFilterCls::Ability)
        || abilities.ability_kind != Some(ast::ObjectFilterAbilityKind::Triggered)
        || present_fields(abilities) != ["cls", "ability_kind", "ability_source"]
    {
        return Err(gap("additional-triggers:abilities"));
    }
    let Some(source) = abilities.ability_source.as_deref() else {
        return Err(gap("additional-triggers:abilities"));
    };
    let ast::ObjectRef::Filter(source) = source else {
        return Err(gap("additional-triggers:ability-source"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to: None,
        group_constraints: None,
        random: None,
    } = &**source
    else {
        return Err(gap("additional-triggers:ability-source"));
    };
    if !matches!(&**count, ast::Amount::Fixed(one) if one.value == 1) {
        return Err(gap("additional-triggers:ability-source"));
    }
    let affects = matching(filter, false)?;
    let cause = (site.cause)(cause)?;
    if kir::check_additional_trigger_cause(&cause).is_err() {
        return Err(gap("additional-triggers:cause"));
    }
    let count = u32::try_from(*additional)
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| gap("additional-triggers:count"))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::AdditionalTriggers {
            affects,
            cause,
            count,
        },
        None,
    ))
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

/// CR 400.7, 614.12: both a per-object multiplier and a defined X
/// count the same objects as the permanent enters.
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
    let set = counted_set(&terms, None)?;
    // CR 400.7: a card entering from the counted graveyard is
    // not the entrant, so "other" there cannot exclude it.
    if terms.other == Some(true)
        && matches!(
            set,
            kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyards | kir::ZoneExpr::Graveyard { .. },
                ..
            }
        )
    {
        return Err(gap("enters-with-counters:graveyard-other"));
    }
    Ok(Amount::Count { set })
}

fn scope(what: &ast::ObjectRef, spell: bool) -> Result<Scope, Failure> {
    use ast::ObjectRef as R;
    match what {
        // CR 700.7: the account's source; "this spell" only on the stack.
        R::This(x) if crate::references::names_source(what) && (x.noun == "spell") == spell => {
            Ok(Scope::Source)
        }
        R::SelfObject(_) if !crate::references::in_quoted() => Ok(Scope::Source),
        // CR 608.2c, 700.7: any other node the block account resolved to the
        // unscoped source, such as "it" after "this creature". The account,
        // not the wording, names it. `this` and `~` keep their own guards above.
        other
            if !spell
                && !matches!(other, R::This(_) | R::SelfObject(_))
                && crate::references::names_source(other) =>
        {
            Ok(Scope::Source)
        }
        R::Each(x) => matching(&x.filter, spell),
        R::All(x) => matching(&x.filter, spell),
        // CR 301.5, 303.4: the host is whatever the source is attached to;
        // [`attachment_kinds`] matched "equipped" or "enchanted" to the
        // card's subtype.
        R::Variant29(x) if !spell => {
            let atoms = match x.noun.as_str() {
                "permanent" => vec![],
                "land" => vec![kir::Atom::Type {
                    kind: CardKind::Land,
                }],
                "artifact" => vec![kir::Atom::Type {
                    kind: CardKind::Artifact,
                }],
                "creature" => vec![kir::Atom::Type {
                    kind: CardKind::Creature,
                }],
                _ => return Err(gap("attachment-noun")),
            };
            Ok(Scope::attached(Pred(atoms)))
        }
        // CR 301.5f: a spell is attached to nothing; no attachment scope
        // names a fortified land.
        R::Variant29(_) => Err(gap("scope:attached:spell")),
        R::Fortified(_) => Err(gap("scope:fortified")),
        // CR 301.5, 303.4: a node the block account resolved to the host,
        // such as "it" after "equipped creature".
        other if !spell && crate::references::names_attached_host(other) => {
            Ok(Scope::attached(Pred(vec![])))
        }
        other => Err(gap(&format!("scope:{}", variant(other)))),
    }
}

/// CR 604.1, 611.3a, 613.8: "as long as equipped creature is legendary, it
/// has hexproof" applies to the host only while the host has the
/// characteristic, so the condition joins the effect's affected set and the
/// scope reads it wherever it reads the host. Any other subject is refused.
fn host_filter_fold(
    is: &ast::ConditionIsFilter,
    effect: &ast::StaticEffect,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    use ast::ObjectRef as R;
    let ast::ConditionIsFilter { what, filter, time } = is;
    if time.is_some() {
        return Err(gap("conditional:is_filter:time"));
    }
    let host = match what.as_ref() {
        R::Variant29(_) => scope(what, false)?,
        other if crate::references::names_attached_host(other) => Scope::attached(Pred(vec![])),
        _ => return Err(gap("conditional:is_filter:subject")),
    };
    let Some(host) = host.attachment() else {
        return Err(gap("conditional:is_filter:subject"));
    };
    let mut held = host.to_vec();
    held.extend(static_filter(filter)?.0);
    let mut abilities = lower_static(effect, site)?;
    for a in &mut abilities {
        let StaticEffect::Continuous {
            affects,
            condition: None,
            ..
        } = &mut a.effect
        else {
            return Err(gap("conditional:is_filter:effect"));
        };
        let Some(rest) = affects.attachment() else {
            return Err(gap("conditional:is_filter:effect"));
        };
        let mut atoms = held.clone();
        atoms.extend(rest.iter().filter(|atom| !held.contains(atom)).cloned());
        *affects = Scope::attached(Pred(atoms));
    }
    Ok(abilities)
}

fn matching(filter: &ast::ObjectFilter, spell: bool) -> Result<Scope, Failure> {
    let mut filter = filter.clone();
    if spell {
        spell_class(&mut filter)?;
    }
    Ok(Scope::matching(static_filter(&filter)?))
}

/// CR 109.2: a spell rule's subject and each of its alternatives at any
/// depth ("Treefolk spells and Shaman spells") are spells. The class is
/// dropped; any other class ("artifact permanents") is refused.
fn spell_class(filter: &mut ast::ObjectFilter) -> Result<(), Failure> {
    match filter.cls {
        Some(ast::ObjectFilterCls::Spell) => filter.cls = None,
        Some(_) => return Err(gap("scope:spell-class")),
        None => {}
    }
    for child in filter
        .any_of
        .iter_mut()
        .chain(filter.all_of.iter_mut())
        .flatten()
    {
        spell_class(child)?;
    }
    Ok(())
}

/// CR 611.3a: a set named as alternatives of different classes ("cards
/// that aren't on the battlefield, spells, and permanents"), one per
/// part, since each class reads its own zones.
fn class_alternatives(what: &ast::ObjectRef) -> Option<Vec<ast::ObjectRef>> {
    let filter = match what {
        ast::ObjectRef::Each(x) => &x.filter,
        ast::ObjectRef::All(x) => &x.filter,
        _ => return None,
    };
    let children = filter.any_of.as_ref()?;
    if present_fields(filter) != ["any_of"]
        || children.len() < 2
        || children.iter().any(|child| child.cls.is_none())
    {
        return None;
    }
    Some(
        children
            .iter()
            .map(|child| {
                let mut part = what.clone();
                if let ast::ObjectRef::Each(x) = &mut part {
                    *x.filter = child.clone();
                } else if let ast::ObjectRef::All(x) = &mut part {
                    *x.filter = child.clone();
                }
                part
            })
            .collect(),
    )
}

/// CR 109.2, 109.2a-b, 611.3a: a characteristic change on "spells" reaches
/// the stack, and one on "cards that aren't on the battlefield" every other
/// zone. "Permanent" there is the card's type (CR 110.4a-b). `None` for any
/// other subject, which [`scope`] lowers.
fn zoned_scope(what: &ast::ObjectRef) -> Result<Option<Scope>, Failure> {
    let mut filter = match what {
        ast::ObjectRef::Each(x) => x.filter.clone(),
        ast::ObjectRef::All(x) => x.filter.clone(),
        _ => return Ok(None),
    };
    let zone = match (filter.cls.as_ref(), filter.outside_zone.as_deref()) {
        (Some(ast::ObjectFilterCls::Spell), None) => kir::ZoneExpr::Stack,
        (Some(ast::ObjectFilterCls::Card), Some(outside))
            if outside.zone == ast::Zone::Battlefield
                && outside.position.is_none()
                && outside.depth.is_none()
                && outside.owner.is_none() =>
        {
            filter.outside_zone = None;
            kir::ZoneExpr::NotBattlefield
        }
        _ => return Ok(None),
    };
    filter.cls = None;
    let permanent = filter.permanent.take().map(|_| kir::Atom::permanent_card());
    let mut pred = static_filter(&filter)?;
    pred.0.extend(permanent);
    Ok(Some(Scope::Matching {
        filter: pred,
        member: None,
        zone,
    }))
}

/// CR 707.5, 614.1c: "you may have this enter as a copy of [a permanent]",
/// with its exceptions (CR 707.9, [`copy_change`]) modifying the copied
/// values; entering tapped, the entry
/// counters and an end-of-turn duration ride on the entry. Every other
/// exception is refused by name.
fn entry_copy(x: &ast::StaticEffectEntryCopy) -> Result<StaticEffect, Failure> {
    let ast::StaticEffectEntryCopy {
        what,
        model,
        optional,
        changes,
        entry,
        entry_exceptions,
        duration,
    } = x;
    if !crate::references::names_source(what) {
        return Err(gap("entry-copy:source"));
    }
    let ast::StaticEffectEntryCopyModel::Choose(choose) = &**model else {
        return Err(gap("entry-copy:reference"));
    };
    let you = |who: &ast::PlayerRef| matches!(who, ast::PlayerRef::You(_));
    if !you(&choose.who) || optional.as_ref().is_some_and(|o| !you(&o.who)) {
        return Err(gap("entry-copy:who"));
    }
    let mut filter = (*choose.filter).clone();
    // CR 707.5: the choice is among permanents, as the AST's zone says.
    if filter
        .zone
        .take()
        .is_some_and(|zone| zone.zone != ast::Zone::Battlefield)
    {
        return Err(gap("entry-copy:zone"));
    }
    let choices = static_filter(&filter)?;
    let duration = match duration.as_deref() {
        None => None,
        Some(ast::Duration::EndOfTurn(_)) => Some(mtg_contracts::Duration::UntilEndOfTurn),
        Some(_) => return Err(gap("entry-copy:duration")),
    };
    Ok(StaticEffect::EnterAsCopy {
        choices,
        optional: optional.is_some(),
        exceptions: changes
            .iter()
            .flatten()
            .map(|change| copy_change(change, &|code| gap(&format!("entry-copy:{code}"))))
            .collect::<Result<Vec<_>, _>>()?
            .concat(),
        counters: entry_exceptions
            .iter()
            .flatten()
            .map(entry_copy_counter)
            .collect::<Result<_, _>>()?,
        tapped: entry.is_some(),
        duration,
    })
}

/// CR 707.9b, 707.9d: the copy exceptions one printed change makes: card
/// types and subtypes added "in addition to its other types" (CR 205.3d:
/// each subtype names its card type), supertypes removed, keywords gained
/// (CR 707.9a), or a constant base power and toughness. `refuse` names
/// every other change (a set type line, colours, a name, a computed
/// power or toughness, a chosen or every-type subtype).
pub(crate) fn copy_change(
    change: &ast::CopyCharacteristicChange,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<Vec<kir::CopyException>, Failure> {
    match change {
        ast::CopyCharacteristicChange::Types(change) => {
            let ast::TypeChange {
                card_types,
                subtypes,
                chosen_subtype: None,
                supertypes,
            } = &*change.types
            else {
                return Err(refuse("chosen-subtype"));
            };
            let add = match card_types.as_deref() {
                None => vec![],
                Some(ast::TypeChangeCardTypes {
                    operation: ast::TypeChangeCardTypesOperation::Add,
                    types,
                }) => types
                    .iter()
                    .map(|kind| {
                        crate::operands::spelled(kind)
                            .ok_or_else(|| refuse(&format!("type:{kind}")))
                    })
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err(refuse("set-types")),
            };
            let remove_supertypes = match supertypes.as_deref() {
                None => vec![],
                Some(ast::TypeChangeSupertypes {
                    operation: ast::TypeChangeSupertypesOperation::Remove,
                    types,
                }) => types
                    .iter()
                    .map(|name| {
                        crate::operands::spelled(name)
                            .ok_or_else(|| refuse(&format!("supertype:{name}")))
                    })
                    .collect::<Result<_, _>>()?,
                Some(_) => return Err(refuse("add-supertypes")),
            };
            let mut added = Vec::new();
            for item in subtypes.iter().flatten() {
                let names = match (&item.operation, &*item.types) {
                    (
                        ast::TypeChangeCardTypesOperation::Add,
                        ast::TypeChangeSubtypesItemTypes::Array(names),
                    ) => names,
                    _ => return Err(refuse("subtypes")),
                };
                for name in names {
                    let family = crate::operands::spelled::<CardKind>(item.family.as_str());
                    added.push(copy_subtype(name, family, refuse)?);
                }
            }
            let mut out = Vec::new();
            if !add.is_empty() || !remove_supertypes.is_empty() {
                out.push(kir::CopyException::Types {
                    add,
                    remove_supertypes,
                });
            }
            if !added.is_empty() {
                out.push(kir::CopyException::Subtypes { add: added });
            }
            if out.is_empty() {
                return Err(refuse("types"));
            }
            Ok(out)
        }
        ast::CopyCharacteristicChange::Abilities(change) => {
            Ok(vec![kir::CopyException::Keywords {
                keywords: change
                    .abilities
                    .iter()
                    .map(|ability| {
                        crate::rules::gained_keyword(ability).map_err(|_| refuse("ability"))
                    })
                    .collect::<Result<_, _>>()?,
            }])
        }
        ast::CopyCharacteristicChange::PowerToughness(change) => Ok(vec![copy_power_toughness(
            &change.power,
            &change.toughness,
            refuse,
        )?]),
        ast::CopyCharacteristicChange::Colors(_) => Err(refuse("colors")),
        ast::CopyCharacteristicChange::Name(_) => Err(refuse("name")),
    }
}

/// CR 707.9b, 707.9a: the exceptions of a token copy's printed "except"
/// clause ("except it isn't legendary", "except it's a 1/1 Soldier
/// creature in addition to its other types", "except it has flying"), the
/// same exceptions [`copy_change`] makes. Colours, a set type line, a
/// computed power or toughness and quoted abilities reject through
/// `refuse`.
pub(crate) fn token_copy_change(
    change: &ast::CopyModification,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<Vec<kir::CopyException>, Failure> {
    let spec = match change {
        ast::CopyModification::NotLegendary(_) => {
            return Ok(vec![kir::CopyException::Types {
                add: vec![],
                remove_supertypes: vec![kir::Supertype::Legendary],
            }]);
        }
        ast::CopyModification::Abilities(change) => {
            return copy_change(
                &ast::CopyCharacteristicChange::Abilities(Box::new(
                    ast::CopyCharacteristicChangeAbilities {
                        abilities: change.abilities.clone(),
                    },
                )),
                refuse,
            );
        }
        ast::CopyModification::Characteristics(change) => &*change.spec,
    };
    let ast::BecomeSpec {
        copy_of: None,
        copy_exceptions: None,
        types,
        subtypes,
        colors: None,
        power,
        toughness,
        in_addition,
    } = spec
    else {
        return Err(refuse("characteristics"));
    };
    let mut out = Vec::new();
    if types.is_some() || subtypes.is_some() {
        if *in_addition != Some(ast::BecomeSpecInAddition::Types) {
            return Err(refuse("set-types"));
        }
    } else if in_addition.is_some() {
        return Err(refuse("characteristics"));
    }
    if let Some(types) = types {
        out.push(kir::CopyException::Types {
            add: types
                .iter()
                .map(|kind| {
                    crate::operands::spelled(kind).ok_or_else(|| refuse(&format!("type:{kind}")))
                })
                .collect::<Result<_, _>>()?,
            remove_supertypes: vec![],
        });
    }
    if let Some(subtypes) = subtypes {
        out.push(kir::CopyException::Subtypes {
            add: subtypes
                .iter()
                .map(|name| copy_subtype(name, None, refuse))
                .collect::<Result<_, _>>()?,
        });
    }
    match (power, toughness) {
        (None, None) => {}
        (Some(power), Some(toughness)) => {
            out.push(copy_power_toughness(power, toughness, refuse)?);
        }
        _ => return Err(refuse("power-toughness")),
    }
    if out.is_empty() {
        return Err(refuse("characteristics"));
    }
    Ok(out)
}

/// CR 205.3d: a subtype a copy exception adds, of the card type it
/// correlates to (and of `family` when the parse names one).
fn copy_subtype(
    name: &str,
    family: Option<CardKind>,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<String, Failure> {
    match kir::subtype_card_type(name) {
        Some(kind) if family.is_none_or(|family| family == kind) => Ok(name.to_owned()),
        _ => Err(refuse(&format!("subtype:{name}"))),
    }
}

/// CR 707.9b, 707.9d: a copy exception's constant base power and
/// toughness; a computed one rejects through `refuse`.
fn copy_power_toughness(
    power: &ast::Amount,
    toughness: &ast::Amount,
    refuse: &dyn Fn(&str) -> Failure,
) -> Result<kir::CopyException, Failure> {
    let constant = |stat: &ast::Amount| match stat {
        ast::Amount::Fixed(n) if n.value >= 0 => Ok(Quantity::from(n.value)),
        _ => Err(refuse("power-toughness")),
    };
    Ok(kir::CopyException::BasePowerToughness {
        power: constant(power)?,
        toughness: constant(toughness)?,
    })
}

/// CR 707.9e, 707.9f, 122.6: "it enters with N additional [kind] counters
/// on it if it's a [type]".
fn entry_copy_counter(
    item: &ast::StaticEffectEntryCopyEntryExceptionsItem,
) -> Result<kir::EntryCopyCounter, Failure> {
    use ast::StaticEffectEntryCopyEntryExceptionsItemEntrantType as Entrant;
    let if_type = match item.entrant_type {
        Some(Entrant::Creature) => CardKind::Creature,
        Some(Entrant::Planeswalker) => CardKind::Planeswalker,
        None => return Err(gap("entry-copy:counter-entrant")),
    };
    let count = crate::operands::fixed_count(&item.count)
        .filter(|count| *count > 0)
        .ok_or_else(|| gap("entry-copy:counter-count"))?;
    let counter = match item.counter.r#type.as_str() {
        "loyalty" => kir::CounterKind::Loyalty,
        name => crate::operands::object_counter_kind(name)?,
    };
    Ok(kir::EntryCopyCounter {
        entry: kir::EntryCounter {
            counter,
            amount: kir::Amount::fixed(i64::from(count)),
        },
        if_type,
    })
}

fn static_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_static_filter(filter).map_err(|e| gap(&format!("scope:{}", e.reason)))
}

fn player(who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::static_controller()),
        ast::PlayerRef::EachOpponent(_) => {
            Ok(PlayerExpr::opponents_of(PlayerExpr::static_controller()))
        }
        ast::PlayerRef::EachPlayer(_) => Ok(PlayerExpr::EachPlayer),
        _ => Err(gap("player")),
    }
}

/// CR 611.3a: a recipient read must refer to the very set this static describes.
fn refers_to_member(object: &ast::ObjectRef, set: &ast::ObjectRef) -> Result<bool, Failure> {
    let Some(crate::references::Resolved {
        entry: crate::resolution::RefEntry::Ref(entry),
    }) = crate::references::object(object)
    else {
        return Ok(false);
    };
    let crate::resolution::ResolvedRef::BoundVar(bound) = &*entry.r#ref else {
        return Ok(false);
    };
    if crate::references::path(set).as_deref() != Some(bound.id.as_str()) {
        return Err(gap("modifier:member-scope"));
    }
    Ok(true)
}

/// CR 613.4b: a base P/T setter may read the recipient's mana value.
fn member_read(n: &ast::Amount, set: &ast::ObjectRef, id: u32) -> Result<Option<Amount>, Failure> {
    let ast::Amount::Attribute(attribute) = n else {
        return Ok(None);
    };
    if !refers_to_member(&attribute.of, set)? {
        return Ok(None);
    }
    if attribute.attribute != ast::PropertyConstraintProperty::ManaValue {
        return Err(gap("modifier:member-stat"));
    }
    Ok(Some(Amount::StatOf {
        object: Ref::BoundVar { id },
        stat: kir::Stat::ManaValue,
    }))
}

fn fixed_value(n: &ast::Amount) -> Result<i64, Failure> {
    match n {
        ast::Amount::Fixed(x) => Ok(x.value),
        _ => Err(gap(&format!("amount:{}", variant(n)))),
    }
}

fn fixed_nonnegative(n: &ast::Amount) -> Result<Quantity, Failure> {
    let n = fixed_value(n)?;
    if n < 0 {
        return Err(gap("amount:negative"));
    }
    Ok(n.into())
}

fn signed(n: &ast::SignedAmount) -> Result<Amount, Failure> {
    let n_value = fixed_nonnegative(&n.amount)?;
    Ok(Amount::fixed(match &*n.sign {
        ast::SignedAmountSign::N1 => n_value,
        ast::SignedAmountSign::Minus1 => negative(&n_value),
    }))
}

/// CR 608.2h, 613.4c: "+N/+M for each [filter]": each stat gains its
/// printed bonus times the number of matching public objects, recounted
/// whenever it is read. A bonus of zero contributes nothing. A penalty
/// ("-1/-1 for each") has no nonnegative count form and rejects by name.
fn counted(n: &ast::SignedAmount, set: &SetExpr) -> Result<Amount, Failure> {
    scaled(n, Amount::Count { set: set.clone() })
}

fn scaled(n: &ast::SignedAmount, count: Amount) -> Result<Amount, Failure> {
    let value = fixed_nonnegative(&n.amount)?;
    if value == Quantity::zero() {
        return Ok(Amount::fixed(0));
    }
    if matches!(&*n.sign, ast::SignedAmountSign::Minus1) {
        return Err(gap("modifier:for-each:negative"));
    }
    Ok(if value == Quantity::from(1) {
        count
    } else {
        Amount::Times {
            factor: value,
            of: Box::new(count),
        }
    })
}

fn negative(value: &Quantity) -> Quantity {
    let mut result = Quantity::zero();
    result.subtract(value);
    result
}

fn and(first: Option<Cond>, last: Option<Cond>) -> Option<Cond> {
    match (first, last) {
        (Some(first), Some(last)) => Some(Cond::All {
            conditions: vec![first, last],
        }),
        (first, last) => first.or(last),
    }
}

fn qualified_condition(
    value: Option<&ast::Condition>,
    kind: Option<ast::SentenceConditionKind>,
) -> Result<Option<Cond>, Failure> {
    match (value, kind) {
        (None, None) => Ok(None),
        (Some(value), Some(ast::SentenceConditionKind::Unless)) => Ok(Some(Cond::Not {
            condition: Box::new(condition(value)?),
        })),
        (Some(value), _) => condition(value).map(Some),
        (None, Some(_)) => Err(gap("conditional:missing")),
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

fn counted_set(
    filter: &ast::ObjectFilter,
    controller: Option<PlayerExpr>,
) -> Result<SetExpr, Failure> {
    let mut terms = filter.clone();
    let zone = match terms.zone.take().as_deref() {
        None => ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            depth: None,
            position: None,
            owner: None,
        }) => ZoneExpr::Battlefield,
        // CR 402.3: the number of cards in a player's hand is public; the
        // cards' characteristics are not, so only the unfiltered count reads.
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            depth: None,
            position: None,
            owner,
        }) => {
            use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
            if owner.as_deref() != Some(&Owner::Your)
                || controller.is_some()
                || terms.cls != Some(ast::ObjectFilterCls::Card)
                || present_fields(&terms) != ["cls"]
            {
                return Err(gap("conditional:hand"));
            }
            return Ok(SetExpr::Matching {
                zone: ZoneExpr::Hand {
                    of: PlayerExpr::static_controller(),
                },
                filter: Pred::default(),
            });
        }
        Some(other) => graveyard_zone(other)?,
    };
    if !matches!(zone, ZoneExpr::Battlefield) && terms.cls == Some(ast::ObjectFilterCls::Card) {
        terms.cls = None;
    }
    let mut filter = static_filter(&terms)?;
    if let Some(player) = controller {
        if !matches!(zone, ZoneExpr::Battlefield) {
            return Err(gap("conditional:control-zone"));
        }
        filter.0.push(Atom::ControlledBy { player });
    }
    Ok(SetExpr::Matching { zone, filter })
}

fn amount(value: &ast::Amount) -> Result<Amount, Failure> {
    match value {
        ast::Amount::Fixed(n) => Ok(Amount::fixed(n.value)),
        ast::Amount::Count(n) => Ok(Amount::Count {
            set: counted_set(&n.of, None)?,
        }),
        // CR 611.3a: "you've drawn this turn" is read on each check.
        ast::Amount::CastCount(_) | ast::Amount::PlayerActionCount(_) => {
            match crate::compose::history_amount(value) {
                Ok(Some(query)) => Ok(query.amount()),
                _ => Err(gap(&format!("amount:{}", variant(value)))),
            }
        }
        // CR 122.1: counters of one kind on the source itself.
        ast::Amount::CounterCount(_) => crate::operands::source_counter_amount(value)
            .map_err(|_| gap("conditional:amount:counter_count")),
        ast::Amount::Devotion(n) => {
            let colors = match &*n.colors {
                ast::AmountDevotionColors::Array((a,)) => vec![color(a)],
                ast::AmountDevotionColors::Array2((a, b)) => vec![color(a), color(b)],
                ast::AmountDevotionColors::Choice(_) => {
                    return Err(gap("conditional:chosen-devotion"));
                }
            };
            Ok(Amount::Devotion {
                player: player(&n.who)?,
                colors,
            })
        }
        other => Err(gap(&format!("conditional:amount:{}", variant(other)))),
    }
}

/// CR 604.1, 611.3a: a static ability's condition
/// ([`crate::compose::condition::lower`]); the static site admits it.
fn condition(value: &ast::Condition) -> Result<Cond, Failure> {
    let site = crate::compose::condition::Site {
        you: PlayerExpr::static_controller(),
        resolved: None,
        event_pattern: None,
        set: &counted_set,
        amount: &|_, value| amount(value),
        reject: &|what| gap(&format!("conditional:{what}")),
        object: None,
        at: crate::compose::condition::ReadAt::Source,
        leaf: Some(&static_leaf),
        vars: &crate::compose::vars::VarIds::default(),
    };
    crate::compose::condition::lower(&site, "", value)
}

/// "This creature", "this enchantment" or a node the account resolved to
/// the source.
fn names_source_subject(what: &ast::ObjectRef) -> bool {
    matches!(
        what,
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
    ) || crate::references::names_source(what)
}

/// CR 113.6b, 604.2: only a required conjunct can establish the zone
/// where this static functions. Keep every other test for normal lowering.
fn take_graveyard_guard<'a>(
    clause: &'a ast::Condition,
    remaining: &mut Vec<&'a ast::Condition>,
) -> bool {
    match clause {
        ast::Condition::Conditions(group)
            if group.condition == ast::ConditionConditionsCondition::AllOf
                && !group.conditions.is_empty() =>
        {
            let mut found = false;
            for part in &group.conditions {
                found |= take_graveyard_guard(part, remaining);
            }
            found
        }
        ast::Condition::IsFilter(is)
            if is.time.is_none()
                && matches!(&*is.what, ast::ObjectRef::This(this) if this.noun == "card")
                && crate::operands::present_fields(&is.filter) == ["zone"]
                && is.filter.zone.as_deref().is_some_and(|z| {
                    matches!(graveyard_zone(z), Ok(ZoneExpr::Graveyard { .. }))
                }) =>
        {
            true
        }
        _ => {
            remaining.push(clause);
            false
        }
    }
}

fn static_leaf(path: &str, clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
    match attached_to_source(path, clause)? {
        Some(cond) => Ok(Some(cond)),
        None => source_counters(clause),
    }
}

/// CR 122.1, 611.3a: "as long as this creature has four or more +1/+1
/// counters on it": the source's counters of one named kind, read whenever
/// the effect is, so it turns on and off as counters come and go. Any other
/// filter on the source is refused by the field it reads.
fn source_counters(clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
    let ast::Condition::IsFilter(is) = clause else {
        return Ok(None);
    };
    if !names_source_subject(&is.what) {
        return Ok(None);
    }
    // A quoted static's "this" would name the holder, a host no reader binds.
    if crate::references::in_quoted() {
        return Err(gap("conditional:is_filter:source"));
    }
    if is.time.is_some() {
        return Err(gap("conditional:is_filter:time"));
    }
    let Some(constraint) = crate::compose::condition::counter_comparison(is) else {
        let fields = crate::operands::present_fields(&is.filter).join("+");
        return Err(gap(&format!("conditional:is_filter:source:{fields}")));
    };
    let (counter, cmp, value) = crate::operands::lower_counter_comparison(constraint, "condition")?;
    // CR 122.1: "a counter on it" sums every kind, which no reader admits.
    let Some(kind) = counter else {
        return Err(gap("conditional:is_filter:source:all_kinds"));
    };
    if !kind.admitted() || kind == kir::CounterKind::Loyalty {
        return Err(gap("conditional:is_filter:source:counter_kind"));
    }
    Ok(Some(Cond::Compare {
        left: kir::Amount::CountersOn {
            object: kir::Ref::Source,
            counter: Some(kind),
        },
        cmp,
        right: kir::Amount::fixed(value),
    }))
}

/// CR 301.5a, 303.4b, 604.1: "as long as this creature is equipped" (or
/// "enchanted"): some Equipment (or Aura) is attached to the source now.
/// The creature requirement of "equipped" is CR 301.5c and 704.5n's, which
/// unattach an Equipment from anything else; the read is the attachment.
fn attached_to_source(_: &str, clause: &ast::Condition) -> Result<Option<Cond>, Failure> {
    let ast::Condition::Status(status) = clause else {
        return Ok(None);
    };
    let ast::ConditionStatus { what, status, time } = status.as_ref();
    let Some(kind) = crate::compose::attachment_status(status) else {
        return Ok(None);
    };
    // A quoted static's "this" would name the holder, a host no reader binds.
    if time.is_some() || crate::references::in_quoted() || !crate::references::names_source(what) {
        return Err(gap("conditional:status"));
    }
    Ok(Some(Cond::Exists {
        set: kir::SetExpr::battlefield(Pred(vec![
            kir::Atom::Subtype {
                subtype: crate::compose::attachment_subtype(kind).into(),
            },
            kir::Atom::AttachedTo {
                host: kir::Ref::Source,
            },
        ])),
    }))
}

fn prohibition(action: &ast::CantAction) -> Result<CombatRequirement, Failure> {
    use ast::CantAction as A;
    Ok(match action {
        A::Attack => CombatRequirement::CantAttack,
        A::Block => CombatRequirement::CantBlock,
        A::AttackOrBlock => CombatRequirement::CantAttackOrBlock,
        A::BeBlocked => CombatRequirement::CantBeBlocked,
        other => return Err(gap(&format!("cant:{}", variant(other)))),
    })
}

/// CR 509.1b, 611.3a: the sole singular referent of "can't block it" is
/// the creature whose power bounds the class of blockers. Complement the
/// strict exclusion so the permitted comparison keeps equality and sign.
pub(crate) fn source_blocker_power(
    what: &ast::ObjectRef,
    rule: &ast::CombatRule,
) -> Option<kir::Cmp> {
    use ast::PropertyConstraintProperty::Power;
    let ast::CombatRule::BlockingFilter(filter) = rule else {
        return None;
    };
    let ast::ObjectRef::Each(each) = what else {
        return None;
    };
    let [property] = each.filter.properties.as_deref()? else {
        return None;
    };
    let ast::Amount::Attribute(value) = property.comparison.value.as_ref() else {
        return None;
    };
    if filter.condition.is_some()
        || filter.condition_kind.is_some()
        || filter.mode != ast::CombatRuleBlockerFilterMode::Exclude
        || !matches!(*filter.attackers, ast::ObjectRef::It(_))
        || each.filter.types.as_deref() != Some(&["creature".to_owned()])
        || crate::operands::present_fields(&each.filter) != ["types", "properties"]
        || property.property != Power
        || value.attribute != Power
        || !matches!(&*value.of, ast::ObjectRef::This(this) if this.noun == "creature")
    {
        return None;
    }
    match property.comparison.op {
        ast::ComparisonOp::Lt => Some(kir::Cmp::AtLeast),
        ast::ComparisonOp::Gt => Some(kir::Cmp::AtMost),
        _ => None,
    }
}

fn combat_rule(what: &ast::ObjectRef, value: &ast::CombatRule) -> Result<StaticAbility, Failure> {
    use ast::CombatRule as C;
    let (requirement, condition) = match value {
        C::AttackRequirement(x)
            if x.frequency == ast::CombatRuleAttackRequirementFrequency::EachCombat
                && x.defender.is_none()
                && x.when_attacking.is_none() =>
        {
            (
                CombatRequirement::AttackEachCombat,
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::BlockCapacity(x) => {
            use ast::CombatRuleBlockCapacityCapacity as Capacity;
            let requirement = match x.capacity.as_ref() {
                Capacity::Additional(extra) => {
                    let count = u32::try_from(fixed_value(&extra.additional)?)
                        .ok()
                        .filter(|count| *count > 0)
                        .ok_or_else(|| gap("combat-rule:block-capacity:amount"))?;
                    CombatRequirement::AdditionalBlocks(count)
                }
                Capacity::Maximum(maximum)
                    if matches!(
                        maximum.maximum.as_ref(),
                        ast::LandPlayAllowanceAdditional::Unlimited
                    ) =>
                {
                    CombatRequirement::UnlimitedBlocks
                }
                _ => return Err(gap("combat-rule:block-capacity:maximum")),
            };
            (
                requirement,
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::DamageAssignmentValue(x)
            if x.value == ast::CombatRuleDamageAssignmentValueValue::Toughness =>
        {
            (
                CombatRequirement::AssignCombatDamageWithToughness,
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::AsThough(x)
            if x.defenders.is_none() && x.attackers.is_none() && lacks_defender_to_attack(x) =>
        {
            (
                CombatRequirement::AttackAsThoughNoDefender,
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::BlockerFilter(x) => {
            return declaration_rule(what, x.condition.as_deref(), x.condition_kind, || {
                Ok(kir::BlockRestriction::Blockers {
                    only: x.mode == ast::CombatRuleBlockerFilterMode::Only,
                    filter: declaration_set(&x.blockers)?,
                })
            });
        }
        C::BlockingFilter(x) => {
            if crate::references::names_source(&x.attackers)
                && let Some(cmp) = source_blocker_power(what, value)
            {
                return Ok(rule(
                    FunctioningZone::Battlefield,
                    StaticRule::Block {
                        affects: Scope::Source,
                        restriction: kir::BlockRestriction::Blockers {
                            only: true,
                            filter: Pred(vec![Atom::Power {
                                cmp,
                                value: kir::Amount::SignedStatOf {
                                    object: kir::Ref::Recipient,
                                    stat: kir::Stat::Power,
                                },
                            }]),
                        },
                    },
                    None,
                ));
            }
            return declaration_rule(what, x.condition.as_deref(), x.condition_kind, || {
                Ok(kir::BlockRestriction::Attackers {
                    only: x.mode == ast::CombatRuleBlockerFilterMode::Only,
                    filter: declaration_set(&x.attackers)?,
                })
            });
        }
        C::BlockerCount(x) => {
            return declaration_rule(what, x.condition.as_deref(), x.condition_kind, || {
                let ast::Amount::Fixed(n) = &*x.comparison.value else {
                    return Err(gap("combat-rule:blocker-count:amount"));
                };
                let n =
                    u32::try_from(n.value).map_err(|_| gap("combat-rule:blocker-count:amount"))?;
                use ast::CombatRuleBlockerFilterMode as M;
                use ast::ComparisonOp as O;
                // "can't be blocked by more than N" and "except by N or more".
                match (x.mode, x.comparison.op) {
                    (M::Exclude, O::Gt) if n >= 1 => Ok(kir::BlockRestriction::AtMost { count: n }),
                    (M::Only, O::Ge) if n >= 2 => Ok(kir::BlockRestriction::AtLeast { count: n }),
                    _ => Err(gap("combat-rule:blocker-count:comparison")),
                }
            });
        }
        C::AttackRestriction(x) => {
            let planeswalkers = attack_defenders(&x.defenders)
                .map_err(|_| gap("combat-rule:attack-restriction:defender"))?;
            let condition = qualified_condition(x.condition.as_deref(), x.condition_kind)?;
            return Ok(rule(
                FunctioningZone::Battlefield,
                StaticRule::AttackRestriction {
                    affects: declaration_scope(what)?,
                    defender: PlayerExpr::static_controller(),
                    planeswalkers,
                },
                condition,
            ));
        }
        C::DeclarationCost(x) => {
            let condition = qualified_condition(x.condition.as_deref(), x.condition_kind)?;
            return Ok(rule(
                FunctioningZone::Battlefield,
                declaration_cost(what, x)?,
                condition,
            ));
        }
        other => return Err(gap(&format!("combat-rule:{}", variant(other)))),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::Combat {
            affects: scope(what, false)?,
            requirement,
        },
        condition,
    ))
}

/// CR 508.1c, 509.1b: "No more than N creatures can attack [you] / block
/// each combat", a limit on every player's declaration. "You" names the
/// static's controller alone (CR 802.3a); other shapes refuse by name.
fn declaration_limit(x: &ast::StaticEffectPlayerCombatRule) -> Result<StaticRule, Failure> {
    use ast::PlayerCombatRule as R;
    let maximum = |amount: &ast::Amount| {
        if !matches!(*x.who, ast::PlayerRef::EachPlayer(_)) {
            return Err(gap("player-combat-rule:who"));
        }
        let ast::Amount::Fixed(n) = amount else {
            return Err(gap("player-combat-rule:maximum"));
        };
        u32::try_from(n.value)
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| gap("player-combat-rule:maximum"))
    };
    Ok(match &*x.rule {
        R::AttackLimit(limit) => StaticRule::DeclarationLimit {
            declaration: kir::Declaration::Attack,
            maximum: maximum(&limit.maximum)?,
            defender: match &limit.defenders {
                None => None,
                Some(defenders) => match attack_defenders(defenders) {
                    Ok(false) => Some(PlayerExpr::static_controller()),
                    _ => return Err(gap("player-combat-rule:defenders")),
                },
            },
        },
        R::BlockLimit(limit) => StaticRule::DeclarationLimit {
            declaration: kir::Declaration::Block,
            maximum: maximum(&limit.maximum)?,
            defender: None,
        },
        R::AttackRequirement(_) => return Err(gap("player-combat-rule:attack-requirement")),
        R::AttackRestriction(_) => return Err(gap("player-combat-rule:attack-restriction")),
        // "May attack only the next player in the chosen direction": no seat order compiles.
        R::AttackOnly(_) => return Err(gap("seat-direction")),
    })
}

/// CR 508.1b: "you" alone, or "you or planeswalkers you control" (true);
/// player and planeswalker defenders are distinct.
fn attack_defenders(defenders: &[ast::CombatDefender]) -> Result<bool, Failure> {
    let test = declaration_defenders(defenders, false)?;
    if test.player.is_none() {
        return Err(gap("combat-rule:defender"));
    }
    Ok(test.planeswalker_controller.is_some())
}

/// CR 508.1b: a count of creatures attacking "a planeswalker" uses a
/// singular destination for the same class the restriction names.
fn declaration_defenders(
    defenders: &[ast::CombatDefender],
    counted: bool,
) -> Result<kir::AttackDefenderTest, Failure> {
    let reject = || gap("combat-rule:defender");
    let mut test = kir::AttackDefenderTest::default();
    for defender in defenders {
        match defender {
            ast::CombatDefender::Player(p)
                if test.player.is_none() && player(&p.who)? == PlayerExpr::static_controller() =>
            {
                test.player = Some(kir::AttackPlayerTest::Player {
                    who: PlayerExpr::static_controller(),
                });
            }
            ast::CombatDefender::Object(o) if test.planeswalker_controller.is_none() => {
                let filter = match &*o.what {
                    ast::ObjectRef::Each(each) => &each.filter,
                    ast::ObjectRef::Filter(one)
                        if counted
                            && one.up_to.is_none()
                            && one.random.is_none()
                            && one.group_constraints.is_none()
                            && matches!(&*one.count, ast::Amount::Fixed(n) if n.value == 1) =>
                    {
                        &one.filter
                    }
                    _ => return Err(reject()),
                };
                if filter.types.as_deref() != Some(&["planeswalker".to_owned()])
                    || filter.control != Some(ast::ObjectFilterControl::You)
                    || present_fields(filter).len() != 2
                {
                    return Err(reject());
                }
                test.planeswalker_controller = Some(PlayerExpr::static_controller());
            }
            _ => return Err(reject()),
        }
    }
    if defenders.is_empty() {
        return Err(reject());
    }
    Ok(test)
}

/// CR 508.1h, 509.1d: the player declaring the affected creatures pays
/// once per creature. The payer and any explicit count read the same
/// declaration. A printed X needs its own binding (CR 107.3).
pub(crate) fn declaration_cost(
    what: &ast::ObjectRef,
    x: &ast::CombatRuleDeclarationCost,
) -> Result<StaticRule, Failure> {
    use ast::CombatRuleDeclarationCostAction as Action;
    let ast::CombatRuleDeclarationCost {
        condition: None,
        condition_kind: None,
        action,
        who,
        costs,
        scope,
        multiplier,
        defenders,
        attackers: None,
        bindings,
    } = x
    else {
        return Err(gap("combat-rule:declaration-cost:shape"));
    };
    let declaration = match (action, defenders.as_deref()) {
        (Action::Attack, Some(destinations)) => kir::CostDeclaration::Attack {
            defender: declaration_defenders(destinations, false)?,
        },
        (Action::Block, None) => kir::CostDeclaration::Block,
        _ => return Err(gap("combat-rule:declaration-cost:shape")),
    };
    let their = matches!(&**who, ast::PlayerRef::Controller(c)
        if matches!(&*c.of, ast::ObjectRef::Them(_)));
    if !their {
        return Err(gap("combat-rule:declaration-cost:payer"));
    }
    // "for each creature they control that's attacking you": the count of
    // the affected creatures attacking the same defenders.
    let per_creature = match (scope, multiplier.as_deref()) {
        (ast::CombatRuleDeclarationCostScope::EachAffectedCreature, None) => true,
        (ast::CombatRuleDeclarationCostScope::Declaration, Some(ast::Amount::Count(count))) => {
            let filter = &count.of;
            let (kir::CostDeclaration::Attack { defender }, Some(attacking)) =
                (&declaration, filter.attacking.as_deref())
            else {
                return Err(gap("combat-rule:declaration-cost:scope"));
            };
            filter.types.as_deref() == Some(&["creature".to_owned()])
                && matches!(
                    filter.controlled_by.as_deref(),
                    Some(ast::PlayerRef::They(_))
                )
                && declaration_defenders(attacking, true)? == *defender
                && present_fields(filter).len() == 3
                && declaration_scope(what)?
                    == (Scope::matching(kir::Pred(vec![Atom::Type {
                        kind: CardKind::Creature,
                    }])))
        }
        _ => false,
    };
    if !per_creature {
        return Err(gap("combat-rule:declaration-cost:scope"));
    }
    let [ast::Cost::Mana(cost)] = costs.as_slice() else {
        return Err(gap("combat-rule:declaration-cost:cost"));
    };
    if cost.multiplier.is_some()
        || cost.symbols.is_empty()
        || cost.symbols.iter().any(|s| s.contains(['{', '}']))
    {
        return Err(gap("combat-rule:declaration-cost:cost"));
    }
    let symbols_gap = || gap("combat-rule:declaration-cost:symbols");
    let (mana, hybrid_mana, multiplier) = match (cost.symbols.as_slice(), bindings.as_deref()) {
        ([x], Some([binding])) if x == "X" => (
            ManaCost {
                generic: 1.into(),
                colored: vec![],
            },
            vec![],
            Some(cost_amount(&binding.value)?),
        ),
        (symbols, None) => {
            let parsed =
                crate::ingest::activation_mana(symbols, "static").map_err(|_| symbols_gap())?;
            if parsed.x != 0 || !parsed.hybrid.iter().all(|s| s.is_phyrexian()) {
                return Err(symbols_gap());
            }
            (parsed.base, parsed.hybrid, None)
        }
        _ => return Err(symbols_gap()),
    };
    Ok(StaticRule::DeclarationCost {
        affects: declaration_scope(what)?,
        declaration,
        mana,
        hybrid_mana,
        multiplier,
    })
}

/// CR 509.1b, 613.11: block restrictions read the affected creature and its
/// counterpart at the declaration, after every layer.
fn declaration_rule(
    what: &ast::ObjectRef,
    condition: Option<&ast::Condition>,
    kind: Option<ast::SentenceConditionKind>,
    restriction: impl FnOnce() -> Result<kir::BlockRestriction, Failure>,
) -> Result<StaticAbility, Failure> {
    let condition = qualified_condition(condition, kind)?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::Block {
            affects: declaration_scope(what)?,
            restriction: restriction()?,
        },
        condition,
    ))
}

fn declaration_scope(what: &ast::ObjectRef) -> Result<Scope, Failure> {
    match what {
        ast::ObjectRef::Each(x) => Ok(Scope::matching(declaration_filter(&x.filter)?)),
        ast::ObjectRef::All(x) => Ok(Scope::matching(declaration_filter(&x.filter)?)),
        other => scope(other, false),
    }
}

/// The creatures a restriction names ("Walls", "creatures with flying").
fn declaration_set(what: &ast::ObjectRef) -> Result<kir::Pred, Failure> {
    match what {
        ast::ObjectRef::Each(x) => declaration_filter(&x.filter),
        ast::ObjectRef::All(x) => declaration_filter(&x.filter),
        other => Err(gap(&format!("combat-rule:set:{}", variant(other)))),
    }
}

fn declaration_filter(filter: &ast::ObjectFilter) -> Result<kir::Pred, Failure> {
    lower_declaration_filter(filter).map_err(|e| gap(&format!("scope:{}", e.reason)))
}

/// CR 702.11c, 702.18a: "You have hexproof" / "Players have shroud". Only
/// hexproof and shroud have a player runtime; any other player keyword,
/// "hexproof from" included, is refused by name.
fn player_keywords(value: &ast::StaticEffectPlayerAbilities) -> Result<StaticAbility, Failure> {
    let keywords = value
        .abilities
        .iter()
        .map(|grant| match keyword(grant)? {
            k @ (KeywordAbility::Hexproof | KeywordAbility::Shroud) => Ok(k),
            other => Err(gap(&format!("player-abilities:{other:?}"))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::PlayerKeywords {
            player: player(&value.who)?,
            keywords,
        },
        None,
    ))
}

/// CR 101.2: a rule about what players can or can't do. "Can't" rules
/// lower to one `PlayerRestriction` per printed clause; the parser gives
/// "Your life total can't change" as its two clauses (CR 119.7, 119.8).
fn player_rule(value: &ast::PlayerRule) -> Result<StaticAbility, Failure> {
    if let ast::PlayerRule::MaximumHandSize(x) = value {
        return hand_size(x);
    }
    let (who, action) = restricted_action(value).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::PlayerRestriction(PlayerRestriction {
            player: player(who)?,
            action,
        }),
        None,
    ))
}

/// CR 101.2: the player and action of a "[players] can't [action]" rule,
/// shared by the static rule and the resolving install
/// (`Verb::InstallRule`), which each lower the player and reject with
/// their own prefix.
pub(super) fn restricted_action(
    value: &ast::PlayerRule,
) -> Result<(&ast::PlayerRef, PlayerAction), String> {
    use ast::PlayerRule as R;
    Ok(match value {
        R::Variant1(x) => (
            &x.who,
            match x.rule {
                ast::PlayerRuleVariant1Rule::CantGainLife => PlayerAction::GainLife,
                ast::PlayerRuleVariant1Rule::CantLoseLife => PlayerAction::LoseLife,
            },
        ),
        // Draw and search bans wait for two producers that lower whole;
        // cycling is an activation ban on a keyword class, by player.
        R::Variant2(x) => return Err(format!("player-rule:{}", x.rule.as_str())),
        R::Variant4(x) => (
            &x.who,
            match x.rule {
                ast::PlayerRuleVariant4Rule::CantWinGame => PlayerAction::WinGame,
                ast::PlayerRuleVariant4Rule::CantLoseGame => PlayerAction::LoseGame,
            },
        ),
        _ => return Err(format!("player-rule:{}", variant(value))),
    })
}

/// CR 101.2, 601.3: the player and action of "[players] can't cast
/// [spells]", shared by the static rule and the resolving install, which
/// each lower the player and its window and reject with their own prefix.
/// The spell filter is one [`kir::Pred::matches_characteristics`] reads (face-fixed
/// values, CR 601.2a); a zone the spell is cast from (Grafdigger's Cage) or
/// "can't play" rejects by name.
pub(super) fn cast_prohibition(
    x: &ast::GameProhibitionVariant0,
) -> Result<(&ast::PlayerRef, PlayerAction), String> {
    if x.prohibition != ast::CardPlayInstructionAction::Cast {
        return Err(format!("prohibit:{}", x.prohibition.as_str()));
    }
    if x.from.is_some() {
        return Err("prohibit:cast:from".into());
    }
    let ast::ObjectRef::Each(each) = &*x.what else {
        return Err(format!("prohibit:cast:spells:{}", variant(&*x.what)));
    };
    if each.filter.cls != Some(ast::ObjectFilterCls::Spell) {
        return Err("prohibit:cast:spells:class".into());
    }
    let mut filter = (*each.filter).clone();
    filter.cls = None;
    let spells =
        lower_static_filter(&filter).map_err(|e| format!("prohibit:cast:spells:{}", e.reason))?;
    if !spells.characteristics_only() {
        return Err("player_restriction:cast:spell_filter".into());
    }
    Ok((&x.who, PlayerAction::Cast { spells }))
}

/// CR 101.2, 500.1, 604.1: "[players] can't cast [spells] [during your
/// turn]": a player rule whose window is its static condition. Any other
/// window ("during combat", "next turn", a card's first turns) rejects
/// by name.
fn cast_prohibition_rule(x: &ast::GameProhibitionVariant0) -> Result<StaticAbility, Failure> {
    let (who, action) = cast_prohibition(x).map_err(|code| gap(&code))?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::PlayerRestriction(PlayerRestriction {
            player: player(who)?,
            action,
        }),
        your_turn_window(x.when.as_deref())?,
    ))
}

/// CR 500.1, 604.1: a player rule's "during your turn" window, its static
/// condition. Any other window ("during combat", "next turn", a card's
/// first turns) rejects by name.
fn your_turn_window(when: Option<&ast::ProhibitionWindow>) -> Result<Option<Cond>, Failure> {
    match when {
        None => Ok(None),
        Some(ast::ProhibitionWindow::Turn(turn))
            if matches!(*turn.whose, ast::PlayerRef::You(_)) =>
        {
            Ok(Some(Cond::Among {
                player: PlayerExpr::active(),
                players: PlayerExpr::static_controller(),
            }))
        }
        Some(other) => Err(gap(&format!("prohibit:window:{}", variant(other)))),
    }
}

fn hand_size(x: &ast::PlayerRuleMaximumHandSize) -> Result<StaticAbility, Failure> {
    use ast::PlayerRuleMaximumHandSizeChange as C;
    let change = match &*x.change {
        C::None(_) => HandSizeChange::Unlimited,
        C::Set(x) => HandSizeChange::Set {
            size: fixed_nonnegative(&x.value)?,
        },
        C::Amount(x) => {
            let amount = fixed_nonnegative(&x.amount)?;
            let delta = match x.operation {
                ast::CostModificationChangeDirection::Increase => amount,
                ast::CostModificationChangeDirection::Reduce => negative(&amount),
            };
            HandSizeChange::Adjust { delta }
        }
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::MaximumHandSize {
            player: player(&x.who)?,
            change,
        },
        None,
    ))
}

/// CR 502.3: "[permanents] don't untap during [their controller's] untap
/// step". "Your untap step" is that step only when the rule keeps its own
/// source tapped; an Aura's "enchanted creature … your untap step" names
/// another player's step and is refused.
fn untap_step_skip(x: &ast::StaticEffectUntapStepSuppression) -> Result<StaticAbility, Failure> {
    use ast::UntapStepWindowOwner as Owner;
    let affects = scope(&x.what, false)?;
    let controllers_step = match &*x.step.owner {
        Owner::EachAffectedObjectsController => true,
        Owner::PlayerRef(who) => {
            matches!(&**who, ast::PlayerRef::You(_)) && affects == Scope::Source
        }
    };
    if x.step.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each || !controllers_step {
        return Err(gap("untap-step-suppression:owner"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::UntapStep {
            step: UntapStepRule::Skip { affects },
        },
        None,
    ))
}

/// CR 502.3: "[permanents] untap during each other player's untap step".
/// "Each other player" is every player but the static's controller.
fn untap_step_join(x: &ast::StaticEffectUntapDuringStep) -> Result<StaticAbility, Failure> {
    let ast::PlayerRef::Filtered(owner) = &*x.step.owner else {
        return Err(gap("untap-during-step:owner"));
    };
    if owner.random.is_some()
        || !matches!(*owner.base, ast::PlayerRef::EachPlayer(_))
        || crate::operands::player_filter_fields(&owner.filter) != ["otherThan"]
        || !matches!(
            owner.filter.other_than.as_deref(),
            Some(ast::PlayerRef::You(_))
        )
    {
        return Err(gap("untap-during-step:owner"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::UntapStep {
            step: UntapStepRule::Join {
                affects: scope(&x.what, false)?,
                players: PlayerExpr::each_other_than(PlayerExpr::static_controller()),
            },
        },
        None,
    ))
}

/// CR 502.3, 101.2: "players can't untap more than N [permanents] during
/// their untap steps" binds each player's own step; "you can't" binds the
/// source's controller's.
fn untap_step_limit(x: &ast::StaticEffectUntapStepLimit) -> Result<StaticAbility, Failure> {
    let players = match &*x.who {
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::You(_) => PlayerExpr::static_controller(),
        _ => return Err(gap("untap-step-limit:who")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::UntapStep {
            step: UntapStepRule::Limit {
                players,
                filter: static_filter(&x.what)?,
                maximum: fixed_nonnegative(&x.maximum)?,
            },
        },
        None,
    ))
}

/// CR 401.5: a continuing private look at exactly the controller's top card.
/// CR 406.3, 607.2a: "You may look at cards exiled with this [permanent]".
fn look_permission(permission: &ast::LookPermission) -> Result<StaticAbility, Failure> {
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

fn library_top_look(player: PlayerExpr, audience: kir::LookAudience) -> StaticAbility {
    rule(
        FunctioningZone::Battlefield,
        StaticRule::LookPermission { player, audience },
        None,
    )
}

fn cast_permission(permission: &ast::CardPlayInstruction) -> Result<StaticAbility, Failure> {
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
        riders: None,
    } = permission
    else {
        return Err(gap("play-permission:qualifier"));
    };
    // CR 118.9, 601.2f: only a card's own graveyard permission states a cost.
    let cost = permission_cost(alternative_cost.as_deref(), additional_costs.as_deref())?;
    if cost.is_some()
        && (use_limit.is_some()
            || !matches!(from.as_deref(), Some(ast::CardPlayInstructionFrom::ZoneRef(zone))
                if zone.zone == ast::Zone::Graveyard))
    {
        return Err(gap("play-permission:qualifier"));
    }
    // CR 116.2a, 611.3a: an unlimited, uncosted permission to play or cast
    // each matching card on top of your library, or to play each matching
    // card in your graveyard; its condition is read at each offer.
    if let Some(ast::CardPlayInstructionFrom::ZoneRef(origin)) = from.as_deref()
        && let Some(zone) = match (&origin.zone, &origin.position) {
            (
                ast::Zone::Library,
                Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top),
            ) => Some(kir::PlayZone::OwnLibraryTop),
            (ast::Zone::Graveyard, None) if *action == ast::CardPlayInstructionAction::Play => {
                Some(kir::PlayZone::OwnGraveyard)
            }
            _ => None,
        }
        && origin.depth.is_none()
        && origin.owner.as_deref()
            == Some(&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your)
        && matches!(&**who, ast::PlayerRef::You(_))
        && timing.is_none()
        && use_limit.is_none()
        && cost.is_none()
        && let ast::ObjectRef::Each(each) = &**what
    {
        let action = match action {
            ast::CardPlayInstructionAction::Cast => kir::PlayAction::Cast,
            ast::CardPlayInstructionAction::Play => kir::PlayAction::Play,
        };
        return Ok(rule(
            FunctioningZone::Battlefield,
            StaticRule::PlayPermission {
                zone,
                affects: matching(&each.filter, action == kir::PlayAction::Cast)?,
                action,
                use_limit: None,
                cost: None,
            },
            guard.as_deref().map(condition).transpose()?,
        ));
    }
    if matches!(from.as_deref(), Some(ast::CardPlayInstructionFrom::ZoneRef(zone)) if zone.zone == ast::Zone::Library)
    {
        return Err(gap("play-permission:library-scope"));
    }
    if *action != ast::CardPlayInstructionAction::Cast {
        return Err(gap("play-permission:action"));
    }
    if let Some(from) = from {
        use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
        let ast::CardPlayInstructionFrom::ZoneRef(from) = from.as_ref() else {
            return Err(gap("play-permission:origin"));
        };
        if from.zone != ast::Zone::Graveyard
            || from.owner.as_deref() != Some(&Owner::Your)
            || from.position.is_some()
            || from.depth.is_some()
            || timing.is_some()
            || !matches!(who.as_ref(), ast::PlayerRef::You(_))
        {
            return Err(gap("play-permission:graveyard-scope"));
        }
        if let Some(use_limit) = use_limit {
            let ast::CardPlayInstructionUseLimit::Turn(limit) = use_limit.as_ref() else {
                return Err(gap("play-permission:turn-use-ledger"));
            };
            let ast::ObjectRef::Filter(what) = what.as_ref() else {
                return Err(gap("play-permission:limited-scope"));
            };
            let maximum = u32::try_from(limit.maximum)
                .ok()
                .filter(|maximum| *maximum > 0)
                .ok_or_else(|| gap("play-permission:turn-use-ledger"))?;
            if !matches!(&*what.count, ast::Amount::Fixed(n) if n.value == 1)
                || what.filter.cls != Some(ast::ObjectFilterCls::Spell)
            {
                return Err(gap("play-permission:turn-use-ledger"));
            }
            let Scope::Matching { filter, .. } = matching(&what.filter, true)? else {
                unreachable!("matching gives a matching scope")
            };
            return Ok(rule(
                FunctioningZone::Battlefield,
                StaticRule::PlayPermission {
                    zone: kir::PlayZone::OwnGraveyard,
                    affects: Scope::matching(filter),
                    action: kir::PlayAction::Cast,
                    use_limit: Some(kir::TurnUseLimit {
                        maximum,
                        only_your_turn: limit.during
                            == ast::CardPlayInstructionUseLimitTurnDuring::Your,
                    }),
                    cost: None,
                },
                guard.as_deref().map(condition).transpose()?,
            ));
        }
        // CR 201.5, 108.2: "this card" or "this [face type]" (the account's
        // source nouns) names the card itself; a spell, token, emblem or
        // ability is not a graveyard card.
        if !(matches!(what.as_ref(), ast::ObjectRef::This(this)
            if !matches!(this.noun.as_str(), "spell" | "token" | "emblem" | "ability"))
            && crate::references::names_source(what))
        {
            return Err(gap("play-permission:graveyard-scope"));
        }
        return Ok(rule(
            FunctioningZone::Graveyard,
            StaticRule::PlayPermission {
                zone: kir::PlayZone::OwnGraveyard,
                affects: Scope::Source,
                action: kir::PlayAction::Cast,
                use_limit: None,
                cost,
            },
            guard.as_deref().map(condition).transpose()?,
        ));
    }
    if timing.is_none() || use_limit.is_some() {
        return Err(gap("play-permission:qualifier"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::CastAsThoughFlash {
            affects: scope(what, true)?,
            caster: player(who)?,
        },
        guard.as_deref().map(condition).transpose()?,
    ))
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
fn granted_graveyard_flashback(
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
            cost: Some(kir::PermissionCost {
                alternative: Some(kir::PermissionMana::OwnManaCost),
                terms: vec![],
                exile_on_leave: true,
            }),
        },
        x.condition.as_deref().map(condition).transpose()?,
    )))
}

fn spell_cost(x: &ast::StaticEffectCostModification) -> Result<StaticAbility, Failure> {
    let scope_data = match &*x.scope {
        ast::CostModificationScope::Cast(scope_data) => scope_data,
        ast::CostModificationScope::Activate(scope_data) => return activation_cost(x, scope_data),
        _ => return Err(gap("cost-modification:activation")),
    };
    if scope_data.from.is_some()
        || scope_data.not_from.is_some()
        || scope_data.occurrence.is_some()
        || x.minimum_total_mana.is_some()
        || x.maximum_reduction.is_some()
        || x.colored_only.is_some()
        || x.only_color.is_some()
    {
        return Err(gap("cost-modification:qualifier"));
    }
    let affects = scope(&scope_data.spells, true)?;
    let (change, multiplier) = match (x.bindings.as_deref(), x.multiplier.as_deref()) {
        (None, Some(ast::Amount::TargetCount(count))) => (
            cost_change(&x.change)?,
            Some(spell_targets(count, &affects)?),
        ),
        (bindings, multiplier) => bound_cost_change(&x.change, bindings, multiplier)?,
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
    Ok(rule(
        zone,
        StaticRule::SpellCost {
            affects,
            caster,
            change,
            multiplier,
            targets: None,
        },
        x.condition.as_deref().map(condition).transpose()?,
    ))
}

/// CR 601.2c, 601.2f, 602.2b: "if it targets [an object]": the spell or
/// ability whose total cost is being determined chose some object target
/// the filter matches. It reads the targets the announcement chose, so
/// only a reduction waits on them; a count, "up to" or a player rejects.
fn own_targets(clause: &ast::Condition) -> Option<Result<Scope, Failure>> {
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
                change: SpellCostChange::Reduce { mana, floor },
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
                ast::CostModificationScopeActivateKeyword::Equip => ActivationKeyword::Equip,
                ast::CostModificationScopeActivateKeyword::Cycling => ActivationKeyword::Cycling,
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
fn spell_targets(count: &ast::AmountTargetCount, affects: &Scope) -> Result<Amount, Failure> {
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
        (None, multiplier) => Ok((cost_change(change)?, multiplier.map(amount).transpose()?)),
        (Some([binding]), None) if change.symbols == ["X"] => {
            let mana = ManaCost {
                generic: 1.into(),
                colored: vec![],
            };
            let change = match change.direction {
                ast::CostModificationChangeDirection::Increase => {
                    SpellCostChange::Increase { mana }
                }
                ast::CostModificationChangeDirection::Reduce => {
                    SpellCostChange::Reduce { mana, floor: false }
                }
            };
            Ok((change, Some(cost_amount(&binding.value)?)))
        }
        _ => Err(gap("cost-modification:qualifier")),
    }
}

/// CR 601.2f: what a cost change counts, read as the cost is determined:
/// a static amount, or the greatest or total power or toughness among
/// battlefield permanents.
fn cost_amount(value: &ast::Amount) -> Result<Amount, Failure> {
    use ast::ObjectFilterImplicitComparisonAttribute as A;
    let stat = |attribute: &A| match attribute {
        A::Power => Ok(kir::Stat::Power),
        A::Toughness => Ok(kir::Stat::Toughness),
        A::ManaValue => Err(gap("cost-modification:amount:mana-value")),
    };
    match value {
        ast::Amount::AttributeExtremum(x)
            if x.extremum == ast::AmountAttributeExtremumExtremum::Maximum =>
        {
            // A static ability's own allocator: no enclosing binder.
            Ok(Amount::greatest_stat_of(
                0,
                counted_set(&x.among, None)?,
                stat(&x.attribute)?,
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
                stat: stat(&x.attribute)?,
            })
        }
        other => amount(other),
    }
}

fn cost_change(change: &ast::CostModificationChange) -> Result<SpellCostChange, Failure> {
    if change.symbols.is_empty() || change.symbols.iter().any(|s| s.contains(['{', '}'])) {
        return Err(gap("cost-modification:symbols"));
    }
    let text = change
        .symbols
        .iter()
        .map(|symbol| format!("{{{symbol}}}"))
        .collect::<String>();
    let mana = mana_cost(&text).map_err(|_| gap("cost-modification:symbols"))?;
    Ok(match change.direction {
        ast::CostModificationChangeDirection::Increase => SpellCostChange::Increase { mana },
        ast::CostModificationChangeDirection::Reduce => {
            SpellCostChange::Reduce { mana, floor: false }
        }
    })
}

fn graveyard_zone(zone: &ast::ZoneRef) -> Result<ZoneExpr, Failure> {
    if zone.zone != ast::Zone::Graveyard || zone.position.is_some() || zone.depth.is_some() {
        return Err(gap("conditional:zone"));
    }
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    match zone.owner.as_deref() {
        Some(Owner::Your) => Ok(ZoneExpr::Graveyard {
            of: PlayerExpr::static_controller(),
        }),
        None | Some(Owner::Any | Owner::EachPlayer | Owner::AllPlayers) => Ok(ZoneExpr::Graveyards),
        _ => Err(gap("conditional:graveyard-owner")),
    }
}

fn keyword(grant: &ast::GainedAbility) -> Result<KeywordAbility, Failure> {
    let ast::GainedAbility::Keyword(g) = grant else {
        return Err(gap(&format!("modifier:grant:{}", variant(grant))));
    };
    let ast::KeywordInstance {
        keyword,
        cost,
        cost_modifications,
        restriction,
        amount,
        bindings,
        variable_constraints,
        from,
        filter,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = &*g.keyword;
    if cost.is_some()
        || cost_modifications.is_some()
        || restriction.is_some()
        || amount.is_some()
        || bindings.is_some()
        || variable_constraints.is_some()
        || from.is_some()
        || (filter.is_some() && keyword != "landwalk")
        || materials.is_some()
        || companion.is_some()
        || paired_with.is_some()
        || enchant_player.is_some()
        || prototype.is_some()
        || additional_costs.is_some()
        || gift.is_some()
    {
        return Err(gap("modifier:parameterized-keyword"));
    }
    if keyword == "landwalk" {
        return filter
            .as_deref()
            .and_then(crate::compose::keywords::basic_landwalk)
            .ok_or_else(|| gap("modifier:landwalk:quality"));
    }
    KeywordAbility::deserialize(
        serde::de::value::StrDeserializer::<serde::de::value::Error>::new(keyword),
    )
    .map_err(|_| gap(&format!("keyword:{keyword}")))
}

/// CR 702.16a, 702.16g: a granted protection from named colors, or from
/// each color, is one independent protection keyword per color, read by
/// the protection runtime as a printed one is. Any other quality keeps a
/// located `modifier:protection:<quality>`. `Ok(None)` is protection from
/// the colors of each recipient itself ("from its own colors"): the
/// account resolves that object to the effect's own member, and
/// [`own_color_protection`] lowers it per color. Every other grant is
/// [`keyword`]'s.
fn granted_keywords(
    grant: &ast::GainedAbility,
    what: &ast::ObjectRef,
) -> Result<Option<Change>, Failure> {
    let one = |k| Change::AddKeywords { keywords: vec![k] };
    let ast::GainedAbility::Keyword(g) = grant else {
        return keyword(grant).map(|k| Some(one(k)));
    };
    let ast::GainedAbilityKeyword {
        keyword: k,
        protection_attachment_exception,
        cost_definition,
    } = &**g;
    // CR 702.16c-d: "This effect doesn't remove <this Aura>" exempts an
    // attachment from the protection's SBA, which the printed keyword's
    // runtime has no exception for; a defined cost is a cost no keyword
    // here reads.
    if protection_attachment_exception.is_some() {
        return Err(gap("modifier:protection:attachment-exception"));
    }
    if cost_definition.is_some() {
        return Err(gap("modifier:grant:cost-definition"));
    }
    let k = &**k;
    let (true, Some(from)) = (k.keyword == "protection", k.from.as_deref()) else {
        return keyword(grant).map(|k| Some(one(k)));
    };
    let mut bare = k.clone();
    bare.from = None;
    if !bare_keyword(&bare, "protection") {
        return Err(gap("modifier:parameterized-keyword"));
    }
    use ast::ProtectionScope as P;
    match from {
        [P::ColorsOf(of)] => {
            let Some(crate::references::Resolved {
                entry: crate::resolution::RefEntry::Ref(entry),
            }) = crate::references::object(&of.what)
            else {
                return Err(gap("modifier:protection:colors-of"));
            };
            match &*entry.r#ref {
                crate::resolution::ResolvedRef::BoundVar(bound)
                    if crate::references::path(what).as_deref() == Some(bound.id.as_str()) =>
                {
                    Ok(None)
                }
                _ => Err(gap("modifier:protection:colors-of")),
            }
        }
        scopes => crate::compose::keywords::fixed_color_grant(scopes)
            .map(|colors| {
                Some(Change::ColorProtection {
                    colors: kir::ColorsValue::Listed { colors },
                })
            })
            .map_err(|reason| gap(&format!("modifier:protection:{reason}"))),
    }
}

/// CR 702.16a, 105.2, 613.1e-f: "each creature has protection from its own
/// colors". A recipient's colors are settled in layer 5, before this
/// layer-6 grant, so the effect is one grant per color over the recipients
/// of that color: a colorless one gets none, a multicolored one each of its
/// colors. The grant must be the effect's only change.
fn own_color_protection(
    affects: Scope,
    changes: Vec<Change>,
    rules: Vec<StaticAbility>,
    every_type: Vec<StaticAbility>,
    condition: Option<Cond>,
    reads_member: bool,
) -> Result<Vec<StaticAbility>, Failure> {
    let Scope::Matching {
        filter,
        member: None,
        zone: kir::ZoneExpr::Battlefield,
    } = affects
    else {
        return Err(gap("modifier:protection:colors-of:scope"));
    };
    if !changes.is_empty() || !rules.is_empty() || !every_type.is_empty() || reads_member {
        return Err(gap("modifier:protection:colors-of:mixed"));
    }
    [Color::W, Color::U, Color::B, Color::R, Color::G]
        .into_iter()
        .map(|color| {
            let mut filter = filter.clone();
            filter.0.push(kir::Atom::Color { color });
            Ok(ability(
                FunctioningZone::Battlefield,
                StaticEffect::Continuous {
                    affects: Scope::Matching {
                        filter,
                        member: None,
                        zone: kir::ZoneExpr::Battlefield,
                    },
                    changes: vec![Change::ColorProtection {
                        colors: kir::ColorsValue::Listed {
                            colors: vec![color],
                        },
                    }],
                    condition: condition.clone(),
                },
            ))
        })
        .collect()
}

/// "[Spells] [caster] cast": the spell filter and its cast clause of a
/// static that modifies spells as they are cast.
fn cast_spells(what: &ast::ObjectRef) -> Option<(&ast::ObjectFilter, &ast::ObjectFilterCast)> {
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
fn spell_ability_grant(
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
    Ok(granted_cast_triggers(&m.abilities, permanent, site.block)?
        .into_iter()
        .map(|ability| {
            rule(
                FunctioningZone::Battlefield,
                StaticRule::SpellAbility(SpellAbilityGrant {
                    caster: caster.clone(),
                    spells: spells.clone(),
                    from,
                    nth: None,
                    ability,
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
fn cast_spell_abilities(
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
    Ok(granted_cast_triggers(&x.abilities, true, site.block)?
        .into_iter()
        .map(|ability| {
            rule(
                FunctioningZone::Battlefield,
                StaticRule::SpellAbility(SpellAbilityGrant {
                    caster: caster.clone(),
                    spells: Pred::default(),
                    from,
                    nth: Some(nth),
                    ability,
                }),
                None,
            )
        })
        .collect())
}

/// CR 702.40a, 702.85a: each gained ability as its keyword's own cast
/// trigger. Storm needs a filter no permanent spell matches, as a printed
/// storm does; any other gained ability rejects by name.
pub(crate) fn granted_cast_triggers(
    abilities: &[ast::GainedAbility],
    permanent: bool,
    block: u32,
) -> Result<Vec<mtg_contracts::TriggeredAbility>, Failure> {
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
            crate::compose::keywords::cast_keyword_trigger(name, permanent, block).ok_or_else(
                || match name {
                    "storm" => gap("grant:storm:permanent_spell"),
                    _ => gap(&format!("grant:keyword:{name}")),
                },
            )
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

fn modify(
    x: &ast::StaticEffectModify,
    site: &StaticSite<'_>,
) -> Result<Vec<StaticAbility>, Failure> {
    if x.condition_scope.is_some() || x.duration.is_some() || x.modifiers.is_empty() {
        return Err(gap("modifier:qualifier"));
    }
    // CR 611.3a, 613.4c: "where X is [a number]" is read again whenever the
    // static's changes are applied. One binding, read by a +X/+X bonus.
    let bound = match x.bindings.as_deref() {
        None => None,
        Some([binding]) => {
            let ast::LitX::X = binding.variable;
            Some(amount(&binding.value)?)
        }
        Some(_) => return Err(gap("modifier:bindings")),
    };
    let mut bound_read = false;
    if let Some(rule) = granted_graveyard_flashback(x)? {
        return Ok(vec![rule]);
    }
    if let Some((filter, cast)) = cast_spells(&x.what) {
        return spell_ability_grant(x, filter, cast, site);
    }
    if let Some(parts) = class_alternatives(&x.what) {
        let mut out = Vec::new();
        for what in parts {
            let part = ast::StaticEffectModify {
                what: Box::new(what),
                ..x.clone()
            };
            out.extend(modify(&part, site)?);
        }
        // An object of two classes (a card spell) gets each part's changes;
        // only additions leave it as one static would (CR 613.1d-e).
        let additive = |change: &Change| {
            matches!(
                change,
                Change::AddTypes { .. }
                    | Change::AllCreatureTypes
                    | Change::Colors {
                        op: kir::ChangeOp::Add,
                        ..
                    }
                    | Change::Subtypes {
                        op: kir::ChangeOp::Add,
                        ..
                    }
            )
        };
        if !out.iter().all(|s| match &s.effect {
            StaticEffect::Continuous { changes, .. } => changes.iter().all(additive),
            _ => false,
        }) {
            return Err(gap("scope:class-alternatives"));
        }
        return Ok(out);
    }
    let condition = x.condition.as_deref().map(condition).transpose()?;
    let mut affects = match zoned_scope(&x.what)? {
        Some(zoned) => zoned,
        None => scope(&x.what, false)?,
    };
    // CR 611.3a, 613.1: the variable bound to each object the effect applies
    // to while its changes are read; it is the static's only binder.
    let vars = crate::compose::vars::VarIds::default();
    let member = vars.bind();
    let mut reads_member = false;
    let mut own_colors = false;
    let mut changes = Vec::new();
    let mut rules = Vec::new();
    let mut every_type = Vec::new();
    // A modifier's value or condition may refer to each recipient rather
    // than the source. Those forms need their own binding and admission.
    macro_rules! plain {
        ($m:ident) => {
            if $m.for_each.is_some()
                || $m.multiplier.is_some()
                || $m.value_scope.is_some()
                || $m.condition.is_some()
                || $m.condition_scope.is_some()
            {
                return Err(gap("modifier:qualified"));
            }
        };
    }
    use ast::StaticModifier as M;
    for modifier in &x.modifiers {
        let change = match modifier {
            M::Pt(m) => match &m.for_each {
                None if let Some(multiplier) = m.multiplier.as_deref()
                    && m.condition.is_none()
                    && m.condition_scope.is_none() =>
                {
                    let count = match multiplier {
                        ast::Amount::CounterCount(count)
                            if let ast::AmountCounterCountOn::ObjectRef(on) = &*count.on
                                && refers_to_member(on, &x.what)? =>
                        {
                            if m.value_scope.is_none() {
                                return Err(gap("modifier:member-scope"));
                            }
                            reads_member = true;
                            crate::operands::lower_counter_amount(count, |_| {
                                Ok(Ref::BoundVar { id: member.id() })
                            })
                            .map_err(|_| gap("modifier:member-counter"))?
                        }
                        ast::Amount::OpponentCount(count)
                            if matches!(*count.who, ast::PlayerRef::You(_)) =>
                        {
                            Amount::CountPlayers {
                                players: PlayerExpr::opponents_of(PlayerExpr::static_controller()),
                            }
                        }
                        other => amount(other)?,
                    };
                    Change::PowerToughness {
                        power: scaled(&m.power, count.clone())?,
                        toughness: scaled(&m.toughness, count)?,
                    }
                }
                Some(each)
                    if m.multiplier.is_none()
                        && m.value_scope.is_none()
                        && m.condition.is_none()
                        && m.condition_scope.is_none() =>
                {
                    let set = count_set(each).map_err(|e| {
                        gap(&format!(
                            "modifier:for-each:{}",
                            e.reason.strip_prefix("static:cda-pt:").unwrap_or(&e.reason)
                        ))
                    })?;
                    Change::PowerToughness {
                        power: counted(&m.power, &set)?,
                        toughness: counted(&m.toughness, &set)?,
                    }
                }
                _ => {
                    plain!(m);
                    let mut stat = |n: &ast::SignedAmount| match (&bound, &*n.amount, &*n.sign) {
                        (Some(bound), ast::Amount::X(_), ast::SignedAmountSign::N1) => {
                            bound_read = true;
                            Ok(bound.clone())
                        }
                        (Some(_), ast::Amount::X(_), _) => Err(gap("modifier:bound-penalty")),
                        _ => signed(n),
                    };
                    Change::PowerToughness {
                        power: stat(&m.power)?,
                        toughness: stat(&m.toughness)?,
                    }
                }
            },
            M::BasePt(m) => {
                if m.for_each.is_some()
                    || m.multiplier.is_some()
                    || m.condition.is_some()
                    || m.condition_scope.is_some()
                {
                    return Err(gap("modifier:qualified"));
                }
                let (Some(power), Some(toughness)) = (&m.power, &m.toughness) else {
                    return Err(gap("modifier:partial-base-pt"));
                };
                // "each equal to its mana value": the grammar's value scope
                // and the account's member answer must agree.
                let each = m.value_scope.is_some();
                let mut base = |n: &ast::Amount| match member_read(n, &x.what, member.id())? {
                    Some(read) if each => {
                        reads_member = true;
                        Ok(read)
                    }
                    Some(_) => Err(gap("modifier:member-scope")),
                    None => Ok(Amount::fixed(fixed_value(n)?)),
                };
                let change = Change::SetPowerToughness {
                    power: Some(base(power)?),
                    toughness: Some(base(toughness)?),
                };
                if each && !reads_member {
                    return Err(gap("modifier:qualified"));
                }
                change
            }
            M::Abilities(m) => {
                plain!(m);
                // CR 113.10, 613.1f: one layer-6 effect may add keywords and
                // quoted abilities; each kind is its own change.
                let (mut keywords, mut quoted, mut protection) =
                    (Vec::new(), Vec::new(), Vec::new());
                for grant in &m.abilities {
                    match grant {
                        ast::GainedAbility::Quoted(ability) => {
                            quoted.push(match (site.quoted)(&ability.ability)? {
                                QuotedAbility::Mana(ability) => GrantedAbility::Mana(ability),
                                QuotedAbility::Activated(ability) => {
                                    GrantedAbility::Activated(ability)
                                }
                                QuotedAbility::Triggered(ability) => {
                                    GrantedAbility::Triggered(ability)
                                }
                                QuotedAbility::Static(_) => {
                                    return Err(gap("modifier:grant:quoted:static"));
                                }
                            });
                        }
                        other => {
                            if let Some(ability) = (site.keyword)(other, &affects)? {
                                quoted.push(ability);
                                continue;
                            }
                            match granted_keywords(other, &x.what)? {
                                Some(Change::AddKeywords { keywords: granted }) => {
                                    keywords.extend(granted)
                                }
                                Some(Change::ColorProtection {
                                    colors: kir::ColorsValue::Listed { colors },
                                }) => protection.extend(colors),
                                Some(_) => return Err(gap("modifier:grant")),
                                None => own_colors = true,
                            }
                        }
                    }
                }
                // One change per quoted ability: each is a grant of its own.
                changes.extend(
                    quoted
                        .into_iter()
                        .map(|ability| Change::GrantAbility { ability }),
                );
                if !protection.is_empty() {
                    changes.push(Change::ColorProtection {
                        colors: kir::ColorsValue::Listed { colors: protection },
                    });
                }
                if keywords.is_empty() {
                    continue;
                }
                Change::AddKeywords { keywords }
            }
            M::Colors(m) => {
                plain!(m);
                let colors = match &*m.colors {
                    ast::StaticModifierColorsColors::Array(colors) => kir::ColorsValue::Listed {
                        colors: colors.iter().map(color).collect(),
                    },
                    // CR 607.2d: "the chosen color" is the source's linked
                    // entry choice; the checker requires that choice.
                    ast::StaticModifierColorsColors::Choice(choice)
                        if choice.which == ast::ObjectFilterChosenColorWhich::Chosen =>
                    {
                        kir::ColorsValue::SourceChosen {}
                    }
                    ast::StaticModifierColorsColors::Choice(_) => {
                        return Err(gap("modifier:chosen-color:which"));
                    }
                };
                Change::Colors {
                    op: super::verbs::change_op(m.operation),
                    colors,
                }
            }
            M::Types(m) if every_creature_type(&m.change) => {
                plain!(m);
                // CR 205.3d: the change matters only while the recipient is
                // a creature, so it needs no type filter; it is its own
                // layer-4 effect beside the printed sentence's other changes.
                let affects = match &affects {
                    Scope::Source => Scope::Source,
                    _ if affects.attachment()
                        == Some(&[kir::Atom::Type {
                            kind: CardKind::Creature,
                        }]) =>
                    {
                        Scope::attached(Pred(vec![]))
                    }
                    _ if affects.is_set() => affects.clone(),
                    _ => return Err(gap("modifier:all-creature-types:scope")),
                };
                if condition.is_some() {
                    return Err(gap("modifier:all-creature-types:condition"));
                }
                every_type.push(ability(
                    FunctioningZone::Battlefield,
                    StaticEffect::Continuous {
                        affects,
                        changes: vec![Change::AllCreatureTypes],
                        condition: None,
                    },
                ));
                continue;
            }
            M::Types(m) => {
                plain!(m);
                changes.extend(type_changes::Site::Static.lower(&m.change)?);
                continue;
            }
            M::LoseAbilities(m) => {
                plain!(m);
                use ast::AbilityRemoval as R;
                match &*m.removal {
                    R::All(_) => Change::RemoveAllAbilities {
                        except_own_grants: false,
                    },
                    // "loses all other abilities": the grants of this effect stay.
                    R::AllOther(_) => Change::RemoveAllAbilities {
                        except_own_grants: true,
                    },
                    R::Listed(listed) => Change::RemoveKeywords {
                        keywords: listed
                            .abilities
                            .iter()
                            .map(keyword)
                            .collect::<Result<_, _>>()?,
                    },
                    R::ThisAbility(_) => return Err(gap("modifier:lose-abilities:this-ability")),
                    R::Choice(_) => return Err(gap("modifier:lose-abilities:choice")),
                }
            }
            M::CantHaveAbilities(m) => {
                plain!(m);
                Change::ForbidKeywords {
                    keywords: m
                        .abilities
                        .iter()
                        .map(|k| {
                            if !bare_keyword(k, &k.keyword) {
                                return Err(gap("modifier:parameterized-keyword"));
                            }
                            KeywordAbility::deserialize(serde::de::value::StrDeserializer::<
                                serde::de::value::Error,
                            >::new(
                                &k.keyword
                            ))
                            .map_err(|_| gap(&format!("keyword:{}", k.keyword)))
                        })
                        .collect::<Result<_, _>>()?,
                }
            }
            M::Cant(m) => {
                plain!(m);
                rules.push(rule(
                    FunctioningZone::Battlefield,
                    StaticRule::Combat {
                        affects: affects.clone(),
                        requirement: prohibition(&m.action)?,
                    },
                    condition.clone(),
                ));
                continue;
            }
            M::Goaded(m) => {
                plain!(m);
                rules.push(rule(
                    FunctioningZone::Battlefield,
                    StaticRule::Combat {
                        affects: affects.clone(),
                        requirement: CombatRequirement::Designated(kir::ObjectDesignation::Goaded),
                    },
                    condition.clone(),
                ));
                continue;
            }
            M::CombatRule(m) => {
                plain!(m);
                let mut ability = combat_rule(&x.what, &m.rule)?;
                if let StaticEffect::Rule {
                    condition: guard, ..
                } = &mut ability.effect
                {
                    *guard = and(guard.take(), condition.clone());
                }
                rules.push(ability);
                continue;
            }
            other => return Err(gap(&format!("modifier:{}", variant(other)))),
        };
        changes.push(change);
    }
    if bound.is_some() && !bound_read {
        return Err(gap("modifier:bindings"));
    }
    if !rules.is_empty() && changes.iter().any(|c| c.layer() <= kir::Layer::Color) {
        return Err(gap("modifier:mixed-selection-layer"));
    }
    if own_colors {
        return own_color_protection(affects, changes, rules, every_type, condition, reads_member);
    }
    if reads_member {
        // Only the effect's own changes read the member, so only its
        // `affects` binds it.
        let Scope::Matching { member: bound, .. } = &mut affects else {
            return Err(gap("modifier:member-scope"));
        };
        *bound = Some(member.id());
    }
    drop(member);
    if !changes.is_empty() {
        rules.insert(
            0,
            ability(
                FunctioningZone::Battlefield,
                StaticEffect::Continuous {
                    affects,
                    changes,
                    condition,
                },
            ),
        );
    }
    rules.extend(every_type);
    Ok(rules)
}

/// CR 609.4, 702.3b: "can attack as though it didn't have defender".
pub(crate) fn lacks_defender_to_attack(x: &ast::CombatRuleAsThough) -> bool {
    x.action == ast::CombatRuleAsThoughAction::Attack
        && matches!(&*x.pretense, ast::CombatPretense::Keyword(p)
            if p.pretend == ast::CombatPretenseKeywordPretend::LacksKeyword
                && p.of == ast::CombatPretenseKeywordOf::AffectedCreature
                && bare_keyword(&p.keyword, "defender"))
}

/// The keyword alone, with no cost, amount, filter or other parameter.
fn bare_keyword(k: &ast::KeywordInstance, name: &str) -> bool {
    let ast::KeywordInstance {
        keyword,
        cost,
        cost_modifications,
        restriction,
        amount,
        bindings,
        variable_constraints,
        from,
        filter,
        materials,
        companion,
        paired_with,
        enchant_player,
        prototype,
        additional_costs,
        gift,
    } = k;
    keyword == name
        && cost.is_none()
        && cost_modifications.is_none()
        && restriction.is_none()
        && amount.is_none()
        && bindings.is_none()
        && variable_constraints.is_none()
        && from.is_none()
        && filter.is_none()
        && materials.is_none()
        && companion.is_none()
        && paired_with.is_none()
        && enchant_player.is_none()
        && prototype.is_none()
        && additional_costs.is_none()
        && gift.is_none()
}

/// CR 609.7a: the source of damage a static damage rule names: the static's
/// own permanent, the permanent it is attached to, or every matching source,
/// read from its damage-time facts. "Source" is no characteristic.
fn damage_source_scope(what: &ast::ObjectRef) -> Result<Scope, Failure> {
    use ast::ObjectRef as R;
    match what {
        R::This(x) if x.noun != "spell" && crate::references::names_source(what) => {
            Ok(Scope::Source)
        }
        R::SelfObject(_) if !crate::references::in_quoted() => Ok(Scope::Source),
        R::Variant29(_) => scope(what, false),
        R::Filter(x)
            if one(&x.count)
                && x.up_to.is_none()
                && x.group_constraints.is_none()
                && x.random.is_none() =>
        {
            damage_source_filter(&x.filter)
        }
        R::Each(x) => damage_source_filter(&x.filter),
        R::All(x) => damage_source_filter(&x.filter),
        other => Err(gap(&format!("damage:source:{}", variant(other)))),
    }
}

fn damage_source_filter(filter: &ast::ObjectFilter) -> Result<Scope, Failure> {
    let mut filter = filter.clone();
    if filter.cls == Some(ast::ObjectFilterCls::Source) {
        filter.cls = None;
    }
    let filter = lower_declaration_filter(&filter)
        .map_err(|e| gap(&format!("damage:source:{}", e.reason)))?;
    if !kir::damage_source_pred_valid(&filter) {
        return Err(gap("damage:source:filter"));
    }
    Ok(Scope::matching(filter))
}

/// CR 120.1: the players and permanents a static damage rule names.
fn damage_recipients(
    to: &[ast::AmountCounterCountOn],
    prove_types: bool,
) -> Result<kir::DamageRecipients, Failure> {
    let mut out = kir::DamageRecipients {
        players: None,
        permanents: None,
    };
    for item in to {
        match item {
            ast::AmountCounterCountOn::PlayerRef(who) if out.players.is_none() => {
                out.players = Some(match &**who {
                    ast::PlayerRef::You(_) => PlayerExpr::static_controller(),
                    ast::PlayerRef::AnOpponent(_) | ast::PlayerRef::EachOpponent(_) => {
                        PlayerExpr::opponents_of(PlayerExpr::static_controller())
                    }
                    ast::PlayerRef::APlayer(_) | ast::PlayerRef::EachPlayer(_) => {
                        PlayerExpr::EachPlayer
                    }
                    other => return Err(gap(&format!("damage:recipient:{}", variant(other)))),
                });
            }
            ast::AmountCounterCountOn::ObjectRef(what) if out.permanents.is_none() => {
                out.permanents = Some(match &**what {
                    ast::ObjectRef::Filter(x)
                        if one(&x.count)
                            && x.up_to.is_none()
                            && x.group_constraints.is_none()
                            && x.random.is_none() =>
                    {
                        recipient_filter(&x.filter, prove_types)?
                    }
                    ast::ObjectRef::Each(x) => recipient_filter(&x.filter, prove_types)?,
                    ast::ObjectRef::All(x) => recipient_filter(&x.filter, prove_types)?,
                    other => scope(other, false)?,
                });
            }
            _ => return Err(gap("damage:recipient:repeated")),
        }
    }
    Ok(out)
}

fn damage_recipient_battle() -> Failure {
    unsupported("static.replacement", "replacement:damage_recipient:battle")
}

fn recipient_filter(filter: &ast::ObjectFilter, prove_types: bool) -> Result<Scope, Failure> {
    let lowered = lower_declaration_filter(filter);
    if prove_types {
        if let Ok(pred) = &lowered {
            if !kir::damage_recipient_types_proved(pred) {
                return Err(damage_recipient_battle());
            }
        } else if let Err(err) = &lowered {
            if err.reason.ends_with("type:battle") {
                return Err(damage_recipient_battle());
            }
            // Test the range without the unsupported exclusion. Only the
            // original filter can be used to match a damage recipient.
            if filter.other.is_some() && filter.cls == Some(ast::ObjectFilterCls::Permanent) {
                let mut range = filter.clone();
                range.other = None;
                if lower_declaration_filter(&range)
                    .is_ok_and(|pred| !kir::damage_recipient_types_proved(&pred))
                {
                    return Err(damage_recipient_battle());
                }
            }
        }
    }
    Ok(Scope::matching(lowered.map_err(|e| {
        gap(&format!("damage:recipient:{}", e.reason))
    })?))
}

fn damage_event(
    kind: ast::ReplacementEventDamageKind,
    by: Option<&ast::ObjectRef>,
    to: Option<&[ast::AmountCounterCountOn]>,
    involving: Option<&ast::ObjectRef>,
    prove_types: bool,
) -> Result<kir::DamageEvent, Failure> {
    Ok(kir::DamageEvent {
        kind: super::verbs::damage_kind(kind),
        by: by.map(damage_source_scope).transpose()?,
        to: to
            .map(|to| damage_recipients(to, prove_types))
            .transpose()?,
        involving: involving.map(damage_source_scope).transpose()?,
    })
}

/// CR 614.9, 616.1: a mandatory whole-event redirect to the named
/// permanent. The printed account supplies its source or attached host.
fn static_redirect(r: &ast::DamageRedirection) -> Result<StaticAbility, Failure> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};
    use ast::DamagePreventionEventScopeSources::Simultaneous;
    if r.optional.is_some()
        || r.event_scope.sources != Simultaneous
        || r.event_scope.recipients != Simultaneous
        || !matches!(r.shield.as_ref(), ast::DamageRedirectionShield::Events(events)
            if events.occurrence == ast::EffectCreateDelayedTriggerOccurrence::Each)
    {
        return Err(gap("redirect-damage:whole-event"));
    }
    let by = match r.by.as_deref() {
        None => None,
        Some(ast::DamagePreventionBy::ObjectRef(what)) => Some(&**what),
        Some(_) => return Err(gap("redirect-damage:source-choice")),
    };
    let ast::AmountCounterCountOn::ObjectRef(destination) = r.redirect_to.as_ref() else {
        return Err(gap("redirect-damage:destination"));
    };
    let to = if crate::references::names_source(destination) {
        kir::Ref::Source
    } else if crate::references::object(destination).is_some_and(|resolved| {
        matches!(resolved.entry, RefEntry::Ref(entry)
            if entry.scope.is_none() && matches!(*entry.r#ref, ResolvedRef::AttachedTo(_)))
    }) && scope(destination, false)?.attachment().is_some()
    {
        kir::Ref::AttachedTo
    } else {
        return Err(gap("redirect-damage:destination"));
    };
    let recipients = r.to.as_deref().ok_or_else(damage_recipient_battle)?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::RedirectDamage {
            event: damage_event(r.kind, by, Some(recipients), None, true)?,
            to,
        },
        None,
    ))
}

/// CR 615.1, 615.10: "Prevent all [combat] damage that would be dealt
/// [to/by/to and by X]", "prevent N of that damage" and "prevent half that
/// damage". Conditions, incoming amounts, riders and source choices reject.
fn static_prevention(p: &ast::DamagePrevention) -> Result<StaticAbility, Failure> {
    if p.incoming_amount.is_some()
        || p.condition.is_some()
        || p.optional.is_some()
        || p.bindings.is_some()
        || p.after.is_some()
    {
        return Err(gap("prevent-damage:qualifier"));
    }
    use ast::DamagePreventionEventScopeSources::Each;
    let ast::DamagePreventionShield::Events(events) = &*p.shield else {
        return Err(gap("prevent-damage:shield"));
    };
    if events.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each {
        return Err(gap("prevent-damage:occurrence"));
    }
    // CR 615.10: an amount applies separately to each damage event.
    let separate = p.event_scope.sources == Each && p.event_scope.recipients == Each;
    let prevent = match &*events.prevent {
        ast::PreventionQuantity::All(_) => kir::PreventionAmount::All,
        ast::PreventionQuantity::Amount(x)
            if separate && x.prevent == ast::PreventionQuantityAmountPrevent::UpTo =>
        {
            kir::PreventionAmount::UpTo {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        ast::PreventionQuantity::Half(x) if separate => kir::PreventionAmount::Half {
            round_up: x.round == ast::EffectTurnFaceFace::Up,
        },
        _ => return Err(gap("prevent-damage:amount")),
    };
    let by = match p.by.as_deref() {
        None => None,
        Some(ast::DamagePreventionBy::ObjectRef(what)) => Some(&**what),
        Some(_) => return Err(gap("prevent-damage:source-choice")),
    };
    let event = damage_event(
        p.kind,
        by,
        p.to.as_deref(),
        p.involving.as_deref(),
        prevent == kir::PreventionAmount::All,
    )?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::PreventDamage { event, prevent },
        None,
    ))
}

/// CR 400.6, 614.1a: a static changes the destination of the exact object
/// whose proposed move it describes. Consume the account's binding locally.
fn move_replacement(
    replacement: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventMoveZone,
) -> Result<StaticAbility, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef};
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    let reject = |reason| unsupported("static.replacement", format!("replacement:move:{reason}"));
    let ast::ReplacementEventMoveZone {
        what,
        from,
        to,
        not_controlled_by_before: None,
        resolving: None,
    } = event
    else {
        return Err(reject("event_qualifier"));
    };
    if !matches!(to.as_deref(), Some(ast::ZoneRef {
        zone: ast::Zone::Graveyard,
        position: None,
        depth: None,
        owner: Some(owner),
    }) if **owner == ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Any)
        || replacement.condition.is_some()
        || replacement.optional.is_some()
        || replacement.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
    {
        return Err(reject("event_qualifier"));
    }
    let ast::ReplacementInstructionReplace::Effects(result) = replacement.replace.as_ref() else {
        return Err(reject("result"));
    };
    let [
        ast::Sentence {
            steps,
            condition: None,
            condition_kind: None,
            condition_position: None,
            otherwise: None,
            bindings: None,
            after_conditional: None,
        },
    ] = result.effects.as_slice()
    else {
        return Err(reject("result"));
    };
    let [ast::Effect::Exile(exile)] = steps.as_slice() else {
        return Err(reject("result"));
    };
    let ast::EffectExile {
        what: affected,
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        from: None,
        who: None,
        face_down: None,
        counters: None,
        pile: None,
    } = exile.as_ref()
    else {
        return Err(reject("result"));
    };
    let Some(crate::references::Resolved {
        entry: RefEntry::Ref(row),
    }) = crate::references::object(affected)
    else {
        return Err(reject("affected"));
    };
    let (zone, affects, origin) = match (row.r#ref.as_ref(), what.as_ref()) {
        (ResolvedRef::Source(_), _)
            if crate::references::names_source(what)
                && from.as_deref() == Some(&From::Anywhere) =>
        {
            // CR 113.6, 702.146b: the affected face's own rule applies
            // whenever it would move to a graveyard.
            (FunctioningZone::Any, Scope::Source, None)
        }
        (ResolvedRef::BoundVar(bound), ast::ObjectRef::Filter(selection))
            if crate::references::path(what).as_deref() == Some(bound.id.as_str())
                && one(&selection.count)
                && selection.up_to.is_none()
                && selection.group_constraints.is_none()
                && selection.random.is_none() =>
        {
            let battlefield = match from.as_deref() {
                Some(From::Anywhere) => false,
                Some(From::ZoneRef(zone))
                    if zone.zone == ast::Zone::Battlefield
                        && zone.position.is_none()
                        && zone.depth.is_none()
                        && zone.owner.is_none() =>
                {
                    true
                }
                None if selection.filter.cls == Some(ast::ObjectFilterCls::Permanent) => true,
                _ => return Err(reject("origin")),
            };
            let filter =
                move_subject(&selection.filter, battlefield).ok_or_else(|| reject("subject"))?;
            (
                FunctioningZone::Battlefield,
                Scope::matching(filter),
                battlefield.then_some(ZoneExpr::Battlefield),
            )
        }
        _ => return Err(reject("affected")),
    };
    Ok(rule(
        zone,
        StaticRule::Replacement {
            effect: kir::ReplacementRule::Move {
                affects,
                from: origin,
                to: ZoneExpr::Graveyards,
                instead: kir::Destination::Exile { counters: vec![] },
                cause: None,
            },
        },
        None,
    ))
}

/// The domain is physical cards and tokens. An explicit battlefield origin
/// further restricts it to permanents (CR 108.2, 110.1, 111.1, 707.10).
pub(crate) fn move_subject(filter: &ast::ObjectFilter, battlefield: bool) -> Option<Pred> {
    use ast::ObjectFilterCls as Class;
    if present_fields(filter)
        .into_iter()
        .any(|field| !matches!(field, "cls" | "types" | "all_of" | "any_of"))
    {
        return None;
    }
    let mut atoms = match filter.cls {
        Some(Class::Card) => vec![Atom::NotToken],
        Some(Class::Token) => vec![Atom::Token],
        Some(Class::Permanent) if battlefield => vec![],
        None => vec![],
        _ => return None,
    };
    if let Some(types) = &filter.types {
        if types.is_empty() {
            return None;
        }
        for kind in types {
            atoms.push(Atom::Type {
                kind: card_kind(kind, "replacement subject").ok()?,
            });
        }
    }
    if let Some(children) = &filter.all_of {
        if children.is_empty() {
            return None;
        }
        for child in children {
            atoms.extend(move_subject(child, battlefield)?.0);
        }
    }
    if let Some(children) = &filter.any_of {
        if children.is_empty() {
            return None;
        }
        let alternatives = children
            .iter()
            .map(|child| move_subject(child, battlefield))
            .collect::<Option<_>>()?;
        atoms.push(Atom::AnyOf { alternatives });
    }
    Some(Pred(atoms))
}

/// CR 614.1a, 120.8: "If [a source] would deal damage to [recipients], it
/// deals double/triple/that much plus N damage instead."
fn damage_replacement(r: &ast::ReplacementInstruction) -> Result<StaticAbility, Failure> {
    let ast::ReplacementEvent::Damage(event) = &*r.event else {
        return Err(gap("replacement"));
    };
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
        || event.quantity.is_some()
    {
        return Err(gap("replacement:damage:qualifier"));
    }
    let ast::ReplacementInstructionReplace::ModifyQuantity(modify) = &*r.replace else {
        return Err(gap("replacement:damage:replace"));
    };
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let change = match &*modify.change {
        M::Multiply(x) if x.factor >= 2 => kir::DamageModification::Multiply {
            factor: Quantity::from(x.factor),
        },
        M::Amount(x)
            if x.operation
                == ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation::Add =>
        {
            kir::DamageModification::Add {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        _ => return Err(gap("replacement:damage:change")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::ModifyDamage {
            event: damage_event(
                event.kind,
                event.source.as_deref(),
                event.to.as_deref(),
                None,
                false,
            )?,
            change,
        },
        None,
    ))
}

/// CR 119.10, 121.6, 614.1a, 614.16: one source's gain, an individual
/// draw, or one nonzero group of counters or tokens.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn quantity_replacement(r: &ast::ReplacementInstruction) -> Result<StaticAbility, Failure> {
    use ast::ReplacementEvent as E;
    use ast::ReplacementEventCreateTokenCause as Cause;
    use ast::ReplacementInstructionReplaceModifyQuantityChangeAmountOperation as Op;
    let verb = match &*r.event {
        E::CreateToken(_) => "create-token",
        E::PutCounters(_) => "put-counters",
        E::Variant4(e) if e.event == ast::ReplacementEventVariant4Event::GainLife => "gain-life",
        E::Draw(_) => "draw",
        _ => return Err(gap("replacement")),
    };
    let reject = |what: &str| gap(&format!("replacement:{verb}:{what}"));
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
    {
        return Err(reject("qualifier"));
    }
    let origin = |quantity: &ast::Comparison, cause| {
        if quantity.op != ast::ComparisonOp::Ge || !one(&quantity.value) {
            return Err(reject("quantity"));
        }
        Ok(match cause {
            Cause::Effect => kir::ReplacementOrigin::Effect,
            Cause::Any => kir::ReplacementOrigin::Any,
        })
    };
    let ast::ReplacementInstructionReplace::ModifyQuantity(modify) = &*r.replace else {
        return Err(reject("replace"));
    };
    use ast::ReplacementInstructionReplaceModifyQuantityChange as M;
    let change = match (&*r.event, &*modify.change) {
        // "Draw two instead" replaces exactly one draw. Multiplication
        // here applies to that singleton, never the instruction count.
        (E::Draw(_), M::Amount(x))
            if x.operation == Op::Set
                && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 2) =>
        {
            mtg_contracts::QuantityModification::Multiply { factor: 2.into() }
        }
        (E::Variant4(_), M::Amount(x))
            if x.operation == Op::Set
                && matches!(&*x.amount, ast::Amount::Fixed(n) if n.value == 0) =>
        {
            mtg_contracts::QuantityModification::Skip
        }
        (E::Variant4(_) | E::CreateToken(_) | E::PutCounters(_), M::Multiply(x))
            if x.factor >= 2 =>
        {
            mtg_contracts::QuantityModification::Multiply {
                factor: Quantity::from(x.factor),
            }
        }
        (E::Variant4(_) | E::PutCounters(_), M::Amount(x)) if x.operation == Op::Add => {
            mtg_contracts::QuantityModification::Add {
                amount: fixed_positive_amount(&x.amount)?,
            }
        }
        (E::PutCounters(_), M::Amount(x)) if x.operation == Op::Subtract => {
            mtg_contracts::QuantityModification::Subtract {
                amount: fixed_positive_amount(&x.amount).map_err(|_| reject("change"))?,
            }
        }
        _ => return Err(reject("change")),
    };
    let event = match &*r.event {
        E::Variant4(e) => {
            let player = match (&*e.who, &change) {
                (ast::PlayerRef::APlayer(_), mtg_contracts::QuantityModification::Skip) => {
                    PlayerExpr::EachPlayer
                }
                (
                    ast::PlayerRef::You(_),
                    mtg_contracts::QuantityModification::Add { .. }
                    | mtg_contracts::QuantityModification::Multiply { .. },
                ) => PlayerExpr::static_controller(),
                _ => return Err(reject("who")),
            };
            kir::QuantityEvent::GainLife { player }
        }
        E::Draw(e) => {
            if !matches!(&*e.who, ast::PlayerRef::You(_)) {
                return Err(reject("who"));
            }
            if !e
                .quantity
                .as_deref()
                .is_some_and(|q| q.op == ast::ComparisonOp::Eq && one(&q.value))
            {
                return Err(reject("quantity"));
            }
            kir::QuantityEvent::DrawCard {
                except_first_in_draw_step: e.except.is_some(),
            }
        }
        E::CreateToken(e) => {
            let tokens_only = e.tokens.as_deref().is_some_and(|f| {
                present_fields(f) == ["cls"] && f.cls == Some(ast::ObjectFilterCls::Token)
            });
            if !tokens_only
                || e.r#match != ast::ReplacementEventCreateTokenMatch::CreationEvent
                || !matches!(e.under.as_deref(), Some(ast::PlayerRef::You(_)))
            {
                return Err(reject("event"));
            }
            kir::QuantityEvent::CreateTokens {
                origin: origin(&e.quantity, e.cause)?,
            }
        }
        E::PutCounters(e) => {
            if e.by.is_some() {
                return Err(reject("by"));
            }
            let [ast::AmountCounterCountOn::ObjectRef(on)] = e.on.as_slice() else {
                return Err(reject("on"));
            };
            let ast::ObjectRef::Filter(selection) = &**on else {
                return Err(reject("on"));
            };
            if selection.up_to.is_some()
                || selection.group_constraints.is_some()
                || selection.random.is_some()
                || !one(&selection.count)
            {
                return Err(reject("on"));
            }
            let filter = &*selection.filter;
            let recipients = match (present_fields(filter).as_slice(), filter) {
                (["cls", "control"], f) if f.cls == Some(ast::ObjectFilterCls::Permanent) => {
                    kir::CounterRecipients::Permanents
                }
                (["types", "control"], f) if matches!(f.types.as_deref(), Some([t]) if t == "creature") => {
                    kir::CounterRecipients::Creatures
                }
                _ => return Err(reject("on")),
            };
            if filter.control != Some(ast::ObjectFilterControl::You) {
                return Err(reject("on"));
            }
            let counter = match &*e.counter {
                ast::ObjectFilterCounterConstraintsItemCounter::Any => None,
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
                    Some(object_counter_kind(&spec.r#type).map_err(|_| reject("counter_kind"))?)
                }
            };
            kir::QuantityEvent::PutCounters {
                counter,
                recipients,
                origin: origin(&e.quantity, e.cause)?,
            }
        }
        _ => return Err(gap("replacement")),
    };
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::ModifyQuantity { event, change },
        None,
    ))
}

/// CR 106.12a–b: the activator pays the permanent's own {T} cost. This
/// replacement watches each such activation by the static's controller.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn mana_replacement(
    r: &ast::ReplacementInstruction,
    event: &ast::ReplacementEventTapForMana,
) -> Result<StaticAbility, Failure> {
    use ast::ReplacementInstructionReplace::ModifyQuantity;
    use ast::ReplacementInstructionReplaceModifyQuantityChange::Multiply;
    let factor = match &*r.replace {
        ModifyQuantity(modify) => match &*modify.change {
            Multiply(multiply) if multiply.factor >= 2 => Quantity::from(multiply.factor),
            _ => return Err(gap("replacement:mana-noncommuting")),
        },
        _ => return Err(gap("replacement:mana-noncommuting")),
    };
    if r.occurrence != ast::EffectCreateDelayedTriggerOccurrence::Each
        || r.condition.is_some()
        || r.optional.is_some()
        || event.quantity.is_some()
        || !matches!(event.by.as_deref(), Some(ast::PlayerRef::You(_)))
        || !matches!(&*event.what, ast::ObjectRef::Filter(selection)
            if one(&selection.count)
                && selection.up_to.is_none()
                && selection.group_constraints.is_none()
                && selection.random.is_none()
                && selection.filter.cls == Some(ast::ObjectFilterCls::Permanent)
                && present_fields(&selection.filter) == ["cls"])
    {
        return Err(gap("replacement:mana-qualifier"));
    }
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::ModifyQuantity {
            event: kir::QuantityEvent::ProduceMana,
            change: mtg_contracts::QuantityModification::Multiply { factor },
        },
        None,
    ))
}

fn one(count: &ast::Amount) -> bool {
    matches!(count, ast::Amount::Fixed(n) if n.value == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn j(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    fn merge(mut base: Value, extra: Value) -> Value {
        base.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        base
    }

    fn run_static(v: Value) -> Result<Vec<StaticAbility>, String> {
        let e: ast::StaticEffect = serde_json::from_value(v).unwrap();
        let site = StaticSite {
            quoted: &|_| panic!("quoted"),
            keyword: &|_, _| Ok(None),
            block: 0,
            cause: &|_| unreachable!(),
        };
        lower_static(&e, &site).map_err(|e| e.reason)
    }

    #[test]
    fn target_counts_prohibitions_and_spell_keyword_grants() {
        let tc = |ex: &str| {
            let v = merge(
                j(r#"{"amount":"target-count","of":{"ref":"this","noun":"spell"},"beyond":1}"#),
                j(ex),
            );
            let ast::Amount::TargetCount(c) = serde_json::from_value(v).unwrap() else {
                panic!()
            };
            c
        };
        let others = Scope::Matching {
            filter: Pred::default(),
            member: None,
            zone: kir::ZoneExpr::Battlefield,
        };
        assert!(
            spell_targets(&tc("{}"), &Scope::Source).unwrap() == Amount::SpellTargets { beyond: 1 }
        );
        for ex in [
            r#"{"matching":{"types":["creature"]}}"#,
            r#"{"beyond":-1}"#,
            r#"{"of":{"ref":"this","noun":"permanent"}}"#,
        ] {
            assert!(spell_targets(&tc(ex), &Scope::Source).is_err());
        }
        assert!(spell_targets(&tc("{}"), &others).is_err());
        let aff = tc(r#"{"of":{"ref":"affected-object"},"beyond":0}"#);
        assert!(
            spell_targets(&aff, &others).unwrap() == Amount::SpellTargets { beyond: 0 }
                && spell_targets(&aff, &Scope::Source).is_err()
        );

        let opp = format!(
            "{:?}",
            PlayerExpr::opponents_of(PlayerExpr::static_controller())
        );
        for row in [
            r#"{"prohibition":"cast","who":{"player":"each-opponent"},"what":{"ref":"each","filter":{"cls":"spell"}},"when":{"during":"turn","whose":{"player":"you"}}}|Cast { spells: Pred([]) }"#,
            r#"{"prohibition":"activate","who":{"player":"each-opponent"},"abilities":{"ref":"each","filter":{"cls":"ability","abilityKind":"activated","abilitySource":{"ref":"each","filter":{"types":["creature"]}}}},"when":{"during":"turn","whose":{"player":"you"}}}|Activate { abilities: All, sources: Some(Pred([Type { kind: Creature }])) }"#,
        ] {
            let (raw, needle) = row.split_once('|').unwrap();
            let d = format!(
                "{:?}",
                game_prohibition(&serde_json::from_str(raw).unwrap())
                    .unwrap()
                    .effect
            );
            assert!(d.contains(&opp) && d.contains("Active") && d.contains(needle));
        }

        let grant = |f: &str, k: &str| {
            run_static(
                json!({"static":"modify","what":{"ref":"each","filter":j(f)},"modifiers":[{"modifier":"abilities","abilities":[{"gained":"keyword","keyword":{"keyword":k}}]}]}),
            )
        };
        let inst = r#"{"cls":"spell","cast":{"by":{"player":"you"}},"allOf":[{"anyOf":[{"types":["instant"]},{"types":["sorcery"]}]}]}"#;
        let crea = r#"{"cls":"spell","cast":{"by":{"player":"you"}},"types":["creature"]}"#;
        let [p] = grant(inst, "storm").unwrap().try_into().unwrap();
        assert!(
            matches!(&p.effect, StaticEffect::Rule { rule: StaticRule::SpellAbility(g), condition: None } if g.admitted() && g.caster == PlayerExpr::static_controller())
        );
        assert!(grant(crea, "cascade").is_ok());
        for row in [
            "C|storm|static:grant:storm:permanent_spell",
            "C|convoke|static:grant:keyword:convoke",
            r#"{"cls":"spell","types":["creature"],"cast":{"by":{"player":"you"},"from":{"zone":"library","owner":"your"}}}|cascade|static:spell-grant:from"#,
            r#"{"cls":"spell","cast":{"by":{"player":"you"}},"commander":true}|cascade|static:spell-grant:spell-filter"#,
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(
                grant(if p[0] == "C" { crea } else { p[0] }, p[1])
                    .unwrap_err()
                    .starts_with(p[2])
            );
        }
        assert!(run_static(json!({"static":"conditional","condition":{"condition":"your-turn"},"effect":{"static":"modify","what":{"ref":"each","filter":j(crea)},"modifiers":[{"modifier":"abilities","abilities":[{"gained":"keyword","keyword":{"keyword":"cascade"}}]}]}})).unwrap_err() == "static:spell-grant:condition");

        let ord = |ex: &str, k: &str| {
            let scope = merge(
                j(
                    r#"{"action":"cast","spells":{"ref":"each","filter":{"cls":"spell"}},"caster":{"player":"you"},"occurrence":{"ordinal":1,"period":"turn"}}"#,
                ),
                j(ex),
            );
            run_static(
                json!({"static":"cast-spell-abilities","scope":scope,"abilities":[{"gained":"keyword","keyword":{"keyword":k}}]}),
            )
        };
        let [s] = ord(r#"{"from":{"zone":"exile"}}"#, "cascade")
            .unwrap()
            .try_into()
            .unwrap();
        assert!(
            matches!(&s.effect, StaticEffect::Rule { rule: StaticRule::SpellAbility(g), condition: None } if g.admitted() && (g.nth, g.from, g.spells.is_empty()) == (Some(1), Some(HistoryZone::Exile), true))
        );
        for row in [
            "{}|storm|static:grant:storm:permanent_spell",
            r#"{"spells":{"ref":"each","filter":{"cls":"spell","types":["creature"]}}}|cascade|static:cast-spell-abilities:spells"#,
            r#"{"occurrence":{"ordinal":5,"period":"turn"}}|cascade|static:cast-spell-abilities:ordinal"#,
        ] {
            let p: Vec<_> = row.split('|').collect();
            assert!(ord(p[0], p[1]).unwrap_err() == p[2]);
        }
        assert!(run_static(j(r#"{"static":"cast-spell-abilities","scope":{"action":"cast","spells":{"ref":"each","filter":{"cls":"spell"}},"caster":{"player":"you"}},"abilities":[{"gained":"keyword","keyword":{"keyword":"cascade"}}]}"#)).unwrap_err() == "static:cast-spell-abilities:occurrence");
    }
}
