//! One rule step: the suspended frame selects the routine that advances it.
use crate::engine::*;

impl RulesTxn {
    pub(crate) fn step(&mut self) -> Result<(), RuleError> {
        self.check_history_capacity()?;
        self.refresh_removal_target_facts()?;
        if let Some(player) = self.state.rules.pending_concessions.first().copied() {
            self.rules_mut().pending_concessions.remove(0);
            self.apply_departure(player)?;
        } else {
            let frame = self.working_frame();
            self.step_frame(frame)?;
        }
        self.schedule_linked_return();
        // An invocation that left the stack stays owned only while the
        // installed frame still resumes it (CR 608.2m).
        self.retire_returned_frames()?;
        self.release_detached();
        self.retire_resolution_triggers();
        Ok(())
    }
    /// The working copy of the suspended frame that one rule step advances.
    /// A frame holds progress only, so the copy has nothing to reconcile. The
    /// suspended frame stays installed, for authority checks, until the step
    /// installs its successor.
    pub(crate) fn working_frame(&self) -> Frame {
        Frame::clone(&self.state.rules.frame)
    }
    pub(in crate::engine) fn step_frame(&mut self, frame: Frame) -> Result<(), RuleError> {
        match frame {
            Frame::BattlefieldEntry { entry } => self.battlefield_entry_step(*entry)?,
            Frame::LinkedReturn { group } => self.linked_return_step(*group)?,
            Frame::ReplacementOrder { order } => self.replacement_order_step(*order)?,
            Frame::Kernel { task } => self.step_kernel_task(*task)?,
            Frame::SettleBatch { batch } => self.settle_pending_batch(*batch)?,

            Frame::ResolutionPayment { frame, payment } => {
                self.resolution_payment_step(frame, payment)?
            }
            Frame::TurnFaceUp { payment } => self.face_up_step(payment)?,
            Frame::AttackPayment { payment } => self.attack_payment_step(payment)?,
            frame @ Frame::LegendRule { .. } => self.legend_step(frame)?,
            frame @ Frame::SacrificeCost { .. } => self.sacrifice_step(frame)?,
            Frame::ChosenObjectCost { cast, selected } => self.chosen_cost_step(cast, selected)?,
            Frame::Setup => self.setup_step()?,

            Frame::AdditionalCosts { cast } => self.bind_additional_costs(cast)?,
            Frame::ChooseModes { cast } => self.bind_modes(cast)?,
            Frame::HybridCost { cast } => {
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing hybrid cost choice")?;

                let colors = input.hybrid_colors()?;
                self.rules_mut()
                    .stack
                    .last_mut()
                    .ok_or("missing hybrid spell")?
                    .hybrid_colors = colors;
                self.continue_announcement(cast)?;
            }
            Frame::AnnounceX { cast } => self.bind_x(cast)?,
            Frame::CounterPlacement { .. } => self.counter_placement_step()?,
            Frame::Priority => {
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing accepted priority input")?;
                match input.action()? {
                    Action::ActivateAbility { object, ability } => {
                        self.activate_ability(input.player, input.decision_id, object, ability)?
                    }
                    Action::PlayLand { object } => {
                        self.play_land(
                            input.player,
                            input.decision_id,
                            object.card,
                            CardFace::Front,
                        )?;
                    }
                    Action::PlayLandBackFace { object } => {
                        self.play_land(
                            input.player,
                            input.decision_id,
                            object.card,
                            CardFace::Back,
                        )?;
                    }
                    Action::ActivateMana { object } => {
                        self.begin_payment_mana(&input, object, Frame::Priority)?;
                    }
                    Action::Cast { card } => {
                        self.announce_priority_spell(input.player, card.card, CardFace::Front)?;
                    }
                    Action::CastBackFace { card } => {
                        self.announce_priority_spell(input.player, card.card, CardFace::Back)?;
                    }
                    Action::CastGranted { card, face, source } => {
                        self.announce_granted_spell(input.player, card.card, face, source)?
                    }
                    Action::CastFaceDown { card } => {
                        self.announce_face_down_spell(input.player, card.card)?;
                    }
                    Action::TurnFaceUp { object } => {
                        self.begin_turn_face_up(input.player, object)?;
                    }
                    Action::Pass => {
                        self.record_event(Event::PriorityPassed {
                            player: input.player,
                        })?;
                        self.rules_mut().passes.push(input.player);
                        // CR 117.4 applies to the current live player set.
                        if self.all_live_passed() {
                            self.begin_resolution()?;
                        } else {
                            self.rules_mut().priority = self
                                .next_live(input.player)
                                .ok_or("no live priority recipient")?;
                            self.stabilize()?;
                        }
                    }
                }
            }
            Frame::Targets { cast } => {
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing accepted target input")?;
                let objects = input.objects()?;
                let announced = (0..4)
                    .map(|v| {
                        objects
                            .iter()
                            .map(|object| self.object_handle_id(PlayerId(v), *object).cloned())
                            .collect::<Result<Vec<_>, _>>()
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let top = self.rules_mut().stack.last_mut().ok_or("missing stack")?;
                top.targets.extend(objects);
                if top.announced_targets.is_empty() {
                    top.announced_targets = announced;
                } else {
                    for (old, new) in top.announced_targets.iter_mut().zip(announced) {
                        old.extend(new);
                    }
                }
                self.stage_target_triggers()?;
                if cast.origin.is_spell() {
                    self.rules_mut().frame = self.announcement_mana_frame(cast)?;
                } else {
                    // The activation cost determines its next payment stage.
                    self.continue_activation_after_targets(cast)?;
                }
            }
            Frame::Mana { mut cast } => {
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing accepted mana input")?;
                match &input.answer {
                    Answer::Pay {
                        pay: PayAnswer::Activate { source },
                    } => {
                        let object = input.mana_source(*source)?;
                        self.begin_payment_mana(&input, object, Frame::Mana { cast })?;
                    }
                    Answer::Pay {
                        pay: PayAnswer::Finish { undo_on_failure },
                    } => {
                        cast.undo_mana = *undo_on_failure;
                        self.rules_mut().frame = self.finish_mana_frame(cast)?;
                    }
                    _ => return Err("mana response/frame invariant".into()),
                }
            }
            Frame::ManaSourceChoice {
                player,
                source,
                scope,
                resume,
            } => self.mana_source_choice_step(
                player,
                source,
                scope,
                self.saved_frame(resume)?.clone(),
            )?,
            Frame::ManaAbility { activation } => self.permanent_mana_step(*activation)?,
            Frame::Payment {
                cast,
                activation: Some(order),
            } => {
                self.activation_order_step(cast, order)?;
            }
            Frame::Payment {
                cast,
                activation: None,
            } => self.payment_step(cast)?,
            Frame::SpendMana { cast } => self.spend_mana_step(cast)?,
            frame @ (Frame::TriggerOrder { .. } | Frame::TriggerTargets { .. }) => {
                self.trigger_step(frame)?
            }
            frame @ (Frame::EntityTargets { .. }
            | Frame::PlayerTargets { .. }
            | Frame::StackTargets { .. }
            | Frame::ResolutionChoice { .. }) => self.actions_step(frame)?,
            Frame::Resolve { frame } => {
                let stack = self.entry(frame.stack_id)?.clone();
                let program = self.program_for(&stack)?.clone();
                // One spell-wide legality check before any block resolves.
                // CR 608.2b: if all targets are illegal, the entire spell does
                // not resolve, including its otherwise untargeted blocks.
                if frame
                    .condition_check
                    .as_ref()
                    .is_some_and(|check| !check.passed)
                    || (!frame.legal_targets.is_empty() && !frame.legal_targets.iter().any(|l| *l))
                {
                    self.finish_spell(stack.id, false)?;
                } else if let Some(instruction) = program.instructions.get(frame.cursor as usize) {
                    let Instruction::Kernel { node, .. } = instruction;
                    // CR 115.1d, 608.2b: choosing zero doesn't stop the spell
                    // or ability. Only its independently targeted leaves do nothing.
                    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
                    // CR 115.3, 608.2b: a group leaf whose object was not
                    // chosen, or is now an illegal target, does nothing.
                    let skipped_leaf = program.target_group().is_some()
                        && node.group_leaf_slot().is_some_and(|slot| {
                            frame.legal_targets.get(slot as usize) != Some(&true)
                        });
                    // CR 608.2b: separate modal target occurrences are checked
                    // independently. Untargeted instructions still execute if
                    // at least one announced target remains legal.
                    if stack.mode_mask.is_some()
                        && program.targets.len() > 1
                        && program.target_group().is_none()
                    {
                        let slots = mtg_contracts::kir::target_slots(node);
                        if let Some(&slot) = slots.first().filter(|_| slots.len() == 1)
                            && frame.legal_targets.get(slot as usize) != Some(&true)
                        {
                            let target = *self
                                .bound_object_target(&stack, slot as usize)
                                .ok_or("missing independent modal target")?;
                            self.finish_instruction(
                                frame,
                                InstructionOutcome::IllegalTarget { target },
                            )?;
                            return Ok(());
                        }
                    }
                    let skipped_optional = program.target_group().is_none()
                        && mtg_contracts::kir::target_slots(node).iter().any(|&slot| {
                            program
                                .targets
                                .get(slot as usize)
                                .is_some_and(|spec| spec.announcement.optional)
                                && frame.legal_targets.get(slot as usize) != Some(&true)
                        });
                    if skipped_leaf || skipped_optional {
                        self.finish_instruction(
                            frame,
                            InstructionOutcome::Effect { actual: None },
                        )?;
                        return Ok(());
                    }
                    return Ok(self.execute_kernel(
                        frame,
                        node.clone(),
                        instruction.source_block(),
                    )?);
                } else {
                    self.finish_spell(stack.id, true)?;
                }
            }
            Frame::CommanderReturn {
                object,
                destination,
                continuation,
            } => self.answer_commander_return(object, destination, continuation)?,
            frame @ (Frame::Attackers
            | Frame::Blockers { .. }
            | Frame::Damage
            | Frame::DamageChoice { .. }
            | Frame::Discard { .. }
            | Frame::CleanupClear
            | Frame::Stabilize { .. }) => self.combat_step(frame)?,
            Frame::Draw => {}
            Frame::Transition => self.transition_turn_step()?,
            Frame::EnterStep => self.enter_turn_step()?,
            Frame::TurnDraw { player, remaining } => self.turn_draw_step(player, remaining)?,
            Frame::Fault { reason } => return Err(RuleError::invariant(reason)),
            Frame::Finished { .. } => {}
        }
        Ok(())
    }
}
