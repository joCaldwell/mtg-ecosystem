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
}

/// CR 104.3e: each denoted live player who can lose leaves the game at
/// once, as one simultaneous loss (CR 104.4a's draw follows if none are
/// left). CR 104.2b: the denoted player who can win ends the game as its
/// winner, opponents still in it. A player under a "can't lose" or "can't
/// win" rule is left out (CR 101.2); both read `player_restricted`.
///
/// When the game ends here the instruction isn't finished: the frame is
/// `Finished`, and the resolving entry and everything under it stay on the
/// stack as they were.
fn kernel_game_result(
    txn: &mut RulesTxn,
    frame: Resolving,
    player: &PlayerExpr,
    result: PlayerResult,
    source_block: u32,
) -> Result<(), String> {
    let mut players = Vec::new();
    for p in txn.kernel_players(&frame, player)? {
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
            if txn.table_events.is_some() {
                // CR 113.7a: the card the stack showed it as, though it has left.
                let entry = txn.entry(frame.stack_id)?;
                let oracle_id = (entry.source)
                    .map(|id| txn.kept_ability_oracle_id(id, entry.source_facts.as_ref()))
                    .transpose()?
                    .filter(|oracle| !oracle.is_empty());
                let source = entry.source.and_then(|id| Some((id, txn.zone(id)?)));
                let beat = publish::table_events::Beat::Won(*winner, source, oracle_id);
                txn.table_events.get_or_insert_default().push(beat);
            }
            txn.finish_game(*winner)?;
            return Ok(());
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
            let batch = txn.commit_batch(
                txn.instruction_cause(&frame, source_block)?,
                EventGroup::Simultaneous { occurrences },
            )?;
            if txn.finish_committed_player_losses(&batch)? {
                return Ok(());
            }
        }
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}
