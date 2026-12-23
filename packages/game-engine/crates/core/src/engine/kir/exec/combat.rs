//! CR 608.2b, 611.2c, 514.2: a resolved combat rule follows either
//! the legal target incarnation or the current members of a stated class.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use crate::engine::combat::BoundPlayer;
use mtg_contracts::kir::{
    CombatRule, CombatSays, CombatScope as Scope, PlayerExpr, SetExpr, Until,
};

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
    // CR 608.2b, 608.2h: a rule about a player or permanent that is gone, or
    // was an illegal target, says nothing.
    let one_player = |one: &PlayerExpr| match super::super::control::denoted_players_in_frame(
        txn, frame, task, one,
    )
    .map_err(Some)?
    {
        Resolved::Present(players) => match players.as_slice() {
            [player] => Ok(*player),
            [] => Err(None),
            _ => Err(Some("one player expected in a combat rule".to_owned())),
        },
        Resolved::Absent(_) => Err(None),
    };
    let mut live = vec![];
    for rule in rules {
        let bound = rule.bind(
            |player| BoundPlayer::bind(player, one_player),
            |object| rule_object(txn, frame, object).map_err(Some)?.ok_or(None),
        );
        match bound {
            Ok(mut rule) => {
                if let CombatRule::Declare {
                    says:
                        CombatSays::Price {
                            mana, multiplier, ..
                        },
                    ..
                } = &mut rule
                    && let Some(by) = multiplier.take()
                {
                    // CR 107.3a, 608.2h: the announced X is fixed now, and a
                    // price of {0} is no price.
                    *mana = mana.times(&txn.kernel_amount(frame, &by)?)?;
                    if mana.generic == Quantity::zero() && mana.colored.is_empty() {
                        continue;
                    }
                }
                live.push(rule);
            }
            Err(None) => {}
            Err(Some(error)) => return Err(error),
        }
    }
    let rules = live;
    if rules.is_empty() {
        return Ok(vec![]);
    }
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
        Scope::Matching { filter, of, except } => {
            let of = match of.as_ref().map(one_player).transpose() {
                Ok(of) => of,
                Err(None) => return Ok(vec![]),
                Err(Some(error)) => return Err(error),
            };
            // CR 608.2h: with the excepted creature gone, all are others.
            let except = match except {
                Some(object) => rule_object(txn, frame, object)?,
                None => None,
            };
            return Ok(vec![kind(Scope::Matching {
                filter: filter.clone(),
                of,
                except,
            })]);
        }
        Scope::Target {
            target:
                SetExpr::Past {
                    of: Past::Kept { id },
                    ..
                },
        } => {
            let task = task.ok_or("missing member result")?;
            return Ok(txn
                .kept_objects(task, *id)?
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
    Ok(rule_object(txn, frame, object)?
        .map(|target| kind(Scope::Target { target }))
        .into_iter()
        .collect())
}

/// CR 611.2c, 400.7: the one permanent an instruction names, while that
/// incarnation remains on the battlefield. It is fixed now; whether it is a
/// creature is read when it would attack or block (CR 508.1a, 509.1a).
fn rule_object(
    txn: &RulesTxn,
    frame: &Resolving,
    object: &Ref,
) -> Result<Option<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let object = match object {
        // CR 608.2b: the saved legality is the printed filter's recheck as
        // resolution starts.
        Ref::Target { slot } => {
            let slot = *slot as usize;
            if frame.legal_targets.get(slot) != Some(&true) {
                return Ok(None);
            }
            Some(
                *txn.bound_object_target(entry, slot)
                    .ok_or("missing combat rule target")?,
            )
        }
        Ref::Source => Some(entry.source_id()?),
        // CR 301.5f, 303.4m, 608.2h: the host the source is attached to, or
        // was attached to when it left.
        Ref::AttachedTo => txn.source_host(entry)?,
        // CR 603.2: the permanent the trigger's event names.
        Ref::EventObject { role } => entry.kind.event_binding()?.live_object(txn, *role)?,
        _ => return Err("unaudited combat rule object".into()),
    };
    Ok(object.filter(|object| txn.is_battlefield_object(*object)))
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
