//! CR 611.2a, 611.3d: what a play permission gives the spell or land played
//! under it ([`PermissionRider::Gains`]), saved as a resolved effect: it
//! stays after the permission's source left, and it follows a spell to the
//! permanent it becomes (CR 400.7a), not the card later.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use cast_uses::StaticPlace;
use mtg_contracts::kir::{Change, Node, PermissionRider, StaticRule, Verb};

/// The program of what `ability`, a play permission, gives.
pub(super) fn gains<'t>(txn: &'t RulesTxn, ability: &StaticPlace) -> Option<&'t SpellProgram> {
    let face = txn.face_definition(ability.key).ok()?;
    match &(face.static_abilities.get(ability.ability as usize)?).effect {
        StaticEffect::Rule {
            rule: StaticRule::PlayPermission { riders, .. },
            ..
        } => riders.iter().find_map(PermissionRider::program),
        _ => None,
    }
}

/// CR 601.2i, 305.1: `played`, a spell just cast or a land that just entered,
/// has what `ability` gives it from now on.
pub(super) fn give(
    txn: &mut RulesTxn,
    ability: StaticPlace,
    player: PlayerId,
    played: ObjectId,
    stack_id: StackId,
) -> Result<(), String> {
    let Some((verb, block)) = gains(txn, &ability).and_then(granting_step) else {
        return Ok(());
    };
    let Verb::Continuous(lasting) = verb else {
        return Err("a play permission gives a continuous change".into());
    };
    let [change] = lasting.changes.as_slice() else {
        return Err("a play permission gives one change".into());
    };
    let change = match change {
        Change::GrantAbility { .. } => {
            let steps = txn.face_definition(ability.key)?.grant_steps();
            let step = (steps.iter())
                .position(|(_, step)| std::ptr::eq(*step, verb))
                .ok_or("a play permission's grant is not on its face")?;
            ResolvedChange::GrantAbility {
                step: u32::try_from(step).map_err(|_| "grant step limit")?,
            }
        }
        change => RulesTxn::fixed_resolved_change(change, 1)?
            .ok_or("a play permission gives a fixed change")?,
    };
    let until = lasting.hold.until.clone();
    txn.reserve_effect_slot()?;
    let effect = ResolvedEffect {
        target_handles: txn.capture_trigger_source_handles(played)?,
        id: EffectId(txn.state.rules.next_effect_id),
        timestamp: txn.state.rules.timestamps.next(),
        origin: EffectOrigin {
            activated_ability: None,
            granted: None,
            permission: Some(ability.ability),
            source_key: ability.key,
            own_key: None,
            face: None,
            stack_id,
            source: ability.source,
            controller: player,
            source_handles: txn.capture_trigger_source_handles(ability.source)?,
            cursor: 0,
            path: vec![],
            source_block: block,
            source_facts: None,
        },
        duration: EffectDuration {
            until,
            turn: txn.state.rules.turn.number,
        },
        kind: ResolvedEffectKind::Continuous {
            targets: vec![played],
            changes: vec![change],
            announced_x: None,
        },
    };
    txn.allocate_timestamp(None)?;
    let rules = txn.rules_mut();
    rules.next_effect_id = (rules.next_effect_id.checked_add(1)).ok_or("effect identity limit")?;
    rules.effects.push(effect);
    Ok(())
}

fn granting_step(program: &SpellProgram) -> Option<(&Verb, u32)> {
    match program.instructions.first()? {
        Instruction::Kernel {
            node: Node::Do(verb),
            source_block,
        } => Some((verb, *source_block)),
        _ => None,
    }
}
