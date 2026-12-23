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
    if let Some(player) = txn.state.rules.pending_concessions.first().copied() {
        txn.rules_mut().pending_concessions.remove(0);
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
        txn.back_to_hybrid()?;
    } else if let Frame::Mana { cast } = &txn.state.rules.frame
        && cast.tap_payment.is_none()
        && txn.state.rules.pending.is_none()
    {
        txn.spend_free_mana(cast.clone())?;
    } else {
        let frame = txn.working_frame();
        txn.step_frame(frame)?;
    }
    // Direct changes (e.g. designation changes) can restore an ability
    // without a batch to publish. CR 702.131b.
    if txn.step_first_batch == Some(txn.state.rules.next_batch_id) {
        txn.grant_ascend()?;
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

        Frame::ResolutionPayment { frame, payment } => {
            txn.resolution_payment_step(frame, payment)?
        }
        Frame::SpecialAction { payment } => txn.special_action_step(payment)?,
        Frame::DeclarationPayment { payment } => txn.declaration_payment_step(payment)?,
        frame @ Frame::LegendRule { .. } => txn.legend_step(frame)?,
        frame @ Frame::RevealAsDrawn { .. } => txn.reveal_as_drawn_step(frame)?,
        Frame::UntapStep { choice } => txn.untap_step_answer(choice)?,
        frame @ Frame::SacrificeCost { .. } => txn.sacrifice_step(frame)?,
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

            let colors = input.hybrid_colors(txn.entry_hybrid_symbols(txn.top()?)?)?;
            txn.rules_mut()
                .stack
                .last_mut()
                .ok_or("missing hybrid spell")?
                .hybrid_colors = colors;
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
                Action::PlayLand { object } => {
                    txn.play_land(
                        input.player,
                        input.decision_id,
                        object.card,
                        CardFace::Front,
                    )?;
                }
                Action::PlayLandBackFace { object } => {
                    txn.play_land(input.player, input.decision_id, object.card, CardFace::Back)?;
                }
                Action::ActivateMana { object } => {
                    txn.begin_payment_mana(&input, object, Frame::Priority)?;
                }
                Action::Cast { card } => {
                    txn.announce_priority_spell(input.player, card.card, CardFace::Front)?;
                }
                Action::CastBackFace { card } => {
                    txn.announce_priority_spell(input.player, card.card, CardFace::Back)?;
                }
                Action::CastFused { card } => {
                    txn.announce_priority_spell(input.player, card.card, CardFace::Fused)?;
                }
                Action::CastGranted { card, face, source } => {
                    txn.announce_granted_spell(input.player, card.card, face.into(), source)?
                }
                Action::CastFaceDown { card } => {
                    txn.announce_face_down_spell(input.player, card.card)?;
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
                        face_down::SpecialActionKind::Unlock { half: half.into() },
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
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing accepted target input")?;
            if txn
                .program()?
                .targets
                .first()
                .is_some_and(|t| t.domain == TargetDomain::StackOrBattlefield)
                && let Candidate::Stack { stack } = *input.one()?
            {
                txn.store_stack_targets(cast.stack_id, vec![stack])?;
                if cast.origin.is_spell() {
                    txn.rules_mut().frame = txn.announcement_mana_frame(cast)?;
                } else {
                    // The activation cost determines its next payment stage.
                    txn.continue_activation_after_targets(cast)?;
                }
                return Ok(());
            }
            let objects = input.objects()?;
            let pick_players = input.pick_players()?;
            let announced = (0..4)
                .map(|v| {
                    objects
                        .iter()
                        .map(|object| txn.object_handle_id(PlayerId(v), *object).cloned())
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?;
            let top = txn.rules_mut().stack.last_mut().ok_or("missing stack")?;
            top.targets.extend(objects);
            top.target_players.extend(pick_players);
            if top.announced_targets.is_empty() {
                top.announced_targets = announced;
            } else {
                for (old, new) in top.announced_targets.iter_mut().zip(announced) {
                    old.extend(new);
                }
            }
            txn.after_targets(cast)?;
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
        frame @ (Frame::EntityTargets { .. }
        | Frame::PlayerTargets { .. }
        | Frame::StackTargets { .. }
        | Frame::ResolutionChoice { .. }) => txn.actions_step(frame)?,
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
                || (!frame.legal_targets.is_empty() && !frame.legal_targets.iter().any(|l| *l))
            {
                // CR 702.140b, 608.3b: with no legal target a mutating spell
                // resolves as the creature spell it is.
                let creature = program.resolution == SpellResolution::Merge;
                txn.finish_spell(stack.id, creature)?;
            } else if let Some(instruction) = program.instructions.get(frame.cursor as usize) {
                let Instruction::Kernel { node, .. } = instruction;
                // CR 115.1d, 608.2b: choosing zero doesn't stop the spell
                // or ability. Only its independently targeted leaves do nothing.
                // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
                // CR 115.3, 608.2b: a group leaf whose object was not
                // chosen, or is now an illegal target, does nothing.
                let skipped_leaf = program.target_group().is_some()
                    && node
                        .group_leaf_slot()
                        .is_some_and(|slot| frame.legal_targets.get(slot as usize) != Some(&true));
                // CR 608.2b: separate modal target occurrences are checked
                // independently. An instruction that needs its illegal target
                // is skipped; any other still executes, and its own actions
                // on that target do nothing.
                if stack.mode_mask.is_some()
                    && program.targets.len() > 1
                    && program.target_group().is_none()
                {
                    let slots = mtg_contracts::kir::target_slots(node);
                    if let Some(&slot) = slots.first().filter(|_| slots.len() == 1)
                        && frame.legal_targets.get(slot as usize) != Some(&true)
                        && mtg_contracts::kir::needs_target(node, slot)
                    {
                        let slot = slot as usize;
                        let outcome = if let Some(&target) = txn.bound_stack_target(&stack, slot) {
                            InstructionOutcome::StackTargetIllegal { target }
                        } else if let Some(&target) = txn.bound_object_target(&stack, slot) {
                            InstructionOutcome::IllegalTarget { target }
                        } else {
                            InstructionOutcome::Effect { actual: None }
                        };
                        txn.finish_instruction(frame, outcome)?;
                        return Ok(());
                    }
                }
                let skipped_optional = program.target_group().is_none()
                    && !program.whole_target_set(node)
                    && mtg_contracts::kir::target_slots(node).iter().any(|&slot| {
                        program
                            .targets
                            .get(slot as usize)
                            .is_some_and(|spec| spec.announcement.optional)
                            && frame.legal_targets.get(slot as usize) != Some(&true)
                            && !node.places_without_target(slot)
                    });
                if skipped_leaf || skipped_optional {
                    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })?;
                    return Ok(());
                }
                return Ok(txn.execute_kernel(frame, node.clone(), instruction.source_block())?);
            } else if matches!(stack.kind, StackKind::Replacement { .. }) {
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
