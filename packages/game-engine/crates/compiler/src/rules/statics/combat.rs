//! Combat rules, block restrictions, declaration limits and costs (CR 508, 509).
use super::*;
use kir::{CombatAct, CombatRule, DamageAssignment};

/// CR 109.5: a static ability names no player but its controller, and no
/// other creature.
#[derive(Default)]
struct Static {
    /// The sentence belongs to an instruction, whose X is announced.
    resolving: bool,
}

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
            .map(|who| {
                if who == PlayerExpr::opponents_of(self.you()) {
                    PlayerExpr::each_other_than(self.you())
                } else {
                    who
                }
            })
            .filter(|who| *who.all_but().0 == self.you())
            .ok_or_else(|| self.gap("defender"))
    }

    fn creature(&mut self, what: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
        Err(self.gap(&format!("creature:{}", variant(what))))
    }

    fn x(&mut self) -> Result<Amount, Failure> {
        (self.resolving.then(Amount::announced_x))
            .ok_or_else(|| self.gap("declaration-cost:symbols"))
    }

    fn cost(&self, value: &ast::Amount, own: bool) -> Result<Amount, Failure> {
        match value {
            _ if self.resolving => Err(self.gap("declaration-cost:amount")),
            // CR 122.1: "each +1/+1 counter on it", said of the source.
            ast::Amount::CounterCount(count) if own => {
                crate::operands::lower_counter_amount(count, |on| match on {
                    ast::AmountCounterCountOn::ObjectRef(on)
                        if matches!(**on, ast::ObjectRef::It(_)) || names_itself(on) =>
                    {
                        Ok(crate::operands::CounterHolder::Object(kir::Ref::Source))
                    }
                    _ => Err(self.gap("declaration-cost:counters")),
                })
            }
            value => number(value),
        }
    }
}

/// CR 609.4a, 702.122a.
pub(super) fn cost_contribution(
    x: &ast::StaticEffectCrewContribution,
) -> Result<kir::CostContribution, Failure> {
    use KeywordAbility::{Crew, Saddle};
    use ast::{
        StaticEffectCrewContributionActionsItem as Action,
        StaticEffectCrewContributionValue as Value,
    };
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

/// CR 508.1c, 508.5, 509.1b: "can't attack unless defending player ...",
/// "can't be blocked as long as defending player ...": a ban for each
/// defending player the condition is about.
pub(super) fn against_defenders(
    x: &ast::StaticEffectCant,
) -> Option<Result<Vec<CombatRule>, Failure>> {
    let condition = x.condition.as_deref()?;
    let rules = banned(&x.action)?;
    let unless = x.condition_kind == Some(ast::SentenceConditionKind::Unless);
    let players = defenders(condition, !unless).ok()?;
    let against = |rule| match rule {
        CombatRule::Declare {
            act: act @ (CombatAct::Attack | CombatAct::BeBlocked),
            other: kir::CombatOther::Any,
            says,
        } => Ok(CombatRule::Declare {
            act,
            other: kir::CombatOther::Defender {
                player: Some(players.clone()),
                walkers_of: (act == CombatAct::Attack).then(|| players.clone()),
            },
            says,
        }),
        _ => Err(gap("conditional:defending-player")),
    };
    Some(rules.into_iter().map(against).collect())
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
    let value = kir::Amount::StatOf {
        object,
        stat: kir::Stat::Power,
    };
    Some((
        Pred(vec![Atom::Power {
            cmp,
            value,
            base: false,
        }]),
        condition,
    ))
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
            let value = kir::Amount::StatOf {
                object: kir::Ref::Recipient,
                stat: kir::Stat::Power,
            };
            let filter = Pred(vec![Atom::Power {
                cmp,
                value,
                base: false,
            }]);
            Ok(only_blocked_by(Scope::Source, filter, None))
        }
        // "Creatures with power less than this creature's power can't
        // block creatures you control" restricts those attackers.
        C::BlockingFilter(x)
            if bounded
                && x.mode == Exclude
                && let Some((filter, condition @ Some(_))) = power_bound(what) =>
        {
            let affects = Scope::matching(declaration_set(&Static::default(), &x.attackers)?);
            Ok(only_blocked_by(affects, filter, condition))
        }
        value => {
            let (on, rules) = declared(&mut Static::default(), what, value)?;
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

/// CR 508.1c-d, 509.1b: a rule on each player's declaration.
pub(super) fn declaration_limit(
    x: &ast::StaticEffectPlayerCombatRule,
) -> Result<StaticRule, Failure> {
    let who = player(&x.who).map_err(|_| gap("player-combat-rule:who"))?;
    Ok(StaticRule::Combat {
        rules: vec![declared_by_players(&mut Static::default(), &x.rule)?],
        affects: Scope::matching(creatures_of(who)),
    })
}

/// Whether the static or, with `resolving`, the instruction lowerer reads
/// this declaration cost whole: its payer, count and amount together.
pub(crate) fn whole_declaration_cost(
    what: &ast::ObjectRef,
    x: &ast::CombatRuleDeclarationCost,
    resolving: bool,
) -> bool {
    declaration_cost(&mut Static { resolving }, what, x).is_ok()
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
    let filter = match what {
        ast::ObjectRef::Each(x) => &x.filter,
        ast::ObjectRef::All(x) => &x.filter,
        _ => return scope(what, false),
    };
    let mut plain = (**filter).clone();
    let other = plain.other.take_if(|other| *other).is_some();
    let plain = crate::references::copied(&**filter, plain);
    let mut affected = declaration_filter(&Static::default(), &plain)?;
    if other {
        affected.0.push(Atom::IsNot {
            object: kir::Ref::Source,
        });
    }
    Ok(Scope::matching(affected))
}
