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
    // CR 611.2a, 514.2, 800.4m: until cleanup, or until the controller's
    // next turn begins; the one duration mapping reads the printed words.
    let until = match super::continuous::until(cx, Some(duration), None) {
        Some(until @ (kir::Until::EndOfTurn | kir::Until::ControllerNextTurn)) => until,
        _ => return Err(operand("duration", variant(duration))),
    };
    restrict(cx, what, restriction, until)
}

/// CR 611.2a,c: `restriction` on the printed recipient for `until`. A named
/// permanent is restricted whenever it is a creature that could be declared
/// (CR 508.1a, 509.1a), so a target need only be a permanent.
fn restrict(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    restriction: CombatRequirement,
    until: kir::Until,
) -> Result<Instruction, Failure> {
    let target = |slot| CombatProhibitionScope::Target {
        target: kir::Ref::Target { slot },
    };
    let affects = match what {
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
    // CR 611.2a: a class of creatures is restricted until cleanup only.
    if !affects.admits_until(&until) {
        return Err(operand("duration", "class_until_next_turn"));
    }
    Ok(cx.act(Verb::RestrictCombat {
        affects,
        restriction,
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
    uncounted(cx)?;
    // "Detain each …" captures a set, not a target (Lavinia of the Tenth).
    let ast::ObjectRef::Target(_) = what else {
        return Err(operand("detain_recipient", variant(what)));
    };
    let until = kir::Until::ControllerNextTurn;
    let combat = restrict(
        cx,
        what,
        CombatRequirement::CantAttackOrBlock,
        until.clone(),
    )?;
    let Some(Verb::RestrictCombat {
        affects: CombatProhibitionScope::Target { target },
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
