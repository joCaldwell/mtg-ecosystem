//! One rule step: the suspended frame selects the routine that advances it.
use crate::engine::*;

impl RulesTxn {
    #[inline]
    pub(crate) fn step(&mut self) -> Result<(), RuleError> {
        step(self)
    }

    /// The working copy of the suspended frame that one rule step advances.
    /// A frame holds progress only, so the copy has nothing to reconcile. The
    /// suspended frame stays installed, for authority checks, until the step
    /// installs its successor.
    #[inline]
    pub(crate) fn working_frame(&self) -> Frame {
        working_frame(self)
    }

    #[inline]
    pub(in crate::engine) fn step_frame(&mut self, frame: Frame) -> Result<(), RuleError> {
        step_frame(self, frame)
    }
}

fn step(txn: &mut RulesTxn) -> Result<(), RuleError> {
    txn.check_history_capacity()?;
    txn.refresh_removal_target_facts()?;
    if let Some(player) = txn.departs_next()? {
        txn.apply_departure(player)?;
    } else if txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|input| matches!(input.answer, Answer::Cancel))
    {
        txn.cancel_payment()?;
    } else if txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|input| matches!(input.answer, Answer::Back))
    {
        txn.go_back()?;
    } else if let Frame::Mana { cast } = &txn.state.rules.frame
        && cast.tap_payment.is_none()
        && txn.state.rules.pending.is_none()
    {
        txn.spend_free_mana(cast.clone())?;
    } else {
        let frame = txn.working_frame();
        txn.step_frame(frame)?;
    }
    // Direct changes (e.g. marks) can restore an ability
    // without a batch to publish. CR 702.131b.
    if txn.step_first_batch == Some(txn.state.rules.next_batch_id) {
        marks::grant_automatic(txn)?;
    }
    if day_night::follow(txn)? {
        txn.stabilize()?;
    }
    txn.schedule_linked_return();
    // An invocation that left the stack stays owned only while the
    // installed frame still resumes it (CR 608.2m).
    txn.retire_returned_frames()?;
    replacement::body::start_queued(txn)?;
    txn.release_detached();
    txn.retire_resolution_triggers();
    Ok(())
}
fn working_frame(txn: &RulesTxn) -> Frame {
    Frame::clone(&txn.state.rules.frame)
}
fn step_frame(txn: &mut RulesTxn, frame: Frame) -> Result<(), RuleError> {
    match frame {
        Frame::BattlefieldEntry { entry } => txn.battlefield_entry_step(*entry)?,
        Frame::LinkedReturn { group } => txn.linked_return_step(*group)?,
        Frame::ReplacementOrder { order } => txn.replacement_order_step(*order)?,
        Frame::Kernel { task } => txn.step_kernel_task(*task)?,
        Frame::SettleBatch { batch } => txn.settle_pending_batch(*batch)?,

        Frame::Paying { payment } => payment::paying::step(txn, *payment)?,
        frame @ Frame::LegendRule { .. } => txn.legend_step(frame)?,
        frame @ Frame::RevealAsDrawn { .. } => txn.reveal_as_drawn_step(frame)?,
        Frame::UntapStep { choice } => txn.untap_step_answer(choice)?,
        Frame::ChosenObjectCost {
            cast,
            counter_source,
        } => txn.chosen_cost_step(cast, counter_source)?,
        Frame::Setup => txn.setup_step()?,

        Frame::AdditionalCosts { cast } => txn.bind_additional_costs(cast)?,
        Frame::ChooseModes { cast } => txn.bind_modes(cast)?,
        Frame::HybridCost { cast } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing hybrid cost choice")?;

            let colors = input.hybrid_colors(&txn.entry_hybrid_symbols(txn.top()?)?)?;
            txn.rules_mut()
                .stack
                .last_mut()
                .ok_or("missing hybrid spell")?
                .declaration
                .hybrid = colors;
            txn.continue_announcement(cast)?;
        }
        Frame::AnnounceX { cast } => txn.bind_x(cast)?,
        Frame::AnnounceCounterRemoval { cast } => txn.bind_counter_removal(cast)?,
        Frame::CounterPlacement { .. } => txn.counter_placement_step()?,
        Frame::Priority => {
            let input = txn
                .rules_mut_preserving_layers()
                .pending
                .take()
                .ok_or("missing accepted priority input")?;
            match input.action()? {
                Action::ActivateAbility { object, ability } => {
                    txn.activate_ability(input.player, input.decision_id, object, ability)?
                }
                Action::PlayLand { object, under } => {
                    txn.play_land(
                        input.player,
                        input.decision_id,
                        object.card,
                        CardFace::Front,
                        under,
                    )?;
                }
                Action::PlayLandBackFace { object, under } => {
                    txn.play_land(
                        input.player,
                        input.decision_id,
                        object.card,
                        CardFace::Back,
                        under,
                    )?;
                }
                Action::ActivateMana { object } => {
                    txn.begin_payment_mana(&input, object, Frame::Priority)?;
                }
                action @ (Action::Cast { .. }
                | Action::CastBackFace { .. }
                | Action::CastFused { .. }
                | Action::CastGranted { .. }
                | Action::CastFaceDown { .. }) => {
                    let cast = proposals::CastAction::of(&action, |object| Ok(*object))?
                        .ok_or("not a cast action")?;
                    txn.announce_cast(input.player, cast)?;
                }
                Action::TurnFaceUp { object, route } => {
                    txn.begin_special_action(
                        face_down::SpecialActionKind::TurnFaceUp { route },
                        input.player,
                        object,
                    )?;
                }
                Action::ExileFromHand { card } => {
                    txn.begin_special_action(
                        face_down::SpecialActionKind::ExileFromHand,
                        input.player,
                        card,
                    )?;
                }
                Action::UnlockDoor { permanent, half } => {
                    txn.begin_special_action(
                        face_down::SpecialActionKind::Unlock { half },
                        input.player,
                        permanent,
                    )?;
                }
                Action::Pass => {
                    txn.record_event(Event::PriorityPassed {
                        player: input.player,
                    })?;
                    txn.rules_mut_preserving_layers().passes.push(input.player);
                    // CR 117.4 applies to the current live player set.
                    if txn.all_live_passed() {
                        txn.begin_resolution()?;
                    } else {
                        txn.rules_mut_preserving_layers().priority = txn
                            .next_live(input.player)
                            .ok_or("no live priority recipient")?;
                        txn.stabilize()?;
                    }
                }
            }
        }
        Frame::Targets { cast } => {
            if txn.store_targets(cast.stack_id)? {
                txn.after_targets(cast)?;
            }
        }
        Frame::Mana { mut cast } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing accepted mana input")?;
            match &input.answer {
                Answer::Pay {
                    pay: PayAnswer::Tap { picks },
                } => {
                    let mut selected = Vec::with_capacity(picks.len());
                    let pays = input.decision.shape.assign_taps(picks)?;
                    for (pick, pay) in picks.iter().zip(pays) {
                        let Candidate::Object { object } =
                            input.decision.candidate(pick.candidate)?
                        else {
                            return Err("invalid tap payment candidate".into());
                        };
                        selected.push((*object, pay));
                    }
                    cast.tap_payment = (!selected.is_empty()).then_some(selected);
                    txn.mana_due(txn.top()?, &cast)?;
                    txn.rules_mut().frame = Frame::Mana { cast };
                }
                Answer::Pay {
                    pay: PayAnswer::Activate { source, .. },
                } => {
                    let object = input.mana_source(*source)?;
                    txn.begin_payment_mana(&input, object, Frame::Mana { cast })?;
                }
                Answer::Pay {
                    pay: PayAnswer::Announce { halves },
                } => txn.announce_again(cast, halves.clone())?,
                Answer::Pay {
                    pay: PayAnswer::Finish { undo_on_failure },
                } => {
                    cast.undo_mana = *undo_on_failure;
                    txn.rules_mut().frame = txn.finish_mana_frame(cast)?;
                }
                _ => return Err("mana response/frame invariant".into()),
            }
        }
        Frame::ManaSourceChoice {
            player,
            source,
            scope,
            resume,
        } => {
            txn.mana_source_choice_step(player, source, scope, txn.saved_frame(resume)?.clone())?
        }
        Frame::ManaAbility { activation } => txn.permanent_mana_step(*activation)?,
        Frame::ManaTrigger { mana } => txn.mana_child_step(*mana)?,
        Frame::Payment {
            cast,
            order: Some(order),
        } => {
            txn.payment_order_step(cast, order)?;
        }
        Frame::Payment { cast, order: None } => txn.payment_step(cast)?,
        Frame::SpendMana { cast } => txn.spend_mana_step(cast)?,
        frame @ (Frame::TriggerOrder { .. }
        | Frame::TriggerTargets { .. }
        | Frame::TriggerDivide { .. }) => txn.trigger_step(frame)?,
        Frame::Divide { cast } => {
            txn.bind_division(cast.stack_id)?;
            txn.after_entity_targets(cast)?;
        }
        frame @ Frame::ResolutionChoice { .. } => txn.actions_step(frame)?,
        Frame::Resolve { frame } => {
            let stack = txn.entry(frame.stack_id)?.clone();
            let program = txn.program_for(&stack)?.clone();
            // One spell-wide legality check before any block resolves.
            // CR 608.2b: if all targets are illegal, the entire spell does
            // not resolve, including its otherwise untargeted blocks.
            if frame
                .condition_check
                .as_ref()
                .is_some_and(|check| !check.passed)
                || frame.all_targets_illegal()
            {
                // CR 702.140b, 608.3b: with no legal target a mutating spell
                // resolves as the creature spell it is, and a bestowed one
                // as the creature spell it becomes again (CR 702.103e).
                let creature = program.resolution == SpellResolution::Merge
                    || (stack.kind.is_spell()
                        && attachments::bestowed(txn, txn.current(stack.source_id()?)?));
                txn.finish_spell(stack.id, creature)?;
            } else if let Some(instruction) = program.instructions.get(frame.cursor as usize) {
                let Instruction::Kernel { node, .. } = instruction;
                // CR 115.1d, 608.2b-c: an instruction whose target was not
                // chosen, or is now illegal, does nothing. One that does not
                // need it still executes, and its own actions on that target
                // do nothing. Choosing no target doesn't stop the rest.
                let missing = (mtg_contracts::kir::target_uses(node).into_iter())
                    .find(|&at| !frame.legal(at) && mtg_contracts::kir::requires_target(node, at));
                if let Some(at) = missing {
                    let outcome = match stack.targets.pick(at).map(|pick| &pick.target) {
                        Some(&AnnouncedTarget::Stack { stack: target, .. }) => {
                            InstructionOutcome::StackTargetIllegal { target }
                        }
                        Some(&AnnouncedTarget::Object { object, .. }) => {
                            InstructionOutcome::IllegalTarget { target: object }
                        }
                        Some(AnnouncedTarget::Player { .. }) | None => {
                            InstructionOutcome::Effect { actual: None }
                        }
                    };
                    txn.finish_instruction(frame, outcome)?;
                    return Ok(());
                }
                return Ok(txn.execute_kernel(frame, node.clone(), instruction.source_block())?);
            } else if matches!(stack.kind, StackKind::Body { .. }) {
                replacement::body::finish(txn, stack.id)?;
            } else if program.resolution == SpellResolution::Merge {
                return txn.begin_merge(frame);
            } else {
                txn.finish_spell(stack.id, true)?;
            }
        }
        Frame::CommanderReturn {
            object,
            continuation,
            ..
        } => txn.answer_commander_return(object, continuation)?,
        frame @ (Frame::Attackers
        | Frame::Blockers { .. }
        | Frame::Damage
        | Frame::DamageChoice { .. }
        | Frame::Discard { .. }
        | Frame::CleanupClear
        | Frame::Stabilize { .. }) => txn.combat_step(frame)?,
        Frame::Draw => {}
        Frame::Transition => txn.transition_turn_step()?,
        Frame::EnterStep => txn.enter_turn_step()?,
        Frame::TurnDraw { player, remaining } => txn.turn_draw_step(player, remaining)?,
        Frame::Fault { reason } => return Err(RuleError::invariant(reason)),
        Frame::Finished { .. } => {}
    }
    Ok(())
}
