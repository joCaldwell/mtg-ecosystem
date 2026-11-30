//! Public resolution choices for returning objects, copying tokens, adding
//! counters, and attachment (CR 608.2c-d, 701.3, 701.34, 701.36, 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{ChoiceSubjects, SubjectChoiceAction};

impl RulesTxn {
    fn previous_token_subjects(&self, frame: &Resolving) -> Result<Vec<ObjectId>, String> {
        let entry = self.entry(frame.stack_id)?;
        if !self.is_live(entry.controller) {
            return Ok(vec![]);
        }
        let Some(InstructionOutcome::Effect { actual }) = frame.outcomes.last() else {
            return Err("missing token creation outcome for attachment choice".into());
        };
        let Some(creation) = actual.as_ref().and_then(|facts| facts.creation.as_ref()) else {
            return Ok(vec![]);
        };
        if creation.controller != entry.controller
            || creation.objects.iter().any(|object| {
                object.incarnation != 0
                    || self
                        .state
                        .rules
                        .tokens
                        .get(&object.card)
                        .is_none_or(|identity| {
                            Some(identity.source) != entry.source
                                || !matches!(&identity.spec, tokens::TokenTemplate::Created(spec)
                                if creation.token.as_deref() == Some(spec))
                        })
            })
        {
            return Err("attachment choice has invalid token creation subjects".into());
        }
        let mut subjects = Vec::new();
        for &object in &creation.objects {
            if self.resolution_attachment_legal(entry.source_id()?, object)? {
                subjects.push(object);
            }
        }
        Ok(subjects)
    }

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
            ChoiceSubjects::PreviousTokenCreation => {
                let objects = self.previous_token_subjects(frame)?;
                Ok((objects.len() > 1)
                    .then(|| self.pick_objects(player, Reason::ResolveObjectChoice, objects, 1)))
            }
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
        let (_, action, source_block) = self.subject_choice_spec(&frame)?;
        if action == SubjectChoiceAction::AttachSource {
            let subjects = self.previous_token_subjects(&frame)?;
            let selected = match subjects.as_slice() {
                [] => None,
                [only] => Some(*only),
                _ => {
                    let pending = self
                        .rules_mut()
                        .pending
                        .take()
                        .ok_or("missing attachment choice")?;
                    self.validate_pending(&pending)?;
                    Some(pending.object()?)
                }
            };
            let actual = if let Some(target) = selected {
                let source = self.entry(frame.stack_id)?.source_id()?;
                self.attach_during_resolution(&frame, source, target, source_block)?
            } else {
                None
            };
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual });
        }
        let Some(request) = self.subject_choice_request(&frame)? else {
            self.rules_mut().pending = None;
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        };
        let pending = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing subject choice")?;
        let cause = self.instruction_cause(&frame, source_block)?;
        match action {
            SubjectChoiceAction::AttachSource => unreachable!("handled before requesting a choice"),
            SubjectChoiceAction::ReturnToOwnerHand => {
                self.validate_pending(&pending)?;
                self.return_chosen_to_owner_hand(frame, pending.object()?, source_block)
            }
            SubjectChoiceAction::CopyToken => {
                self.validate_pending(&pending)?;
                let actual = self.commit(
                    ProposedEvent::CreateTokens {
                        controller: request.player,
                        source: self.entry(frame.stack_id)?.source_id()?,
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
            SubjectChoiceAction::GrowAndAddType { amount, .. } => {
                self.validate_pending(&pending)?;
                self.begin_creature_growth(frame, pending.object()?, amount, cause)
            }
        }
    }
}
