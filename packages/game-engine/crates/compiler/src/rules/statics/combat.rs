//! Combat rules, block restrictions, declaration limits and costs (CR 508, 509).
use super::*;
use kir::{CombatAct, CombatObstacle, CombatOther, CombatRule, CombatSays, DamageAssignment};

/// CR 609.4a, 702.122a.
pub(super) fn cost_contribution(
    x: &ast::StaticEffectCrewContribution,
) -> Result<kir::CostContribution, Failure> {
    use ast::{
        StaticEffectCrewContributionActionsItem as Action,
        StaticEffectCrewContributionValue as Value,
    };
    use mtg_contracts::ActivationKeyword::{Crew, Saddle};
    if !crate::references::names_source(&x.what) {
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

/// CR 508.1c, 509.1b: what a creature that "can't ..." is forbidden, when
/// it is a combat action.
pub(crate) fn banned(action: &ast::CantAction) -> Option<Vec<CombatRule>> {
    use ast::CantAction as A;
    Some(match action {
        A::Attack => vec![CombatRule::cant(CombatAct::Attack)],
        A::Block => vec![CombatRule::cant(CombatAct::Block)],
        A::AttackOrBlock => vec![
            CombatRule::cant(CombatAct::Attack),
            CombatRule::cant(CombatAct::Block),
        ],
        A::BeBlocked => vec![CombatRule::cant(CombatAct::BeBlocked)],
        _ => return None,
    })
}

pub(super) fn prohibition(action: &ast::CantAction) -> Result<Vec<CombatRule>, Failure> {
    banned(action).ok_or_else(|| gap(&format!("cant:{}", variant(action))))
}

/// CR 509.1b, 611.3a: the sole singular referent of "can't block it" is
/// the creature whose power bounds the class of blockers.
pub(crate) fn source_blocker_power(
    what: &ast::ObjectRef,
    rule: &ast::CombatRule,
) -> Option<kir::Cmp> {
    let (ast::ObjectRef::Each(each), ast::CombatRule::BlockingFilter(filter)) = (what, rule) else {
        return None;
    };
    let (cmp, of) = strict_power(&each.filter)?;
    (filter.condition.is_none()
        && filter.condition_kind.is_none()
        && filter.mode == ast::CombatRuleBlockerFilterMode::Exclude
        && matches!(*filter.attackers, ast::ObjectRef::It(_))
        && matches!(of, Some(ast::ObjectRef::This(this)) if this.noun == "creature"))
    .then_some(cmp)
}

/// Creatures whose one other quality is a strict comparison of their power
/// with a creature's: the named one, or the one the rule affects when the
/// text names none ("creatures with greater power"). The comparison is its
/// complement, so the creatures left keep equality and sign (CR 107.1b).
fn strict_power(filter: &ast::ObjectFilter) -> Option<(Cmp, Option<&ast::ObjectRef>)> {
    use ast::ObjectFilterImplicitComparisonAttribute as Attribute;
    use ast::ObjectFilterImplicitComparisonOp as Op;
    use ast::PropertyConstraintProperty::Power;
    if filter.types.as_deref() != Some(&["creature".to_owned()])
        || present_fields(filter).len() != 2
    {
        return None;
    }
    if let Some(implicit) = filter.implicit_comparison.as_deref() {
        let cmp = match (implicit.attribute, implicit.op) {
            (Attribute::Power, Op::Lt) => Cmp::AtLeast,
            (Attribute::Power, Op::Gt) => Cmp::AtMost,
            _ => return None,
        };
        return Some((cmp, None));
    }
    let [property] = filter.properties.as_deref()? else {
        return None;
    };
    let ast::Amount::Attribute(value) = property.comparison.value.as_ref() else {
        return None;
    };
    if property.property != Power || value.attribute != Power {
        return None;
    }
    let cmp = match property.comparison.op {
        ast::ComparisonOp::Lt => Cmp::AtLeast,
        ast::ComparisonOp::Gt => Cmp::AtMost,
        _ => return None,
    };
    Some((cmp, Some(&value.of)))
}

/// CR 509.1b: "can't be blocked by creatures with greater power" leaves the
/// creatures of the inclusive complement. A noncreature source has no power
/// to compare (CR 208.3), so its rule waits for it to be a creature.
fn power_bound(set: &ast::ObjectRef) -> Option<(Pred, Option<Cond>)> {
    let ast::ObjectRef::Each(each) = set else {
        return None;
    };
    let (cmp, of) = strict_power(&each.filter)?;
    let (object, condition) = match of {
        None => (kir::Ref::Recipient, None),
        Some(of) if crate::references::names_source(of) => (
            kir::Ref::Source,
            Some(Cond::Satisfies {
                object: kir::Ref::Source,
                filter: Pred(vec![Atom::Type {
                    kind: CardKind::Creature,
                }]),
            }),
        ),
        Some(_) => return None,
    };
    let value = kir::Amount::SignedStatOf {
        object,
        stat: kir::Stat::Power,
    };
    Some((Pred(vec![Atom::Power { cmp, value }]), condition))
}

pub(super) fn combat_rule(
    what: &ast::ObjectRef,
    value: &ast::CombatRule,
) -> Result<StaticAbility, Failure> {
    use ast::CombatRule as C;
    let (says, condition) = match value {
        C::AttackRequirement(x)
            if x.frequency == ast::CombatRuleAttackRequirementFrequency::EachCombat
                && x.defender.is_none()
                && x.when_attacking.is_none() =>
        {
            (
                CombatRule::any(CombatAct::Attack, CombatSays::Must),
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::BlockCapacity(x) => {
            use ast::CombatRuleBlockCapacityCapacity as Capacity;
            let creatures = match x.capacity.as_ref() {
                Capacity::Additional(extra) => {
                    let count = u32::try_from(fixed_value(&extra.additional)?)
                        .ok()
                        .filter(|count| *count > 0)
                        .ok_or_else(|| gap("combat-rule:block-capacity:amount"))?;
                    Some(count)
                }
                Capacity::Maximum(maximum)
                    if matches!(
                        maximum.maximum.as_ref(),
                        ast::LandPlayAllowanceAdditional::Unlimited
                    ) =>
                {
                    None
                }
                _ => return Err(gap("combat-rule:block-capacity:maximum")),
            };
            (
                CombatRule::any(CombatAct::Block, CombatSays::More { creatures }),
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::DamageAssignmentValue(x)
            if x.value == ast::CombatRuleDamageAssignmentValueValue::Toughness =>
        {
            (
                CombatRule::Assign {
                    damage: DamageAssignment::WithToughness,
                },
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::AssignAsUnblocked(x) => {
            // CR 609.4, 510.1: discard the chooser only when the attacker’s
            // controller is the player granted the option.
            let affects = scope(what, false)?;
            let controller = match x.chooser.as_deref() {
                Some(ast::PlayerRef::You(_)) => match &affects {
                    Scope::Source => true,
                    Scope::Matching { filter, .. } => {
                        filter.only_creatures()
                            && filter.0.contains(&kir::Atom::ControlledBy {
                                player: PlayerExpr::static_controller(),
                            })
                    }
                },
                Some(ast::PlayerRef::Controller(c)) => {
                    affects.attachment().is_some() && c.of.as_ref() == what
                }
                _ => false,
            };
            if !controller {
                return Err(gap("combat-rule:assign-as-unblocked:chooser"));
            }
            return Ok(rule(
                FunctioningZone::Battlefield,
                StaticRule::Combat {
                    affects,
                    rules: vec![CombatRule::Assign {
                        damage: DamageAssignment::AsThoughUnblocked,
                    }],
                },
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            ));
        }
        C::AsThough(x)
            if x.defenders.is_none() && x.attackers.is_none() && lacks_defender_to_attack(x) =>
        {
            (
                CombatRule::any(
                    CombatAct::Attack,
                    CombatSays::Despite {
                        obstacle: CombatObstacle::Defender,
                    },
                ),
                qualified_condition(x.condition.as_deref(), x.condition_kind)?,
            )
        }
        C::BlockerFilter(x) => {
            if x.mode == ast::CombatRuleBlockerFilterMode::Exclude
                && x.condition.is_none()
                && x.condition_kind.is_none()
                && let Some((filter, condition)) = power_bound(&x.blockers)
            {
                return Ok(only_blocked_by(declaration_scope(what)?, filter, condition));
            }
            return declaration_rule(what, x.condition.as_deref(), x.condition_kind, || {
                Ok(cant_pair(
                    CombatAct::BeBlocked,
                    declaration_set(&x.blockers)?,
                    x.mode == ast::CombatRuleBlockerFilterMode::Only,
                ))
            });
        }
        C::BlockingFilter(x) => {
            if crate::references::names_source(&x.attackers)
                && let Some(cmp) = source_blocker_power(what, value)
            {
                let value = kir::Amount::SignedStatOf {
                    object: kir::Ref::Recipient,
                    stat: kir::Stat::Power,
                };
                let filter = Pred(vec![Atom::Power { cmp, value }]);
                return Ok(only_blocked_by(Scope::Source, filter, None));
            }
            // "Creatures with power less than this creature's power can't
            // block creatures you control" restricts those attackers.
            if x.mode == ast::CombatRuleBlockerFilterMode::Exclude
                && x.condition.is_none()
                && x.condition_kind.is_none()
                && let Some((filter, condition @ Some(_))) = power_bound(what)
            {
                let affects = Scope::matching(declaration_set(&x.attackers)?);
                return Ok(only_blocked_by(affects, filter, condition));
            }
            return declaration_rule(what, x.condition.as_deref(), x.condition_kind, || {
                Ok(cant_pair(
                    CombatAct::Block,
                    declaration_set(&x.attackers)?,
                    x.mode == ast::CombatRuleBlockerFilterMode::Only,
                ))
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
                let (least, most) = match (x.mode, x.comparison.op) {
                    (M::Exclude, O::Gt) if n >= 1 => (None, Some(n)),
                    (M::Only, O::Ge) if n >= 2 => (Some(n), None),
                    _ => return Err(gap("combat-rule:blocker-count:comparison")),
                };
                Ok(CombatRule::any(
                    CombatAct::BeBlocked,
                    CombatSays::Count { least, most },
                ))
            });
        }
        C::AttackRestriction(x) => {
            let other = attack_defenders(&x.defenders)
                .map_err(|_| gap("combat-rule:attack-restriction:defender"))?;
            let condition = qualified_condition(x.condition.as_deref(), x.condition_kind)?;
            return Ok(rule(
                FunctioningZone::Battlefield,
                StaticRule::Combat {
                    affects: declaration_scope(what)?,
                    rules: vec![CombatRule::Declare {
                        act: CombatAct::Attack,
                        other,
                        says: CombatSays::Cant,
                    }],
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
            rules: vec![says],
        },
        condition,
    ))
}

/// CR 508.1c, 509.1b: "No more than N creatures can attack [you] / block
/// each combat", a limit on every player's declaration. "You" names the
/// static's controller alone (CR 802.3a); other shapes refuse by name.
pub(super) fn declaration_limit(
    x: &ast::StaticEffectPlayerCombatRule,
) -> Result<StaticRule, Failure> {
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
    let (act, most, other) = match &*x.rule {
        R::AttackLimit(limit) => (
            CombatAct::Attack,
            maximum(&limit.maximum)?,
            match &limit.defenders {
                None => CombatOther::Any,
                Some(defenders) => match attack_defenders(defenders) {
                    Ok(
                        other @ CombatOther::Defender {
                            walkers_of: None, ..
                        },
                    ) => other,
                    _ => return Err(gap("player-combat-rule:defenders")),
                },
            },
        ),
        R::BlockLimit(limit) => (
            CombatAct::Block,
            maximum(&limit.maximum)?,
            CombatOther::Any,
        ),
        R::AttackRequirement(_) => return Err(gap("player-combat-rule:attack-requirement")),
        R::AttackRestriction(_) => return Err(gap("player-combat-rule:attack-restriction")),
        // "May attack only the next player in the chosen direction": no seat order compiles.
        R::AttackOnly(_) => return Err(gap("seat-direction")),
    };
    Ok(StaticRule::Combat {
        affects: Scope::every_creature(),
        rules: vec![CombatRule::Declare {
            act,
            other,
            says: CombatSays::Together { most },
        }],
    })
}

/// CR 508.1b: "you" alone, or "you or planeswalkers you control"; player
/// and planeswalker defenders are distinct.
pub(crate) fn attack_defenders(defenders: &[ast::CombatDefender]) -> Result<CombatOther, Failure> {
    let other = declaration_defenders(defenders, false)?;
    if matches!(other, CombatOther::Defender { player: None, .. }) {
        return Err(gap("combat-rule:defender"));
    }
    Ok(other)
}

/// CR 508.1b: a count of creatures attacking "a planeswalker" uses a
/// singular destination for the same class the restriction names.
fn declaration_defenders(
    defenders: &[ast::CombatDefender],
    counted: bool,
) -> Result<CombatOther, Failure> {
    let reject = || gap("combat-rule:defender");
    let (mut attacked, mut walkers_of) = (None, None);
    for defender in defenders {
        match defender {
            ast::CombatDefender::Player(p)
                if attacked.is_none() && player(&p.who)? == PlayerExpr::static_controller() =>
            {
                attacked = Some(PlayerExpr::static_controller());
            }
            ast::CombatDefender::Object(o) if walkers_of.is_none() => {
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
                walkers_of = Some(PlayerExpr::static_controller());
            }
            _ => return Err(reject()),
        }
    }
    if defenders.is_empty() {
        return Err(reject());
    }
    Ok(CombatOther::Defender {
        player: attacked,
        walkers_of,
    })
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
    let (act, other) = match (action, defenders.as_deref()) {
        (Action::Attack, Some(destinations)) => (
            CombatAct::Attack,
            declaration_defenders(destinations, false)?,
        ),
        (Action::Block, None) => (CombatAct::Block, CombatOther::Any),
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
            let (CombatAct::Attack, Some(attacking)) = (act, filter.attacking.as_deref())
            else {
                return Err(gap("combat-rule:declaration-cost:scope"));
            };
            filter.types.as_deref() == Some(&["creature".to_owned()])
                && matches!(
                    filter.controlled_by.as_deref(),
                    Some(ast::PlayerRef::They(_))
                )
                && declaration_defenders(attacking, true)? == other
                && present_fields(filter).len() == 3
                && declaration_scope(what)? == Scope::every_creature()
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
    Ok(StaticRule::Combat {
        affects: declaration_scope(what)?,
        rules: vec![CombatRule::Declare {
            act,
            other,
            says: CombatSays::Price {
                mana,
                hybrid_mana,
                multiplier,
            },
        }],
    })
}

fn only_blocked_by(affects: Scope, filter: Pred, condition: Option<Cond>) -> StaticAbility {
    rule(
        FunctioningZone::Battlefield,
        StaticRule::Combat {
            affects,
            rules: vec![cant_pair(CombatAct::BeBlocked, filter, true)],
        },
        condition,
    )
}

/// CR 509.1b: `act` is forbidden with creatures matching `filter` or, with
/// `except`, with all others.
fn cant_pair(act: CombatAct, filter: Pred, except: bool) -> CombatRule {
    CombatRule::Declare {
        act,
        other: CombatOther::Creatures { filter, except },
        says: CombatSays::Cant,
    }
}

/// CR 509.1b, 613.11: block restrictions read the affected creature and its
/// counterpart at the declaration, after every layer.
fn declaration_rule(
    what: &ast::ObjectRef,
    condition: Option<&ast::Condition>,
    kind: Option<ast::SentenceConditionKind>,
    restriction: impl FnOnce() -> Result<CombatRule, Failure>,
) -> Result<StaticAbility, Failure> {
    let condition = qualified_condition(condition, kind)?;
    Ok(rule(
        FunctioningZone::Battlefield,
        StaticRule::Combat {
            affects: declaration_scope(what)?,
            rules: vec![restriction()?],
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

/// CR 609.4, 702.3b: "can attack as though it didn't have defender".
pub(crate) fn lacks_defender_to_attack(x: &ast::CombatRuleAsThough) -> bool {
    x.action == ast::CombatRuleAsThoughAction::Attack
        && matches!(&*x.pretense, ast::CombatPretense::Keyword(p)
            if p.pretend == ast::CombatPretenseKeywordPretend::LacksKeyword
                && p.of == ast::CombatPretenseKeywordOf::AffectedCreature
                && bare_keyword(&p.keyword, "defender"))
}
