//! One target for each player.

use super::super::{Failure, StepCx, lower_step, operand};
use super::counted::over_group;
use super::field;
use crate::ast;
use mtg_contracts::{
    Instruction, TargetNumber,
    kir::{self, Amount, PlayerExpr, Ref, SetExpr, Verb},
};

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
    let selection = (target.selection_id.clone())
        .filter(|selection| !cx.slots.contains_key(selection))
        .ok_or_else(|| operand("target_count", "per_player:shared_announcement"))?;
    let entry = reanimation(step);
    let member = cx.vars.bind_named(path);
    let outer = cx.pick_player.replace(member.id());
    let leaf = lower_step(cx, entry.as_deref().unwrap_or(step));
    cx.pick_player = outer;
    drop(member);
    let leaf = leaf?;
    let slot =
        *(cx.slots.get(&selection)).ok_or_else(|| operand("target_count", "per_player:slots"))?;
    let instruction = match entry {
        Some(_) => chosen_entry(cx, &leaf, slot)?,
        None => over_group(cx, &leaf, slot).ok_or_else(|| operand("target", "count"))?,
    };
    let slot = &mut cx.program.targets[slot as usize];
    let picked = slot
        .filter
        .as_ref()
        .and_then(|filter| filter.predicate.as_ref())
        .is_some_and(|pred| pred.0.contains(&slot.domain.pick_atom()));
    if !picked {
        return Err(operand("target_count", "per_player:pick_unbound"));
    }
    slot.number = TargetNumber::one_for_each(players.clone());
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
fn chosen_entry(
    cx: &mut StepCx<'_>,
    leaf: &Instruction,
    slot: u32,
) -> Result<Instruction, Failure> {
    let Some(Verb::Move { what, to }) = leaf.verb() else {
        return Err(operand("target_count", "per_player:optional"));
    };
    if *what != SetExpr::target(slot) {
        return Err(operand("target_count", "per_player:optional"));
    }
    let picks = SetExpr::group(slot);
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
