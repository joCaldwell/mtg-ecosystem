//! CR 309, 701.49, 704.5t. A dungeon's timestamp distinguishes successive
//! visits to the same card, including when an earlier room is still resolving.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use emblems::EmblemSource;
use mtg_contracts::dungeons::{Dungeon, DungeonName};
use triggers::EffectiveTriggerAbility;

pub(super) fn destinations(
    txn: &RulesTxn,
    player: PlayerId,
    into: Option<DungeonName>,
) -> Vec<Dungeon> {
    match txn.state.rules.players[player.0 as usize].dungeon {
        Some(d) => d
            .current()
            .into_iter()
            .flat_map(|r| r.exits)
            .map(|&room| Dungeon { name: d.name, room })
            .collect(),
        None => into
            .as_ref()
            .map_or(DungeonName::OPEN, std::slice::from_ref)
            .iter()
            .map(|&name| Dungeon { name, room: 0 })
            .collect(),
    }
}

pub(super) fn enter(
    txn: &mut RulesTxn,
    player: PlayerId,
    destination: Dungeon,
) -> Result<(), String> {
    if !txn.is_live(player)
        || !destinations(txn, player, Some(destination.name)).contains(&destination)
    {
        return Err("invalid room transition".into());
    }
    if destination.room == 0 {
        emblems::push(txn, player, EmblemSource::Dungeon(destination.name))?;
    }
    txn.rules_mut().players[player.0 as usize].dungeon = Some(destination);
    Ok(())
}

pub(super) fn complete(
    txn: &mut RulesTxn,
    player: PlayerId,
    name: DungeonName,
) -> Result<(), String> {
    let rules = txn.rules_mut();
    let p = &mut rules.players[player.0 as usize];
    if !p
        .dungeon
        .is_some_and(|d| d.name == name && d.current().is_some_and(|r| r.exits.is_empty()))
    {
        return Err("completion outside a bottom room".into());
    }
    p.dungeon = None;
    let count = p.completed.entry(name).or_default();
    *count = count.checked_add(1).ok_or("dungeon count overflow")?;
    rules
        .emblems
        .retain(|e| e.owner != player || e.source != EmblemSource::Dungeon(name));
    Ok(())
}

pub(super) fn finished(txn: &RulesTxn) -> impl Iterator<Item = ProposedEvent> + '_ {
    let rules = &txn.state.rules;
    rules.emblems.iter().filter_map(|e| {
        let EmblemSource::Dungeon(dungeon) = e.source else {
            return None;
        };
        let player = e.owner;
        let current = rules.players[player.0 as usize].dungeon?.current()?;
        let from_here =
            |ability| matches!(ability, EffectiveTriggerAbility::Emblem { emblem, .. } if emblem == *e);
        if !current.exits.is_empty()
            || rules.pending_triggers.iter().any(|t| from_here(t.ability))
            || rules
                .stack
                .iter()
                // CR 707.10: a copy went straight on the stack, without triggering.
                .any(|s| s.copy_of.is_none() && matches!(s.kind, StackKind::Triggered { ability, .. } if from_here(ability)))
        {
            return None;
        }
        Some(ProposedEvent::CompleteDungeon { player, dungeon })
    })
}
