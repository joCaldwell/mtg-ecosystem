//! Public resolution choices for returning objects, copying tokens and adding
//! counters to existing holders (CR 608.2c-d, 701.34, 701.36, 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{ChoiceSubjects, SubjectChoiceAction};

impl RulesTxn {
    pub(in crate::engine) fn subject_choice_spec(
        &self,
        frame: &Resolving,
    ) -> Result<(&ChoiceSubjects, SubjectChoiceAction, u32), String> {
        let Some(Instruction::Kernel {
            node: Node::ChooseSubjects { from, action },
            source_block,
        }) = self
            .program_for(self.entry(frame.stack_id)?)?
            .instructions
            .get(frame.cursor as usize)
        else {
            return Err("missing resolution subject choice instruction".into());
        };
        Ok((from, *action, *source_block))
    }

    pub(in crate::engine) fn subject_choice_request(
        &self,
        frame: &Resolving,
    ) -> Result<Option<Decision<Rules>>, String> {
        let (from, _, _) = self.subject_choice_spec(frame)?;
        let player = self.entry(frame.stack_id)?.controller;
        if !self.is_live(player) {
            return Ok(None);
        }
        match from {
            ChoiceSubjects::Objects {
                set: SetExpr::Matching { zone, filter },
            } => {
                let (objects, _) = self.kernel_set(frame, zone, filter)?;
                Ok((!objects.is_empty())
                    .then(|| self.pick_objects(player, Reason::ResolveObjectChoice, objects, 1)))
            }
            ChoiceSubjects::Objects { .. } => Err("invalid resolution object choice set".into()),
            ChoiceSubjects::CounterHolders => {
                let candidates: Vec<_> = self
                    .state
                    .rules
                    .objects
                    .values()
                    .filter(|row| self.has_object_counters(row.id))
                    .map(|row| Candidate::Object { object: row.id })
                    .chain(
                        self.live_players()
                            .into_iter()
                            .filter(|player| self.has_player_counters(*player))
                            .map(|player| Candidate::Player { player }),
                    )
                    .collect();
                Ok((!candidates.is_empty()).then(|| {
                    let max = candidates.len() as u32;
                    self.pick(player, Reason::ResolveEntityChoice, candidates, 0, max)
                }))
            }
        }
    }

    pub(in crate::engine) fn subject_choice_step(
        &mut self,
        frame: Resolving,
    ) -> Result<(), String> {
        let Some(request) = self.subject_choice_request(&frame)? else {
            self.rules_mut().pending = None;
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        };
        let (_, action, source_block) = self.subject_choice_spec(&frame)?;
        let pending = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing subject choice")?;
        let cause = self.instruction_cause(&frame, source_block)?;
        match action {
            SubjectChoiceAction::ReturnToOwnerHand => {
                self.validate_pending(&pending)?;
                self.return_chosen_to_owner_hand(frame, pending.object()?, source_block)
            }
            SubjectChoiceAction::CopyToken => {
                self.validate_pending(&pending)?;
                let actual = self.commit(
                    ProposedEvent::CreateTokens {
                        controller: request.player,
                        source: self.entry(frame.stack_id)?.source,
                        count: 1,
                        spec: TokenCreationSpec::Copy {
                            original: pending.object()?,
                        },
                        tapped: false,
                    },
                    cause,
                )?;
                self.finish_instruction(
                    frame,
                    InstructionOutcome::Effect {
                        actual: Some(actual),
                    },
                )
            }
            SubjectChoiceAction::AddExistingCounters { amount } => {
                // CR 800.4a: replacement ordering can lose members of the
                // accepted selection while retaining the rest.
                let entities = pending
                    .entities()?
                    .into_iter()
                    .filter(|entity| match entity {
                        TargetEntity::Object { object } => self.has_object_counters(*object),
                        TargetEntity::Player { player } => self.has_player_counters(*player),
                    })
                    .collect();
                self.add_existing_counters(
                    frame,
                    entities,
                    Quantity::from(i64::from(amount)),
                    cause,
                )
            }
        }
    }
}
