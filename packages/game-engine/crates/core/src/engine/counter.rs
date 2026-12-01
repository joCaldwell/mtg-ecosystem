//! CR 608.2b, 701.6: counter the announced stack instance, leaving paid
//! costs and cast history intact. CR 702.34a still applies to stack departure.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::StackTargetClass;
use mtg_contracts::kir::{Node, Ref, Verb};

impl RulesTxn {
    pub(super) fn bind_stack_targets(&mut self, cast: Casting) -> Result<(), String> {
        let input = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing stack targets")?;
        self.store_stack_targets(self.top()?.id, input.stack_targets()?)?;
        if cast.origin.is_spell() {
            self.rules_mut().frame = self.announcement_mana_frame(cast)?;
        } else {
            self.continue_activation_after_targets(cast, input.decision_id)?;
        }
        Ok(())
    }

    pub(super) fn store_stack_targets(
        &mut self,
        invocation: StackId,
        targets: Vec<StackId>,
    ) -> Result<(), String> {
        let announced = if targets.is_empty() {
            vec![]
        } else {
            (0..4)
                .map(|viewer| {
                    targets
                        .iter()
                        .map(|&target| self.stack_handle_id(PlayerId(viewer), target).cloned())
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?
        };
        let top = self
            .rules_mut()
            .stack
            .last_mut()
            .filter(|entry| entry.id == invocation)
            .ok_or("missing stack-targeting invocation")?;
        top.stack_targets = targets;
        top.announced_stack_targets = announced;
        Ok(())
    }

    pub(super) fn execute_counter(
        &mut self,
        frame: Resolving,
        what: Ref,
        source_block: u32,
    ) -> Result<(), String> {
        let operand = self.stack_operand(&frame, what)?;
        let target = operand.id;
        let present = self
            .live_stack_operand(&operand, self.entry(frame.stack_id)?.controller)
            .is_some();
        let domain = operand.domain;
        let outcome = if !operand.legal {
            InstructionOutcome::StackTargetIllegal { target }
        } else if !present {
            InstructionOutcome::StackObjectNoLongerPresent { target }
        } else {
            match self.commit(
                ProposedEvent::CounterStackObject {
                    target,
                    countering: frame.stack_id,
                    domain,
                },
                self.instruction_cause(&frame, source_block)?,
            )? {
                EventFacts {
                    movement,
                    stack: Some(StackChange { .. }),
                    prevented: false,
                    ..
                } => InstructionOutcome::Countered { target, movement },
                EventFacts {
                    stack: Some(StackChange { .. }),
                    prevented: true,
                    ..
                } => InstructionOutcome::CounterPrevented { target },
                _ => return Err("missing counter outcome".into()),
            }
        };
        self.finish_instruction(frame, outcome)
    }

    pub(super) fn authorize_counter(
        &self,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<(), String> {
        let EventGroup::Occurrence {
            proposed:
                ProposedEvent::CounterStackObject {
                    target,
                    countering,
                    domain,
                },
        } = group
        else {
            return Err("counter requires a resolving instruction and single occurrence".into());
        };
        let (frame, node, block) = match &self.state.rules.frame {
            Frame::Resolve { frame } => {
                let (node, block) = self.resolving_node(frame)?;
                (frame, node, block)
            }
            _ => self.active_kernel_node()?,
        };
        let Node::Do(Verb::Counter { what }) = node else {
            return Err("counter requires a counter instruction".into());
        };
        let operand = self.stack_operand(frame, *what)?;
        if *countering != frame.stack_id
            || operand.id != *target
            || operand.domain != *domain
            || self
                .live_stack_operand(&operand, self.entry(frame.stack_id)?.controller)
                .is_none()
            || *cause != self.instruction_cause(frame, block)?
        {
            return Err("counter occurrence does not match resolution".into());
        }
        Ok(())
    }

    pub(super) fn validate_counter_outcome(
        &self,
        frame: &Resolving,
        instruction: &Instruction,
        outcome: &InstructionOutcome,
    ) -> Result<(), String> {
        match outcome {
            InstructionOutcome::Kernel { outcomes } => {
                for outcome in outcomes {
                    self.validate_counter_outcome(frame, instruction, outcome)?;
                }
            }
            InstructionOutcome::CounterPlacements { events } => {
                let Some((first, last)) = events.first().zip(events.last()) else {
                    return Ok(());
                };
                let batch = first.occurrence.batch;
                let simultaneous = first.occurrence != last.occurrence;
                // Proliferate may put multiple counter kinds on one recipient.
                // Each recipient has one occurrence and consecutive members.
                let occurrences = events.chunk_by(|a, b| a.occurrence == b.occurrence);
                if batch >= self.state.rules.next_batch_id
                    || occurrences.enumerate().any(|(index, members)| {
                        let occurrence = &members[0].occurrence;
                        index >= self.event_group_limit()
                            || occurrence.batch != batch
                            || if simultaneous {
                                occurrence.path != [index as u32]
                            } else {
                                !occurrence.path.is_empty()
                            }
                            || members
                                .iter()
                                .enumerate()
                                .any(|(member, event)| usize::try_from(event.member) != Ok(member))
                    })
                {
                    return Err("snapshot counter placement event invariant".into());
                }
            }
            InstructionOutcome::Countered { target, movement } => {
                let Instruction::Kernel { node, .. } = instruction;
                let mut references = Vec::new();
                mtg_contracts::kir::visit_verbs(node, &mut |verb| {
                    if let Verb::Counter { what } = verb {
                        references.push(*what);
                    }
                });
                let operand = references
                    .into_iter()
                    .find_map(|what| {
                        self.stack_operand(frame, what)
                            .ok()
                            .filter(|operand| operand.id == *target && operand.legal)
                    })
                    .ok_or("snapshot counter outcome lacks its stack operand")?;
                let domain = operand.domain;
                let rules = &self.state.rules;
                // CR 701.6a, 707.10: a spell (including a copy) leaves a
                // movement. An ability only leaves the stack. Use the
                // bound invocation's identity when the slot admits both.
                let mut spell = rules
                    .history
                    .cast(*target)
                    .and_then(|cast| cast.spell.object);
                if spell.is_none() {
                    for (&card, token) in rules.tokens.iter() {
                        if let tokens::TokenTemplate::SpellCopy {
                            stack_id,
                            original,
                            original_face_down,
                            ..
                        } = token.spec
                            && stack_id == *target
                        {
                            let (_, face) =
                                self.spell_copy_definition(original, original_face_down)?;
                            spell = Some(ObjectId {
                                card,
                                face,
                                incarnation: 0,
                            });
                            break;
                        }
                    }
                }
                let class_matches = match movement {
                    Some(m) => {
                        domain.stack_allows(StackTargetClass::Spell)
                            && spell == Some(m.previous)
                            && m.from == Zone::Stack
                            && matches!(m.destination, Zone::Graveyard { .. } | Zone::Exile)
                    }
                    None => {
                        spell.is_none()
                            && (domain.stack_allows(StackTargetClass::ActivatedAbility)
                                || domain.stack_allows(StackTargetClass::TriggeredAbility))
                    }
                };
                if *target != operand.id
                    || !operand.legal
                    || rules.stack.iter().any(|entry| entry.id == *target)
                    || !class_matches
                {
                    return Err("snapshot counter outcome invariant".into());
                }
            }
            _ => {}
        }
        Ok(())
    }
}
