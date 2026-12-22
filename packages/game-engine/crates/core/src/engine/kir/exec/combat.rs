//! CR 608.2b, 611.2c, 514.2: a resolved combat rule follows either
//! the legal target incarnation or the current members of a stated class.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{CombatRule, CombatScope as Scope, PlayerExpr, SetExpr, Until};

impl RulesTxn {
    /// The stored effects one resolving `SetCombatRules` creates: none,
    /// one, or one per legal member of a variable occurrence.
    #[inline]
    pub(in crate::engine) fn combat_rule_kinds(
        &self,
        frame: &Resolving,
        task: Option<&super::super::Task>,
        affects: &Scope<SetExpr>,
        rules: &[CombatRule],
    ) -> Result<Vec<ResolvedEffectKind>, String> {
        combat_rule_kinds(self, frame, task, affects, rules)
    }

    #[inline]
    pub(in crate::engine) fn kernel_set_combat_rules(
        &mut self,
        frame: Resolving,
        affects: &Scope<SetExpr>,
        rules: &[CombatRule],
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_set_combat_rules(self, frame, affects, rules, until, source_block)
    }
}

fn combat_rule_kinds(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&super::super::Task>,
    affects: &Scope<SetExpr>,
    rules: &[CombatRule],
) -> Result<Vec<ResolvedEffectKind>, String> {
    let bound = |rule: &CombatRule| {
        rule.bind(|player| {
            let player = match player {
                PlayerExpr::Is {
                    who: Ref::BoundVar { id },
                } => {
                    super::super::control::bound_player(task.ok_or("missing player action")?, *id)?
                }
                // CR 109.5: "you" is the effect's own controller.
                PlayerExpr::Is {
                    who: Ref::Controller { .. },
                } => txn.entry(frame.stack_id)?.controller,
                _ => return Err("unaudited combat rule player".to_owned()),
            };
            Ok(combat::BoundPlayer::Is(player))
        })
    };
    let rules: Vec<_> = rules.iter().map(bound).collect::<Result<_, _>>()?;
    let kind = |affects| ResolvedEffectKind::Combat {
        affects,
        rules: rules.clone(),
    };
    let object = match affects {
        Scope::Target {
            target: SetExpr::One { object },
        } => object,
        // CR 601.2c, 608.2b, 611.2c: each legal member of a variable
        // occurrence still on the battlefield is restricted alone, as a
        // counted occurrence restricts each member.
        Scope::Target {
            target: SetExpr::Targets { slots },
        } => {
            return Ok(txn
                .legal_kernel_object_targets(frame, slots)?
                .into_iter()
                .filter(|object| txn.is_battlefield_object(*object))
                .map(|target| kind(Scope::Target { target }))
                .collect());
        }
        Scope::Matching { filter } => {
            return Ok(vec![kind(Scope::Matching {
                filter: filter.clone(),
            })]);
        }
        Scope::Target {
            target:
                SetExpr::Pool {
                    pool: Ref::StepResult { step, .. },
                },
        } => {
            let task = task.ok_or("missing member result")?;
            return Ok(txn
                .step_objects(task, *step)?
                .into_iter()
                .filter(|&target| txn.is_battlefield_object(target))
                .map(|target| kind(Scope::Target { target }))
                .collect());
        }
        // CR 608.2c-d, 611.2c: each object the enclosing choice chose that is
        // still on the battlefield, restricted alone.
        Scope::Target {
            target:
                chosen @ SetExpr::Pool {
                    pool: Ref::BoundVar { .. },
                },
        } => {
            let task = task.ok_or("missing chosen objects")?;
            let Resolved::Present(objects) = txn.evaluated_objects(task, chosen)? else {
                return Ok(vec![]);
            };
            return Ok(objects
                .into_iter()
                .filter(|&target| txn.is_battlefield_object(target))
                .map(|target| kind(Scope::Target { target }))
                .collect());
        }
        Scope::Target { .. } => return Err("unaudited combat prohibition target".into()),
    };
    let object = match object {
        Ref::Target { slot } => {
            let slot = *slot as usize;
            if frame.legal_targets.get(slot) != Some(&true) {
                return Ok(vec![]);
            }
            // CR 608.2b, 400.7: the saved legality is the printed filter's
            // recheck as resolution starts; the bound incarnation must still
            // be on the battlefield. Whether it is a creature is read when
            // it would attack or block (CR 611.2c, 508.1a, 509.1a).
            *txn.bound_object_target(txn.entry(frame.stack_id)?, slot)
                .ok_or("missing combat prohibition target")?
        }
        // CR 611.2c, 400.7: the ability's own source, while that
        // incarnation remains on the battlefield. The affected object is
        // fixed now; the rule asks it to be a creature only when it would
        // attack or block (CR 508.1a, 509.1a), not when the effect begins.
        Ref::Source => txn.entry(frame.stack_id)?.source_id()?,
        // CR 301.5f, 303.4m, 608.2h: the host the source is attached
        // to, or was attached to when it left; nothing when that host
        // is no longer the same battlefield object (CR 400.7). As for
        // the source, CR 611.2c fixes the host whether or not it is a
        // creature now.
        Ref::AttachedTo => match txn.source_host(txn.entry(frame.stack_id)?)? {
            Some(object) => object,
            None => return Ok(vec![]),
        },
        _ => return Err("unaudited combat prohibition target".into()),
    };
    Ok(if txn.is_battlefield_object(object) {
        vec![kind(Scope::Target { target: object })]
    } else {
        vec![]
    })
}
fn kernel_set_combat_rules(
    txn: &mut RulesTxn,
    frame: Resolving,
    affects: &Scope<SetExpr>,
    rules: &[CombatRule],
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    let kinds = txn.combat_rule_kinds(&frame, None, affects, rules)?;
    txn.commit_rule_effects(frame, kinds, until, source_block)
}
