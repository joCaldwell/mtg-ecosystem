//! CR 701.24a: each denoted player still in the game shuffles their own
//! library, in APNAP order. Each library has its own random stream, so the
//! order changes no result.
use super::*;

impl RulesTxn {
    /// The live players `players` denotes, in APNAP order.
    pub(in crate::engine::kir::control) fn live_in_turn_order(
        &self,
        task: &Task,
        players: &PlayerExpr,
    ) -> Result<Vec<PlayerId>, String> {
        let denoted = self.control_players(task, players)?;
        Ok(self
            .apnap_seats()
            .filter(|seat| denoted.contains(seat) && self.is_live(*seat))
            .collect())
    }

    /// CR 701.24b: the cards `except` names aren't shuffled.
    pub(super) fn evaluate_shuffle(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        except: Option<&SetExpr>,
        block: u32,
    ) -> Result<(), String> {
        let except = match except {
            Some(set) => self.control_objects(&task, set)?,
            None => vec![],
        };
        let players = self.live_in_turn_order(&task, player)?;
        if let ([], false) = (&players[..], player.is_group()) {
            let outcome = match self.captured_chooser(&task, player)? {
                Some(player) => InstructionOutcome::PlayerActionSkipped { player },
                None => InstructionOutcome::Effect { actual: None },
            };
            return self.complete_evaluated(&task, None, [outcome]);
        }
        let mut children: Vec<_> = (players.into_iter())
            .map(|player| EventGroup::Occurrence {
                proposed: ProposedEvent::ShuffleLibrary {
                    player,
                    except: (except.iter().copied())
                        .filter(|card| self.zone(*card) == Some(Zone::Library { owner: player }))
                        .collect(),
                },
            })
            .collect();
        let group = match children.len() {
            0 => {
                let nothing = InstructionOutcome::Effect { actual: None };
                return self.complete_evaluated(&task, None, [nothing]);
            }
            1 => children.remove(0),
            _ => EventGroup::Ordered { children },
        };
        let cause = self.instruction_cause(self.kernel_root()?, block)?;
        let batch = self.commit_batch(cause, group)?;
        let outcomes: Vec<_> = (batch.occurrences.into_iter())
            .map(|occurrence| InstructionOutcome::Effect {
                actual: Some(occurrence.actual),
            })
            .collect();
        self.complete_evaluated(&task, None, outcomes)
    }
}
