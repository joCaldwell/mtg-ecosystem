//! Variable-count ("X", "any number", paid-count) and per-player target occurrences.

use super::super::{Failure, StepCx, lower_step, operand, unsupported};
use super::counted::batch;
use super::{Group, damaged, field, member, paid_count, printed_count, single_recipient};
use crate::ast;
use mtg_contracts::{
    Instruction,
    kir::{self, Amount, Destination, PlayerExpr, Ref, SetExpr, Verb},
};

/// CR 115.3, 601.2b-c: one selection uses the announced X or the eligible
/// object set. Admitted are audited simultaneous battlefield actions and a
/// lasting change of every legal member (CR 608.2b, 611.2c), whatever the
/// same sentence's single-target form lowers to.
pub(super) fn variable_batch(
    cx: &mut StepCx<'_>,
    step: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    use kir::VariableTargetCount::*;
    if verb_kind(step).is_none() {
        return Ok(None);
    }
    let original = step;
    let mut step = step.clone();
    let Some(target) = field(&mut step).cloned() else {
        return Ok(None);
    };
    let Some((count, up_to, selection)) = printed_count(&target) else {
        return Ok(None);
    };
    // CR 601.2c, 115.6: the slot is optional when the occurrence may be
    // empty ("any number", "up to X"); "one or more" needs one. An X the
    // sentence binds is not announced: "up to X" reads it once, as the
    // targets are announced; an exact bound X stays refused.
    let computed = cx.x.is_some();
    let (variable, optional) = match (count, up_to) {
        (ast::Amount::X(_), _) if computed && up_to != Some(true) => {
            return Err(unsupported("bindings", "bound X as a target count"));
        }
        // The declaration read this count into the program.
        _ if paid_count(&target).is_some() => match cx.program.variable_target_count.take() {
            Some(count @ Computed { .. }) => (count, false),
            _ => return Ok(None),
        },
        (ast::Amount::X(_), Some(true)) if computed => (Any, true),
        (ast::Amount::X(_), None) => (X, false),
        (ast::Amount::X(_), Some(true)) => (X, true),
        (ast::Amount::Chosen(count), None) if count.maximum.is_none() && count.minimum <= 1 => {
            (Any, count.minimum == 0)
        }
        _ => return Ok(None),
    };
    if !cx.program.targets.is_empty() {
        return Ok(None);
    }
    let Some(selection) = selection.clone() else {
        return Ok(None);
    };
    let variable = match count {
        ast::Amount::X(_) if computed => Computed {
            count: cx.bound_x().ok_or_else(|| operand("target", "count"))?,
        },
        _ => variable,
    };
    member(
        field(&mut step).ok_or_else(|| operand("target", "count"))?,
        &Group {
            count: 1,
            required: 1,
            selection,
        },
        0,
    )?;
    if any_target_damage(original) {
        single_recipient(&mut step);
    }
    let step = crate::references::copied(original, step);
    let leaf = lower_step(cx, &step)?;
    let instruction = occurrence(cx, original, leaf, false)?;
    let [slot] = cx.program.targets.as_mut_slice() else {
        return Err(operand("target", "count"));
    };
    slot.announcement.optional = optional;
    cx.program.variable_target_count = Some(variable);
    Ok(Some(vec![instruction]))
}

/// "[from] that player's graveyard".
fn their_graveyard(
    zone: ast::Zone,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> bool {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    zone == ast::Zone::Graveyard && owner == Some(&Owner::ThatPlayer)
}

/// CR 601.2c: "for each opponent, [act on] up to one target [object]
/// that player controls" or "[card] from that player's graveyard"
/// announces one optional pick per member of
/// `players` (opponents or each player), each pick's filter reading its
/// own player ([`Ref::PickPlayer`]). The step is then performed once over
/// the legal picks, as any variable occurrence is. `None` when the step's
/// operand is not such a pick.
pub(in super::super) fn per_player(
    cx: &mut StepCx<'_>,
    path: &str,
    players: &PlayerExpr,
    step: &ast::Effect,
) -> Result<Option<Instruction>, Failure> {
    let mut probe = step.clone();
    let mut graveyard = false;
    let slot = match &mut probe {
        ast::Effect::ExileUntil(exile) => match exile.what.as_mut_slice() {
            [what] => Some(what),
            _ => None,
        },
        ast::Effect::PlayCard(play) => {
            graveyard = matches!(play.instruction.from.as_deref(),
                Some(ast::CardPlayInstructionFrom::ZoneRef(zone)) if their_graveyard(zone.zone, zone.owner.as_deref()));
            Some(&mut *play.instruction.what)
        }
        step => field(step),
    };
    let Some(ast::ObjectRef::Target(target)) = slot else {
        return Ok(None);
    };
    graveyard |= target
        .filter
        .zone
        .as_deref()
        .is_some_and(|zone| their_graveyard(zone.zone, zone.owner.as_deref()));
    if target.filter.control != Some(ast::ObjectFilterControl::ThatPlayer)
        && target.filter.controlled_by.is_none()
        && !graveyard
    {
        return Ok(None);
    }
    match (&*target.count, target.up_to) {
        (ast::Amount::Fixed(one), Some(true)) if one.value == 1 => {}
        (ast::Amount::Fixed(one), None) if one.value == 1 => {
            return Err(operand("target_count", "per_player:required"));
        }
        _ => return Err(operand("target_count", "per_player:count")),
    }
    if *players != PlayerExpr::opponents(cx.context) && *players != PlayerExpr::EachPlayer {
        return Err(operand("target_count", "per_player:players"));
    }
    if !cx.program.targets.is_empty() {
        return Err(operand("target_count", "per_player:shared_announcement"));
    }
    let entry = reanimation(step);
    let member = cx.vars.bind_named(path);
    let outer = cx.pick_player.replace(member.id());
    let leaf = lower_step(cx, entry.as_deref().unwrap_or(step));
    cx.pick_player = outer;
    drop(member);
    let instruction = match entry {
        Some(_) => chosen_entry(cx, &leaf?)?,
        None => occurrence(cx, step, leaf?, true)?,
    };
    let [slot] = cx.program.targets.as_mut_slice() else {
        return Err(operand("target_count", "per_player:slots"));
    };
    let picked = slot
        .filter
        .as_ref()
        .and_then(|filter| filter.predicate.as_ref())
        .is_some_and(|pred| pred.0.contains(&slot.domain.pick_atom()));
    if !picked {
        return Err(operand("target_count", "per_player:pick_unbound"));
    }
    slot.announcement.optional = true;
    cx.program.variable_target_count = Some(kir::VariableTargetCount::PerPlayer {
        players: players.clone(),
    });
    Ok(Some(instruction))
}

/// "You may put [the pick] onto the battlefield", without its "may".
fn reanimation(step: &ast::Effect) -> Option<crate::references::Copied<ast::Effect>> {
    let mut copy = step.clone();
    let ast::Effect::MoveZone(entry) = &mut copy else {
        return None;
    };
    if entry.to.zone != ast::Zone::Battlefield || entry.decided_by.is_some() {
        return None;
    }
    entry.optional.take()?;
    Some(crate::references::copied(step, copy))
}

/// CR 608.2d, 608.2f: a "may" printed for each player's pick is one choice
/// per legal pick. You choose any number of them, and the chosen cards
/// enter together.
fn chosen_entry(cx: &mut StepCx<'_>, leaf: &Instruction) -> Result<Instruction, Failure> {
    let Some(Verb::Move { what, to }) = leaf.verb() else {
        return Err(operand("target_count", "per_player:optional"));
    };
    if *what != SetExpr::target(0) {
        return Err(operand("target_count", "per_player:optional"));
    }
    let picks = SetExpr::Targets { slots: vec![0] };
    let chosen = cx.vars.bind();
    let node = kir::Node::Choose {
        var: chosen.id(),
        chooser: kir::ChoiceBy::Decision {
            player: PlayerExpr::you(cx.context),
        },
        domain: kir::ChoiceDomain::Objects {
            set: picks.clone(),
            minimum: Amount::fixed(0),
            maximum: Amount::Count { set: picks },
        },
        body: Box::new(kir::Node::Do(Verb::Move {
            what: SetExpr::Pool {
                pool: Ref::BoundVar { id: chosen.id() },
            },
            to: to.clone(),
        })),
    };
    if !cx.program.whole_target_set(&node) {
        return Err(operand("target_count", "per_player:optional"));
    }
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}

/// The verb of a single-target leaf over the legal members of the sole
/// occurrence: a linked exile, one damage event (CR 120.3, 608.2b), or free
/// casts made one at a time in the caster's order (CR 608.2g).
fn member_batch(cx: &StepCx<'_>, leaf: &Instruction) -> Option<Instruction> {
    let one = kir::Ref::Target { slot: 0 };
    let verb = match leaf.verb()? {
        Verb::Move {
            what,
            to: to @ Destination::ExileUntilSourceLeaves,
        } if *what == SetExpr::target(0) => Verb::Move {
            what: SetExpr::Targets { slots: vec![0] },
            to: to.clone(),
        },
        Verb::Play {
            what,
            action,
            spell,
            cost,
            any_number: false,
            graveyard_exile,
        } if *what == SetExpr::target(0) => Verb::Play {
            what: SetExpr::Targets { slots: vec![0] },
            action: *action,
            spell: spell.clone(),
            cost: cost.clone(),
            any_number: true,
            graveyard_exile: *graveyard_exile,
        },
        Verb::Damage { source, hits } => match hits.as_slice() {
            [kir::DamageHit { to, amount }]
                if to.as_slice() == [kir::DamageTo::Ref { who: one }] =>
            {
                Verb::Damage {
                    source: *source,
                    hits: vec![kir::DamageHit {
                        to: vec![kir::DamageTo::Objects {
                            set: SetExpr::Targets { slots: vec![0] },
                        }],
                        amount: amount.clone(),
                    }],
                }
            }
            _ => return None,
        },
        _ => return None,
    };
    verb.batches_targets(1).then(|| cx.act(verb))
}

/// Whether a variable occurrence's step acts on its members at once
/// (`Some(true)`) or as one lasting change of each (`Some(false)`).
fn verb_kind(step: &ast::Effect) -> Option<bool> {
    let simultaneous = matches!(
        step,
        ast::Effect::Variant105(_)
            | ast::Effect::DoubleCounters(_)
            | ast::Effect::Destroy(_)
            | ast::Effect::Exile(_)
            | ast::Effect::ReturnToHand(_)
            | ast::Effect::ShuffleIntoLibrary(_)
            | ast::Effect::MoveZone(_)
            | ast::Effect::RemoveFromCombat(_)
    ) || any_target_damage(step)
        || matches!(step, ast::Effect::Variant37(phase)
        if phase.effect == ast::EffectVariant37Effect::PhaseOut);
    let lasting = matches!(
        step,
        ast::Effect::Pump(_)
            | ast::Effect::SwitchPt(_)
            | ast::Effect::GainAbilities(_)
            | ast::Effect::Become(_)
            | ast::Effect::ModifyCharacteristics(_)
            | ast::Effect::GainControl(_)
            | ast::Effect::Cant(_)
    );
    (simultaneous || lasting).then_some(simultaneous)
}

/// CR 115.4: damage to a counted "any target" occurrence.
fn any_target_damage(step: &ast::Effect) -> bool {
    damaged(step)
        .is_some_and(|to| matches!(to, ast::ObjectRef::AnyTarget(_)) && printed_count(to).is_some())
}

/// CR 601.2c: whether `step` is a variable batch over "up to X" targets,
/// which reads a sentence's bound X as its computed count.
pub(in super::super) fn computed_count(step: &ast::Effect) -> bool {
    let mut step = step.clone();
    verb_kind(&step).is_some()
        && field(&mut step).is_some_and(|target| {
            matches!(
                printed_count(target),
                Some((ast::Amount::X(_), Some(true), _))
            )
        })
}

/// The variable occurrence's one instruction over its legal members. A
/// per-player occurrence also admits a linked exile (CR 610.3b, each
/// member linked to the source); it and an "any target" occurrence admit
/// damage, one event dealing the amount to each legal member (CR 120.3).
fn occurrence(
    cx: &StepCx<'_>,
    step: &ast::Effect,
    leaf: Instruction,
    per_player: bool,
) -> Result<Instruction, Failure> {
    if (per_player || any_target_damage(step))
        && let Some(instruction) = member_batch(cx, &leaf)
    {
        return Ok(instruction);
    }
    let simultaneous = verb_kind(step).ok_or_else(|| operand("target", "count"))?;
    if simultaneous {
        batch(cx, &[leaf])
            .filter(|Instruction::Kernel { node, .. }| cx.program.whole_target_set(node))
    } else {
        over_occurrence(leaf)
    }
    .ok_or_else(|| operand("target", "count"))
}

/// CR 608.2b, 611.2c: the single-target lasting change, read over every
/// legal member of the sole occurrence as one effect. A value chosen first
/// is chosen once for the whole set (CR 608.2d).
fn over_occurrence(leaf: Instruction) -> Option<Instruction> {
    let Instruction::Kernel {
        mut node,
        source_block,
    } = leaf;
    let verb = match &mut node {
        kir::Node::Do(verb) => verb,
        kir::Node::Choose {
            domain: kir::ChoiceDomain::Value { .. },
            body,
            ..
        } => match &mut **body {
            kir::Node::Do(verb) => verb,
            _ => return None,
        },
        _ => return None,
    };
    // CR 611.2c: a combat restriction restricts each member alone.
    let what = match verb {
        Verb::Continuous(kir::Lasting {
            hold: kir::Fixed { what, .. },
            ..
        })
        | Verb::SetCombatRules {
            affects: kir::CombatScope::Target { target: what },
            ..
        } => what,
        _ => return None,
    };
    if *what != SetExpr::target(0) {
        return None;
    }
    *what = SetExpr::Targets { slots: vec![0] };
    node.batches_targets(1)
        .then_some(Instruction::Kernel { node, source_block })
}
