//! Fixed and divided target groups, and acting on a whole group.

use super::super::{Failure, StepCx, lower_step, operand, reads_only};
use super::variable::variable_batch;
use super::{MAX_GROUP, divided_total, one_member};
use crate::ast;
use mtg_contracts::{
    Instruction, TargetDomain, TargetNumber,
    kir::{self, Context, Destination, PlayerExpr, SetExpr, TargetRoute, TargetUse, Verb},
};

/// Lower one step whose operand is a counted occurrence, or `None` when it
/// is not one. The group is the program's only target occurrence; a later
/// step may name the same occurrence again (one selection identity).
pub(in super::super) fn lower(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    // CR 601.2d: a divided total is fixed when the division is announced,
    // and each of its targets receives at least one.
    let divided = match divided_total(step) {
        Some(None) => return Err(operand("target", "divided:total")),
        Some(Some(total)) if total > MAX_GROUP => {
            return Err(operand("target", format!("divided:{total}")));
        }
        divided => divided.flatten(),
    };
    let Some((group, member)) = one_member(step) else {
        return variable_batch(cx, step);
    };
    if group.count > MAX_GROUP {
        return Err(operand(
            "target",
            format!("{}:{}", group.code(), group.count),
        ));
    }
    let number = TargetNumber::between(group.required, group.count);
    let shared = || operand("target", format!("{}:shared_announcement", group.code()));
    match cx.program.targets.as_mut_slice() {
        [] => {}
        [target] if target.selection_id == group.selection && target.number == number => {
            target.number = TargetNumber::default();
        }
        _ => return Err(shared()),
    }
    // CR 701.35a: a detained permanent is under two effects.
    let leaves = match &*member {
        ast::Effect::Detain(detain) => {
            reads_only(&member, &["what"])?;
            super::super::combat::detain(cx, &detain.what)?
        }
        _ => vec![lower_step(cx, &member)?],
    };
    let [target] = cx.program.targets.as_mut_slice() else {
        return Err(operand("target", format!("{}:shape", group.code())));
    };
    if target.selection_id != group.selection {
        return Err(operand("target", format!("{}:shape", group.code())));
    }
    target.number = number;
    if let Some(total) = divided {
        let verb = divide(cx, &leaves).ok_or_else(|| operand("target", "divided:shape"))?;
        if cx.program.division.is_some() {
            return Err(operand("target", "divided:shared"));
        }
        // The division is announced for object and any-target groups only.
        if !matches!(
            cx.program.targets[0].route(),
            Some(TargetRoute::Entity | TargetRoute::Object)
        ) {
            return Err(operand("target", "divided:route"));
        }
        cx.program.division = Some(kir::Division {
            total: kir::Amount::fixed(i64::from(total)),
        });
        return Ok(Some(vec![cx.act(verb)]));
    }
    // CR 608.2f: each leaf is one action over the group when it batches.
    let batched: Option<Vec<Instruction>> = leaves.iter().map(|leaf| batch(cx, leaf)).collect();
    // CR 608.2f, 603.2c: counters put on several targets are one placement.
    if matches!(step, ast::Effect::PutCounters(_)) && batched.is_none() {
        return Err(operand("target", "group:counters:leaf"));
    }
    // Damage dealt to the members apart would be one event per member
    // (CR 120.3).
    if matches!(step, ast::Effect::Damage(_)) && batched.is_none() && cx.context != Context::Spell {
        return Err(operand("target", format!("{}:damage_source", group.code())));
    }
    if matches!(step, ast::Effect::Destroy(action) if action.optional.is_some())
        || matches!(step, ast::Effect::ExchangeControl(action) if action.optional.is_some())
    {
        let Some([Instruction::Kernel { node, source_block }]) =
            batched.and_then(|actions| <[Instruction; 1]>::try_from(actions).ok())
        else {
            return Err(operand("target", "optional_group"));
        };
        return Ok(Some(vec![Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                up_to: false,
                node: Box::new(node),
            },
            source_block,
        }]));
    }
    // The leaves are said of every pick in turn, each effect over the group.
    let apart = |leaf: &Instruction| {
        let Instruction::Kernel { node, source_block } = leaf;
        let source_block = *source_block;
        let of = |member| node.of_member(0, member);
        (0..group.count)
            .map(move |member| Instruction::Kernel {
                node: of(member),
                source_block,
            })
            .collect::<Vec<_>>()
    };
    Ok(Some(batched.unwrap_or_else(|| {
        leaves.iter().flat_map(apart).collect()
    })))
}

/// CR 601.2d, 608.2b, 608.2f: the one damage event or counter placement over
/// the group, each legal pick given the share announced for it.
fn divide(cx: &StepCx<'_>, leaves: &[Instruction]) -> Option<Verb> {
    let [leaf] = leaves else {
        return None;
    };
    let mut whole = batch(cx, leaf)?.verb()?.clone();
    let share = kir::Amount::Var {
        of: kir::Ref::DividedShare { slot: 0 },
    };
    match &mut whole {
        Verb::Damage { hits, .. } => match hits.as_mut_slice() {
            [hit] => hit.amount = share,
            _ => return None,
        },
        Verb::PutCounters { parts } => match parts.as_mut_slice() {
            [part] if part.amount == kir::Amount::fixed(1) => part.amount = share,
            _ => return None,
        },
        _ => return None,
    }
    Some(whole)
}

/// CR 608.2f, 603.2c, 120.3, 613.7b: one instruction over several targets
/// affects every legal member at once, as one event or one effect with one
/// timestamp. The result must act on the whole group
/// (`Verb::batches_targets`); a leaf reading its own pick stays a leaf.
pub(super) fn batch(cx: &StepCx<'_>, leaf: &Instruction) -> Option<Instruction> {
    let graveyard = cx.program.targets[0].domain.is_graveyard();
    let any_target = cx.program.targets[0].domain == TargetDomain::AnyDamageTarget;
    if !graveyard
        && !any_target
        && !matches!(
            cx.program.targets[0].domain,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        )
    {
        return None;
    }
    // A read this action leaves as `own` is of one pick, not of the group.
    let own = TargetUse {
        slot: 0,
        member: Some(0),
    };
    let leaf = {
        let Instruction::Kernel { node, source_block } = leaf;
        Instruction::Kernel {
            node: node.of_member(0, 0),
            source_block: *source_block,
        }
    };
    let what = || SetExpr::group(0);
    let whole = match leaf.verb()? {
        verb if any_target && !matches!(verb, Verb::Damage { .. }) => None,
        Verb::Move {
            to: to @ Destination::Battlefield { .. },
            ..
        } if graveyard => Some(Verb::Move {
            what: what(),
            to: to.clone(),
        }),
        Verb::Move {
            to:
                to @ (Destination::Exile { .. }
                | Destination::OwnerHand
                | Destination::OwnerLibraryShuffled),
            ..
        } => Some(Verb::Move {
            what: what(),
            to: to.clone(),
        }),
        _ if graveyard => None,
        Verb::Tap { .. } => Some(Verb::Tap { what: what() }),
        Verb::Untap { .. } => Some(Verb::Untap { what: what() }),
        Verb::PhaseOut { .. } => Some(Verb::PhaseOut { what: what() }),
        Verb::ExchangeControl { .. } => Some(Verb::ExchangeControl { what: what() }),
        Verb::ClearStatus { status, .. } => Some(Verb::ClearStatus {
            what: what(),
            status: *status,
        }),
        // CR 701.10e, 608.2f: one placement across the legal targets.
        Verb::AddExistingCounters {
            players: None,
            amount,
            ..
        } if amount.reads_held_kind() => Some(Verb::AddExistingCounters {
            on: what(),
            players: None,
            amount: amount.clone(),
        }),
        Verb::Destroy {
            regeneration_forbidden: false,
            ..
        } => Some(Verb::Destroy {
            what: what(),
            regeneration_forbidden: false,
        }),
        verb if let Some(part) = verb.sole_counter_part() => Some(Verb::put_counters(
            what(),
            part.counter.clone(),
            part.amount.clone(),
        )),
        // CR 120.3: one damage event dealing the amount to each member.
        Verb::Damage { source, hits } => match hits.as_slice() {
            [kir::DamageHit { amount, .. }] => Some(Verb::Damage {
                source: *source,
                hits: vec![kir::DamageHit {
                    to: vec![kir::DamageTo::Objects { set: what() }],
                    amount: amount.clone(),
                }],
            }),
            _ => None,
        },
        // CR 611.2c, 613.7b: one continuous effect over the legal members.
        verb @ Verb::Continuous(kir::Lasting {
            hold: kir::Fixed { until, .. },
            changes,
        }) if verb.uniform_continuous().is_some() => Some(Verb::Continuous(kir::Lasting {
            hold: kir::Fixed {
                what: what(),
                until: until.clone(),
            },
            changes: changes.clone(),
        })),
        Verb::SetCombatRules {
            affects: kir::CombatScope::Target { .. },
            rules,
            until,
        } => Some(Verb::SetCombatRules {
            affects: kir::CombatScope::Target { target: what() },
            rules: rules.clone(),
            until: until.clone(),
        }),
        _ => None,
    }?;
    let read = kir::target_uses(&kir::Node::Do(whole.clone()));
    (whole.batches_targets() && !read.contains(&own)).then(|| cx.act(whole))
}
