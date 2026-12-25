//! CR 701.12a, 701.12g: a player's life total and one creature's power or
//! toughness each become the other's previous value, or nothing changes.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{PlayerAction, Ref, Stat, Until};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn kernel_exchange_life(
        &mut self,
        at: (Resolving, &[u32]),
        player: &PlayerExpr,
        object: &Ref,
        stat: Stat,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_exchange_life(self, at, player, object, stat, source_block)
    }
}

/// The effect on the creature and the player's gain or loss, when the whole
/// exchange can happen. CR 208.3, 400.7: a creature that left, returned as a
/// new object or stopped being one has no such value. CR 119.7-119.8: the
/// player must be able to gain or lose the difference.
pub(in crate::engine) fn exchanged(
    txn: &RulesTxn,
    frame: &Resolving,
    player: &PlayerExpr,
    object: &Ref,
    stat: Stat,
) -> Result<Option<(ResolvedEffectKind, Option<ProposedEvent>)>, String> {
    let Ref::Source = object else {
        return Err("unsupported exchanged object".into());
    };
    let object = txn.entry(frame.stack_id)?.source_id()?;
    let [player] = *txn.kernel_players(frame, player)? else {
        return Ok(None);
    };
    if !txn.is_live(player) || !txn.is_battlefield_creature(object)? {
        return Ok(None);
    }
    let characteristics = txn.characteristics(object)?;
    let value = match stat {
        Stat::Power => characteristics.power.clone(),
        Stat::Toughness => characteristics.toughness.clone(),
        _ => return Err("unsupported exchanged value".into()),
    };
    let Some(value) = value else {
        return Ok(None);
    };
    let life = txn.state.rules.players[usize::from(player.0)].life.clone();
    let change = life_change(player, &life, &value);
    let barred = match &change {
        Some(ProposedEvent::GainLife { .. }) => {
            txn.player_restricted(player, PlayerAction::GainLife)?
        }
        Some(_) => txn.player_restricted(player, PlayerAction::LoseLife)?,
        None => false,
    };
    if barred {
        return Ok(None);
    }
    let (power, toughness) = match stat {
        Stat::Power => (Some(life), None),
        _ => (None, Some(life)),
    };
    let kind = ResolvedEffectKind::Continuous {
        targets: vec![object],
        changes: vec![ResolvedChange::SetPowerToughness { power, toughness }],
        announced_x: None,
    };
    Ok(Some((kind, change)))
}

/// CR 613.4b: the creature's side is an effect that sets the one value and
/// lasts indefinitely, kept even when both values were equal. The life
/// change is committed last: a replacement of it may ask its player, and
/// this instruction is then performed again from its start.
fn kernel_exchange_life(
    txn: &mut RulesTxn,
    (frame, path): (Resolving, &[u32]),
    player: &PlayerExpr,
    object: &Ref,
    stat: Stat,
    source_block: u32,
) -> Result<(), String> {
    let Some((kind, change)) = exchanged(txn, &frame, player, object, stat)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let actual =
        txn.create_resolved_effect((&frame, path), kind, &Until::Indefinite, source_block)?;
    if let Some(proposed) = change {
        let cause = txn.instruction_cause(&frame, source_block)?;
        publish::table_events::commit_set_life(txn, cause, EventGroup::Occurrence { proposed })?;
    }
    txn.finish_instruction(
        frame,
        InstructionOutcome::Effect {
            actual: Some(actual),
        },
    )
}

/// CR 119.5: the gain or loss that takes `player` from `life` to `total`.
pub(in crate::engine) fn life_change(
    player: PlayerId,
    life: &Quantity,
    total: &Quantity,
) -> Option<ProposedEvent> {
    let (more, less, gain) = match total.cmp(life) {
        std::cmp::Ordering::Greater => (total, life, true),
        std::cmp::Ordering::Less => (life, total, false),
        std::cmp::Ordering::Equal => return None,
    };
    let mut amount = more.clone();
    amount.subtract(less);
    Some(if gain {
        ProposedEvent::GainLife { player, amount }
    } else {
        ProposedEvent::LoseLife { player, amount }
    })
}
