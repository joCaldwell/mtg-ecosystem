//! CR 611.2a,c, 508.1c, 509.1b: temporary combat restrictions and attacking entrants (CR 508.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::rules::{Named, attack_defenders, creatures_of, declared, declared_by_players};
use kir::{CombatAct, CombatRule, CombatSays, CombatScope};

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

/// CR 109.5, 608.2c: an instruction's "you" is its controller; it can name
/// any player or permanent the instruction reads.
impl Named for StepCx<'_> {
    fn gap(&self, detail: &str) -> Failure {
        step("combat-rule", detail)
    }

    fn you(&self) -> PlayerExpr {
        PlayerExpr::you(self.context)
    }

    fn lasting(&self) -> bool {
        false
    }

    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        let who = pilot_player(self, who)?;
        Ok(if who == PlayerExpr::opponents_of(self.you()) {
            PlayerExpr::each_other_than(self.you())
        } else {
            who
        })
    }

    fn creature(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        permanent(self, what)
    }

    fn x(&mut self) -> Option<kir::Amount> {
        Some(self.bound_x().unwrap_or_else(kir::Amount::announced_x))
    }

    fn cost(&self, _: &ast::Amount, _: bool) -> Result<kir::Amount, Failure> {
        Err(self.gap("declaration-cost:amount"))
    }
}

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    action: &ast::CantAction,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let rules = crate::rules::banned(action).ok_or_else(|| step("cant", &variant(action)))?;
    let affects = affected(cx, what)?;
    lasting(cx, affects, rules, duration, None)
}

/// CR 611.2a,c: whom a restriction affects. A named permanent is affected
/// whenever it is a creature that could be declared (CR 508.1a, 509.1a), so
/// a target need only be a permanent.
fn affected(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<CombatScope<kir::SetExpr>, Failure> {
    // CR 608.2c: the permanents of an earlier step.
    if let Some(target) = named::live(cx, what)? {
        return Ok(CombatScope::Target { target });
    }
    // CR 611.2c, 109.5: a class is read at each declaration with "you" as
    // the spell or ability's controller, as a combat filter is.
    let printed = match what {
        ast::ObjectRef::Each(set) => &set.filter,
        ast::ObjectRef::All(set) => &set.filter,
        one => {
            return Ok(CombatScope::Target {
                target: kir::SetExpr::One {
                    object: permanent(cx, one)?,
                },
            });
        }
    };
    // CR 608.2c: whose creatures they are, and which one they are not.
    let whose = printed.controlled_by.is_some()
        || printed.control == Some(ast::ObjectFilterControl::ThatPlayer);
    let of = match whose {
        true => crate::operands::printed_controller(printed, &mut cx.at(None))?,
        false => None,
    };
    let except = referent::excluded_other(cx, printed)?;
    let mut filter = (**printed).clone();
    if of.is_some() {
        (filter.control, filter.controlled_by) = (None, None);
    }
    if except.is_some() {
        filter.other = None;
    }
    let filter = crate::references::copied(printed.as_ref(), filter);
    if crate::operands::ambiguous_nouns(&filter) {
        return Err(operand("describe", "postmodified_alternatives"));
    }
    Ok(CombatScope::Matching {
        filter: Printed::rule()
            .lasting_if(false)
            .describe(&filter, Thing::Permanent)?,
        of,
        except,
    })
}

/// CR 508.1c-d, 509.1b, 611.2c: a rule on the declarations of the players
/// `who` names.
pub(super) fn player_rule(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    rule: &ast::PlayerCombatRule,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    let turn = next_turn_of(cx, duration)?;
    let who = pilot_player(cx, who)?;
    let rules = vec![declared_by_players(cx, rule)?];
    let (filter, of) = if who == PlayerExpr::opponents_of(cx.you()) {
        // A class's "you" is the saved controller, read at each declaration.
        let you = PlayerExpr::static_controller();
        (creatures_of(PlayerExpr::opponents_of(you)), None)
    } else if who.is_group() {
        (creatures_of(who), None)
    } else {
        (kir::Pred::creature(), Some(who))
    };
    let affects = CombatScope::Matching {
        filter,
        of,
        except: None,
    };
    lasting(cx, affects, rules, duration, turn)
}

fn permanent(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Ref, Failure> {
    Ok(match what {
        ast::ObjectRef::Target(_) => Ref::Target {
            slot: printed_target(cx, what, TargetRequirement::Permanent)?,
            member: None,
        },
        // CR 508.1a, 509.1a: only a creature is declared, so a rule about
        // the source binds whenever it is one.
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
            if crate::references::names_source(what) && cx.context != Context::Spell =>
        {
            Ref::Source
        }
        ast::ObjectRef::Variant29(_) | ast::ObjectRef::Fortified(_) => {
            attached_host(cx, what, TargetRequirement::AdmittedCreature)?.expect("an attached host")
        }
        // CR 400.7: the permanent a pronoun names, never a moved one.
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) | ast::ObjectRef::ChoiceResult(_) => {
            referent::permanent(cx, what)?
        }
        other => return Err(operand("combat_rule_recipient", variant(other))),
    })
}

/// CR 601.2c, 611.2a: the player in "during [target player]'s next turn",
/// printed first, so announced before the rule that says "that player".
fn next_turn_of(
    cx: &mut StepCx<'_>,
    duration: &ast::Duration,
) -> Result<Option<PlayerExpr>, Failure> {
    match duration {
        ast::Duration::DuringNextTurnOf(turn) => pilot_player(cx, &turn.who).map(Some),
        _ => Ok(None),
    }
}

/// CR 611.2a: the one duration mapping reads the printed words, and
/// `Until::admits` admits each scope's durations. An effect during the next
/// turn of `turn` is only about that one player's creatures.
fn lasting(
    cx: &mut StepCx<'_>,
    affects: CombatScope<kir::SetExpr>,
    rules: Vec<CombatRule>,
    duration: &ast::Duration,
    turn: Option<PlayerExpr>,
) -> Result<Instruction, Failure> {
    let named = match &affects {
        CombatScope::Target { target } => Some(target),
        CombatScope::Matching { .. } => None,
    };
    let until = match (&turn, &affects) {
        (Some(turn), CombatScope::Matching { of: Some(of), .. })
            if of == turn && matches!(of, PlayerExpr::Is { .. }) && *of != cx.you() =>
        {
            Some(kir::Until::DuringNextTurn)
        }
        (Some(_), _) => None,
        (None, _) => super::continuous::until(cx, Some(duration), named),
    };
    let until = until
        .filter(|until| until.admits(&kir::Lasts::Combat(affects.hold())))
        .ok_or_else(|| operand("duration", variant(duration)))?;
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
    let target = permanent(cx, what)?;
    let combat = cx.act(Verb::SetCombatRules {
        affects: CombatScope::Target {
            target: kir::SetExpr::One { object: target },
        },
        rules: vec![
            CombatRule::cant(CombatAct::Attack),
            CombatRule::cant(CombatAct::Block),
        ],
        until: until.clone(),
    });
    let ban = cx.act(Verb::InstallRule {
        rule: kir::InstallableRule::Activation(kir::ActivationProhibition {
            affects: target,
            abilities: kir::ActivationBan::All,
        }),
        until,
    });
    Ok(vec![combat, ban])
}

/// CR 508.1c-d, 509.1b-c, 611.2c: what a combat sentence says of the
/// permanents it names or of a class read at each declaration.
pub(super) fn lower_rule(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    rule: &ast::CombatRule,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    if crate::rules::combat_condition(rule) != (None, None) {
        return Err(step("combat-rule", "condition"));
    }
    let turn = next_turn_of(cx, duration)?;
    // CR 601.2c: targets are announced in printed order, the creature that
    // acts before the one it acts on.
    let first = match what {
        ast::ObjectRef::Target(_) => Some(affected(cx, what)?),
        _ => None,
    };
    let (on, rules) = declared(cx, what, rule)?;
    let affects = match first {
        Some(affects) => affects,
        None => affected(cx, on)?,
    };
    lasting(cx, affects, rules, duration, turn)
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
    let other = attack_defenders(cx, &rule.defenders).map_err(|_| reject("defender"))?;
    let (Some(condition), Some(ast::SentenceConditionKind::If)) =
        (rule.condition.as_deref(), rule.condition_kind)
    else {
        return Err(reject("duration"));
    };
    let until = super::continuous::as_long_as(cx, condition, Some(&target))
        .map(|cond| kir::Until::AsLongAs { cond })
        .ok_or_else(|| reject("duration"))?;
    let rule = CombatRule::Declare {
        act: CombatAct::Attack,
        other,
        says: CombatSays::Cant,
    };
    let affects = CombatScope::Target { target };
    if !until.admits(&kir::Lasts::Combat(affects.hold())) {
        return Err(reject("duration"));
    }
    Ok(cx.act(Verb::SetCombatRules {
        affects,
        rules: vec![rule],
        until,
    }))
}
