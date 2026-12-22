//! Combat rules, block restrictions, declaration limits and costs (CR 508, 509).
use super::*;
use kir::{CombatAct, CombatOther, CombatRule, CombatSays, DamageAssignment};

/// CR 109.5: a static ability names no player but its controller, and no
/// other creature.
struct Static;

impl Named for Static {
    fn gap(&self, detail: &str) -> Failure {
        gap(&format!("combat-rule:{detail}"))
    }

    fn you(&self) -> PlayerExpr {
        PlayerExpr::static_controller()
    }

    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        player(who)
            .ok()
            .filter(|who| *who == self.you())
            .ok_or_else(|| self.gap("defender"))
    }

    fn creature(&mut self, what: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
        Err(self.gap(&format!("creature:{}", variant(what))))
    }
}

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
    use ast::CombatRuleBlockerFilterMode::Exclude;
    let (printed, kind) = combat_condition(value);
    let guard = || qualified_condition(printed, kind);
    let bounded = printed.is_none() && kind.is_none();
    match value {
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
            let damage = DamageAssignment::AsThoughUnblocked;
            Ok(combat(
                affects,
                vec![CombatRule::Assign { damage }],
                guard()?,
            ))
        }
        C::DeclarationCost(x) => Ok(rule(
            FunctioningZone::Battlefield,
            declaration_cost(what, x)?,
            guard()?,
        )),
        C::BlockerFilter(x)
            if bounded
                && x.mode == Exclude
                && let Some((filter, condition)) = power_bound(&x.blockers) =>
        {
            Ok(only_blocked_by(declaration_scope(what)?, filter, condition))
        }
        C::BlockingFilter(x)
            if crate::references::names_source(&x.attackers)
                && let Some(cmp) = source_blocker_power(what, value) =>
        {
            let value = kir::Amount::SignedStatOf {
                object: kir::Ref::Recipient,
                stat: kir::Stat::Power,
            };
            let filter = Pred(vec![Atom::Power { cmp, value }]);
            Ok(only_blocked_by(Scope::Source, filter, None))
        }
        // "Creatures with power less than this creature's power can't
        // block creatures you control" restricts those attackers.
        C::BlockingFilter(x)
            if bounded
                && x.mode == Exclude
                && let Some((filter, condition @ Some(_))) = power_bound(what) =>
        {
            let affects = Scope::matching(declaration_set(&Static, &x.attackers)?);
            Ok(only_blocked_by(affects, filter, condition))
        }
        value => {
            let (on, rules) = declared(&mut Static, what, value)?;
            Ok(combat(declaration_scope(on)?, rules, guard()?))
        }
    }
}

fn combat(affects: Scope, rules: Vec<CombatRule>, condition: Option<Cond>) -> StaticAbility {
    rule(
        FunctioningZone::Battlefield,
        StaticRule::Combat { affects, rules },
        condition,
    )
}

/// CR 508.1c, 509.1b: "No more than N creatures can attack [you] / block
/// each combat", a limit on every player's declaration. "You" names the
/// static's controller alone (CR 802.3a); other shapes refuse by name.
pub(super) fn declaration_limit(
    x: &ast::StaticEffectPlayerCombatRule,
) -> Result<StaticRule, Failure> {
    use ast::PlayerCombatRule as R;
    let gap = |detail: &str| gap(&format!("player-combat-rule:{detail}"));
    let maximum = |amount: &ast::Amount| {
        if !matches!(*x.who, ast::PlayerRef::EachPlayer(_)) {
            return Err(gap("who"));
        }
        let ast::Amount::Fixed(n) = amount else {
            return Err(gap("maximum"));
        };
        u32::try_from(n.value)
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| gap("maximum"))
    };
    let attacked = |defenders: Option<&[ast::CombatDefender]>, counted| match defenders {
        None => Ok(CombatOther::Any),
        Some(defenders) => declaration_defenders(&mut Static, defenders, counted)
            .ok()
            .filter(|other| !matches!(other, CombatOther::Defender { player: None, .. }))
            .ok_or_else(|| gap("defenders")),
    };
    let mut affects = Scope::every_creature();
    let (act, other, most, wanted) = match &*x.rule {
        R::AttackLimit(limit) => {
            let most = maximum(&limit.maximum)?;
            let other = attacked(limit.defenders.as_deref(), false)?;
            if matches!(
                other,
                CombatOther::Defender {
                    walkers_of: Some(_),
                    ..
                }
            ) {
                return Err(gap("defenders"));
            }
            (CombatAct::Attack, other, Some(most), false)
        }
        R::BlockLimit(limit) => (
            CombatAct::Block,
            CombatOther::Any,
            Some(maximum(&limit.maximum)?),
            false,
        ),
        // CR 508.1d: "each opponent must attack with at least one creature
        // each combat if able" asks it of each such player's declaration.
        R::AttackRequirement(required) => {
            if required.minimum != 1 {
                return Err(gap("attack-requirement:minimum"));
            }
            let who = player(&x.who).map_err(|_| gap("who"))?;
            if who != PlayerExpr::EachPlayer {
                affects = Scope::matching(Pred(vec![
                    Atom::Type {
                        kind: CardKind::Creature,
                    },
                    Atom::ControlledBy { player: who },
                ]));
            }
            let other = attacked(required.defenders.as_deref(), true)?;
            (CombatAct::Attack, other, None, true)
        }
        R::AttackRestriction(_) => return Err(gap("attack-restriction")),
        // "May attack only the next player in the chosen direction": no seat order compiles.
        R::AttackOnly(_) => return Err(super::gap("seat-direction")),
    };
    Ok(StaticRule::Combat {
        affects,
        rules: vec![CombatRule::Declare {
            act,
            other,
            says: CombatSays::Together { most, wanted },
        }],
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
            declaration_defenders(&mut Static, destinations, false)?,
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
            let (CombatAct::Attack, Some(attacking)) = (act, filter.attacking.as_deref()) else {
                return Err(gap("combat-rule:declaration-cost:scope"));
            };
            filter.types.as_deref() == Some(&["creature".to_owned()])
                && matches!(
                    filter.controlled_by.as_deref(),
                    Some(ast::PlayerRef::They(_))
                )
                && declaration_defenders(&mut Static, attacking, true)? == other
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
    combat(
        affects,
        vec![cant_pair(CombatAct::BeBlocked, filter, true)],
        condition,
    )
}

/// CR 509.1b, 613.11: a declaration rule reads the affected creatures at
/// the declaration, after every layer. "Other" is not the source.
fn declaration_scope(what: &ast::ObjectRef) -> Result<Scope, Failure> {
    let mut set = what.clone();
    let filter = match &mut set {
        ast::ObjectRef::Each(x) => &mut x.filter,
        ast::ObjectRef::All(x) => &mut x.filter,
        _ => return scope(what, false),
    };
    let other = filter.other.take_if(|other| *other).is_some();
    let mut affected = declaration_set(&Static, &set)?;
    if other {
        affected.0.push(Atom::IsNot {
            object: kir::Ref::Source,
        });
    }
    Ok(Scope::matching(affected))
}
