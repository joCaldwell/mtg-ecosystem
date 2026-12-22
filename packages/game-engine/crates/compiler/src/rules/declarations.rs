//! CR 508.1c-d, 509.1a-c, 609.4, 510.1a: what one printed combat sentence
//! says of the creatures it affects, for static abilities and resolving
//! instructions alike.
use super::*;
use crate::operands::{lower_declaration_filter, present_fields};
use kir::{
    CombatAct, CombatObstacle, CombatOther, CombatRule, CombatSays, CombatWanted, DamageAssignment,
    PlayerExpr, Pred, Ref,
};

/// Reads the players and permanents a combat sentence names besides the
/// creatures it affects.
pub(crate) trait Named {
    fn gap(&self, detail: &str) -> Failure;
    fn you(&self) -> PlayerExpr;
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure>;
    fn creature(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure>;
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

/// The condition a combat sentence prints on itself.
pub(crate) fn combat_condition(
    rule: &ast::CombatRule,
) -> (Option<&ast::Condition>, Option<ast::SentenceConditionKind>) {
    macro_rules! read {
        ($($form:ident)*) => {
            match rule {
                $(ast::CombatRule::$form(x) => (x.condition.as_deref(), x.condition_kind),)*
            }
        };
    }
    read!(ReselectAttackDefender BlockerFilter BlockerCount BlockingFilter BlockCapacity
        AttackRequirement BlockRequirement BlockedRequirement AttackRestriction DeclaredWith
        AloneRestriction AsThough DamageAssignmentValue AssignAsUnblocked AssignsNoCombatDamage
        DeclarationCost AllOf)
}

/// The creatures affected and what `rule`, printed of `what`, says of them.
/// The caller reads the printed condition.
pub(crate) fn declared<'a>(
    named: &mut impl Named,
    what: &'a ast::ObjectRef,
    rule: &'a ast::CombatRule,
) -> Result<(&'a ast::ObjectRef, Vec<CombatRule>), Failure> {
    use ast::CombatRule as C;
    use ast::CombatRuleBlockerFilterMode as Mode;
    let class = matches!(what, ast::ObjectRef::Each(_) | ast::ObjectRef::All(_));
    let said = match rule {
        // CR 508.1d, 509.1c: each printed rule counts on its own.
        C::AllOf(all) => {
            let mut said = vec![];
            for part in &all.rules {
                if combat_condition(part) != (None, None) {
                    return Err(named.gap("all-of:condition"));
                }
                let (on, rules) = declared(named, what, part)?;
                if !std::ptr::eq(on, what) {
                    return Err(named.gap("all-of:subject"));
                }
                said.extend(rules);
            }
            return Ok((what, said));
        }
        C::AttackRequirement(x)
            if x.frequency == ast::CombatRuleAttackRequirementFrequency::EachCombat
                && x.when_attacking.is_none() =>
        {
            let other = match x.defender.as_deref() {
                None => CombatOther::Any,
                Some(ast::CombatDefender::Player(p)) => CombatOther::player(named.player(&p.who)?),
                Some(ast::CombatDefender::PlayerOtherThan(p)) => {
                    CombatOther::player(PlayerExpr::each_other_than(named.player(&p.who)?))
                }
                Some(_) => return Err(named.gap("attack-requirement:defender")),
            };
            CombatRule::must(CombatAct::Attack, other)
        }
        // CR 509.1c: "all creatures able to block it do so" is one
        // requirement for each of those creatures, read from the attacker.
        C::BlockRequirement(x) => match x.attackers.as_deref() {
            None => CombatRule::must(CombatAct::Block, CombatOther::Any),
            Some(attacker) if class => {
                let filter = declaration_set(named, what)?;
                let other = if filter == Pred::creature() {
                    CombatOther::Any
                } else {
                    CombatOther::Creatures {
                        filter,
                        except: false,
                    }
                };
                let rule = CombatRule::Declare {
                    act: CombatAct::BeBlocked,
                    other,
                    says: CombatSays::Must {
                        wanted: CombatWanted::Every,
                    },
                };
                return Ok((attacker, vec![rule]));
            }
            Some(attacker) => CombatRule::must(
                CombatAct::Block,
                CombatOther::Creature {
                    object: named.creature(attacker)?,
                },
            ),
        },
        C::BlockedRequirement(x) if x.blockers.is_none() => {
            let wanted = match x.count.as_deref() {
                None => CombatWanted::One,
                Some(count) if count.op == ast::ComparisonOp::Eq => CombatWanted::Exactly {
                    creatures: number(named, &count.value, "blocked-requirement:count")?,
                },
                Some(_) => return Err(named.gap("blocked-requirement:count")),
            };
            CombatRule::any(CombatAct::BeBlocked, CombatSays::Must { wanted })
        }
        C::AloneRestriction(x) if x.mode == Mode::Exclude => {
            CombatRule::any(declaring(x.action), CombatSays::Company { others: 1 })
        }
        C::DeclaredWith(x)
            if x.others.types.as_deref() == Some(&["creature".to_owned()])
                && x.others.other == Some(true)
                && present_fields(&x.others).len() == 2 =>
        {
            let others = number(named, &x.minimum, "declared-with:minimum")?;
            CombatRule::any(declaring(x.action), CombatSays::Company { others })
        }
        C::BlockCapacity(x) => {
            use ast::CombatRuleBlockCapacityCapacity as Capacity;
            let creatures = match x.capacity.as_ref() {
                Capacity::Additional(extra) => {
                    Some(number(named, &extra.additional, "block-capacity:amount")?)
                }
                Capacity::Maximum(maximum)
                    if matches!(
                        maximum.maximum.as_ref(),
                        ast::LandPlayAllowanceAdditional::Unlimited
                    ) =>
                {
                    None
                }
                _ => return Err(named.gap("block-capacity:maximum")),
            };
            CombatRule::any(CombatAct::Block, CombatSays::More { creatures })
        }
        C::DamageAssignmentValue(x)
            if x.value == ast::CombatRuleDamageAssignmentValueValue::Toughness =>
        {
            CombatRule::Assign {
                damage: DamageAssignment::WithToughness,
            }
        }
        C::AsThough(x)
            if x.defenders.is_none() && x.attackers.is_none() && lacks_defender_to_attack(x) =>
        {
            CombatRule::any(
                CombatAct::Attack,
                CombatSays::Despite {
                    obstacle: CombatObstacle::Defender,
                },
            )
        }
        C::BlockerFilter(x) => cant_pair(
            CombatAct::BeBlocked,
            declaration_set(named, &x.blockers)?,
            x.mode == Mode::Only,
        ),
        C::BlockingFilter(x) => match &*x.attackers {
            attackers @ (ast::ObjectRef::Each(_) | ast::ObjectRef::All(_)) => cant_pair(
                CombatAct::Block,
                declaration_set(named, attackers)?,
                x.mode == Mode::Only,
            ),
            attacker if x.mode == Mode::Exclude => CombatRule::Declare {
                act: CombatAct::Block,
                other: CombatOther::Creature {
                    object: named.creature(attacker)?,
                },
                says: CombatSays::Cant,
            },
            _ => return Err(named.gap("blocking-filter:only")),
        },
        C::BlockerCount(x) => {
            let n = number(named, &x.comparison.value, "blocker-count:amount")?;
            // "can't be blocked by more than N" and "except by N or more".
            let (least, most) = match (x.mode, x.comparison.op) {
                (Mode::Exclude, ast::ComparisonOp::Gt) => (None, Some(n)),
                (Mode::Only, ast::ComparisonOp::Ge) if n >= 2 => (Some(n), None),
                _ => return Err(named.gap("blocker-count:comparison")),
            };
            CombatRule::any(CombatAct::BeBlocked, CombatSays::Count { least, most })
        }
        C::AttackRestriction(x) => CombatRule::Declare {
            act: CombatAct::Attack,
            other: attack_defenders(named, &x.defenders)?,
            says: CombatSays::Cant,
        },
        other => return Err(named.gap(&variant(other))),
    };
    Ok((what, vec![said]))
}

fn declaring(action: ast::CombatRuleDeclaredWithAction) -> CombatAct {
    match action {
        ast::CombatRuleDeclaredWithAction::Attack => CombatAct::Attack,
        ast::CombatRuleDeclaredWithAction::Block => CombatAct::Block,
    }
}

/// A printed number of creatures, at least one.
fn number(named: &impl Named, amount: &ast::Amount, detail: &str) -> Result<u32, Failure> {
    match amount {
        ast::Amount::Fixed(n) => u32::try_from(n.value).ok().filter(|n| *n >= 1),
        _ => None,
    }
    .ok_or_else(|| named.gap(detail))
}

/// CR 508.1b: "you" alone, or "you or planeswalkers you control"; player
/// and planeswalker defenders are distinct.
pub(crate) fn attack_defenders(
    named: &mut impl Named,
    defenders: &[ast::CombatDefender],
) -> Result<CombatOther, Failure> {
    let other = declaration_defenders(named, defenders, false)?;
    if matches!(other, CombatOther::Defender { player: None, .. }) {
        return Err(named.gap("defender"));
    }
    Ok(other)
}

/// CR 508.1b: a count of creatures attacking "a planeswalker" uses a
/// singular destination for the same class the restriction names.
pub(crate) fn declaration_defenders(
    named: &mut impl Named,
    defenders: &[ast::CombatDefender],
    counted: bool,
) -> Result<CombatOther, Failure> {
    let (mut attacked, mut walkers_of) = (None, None);
    for defender in defenders {
        match defender {
            ast::CombatDefender::Player(p) if attacked.is_none() => {
                attacked = Some(named.player(&p.who)?);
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
                    _ => return Err(named.gap("defender")),
                };
                if filter.types.as_deref() != Some(&["planeswalker".to_owned()])
                    || filter.control != Some(ast::ObjectFilterControl::You)
                    || present_fields(filter).len() != 2
                {
                    return Err(named.gap("defender"));
                }
                walkers_of = Some(named.you());
            }
            _ => return Err(named.gap("defender")),
        }
    }
    if defenders.is_empty() {
        return Err(named.gap("defender"));
    }
    Ok(CombatOther::Defender {
        player: attacked,
        walkers_of,
    })
}

/// CR 509.1b: `act` is forbidden with creatures matching `filter` or, with
/// `except`, with all others.
pub(crate) fn cant_pair(act: CombatAct, filter: Pred, except: bool) -> CombatRule {
    CombatRule::Declare {
        act,
        other: CombatOther::Creatures { filter, except },
        says: CombatSays::Cant,
    }
}

/// The creatures a combat sentence describes ("Walls", "creatures with
/// flying"), read at each declaration after every layer (CR 613.11).
pub(crate) fn declaration_set(named: &impl Named, what: &ast::ObjectRef) -> Result<Pred, Failure> {
    let filter = match what {
        ast::ObjectRef::Each(x) => &x.filter,
        ast::ObjectRef::All(x) => &x.filter,
        other => return Err(named.gap(&format!("set:{}", variant(other)))),
    };
    lower_declaration_filter(filter).map_err(|e| named.gap(&format!("set:{}", e.reason)))
}

/// CR 609.4, 702.3b: "can attack as though it didn't have defender".
fn lacks_defender_to_attack(x: &ast::CombatRuleAsThough) -> bool {
    x.action == ast::CombatRuleAsThoughAction::Attack
        && matches!(&*x.pretense, ast::CombatPretense::Keyword(p)
            if p.pretend == ast::CombatPretenseKeywordPretend::LacksKeyword
                && p.of == ast::CombatPretenseKeywordOf::AffectedCreature
                && bare_keyword(&p.keyword, "defender"))
}
