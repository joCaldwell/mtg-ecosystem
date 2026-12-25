//! An effect that makes a player win or lose the game. CR 101.2, 104.2b,
//! 104.3e, 104.5 and 800.4a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{PlayerAction, PlayerResult};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn kernel_game_result(
        &mut self,
        frame: Resolving,
        player: &PlayerExpr,
        result: PlayerResult,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_game_result(self, frame, player, result, source_block)
    }

    #[inline]
    pub(in crate::engine) fn game_result(
        &mut self,
        denoted: Vec<PlayerId>,
        result: PlayerResult,
        cause: BatchCause,
    ) -> Result<bool, String> {
        game_result(self, denoted, result, cause)
    }
}

/// CR 104.3e: each denoted live player who can lose leaves the game at
/// once, as one simultaneous loss (CR 104.4a's draw follows if none are
/// left). CR 104.2b: the denoted player who can win ends the game as its
/// winner, opponents still in it. A player under a "can't lose" or "can't
/// win" rule is left out (CR 101.2); both read `player_restricted`.
///
/// When the game or its replacement's body ends here the instruction isn't finished: the frame is
/// `Finished`, and the resolving entry and everything under it stay on the
/// stack as they were.
fn kernel_game_result(
    txn: &mut RulesTxn,
    frame: Resolving,
    player: &PlayerExpr,
    result: PlayerResult,
    source_block: u32,
) -> Result<(), String> {
    let players = txn.kernel_players(&frame, player)?;
    let cause = txn.instruction_cause(&frame, source_block)?;
    match game_result(txn, players, result, cause)? {
        true => Ok(()),
        false => txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
    }
}

/// Whether nothing is left of the instruction once `denoted` won or lost: the
/// game is over or, CR 800.4a, the replacement's body it was part of is, whose
/// controller lost.
fn game_result(
    txn: &mut RulesTxn,
    denoted: Vec<PlayerId>,
    result: PlayerResult,
    cause: BatchCause,
) -> Result<bool, String> {
    let mut players = Vec::new();
    for p in denoted {
        let action = match result {
            PlayerResult::Wins => PlayerAction::WinGame,
            PlayerResult::Loses => PlayerAction::LoseGame,
        };
        // CR 104.3a: a player who conceded has lost, though their departure waits.
        let conceded = txn.state.rules.pending_concessions.contains(&p);
        if txn.is_live(p) && !conceded && !txn.player_restricted(p, action)? {
            players.push(p);
        }
    }
    match (result, players.as_slice()) {
        (_, []) => {}
        (PlayerResult::Wins, [winner]) => {
            if let (Some(_), &BatchCause::Instruction { stack_id, .. }) =
                (&txn.table_events, &cause)
            {
                // CR 113.7a: the card the stack showed it as, though it has left.
                let entry = txn.entry(stack_id)?;
                let oracle_id = (entry.source)
                    .map(|id| txn.kept_ability_oracle_id(id, entry.source_facts.as_ref()))
                    .transpose()?
                    .filter(|oracle| !oracle.is_empty());
                let source = entry.source.and_then(|id| Some((id, txn.zone(id)?)));
                let beat = publish::table_events::Beat::Won(*winner, source, oracle_id);
                if let Some(events) = &mut txn.table_events {
                    events.push(beat);
                }
            }
            txn.finish_game(*winner)?;
            return Ok(true);
        }
        (PlayerResult::Wins, _) => return Err("a game has one winner".into()),
        (PlayerResult::Loses, _) => {
            let occurrences = players
                .iter()
                .map(|&player| ProposedEvent::Lose {
                    player,
                    reason: PlayerLossReason::Effect,
                })
                .collect();
            let batch = txn.commit_batch(cause, EventGroup::Simultaneous { occurrences })?;
            let body = |txn: &RulesTxn| txn.state.rules.interrupted.last().map(|level| level.body);
            let running = body(txn);
            return Ok(txn.finish_committed_player_losses(&batch)? || body(txn) != running);
        }
    }
    Ok(false)
}
