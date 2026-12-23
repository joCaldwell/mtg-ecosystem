//! Fixed and divided counted target-group lowering, counter placement, and simultaneous batching.

use super::super::{Failure, StepCx, lower_step, operand, reads_only};
use super::variable::variable_batch;
use super::{MAX_GROUP, divided_total, members};
use crate::ast;
use mtg_contracts::{
    Instruction, TargetDomain,
    kir::{self, Context, Destination, PlayerExpr, SetExpr, Verb},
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
    let Some((group, steps)) = members(step) else {
        return variable_batch(cx, step);
    };
    // CR 608.2f, 603.2c: counters put on each of several targets are one
    // simultaneous placement event over the group's legal members.
    let counters = matches!(step, ast::Effect::PutCounters(_));
    if group.count > MAX_GROUP {
        return Err(operand(
            "target",
            format!("{}:{}", group.code(), group.count),
        ));
    }
    let identities: Vec<String> = (0..group.count).map(|i| group.identity(i)).collect();
    let rebound = cx
        .program
        .targets
        .iter()
        .map(|t| &t.selection_id)
        .eq(identities.iter());
    if !(cx.program.targets.is_empty()
        || rebound && cx.program.minimum_target_count() as u32 == group.required)
    {
        return Err(operand(
            "target",
            format!("{}:shared_announcement", group.code()),
        ));
    }
    for target in &mut cx.program.targets {
        target.announcement.optional = false;
    }
    // CR 701.35a: a detained member is two leaves, each on its own slot.
    // The leaves are emitted in runs of one per member (every combat half,
    // then every ban), so each run is one order-free action over the group.
    let mut runs: Vec<Vec<Instruction>> = vec![];
    for (index, member) in steps.iter().enumerate() {
        let instructions = match &**member {
            ast::Effect::Detain(detain) => {
                reads_only(member, &["what"])?;
                super::super::combat::detain(cx, &detain.what)?
            }
            _ => vec![lower_step(cx, member)?],
        };
        if index == 0 {
            runs.resize_with(instructions.len(), Vec::new);
        } else if instructions.len() != runs.len() {
            return Err(operand("target", format!("{}:leaf", group.code())));
        }
        // Each member reads exactly its own slot as independent leaves.
        for (run, instruction) in runs.iter_mut().zip(instructions) {
            let Instruction::Kernel { node, .. } = &instruction;
            if node.group_leaf_slot() != Some(index as u32)
                || cx.program.targets.len() <= index
                || cx.program.targets[index].selection_id != identities[index]
            {
                return Err(operand("target", format!("{}:leaf", group.code())));
            }
            run.push(instruction);
        }
    }
    if cx.program.targets.len() != group.count as usize || cx.program.target_group().is_none() {
        return Err(operand("target", format!("{}:shape", group.code())));
    }
    for (index, target) in cx.program.targets.iter_mut().enumerate() {
        target.announcement.optional = index as u32 >= group.required;
    }
    if counters {
        let out: Vec<Instruction> = runs.into_iter().flatten().collect();
        return Ok(Some(vec![placement(cx, &out)?]));
    }
    if let (Some(total), ast::Effect::DistributeCounters(_)) = (divided, step) {
        let out: Vec<Instruction> = runs.into_iter().flatten().collect();
        let verb = divide_counters(&out)?;
        if cx.program.division.is_some() {
            return Err(operand("target", "divided:shared"));
        }
        if !matches!(
            cx.program
                .targets
                .last()
                .and_then(mtg_contracts::TargetSpec::route),
            Some(kir::TargetRoute::Entity | kir::TargetRoute::Object)
        ) {
            return Err(operand("target", "divided:route"));
        }
        cx.program.division = Some(kir::Division {
            total: kir::Amount::fixed(i64::from(total)),
        });
        return Ok(Some(vec![cx.act(verb)]));
    }
    // CR 608.2f: each run is one action over the group when it batches.
    let batched: Option<Vec<Instruction>> = runs.iter().map(|run| batch(cx, run)).collect();
    // Damage dealt to the members apart would be one event per member
    // (CR 120.3).
    if matches!(step, ast::Effect::Damage(_)) && batched.is_none() && cx.context != Context::Spell {
        return Err(operand("target", format!("{}:damage_source", group.code())));
    }
    if let Some(total) = divided {
        let verb = divide(batched.as_deref(), group.count)
            .ok_or_else(|| operand("target", "divided:shape"))?;
        if cx.program.division.is_some() {
            return Err(operand("target", "divided:shared"));
        }
        // The division is announced for object and any-target slots only.
        if !matches!(
            cx.program
                .targets
                .last()
                .and_then(mtg_contracts::TargetSpec::route),
            Some(kir::TargetRoute::Entity | kir::TargetRoute::Object)
        ) {
            return Err(operand("target", "divided:route"));
        }
        cx.program.division = Some(kir::Division {
            total: kir::Amount::fixed(i64::from(total)),
        });
        return Ok(Some(vec![cx.act(verb)]));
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
    Ok(Some(
        batched.unwrap_or_else(|| runs.into_iter().flatten().collect()),
    ))
}

/// CR 601.2d, 608.2b: the group's one damage event with member `k` dealt
/// the share announced for slot `k`.
fn divide(batched: Option<&[Instruction]>, count: u32) -> Option<Verb> {
    let [instruction] = batched? else {
        return None;
    };
    let Verb::Damage { source, hits } = instruction.verb()? else {
        return None;
    };
    let verb = Verb::Damage {
        source: *source,
        hits: (0..count)
            .zip(hits)
            .map(|(slot, hit)| kir::DamageHit {
                to: hit.to.clone(),
                amount: kir::Amount::Var {
                    of: kir::Ref::DividedShare { slot },
                },
            })
            .collect(),
    };
    verb.batches_targets(count as usize).then_some(verb)
}

/// CR 601.2d, 608.2f: one placement event; slot `k`'s target gets the share
/// announced for slot `k`.
fn divide_counters(members: &[Instruction]) -> Result<Verb, Failure> {
    let mut parts = vec![];
    for (index, instruction) in members.iter().enumerate() {
        let Some(part) = instruction.verb().and_then(Verb::sole_counter_part) else {
            return Err(operand("target", "divided:counters:leaf"));
        };
        if part.on != SetExpr::target(index as u32) || part.amount != kir::Amount::fixed(1) {
            return Err(operand("target", "divided:counters:leaf"));
        }
        parts.push(kir::CounterPart {
            on: part.on.clone(),
            counter: part.counter.clone(),
            amount: kir::Amount::Var {
                of: kir::Ref::DividedShare { slot: index as u32 },
            },
        });
    }
    Ok(Verb::PutCounters { parts })
}

/// CR 608.2b, 608.2f: the per-member placements of one counted occurrence,
/// identical but for their slot, become one placement on every legal member.
fn placement(cx: &StepCx<'_>, members: &[Instruction]) -> Result<Instruction, Failure> {
    let mut shape = None;
    for (index, instruction) in members.iter().enumerate() {
        let Some(kir::CounterPart {
            on,
            counter,
            amount,
        }) = instruction.verb().and_then(Verb::sole_counter_part)
        else {
            return Err(operand("target", "group:counters:leaf"));
        };
        if *on != SetExpr::target(index as u32)
            || shape.is_some_and(|(c, a)| (c, a) != (counter, amount))
        {
            return Err(operand("target", "group:counters:leaf"));
        }
        shape = Some((counter, amount));
    }
    let (counter, amount) = shape.ok_or_else(|| operand("target", "group:counters:leaf"))?;
    Ok(Instruction::Kernel {
        node: kir::Node::Do(Verb::put_counters(
            SetExpr::Targets {
                slots: (0..members.len() as u32).collect(),
            },
            counter.clone(),
            amount.clone(),
        )),
        source_block: cx.source_block,
    })
}

/// CR 608.2f, 603.2c, 120.3, 613.7b: one instruction over several targets
/// affects every legal member at once, as one event or one effect with one
/// timestamp. Each leaf with its member erased must be the same action, and
/// the result must act on the whole group (`Verb::batches_targets`); a leaf
/// reading its own member stays a leaf.
pub(super) fn batch(cx: &StepCx<'_>, leaves: &[Instruction]) -> Option<Instruction> {
    let graveyard = matches!(
        cx.program.targets[0].domain,
        TargetDomain::GraveyardCard { .. }
            | TargetDomain::OwnGraveyardCard
            | TargetDomain::OwnGraveyardCreatureCard
    );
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
    let count = leaves.len();
    let what = || SetExpr::Targets {
        slots: (0..count as u32).collect(),
    };
    let effect = |leaf: &Instruction| match leaf.verb()? {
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
                | Destination::Library { .. }),
            ..
        } => Some(Verb::Move {
            what: what(),
            to: match to.shuffles() {
                Some(_) => super::super::moving::shuffled(cx, &what())?,
                None => to.clone(),
            },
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
        // CR 120.3: one damage event dealing the amount to each member.
        Verb::Damage { source, hits } => match hits.as_slice() {
            [kir::DamageHit { amount, .. }] => Some(Verb::Damage {
                source: *source,
                hits: (0..count as u32)
                    .map(|slot| kir::DamageHit {
                        to: vec![kir::DamageTo::Ref {
                            who: kir::Ref::Target { slot },
                        }],
                        amount: amount.clone(),
                    })
                    .collect(),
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
    };
    let first = effect(leaves.first()?)?;
    (first.batches_targets(count)
        && leaves
            .iter()
            .skip(1)
            .all(|leaf| effect(leaf).as_ref() == Some(&first)))
    .then(|| cx.act(first))
}
