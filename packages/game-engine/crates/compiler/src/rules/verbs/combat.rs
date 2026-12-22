//! CR 611.2a,c, 508.1c, 509.1b: temporary combat restrictions and attacking entrants (CR 508.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{CombatAct, CombatObstacle, CombatRule, CombatSays, CombatScope};

/// CR 508.4, 608.2c: "that player" is the current player-group member
/// or the attacked player. A printed alternative restricts the controller's
/// choice to that same player and their planeswalkers.
pub(super) fn entry_defender(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    or_planeswalker: bool,
) -> Option<kir::AttackEntry> {
    if !matches!(who, ast::PlayerRef::ThatPlayer(_)) {
        return None;
    }
    let PlayerExpr::Is {
        who:
            player @ (Ref::BoundVar { .. }
            | Ref::EventPlayer {
                role: kir::EventPlayerRole::DefendingPlayer,
            }),
    } = pilot_player(cx, who).ok()?
    else {
        return None;
    };
    Some(if or_planeswalker {
        kir::AttackEntry::Chosen {
            player: Some(player),
        }
    } else {
        kir::AttackEntry::Player { player }
    })
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    action: &ast::CantAction,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let rules = crate::rules::banned(action).ok_or_else(|| step("cant", &variant(action)))?;
    // CR 611.2a: the one duration mapping reads the printed words; the
    // checker admits each scope's durations
    // (`CombatScope::admits_until`).
    let until = super::continuous::until(cx, Some(duration), None)
        .ok_or_else(|| operand("duration", variant(duration)))?;
    restrict(cx, what, rules, until)
}

/// CR 611.2a,c: `rules` on the printed recipient for `until`. A named
/// permanent is restricted whenever it is a creature that could be declared
/// (CR 508.1a, 509.1a), so a target need only be a permanent.
fn restrict(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    rules: Vec<CombatRule>,
    until: kir::Until,
) -> Result<Instruction, Failure> {
    let named = |object| CombatScope::Target {
        target: kir::SetExpr::One { object },
    };
    let target = |slot| named(kir::Ref::Target { slot });
    let affects = match what {
        // CR 608.2c: "those creatures" an earlier step acted on.
        _ if let Some(target) = card_result::acted_selection(cx, what)? => {
            CombatScope::Target { target }
        }
        ast::ObjectRef::Target(_) => {
            target(printed_target(cx, what, TargetRequirement::Permanent)?)
        }
        ast::ObjectRef::Each(_) | ast::ObjectRef::All(_) => class(what)?,
        // CR 508.1a, 509.1a: only a creature is declared, so the source's
        // restriction binds whenever it is one.
        ast::ObjectRef::This(_)
            if crate::references::names_source(what) && cx.context != Context::Spell =>
        {
            named(kir::Ref::Source)
        }
        ast::ObjectRef::Variant29(_) | ast::ObjectRef::Fortified(_) => named(
            attached_host(cx, what, TargetRequirement::AdmittedCreature)?
                .expect("an attached host"),
        ),
        // CR 400.7: the permanent a pronoun names, never a moved one. Only
        // an announced target, the source or the attached host passes the
        // check; another referent (a trigger's event object) is refused there.
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => named(referent::permanent(cx, what)?),
        other => return Err(operand("cant_recipient", variant(other))),
    };
    // CR 611.2a: a class of creatures is restricted until cleanup only.
    if !affects.admits_until(&until) {
        return Err(operand("duration", "class_until_next_turn"));
    }
    Ok(cx.act(Verb::SetCombatRules {
        affects,
        rules,
        until,
    }))
}

/// CR 701.35a: "detain target permanent": until the detaining ability's
/// controller's next turn, that permanent can't attack or block and its
/// activated abilities can't be activated. Detain is two rule changes on
/// one announced permanent, so it lowers to a combat restriction and an
/// installed activation ban that name the same slot and duration; each
/// stands alone (CR 611.2c). Every announced member of a counted
/// occurrence is lowered here once (`target_group`).
pub(super) fn detain(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Vec<Instruction>, Failure> {
    // "Detain each …" captures a set, not a target (Lavinia of the Tenth).
    let ast::ObjectRef::Target(_) = what else {
        return Err(operand("detain_recipient", variant(what)));
    };
    let until = kir::Until::ControllerNextTurn;
    let combat = restrict(
        cx,
        what,
        vec![
            CombatRule::cant(CombatAct::Attack),
            CombatRule::cant(CombatAct::Block),
        ],
        until.clone(),
    )?;
    let Some(Verb::SetCombatRules {
        affects:
            CombatScope::Target {
                target: kir::SetExpr::One { object: target },
            },
        ..
    }) = combat.verb()
    else {
        return Err(operand("detain_recipient", "target"));
    };
    let ban = cx.act(Verb::InstallRule {
        rule: kir::InstallableRule::Activation(kir::ActivationProhibition {
            affects: *target,
            abilities: kir::ActivationBan::All,
        }),
        until,
    });
    Ok(vec![combat, ban])
}

/// CR 508.1d, 609.4, 611.2c: "attacks this turn if able" and "can attack
/// this turn as though it didn't have defender" on one announced or named
/// creature, the ability's own source, or a class read at each declaration.
pub(super) fn lower_rule(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    rule: &ast::CombatRule,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    use ast::CombatRule as C;
    let reject = || step("combat-rule", &variant(rule));
    let rules = vec![match rule {
        C::AttackRequirement(x)
            if x.frequency == ast::CombatRuleAttackRequirementFrequency::EachCombat
                && x.defender.is_none()
                && x.when_attacking.is_none()
                && x.condition.is_none()
                && x.condition_kind.is_none() =>
        {
            CombatRule::any(CombatAct::Attack, CombatSays::Must)
        }
        C::AsThough(x)
            if x.condition.is_none()
                && x.condition_kind.is_none()
                && x.defenders.is_none()
                && x.attackers.is_none()
                && crate::rules::lacks_defender_to_attack(x) =>
        {
            CombatRule::any(
                CombatAct::Attack,
                CombatSays::Despite {
                    obstacle: CombatObstacle::Defender,
                },
            )
        }
        _ => return Err(reject()),
    }];
    match duration {
        ast::Duration::EndOfTurn(_) | ast::Duration::ThisTurn(_) => {}
        other => return Err(operand("duration", variant(other))),
    }
    let target = match what {
        ast::ObjectRef::Target(_) => kir::Ref::Target {
            slot: printed_target(cx, what, TargetRequirement::AdmittedCreature)?,
        },
        // CR 508.1a, 508.1d: a requirement binds the source whenever it is a
        // creature that could be declared.
        ast::ObjectRef::This(_)
            if crate::references::names_source(what) && cx.context != Context::Spell =>
        {
            kir::Ref::Source
        }
        ast::ObjectRef::Variant29(_) | ast::ObjectRef::Fortified(_) => {
            attached_host(cx, what, TargetRequirement::AdmittedCreature)?.expect("an attached host")
        }
        // CR 400.7: the permanent a pronoun names, never a moved one. Only
        // an announced target, the source or the attached host passes the
        // check; another referent (a trigger's event object) is refused there.
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, what)?,
        ast::ObjectRef::Each(_) | ast::ObjectRef::All(_) => {
            return Ok(cx.act(Verb::SetCombatRules {
                affects: class(what)?,
                rules,
                until: kir::Until::EndOfTurn,
            }));
        }
        other => return Err(operand("combat_rule_recipient", variant(other))),
    };
    Ok(cx.act(Verb::SetCombatRules {
        affects: CombatScope::Target {
            target: kir::SetExpr::One { object: target },
        },
        rules,
        until: kir::Until::EndOfTurn,
    }))
}

/// CR 508.1c, 608.2c, 611.2b: "each of those creatures can't attack you [or
/// planeswalkers you control] for as long as it has a [kind] counter on it",
/// on the creatures the enclosing choice chose. The archive records the
/// bound as the rule's condition; `compose::printed` certifies that it reads
/// "as long as", not "if".
pub(super) fn cant_attack_you(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    rule: &ast::CombatRuleAttackRestriction,
) -> Result<Instruction, Failure> {
    let reject = |detail: &str| step("combat-rule:attack-restriction", detail);
    let target = crate::operands::chosen_objects(what).ok_or_else(|| reject("recipient"))?;
    let other = crate::rules::attack_defenders(&rule.defenders).map_err(|_| reject("defender"))?;
    let (Some(condition), Some(ast::SentenceConditionKind::If)) =
        (rule.condition.as_deref(), rule.condition_kind)
    else {
        return Err(reject("duration"));
    };
    let until = super::continuous::as_long_as(cx, condition, Some(&target))
        .map(|cond| kir::Until::AsLongAs { cond })
        .ok_or_else(|| reject("duration"))?;
    // CR 109.5: "you" is the resolving effect's controller.
    let rule = CombatRule::Declare {
        act: CombatAct::Attack,
        other,
        says: CombatSays::Cant,
    }
    .bind(|_| Ok::<_, Failure>(PlayerExpr::you(cx.context)))?;
    let affects = CombatScope::Target { target };
    if !affects.admits_until(&until) {
        return Err(reject("duration"));
    }
    Ok(cx.act(Verb::SetCombatRules {
        affects,
        rules: vec![rule],
        until,
    }))
}

/// CR 611.2c, 109.5: a class is read at each declaration with "you" as the
/// spell or ability's controller, so it lowers as a combat filter does.
fn class<T>(what: &ast::ObjectRef) -> Result<CombatScope<T>, Failure> {
    let filter = match what {
        ast::ObjectRef::Each(set) => &set.filter,
        ast::ObjectRef::All(set) => &set.filter,
        _ => unreachable!("a class recipient"),
    };
    Ok(CombatScope::Matching {
        filter: lower_declaration_filter(filter)?,
    })
}
