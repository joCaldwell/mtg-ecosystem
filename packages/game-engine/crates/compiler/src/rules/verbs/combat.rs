//! CR 611.2a,c, 508.1c, 509.1b: temporary combat restrictions.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use kir::{CombatProhibitionScope, CombatRequirement};

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    action: &ast::CantAction,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    use ast::CantAction as A;
    let restriction = match action {
        A::Attack => CombatRequirement::CantAttack,
        A::Block => CombatRequirement::CantBlock,
        A::AttackOrBlock => CombatRequirement::CantAttackOrBlock,
        A::BeBlocked => CombatRequirement::CantBeBlocked,
        other => return Err(step("cant", &variant(other))),
    };
    // CR 611.2a-b: until cleanup or until the controller's next turn,
    // read through the continuous-effect duration table; the checker admits
    // each scope's subset (`CombatProhibitionScope::admits_until`).
    let until = match super::continuous::until(cx, Some(duration), None) {
        Some(until @ (kir::Until::EndOfTurn | kir::Until::ControllerNextTurn)) => until,
        _ => return Err(operand("duration", variant(duration))),
    };
    let target = |slot| CombatProhibitionScope::Target {
        target: kir::Ref::Target { slot },
    };
    let affects = match what {
        // CR 611.2c, 508.1a, 509.1a: any announced permanent; it is
        // restricted whenever it is a creature that would attack or block.
        ast::ObjectRef::Target(_) => target(bind_printed_target(
            cx.program,
            cx.slots,
            what,
            TargetRequirement::Permanent,
        )?),
        ast::ObjectRef::Each(_) | ast::ObjectRef::All(_) => {
            let set = lower_board_set(what, cx.context)?;
            match set.filter().map(|filter| filter.0.as_slice()) {
                Some(
                    [
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                    ],
                ) => CombatProhibitionScope::Creatures {},
                Some(
                    [
                        Atom::Type {
                            kind: CardKind::Creature,
                        },
                        Atom::NotKeyword {
                            keyword: KeywordAbility::Flying,
                        },
                    ],
                ) => CombatProhibitionScope::CreaturesWithoutFlying {},
                _ => return Err(operand("cant_recipient", "battlefield_filter")),
            }
        }
        // CR 508.1a, 509.1a: only a creature is declared, so the source's
        // restriction binds whenever it is one.
        ast::ObjectRef::This(_)
            if crate::references::names_source(what) && cx.context != Context::Spell =>
        {
            CombatProhibitionScope::Target {
                target: kir::Ref::Source,
            }
        }
        ast::ObjectRef::Variant29(_) | ast::ObjectRef::Fortified(_) => {
            CombatProhibitionScope::Target {
                target: attached_host(cx, what, TargetRequirement::AdmittedCreature)?
                    .expect("an attached host"),
            }
        }
        other => return Err(operand("cant_recipient", variant(other))),
    };
    Ok(cx.act(Verb::RestrictCombat {
        affects,
        restriction,
        until,
    }))
}

/// CR 508.1d, 609.4, 611.2c: "attacks this turn if able" and "can attack
/// this turn as though it didn't have defender" on one announced creature
/// or the ability's own source.
pub(super) fn lower_rule(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    rule: &ast::CombatRule,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    use ast::CombatRule as C;
    let reject = || step("combat-rule", &variant(rule));
    let restriction = match rule {
        C::AttackRequirement(x)
            if x.frequency == ast::CombatRuleAttackRequirementFrequency::EachCombat
                && x.defender.is_none()
                && x.when_attacking.is_none()
                && x.condition.is_none()
                && x.condition_kind.is_none() =>
        {
            CombatRequirement::AttackEachCombat
        }
        C::AsThough(x)
            if x.condition.is_none()
                && x.condition_kind.is_none()
                && x.defenders.is_none()
                && x.attackers.is_none()
                && crate::rules::lacks_defender_to_attack(x) =>
        {
            CombatRequirement::AttackAsThoughNoDefender
        }
        _ => return Err(reject()),
    };
    match duration {
        ast::Duration::EndOfTurn(_) | ast::Duration::ThisTurn(_) => {}
        other => return Err(operand("duration", variant(other))),
    }
    let target = match what {
        ast::ObjectRef::Target(_) => kir::Ref::Target {
            slot: bind_printed_target(
                cx.program,
                cx.slots,
                what,
                TargetRequirement::AdmittedCreature,
            )?,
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
        other => return Err(operand("combat_rule_recipient", variant(other))),
    };
    Ok(cx.act(Verb::RestrictCombat {
        affects: CombatProhibitionScope::Target { target },
        restriction,
        until: kir::Until::EndOfTurn,
    }))
}
