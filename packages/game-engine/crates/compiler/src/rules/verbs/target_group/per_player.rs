//! One target for each player.

use super::super::{
    Failure, StepCx, TargetRequirement, lower_step, operand, targets::zoned_target,
};
use super::counted::over_group;
use super::own_objects;
use crate::ast;
use mtg_contracts::{
    Instruction, TargetNumber,
    kir::{self, Amount, PlayerExpr, SetExpr, Verb},
};

/// The one target of `step` that reads the player it is picked for: "target
/// creature that player controls", "[card] from that player's graveyard".
fn picked_for(step: &ast::Effect) -> Option<&ast::ObjectRefTarget> {
    let mut targets = own_objects(step)
        .into_iter()
        .filter_map(|object| match object {
            ast::ObjectRef::Target(target) => Some(&**target),
            _ => None,
        });
    let target = targets.next().filter(|_| targets.next().is_none())?;
    let mut theirs = target.filter.control == Some(ast::ObjectFilterControl::ThatPlayer)
        || target.filter.controlled_by.is_some();
    step.visit_operands(|_, node| {
        theirs |= matches!(
            node,
            ast::AbilityNode::ZoneOwner(ast::ZoneRefOwner::ThatPlayer)
        );
    });
    theirs.then_some(target)
}

/// CR 601.2c: "for each opponent, [act on] target [object] that player
/// controls" announces one pick, or up to one, for each of `players`
/// (opponents or each player), each described by its own player
/// ([`Ref::PickPlayer`]). `body` lowers while it is announced. `None` when the
/// first of `steps` has no such target.
fn announce<T>(
    cx: &mut StepCx<'_>,
    path: &str,
    players: &PlayerExpr,
    step: &ast::Effect,
    body: impl FnOnce(&mut StepCx<'_>) -> Result<T, Failure>,
) -> Result<Option<(u32, T)>, Failure> {
    let Some(target) = picked_for(step) else {
        return Ok(None);
    };
    let reject = |detail| operand("target_count", detail);
    if !matches!(&*target.count, ast::Amount::Fixed(one) if one.value == 1) {
        return Err(reject("per_player:several"));
    }
    if *players != PlayerExpr::opponents(cx.context) && *players != PlayerExpr::EachPlayer {
        return Err(reject("per_player:players"));
    }
    let selection = (target.selection_id.clone())
        .filter(|selection| !cx.slots.contains_key(selection))
        .ok_or_else(|| reject("per_player:shared_announcement"))?;
    let least = u32::from(target.up_to != Some(true));
    let member = cx.vars.bind_named(path);
    let outer = cx.pick_player.replace(member.id());
    let group = cx.group.replace((
        selection.clone(),
        TargetNumber::one_for_each(players.clone(), least),
    ));
    let lowered = body(cx);
    cx.group = group;
    cx.pick_player = outer;
    drop(member);
    let lowered = lowered?;
    let slot = *(cx.slots.get(&selection)).ok_or_else(|| reject("per_player:slots"))?;
    let spec = &mut cx.program.targets[slot as usize];
    let pick = spec.pick_atom();
    if !(spec.things.iter()).all(|kind| kind.is.0.contains(&pick)) {
        return Err(reject("per_player:pick_unbound"));
    }
    Ok(Some((slot, lowered)))
}

/// The steps of a body [`announce`]s, each performed once over the legal
/// picks, as any variable occurrence is (CR 608.2f).
pub(in super::super) fn per_player(
    cx: &mut StepCx<'_>,
    path: &str,
    players: &PlayerExpr,
    steps: &[ast::Effect],
) -> Result<Option<Instruction>, Failure> {
    let [first, rest @ ..] = steps else {
        return Ok(None);
    };
    let entry = reanimation(first);
    let Some((slot, leaves)) = announce(cx, path, players, first, |cx| {
        let first = entry.as_deref().unwrap_or(first);
        (std::iter::once(first).chain(rest))
            .map(|step| lower_step(cx, step))
            .collect::<Result<Vec<_>, _>>()
    })?
    else {
        return Ok(None);
    };
    let mut nodes = vec![];
    for (index, leaf) in leaves.iter().enumerate() {
        let Instruction::Kernel { node, .. } = match index == 0 && entry.is_some() {
            true => chosen_entry(cx, leaf, slot)?,
            false => over_group(cx, leaf, slot).ok_or_else(|| operand("target", "count"))?,
        };
        nodes.push(node);
    }
    let node = match nodes.len() {
        1 => nodes.remove(0),
        _ => kir::Node::Seq(nodes),
    };
    Ok(Some(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    }))
}

/// "For each opponent, choose up to one target creature that player
/// controls", whose picks the later sentences name; `false` for another loop.
pub(in super::super) fn declare_each(
    cx: &mut StepCx<'_>,
    each: &ast::EffectForEach,
) -> Result<bool, Failure> {
    use ast::ConditionTargetsTarget::{ObjectRef, PlayerRef};
    let (PlayerRef(who), [sentence]) = (&*each.each, each.effects.as_slice()) else {
        return Ok(false);
    };
    let [step @ ast::Effect::DeclareTarget(declared)] = sentence.steps.as_slice() else {
        return Ok(false);
    };
    let (Some(path), ObjectRef(what)) = (crate::references::player_path(who), &*declared.what)
    else {
        return Ok(false);
    };
    super::super::reads_only(step, &["what"])?;
    let players = cx.doer(who)?;
    let announced = announce(cx, &path, &players, step, |cx| {
        zoned_target(cx, what, TargetRequirement::Permanent)
    })?;
    Ok(announced.is_some() && sentence.condition.is_none())
}

/// "You may put [the pick] onto the battlefield", without its "may".
fn reanimation(step: &ast::Effect) -> Option<crate::references::Copied<ast::Effect>> {
    let (offer, copy) = step.take_offer();
    let ast::Effect::MoveZone(entry) = &copy else {
        return None;
    };
    if entry.to.zone != ast::Zone::Battlefield || offer?.who.is_some() {
        return None;
    }
    Some(crate::references::copied(step, copy))
}

/// CR 608.2d, 608.2f: a "may" printed for each player's pick is one choice
/// per legal pick. You choose any number of them, and the chosen cards
/// enter together.
fn chosen_entry(
    cx: &mut StepCx<'_>,
    leaf: &Instruction,
    slot: u32,
) -> Result<Instruction, Failure> {
    let Some(Verb::Move { what, to }) = leaf.verb() else {
        return Err(operand("target_count", "per_player:offer"));
    };
    if *what != SetExpr::target(slot) {
        return Err(operand("target_count", "per_player:offer"));
    }
    let picks = SetExpr::group(slot);
    let chosen = cx.vars.bind();
    let to = to.clone();
    let node = crate::rules::verbs::moving::choice(
        chosen.id(),
        kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
        kir::ChoiceDomain::Objects {
            set: picks.clone(),
            minimum: Amount::fixed(0),
            maximum: Amount::Count { set: picks },
            together: None,
        },
        |what| kir::Node::Do(Verb::Move { what, to }),
    );
    if !kir::group_action(cx.program, &node) {
        return Err(operand("target_count", "per_player:offer"));
    }
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}
