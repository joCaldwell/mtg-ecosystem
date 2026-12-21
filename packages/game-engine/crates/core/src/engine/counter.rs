//! CR 608.2b, 701.6: counter the announced stack instance, leaving paid
//! costs and cast history intact. CR 702.34a still applies to stack departure.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::StackTargetClass;
use mtg_contracts::kir::{Node, Ref, Verb};

impl RulesTxn {
    #[inline]
    pub(super) fn bind_stack_targets(&mut self, cast: Casting) -> Result<(), String> {
        bind_stack_targets(self, cast)
    }

    #[inline]
    pub(super) fn store_stack_targets(
        &mut self,
        invocation: StackId,
        targets: Vec<StackId>,
    ) -> Result<(), String> {
        store_stack_targets(self, invocation, targets)
    }

    #[inline]
    pub(super) fn execute_counter(
        &mut self,
        frame: Resolving,
        what: Ref,
        source_block: u32,
    ) -> Result<(), String> {
        execute_counter(self, frame, what, source_block)
    }

    #[inline]
    pub(super) fn authorize_counter(
        &self,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<(), String> {
        authorize_counter(self, cause, group)
    }

    #[inline]
    pub(super) fn validate_counter_outcome(
        &self,
        frame: &Resolving,
        cursor: u32,
        instruction: &Instruction,
        outcome: &InstructionOutcome,
    ) -> Result<(), String> {
        validate_counter_outcome(self, frame, cursor, instruction, outcome)
    }
}

fn bind_stack_targets(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing stack targets")?;
    txn.store_stack_targets(txn.top()?.id, input.stack_targets()?)?;
    if cast.origin.is_spell() {
        txn.rules_mut().frame = txn.announcement_mana_frame(cast)?;
    } else {
        txn.continue_activation_after_targets(cast)?;
    }
    Ok(())
}
fn store_stack_targets(
    txn: &mut RulesTxn,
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
                    .map(|&target| txn.stack_handle_id(PlayerId(viewer), target).cloned())
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    let top = txn
        .rules_mut()
        .stack
        .last_mut()
        .filter(|entry| entry.id == invocation)
        .ok_or("missing stack-targeting invocation")?;
    top.stack_targets = targets;
    top.announced_stack_targets = announced;
    Ok(())
}
fn execute_counter(
    txn: &mut RulesTxn,
    frame: Resolving,
    what: Ref,
    source_block: u32,
) -> Result<(), String> {
    let operand = txn.stack_operand(&frame, what)?;
    let target = operand.id;
    let present = txn
        .live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
        .is_some();
    let domain = operand.domain;
    let outcome = if !operand.legal {
        InstructionOutcome::StackTargetIllegal { target }
    } else if !present {
        InstructionOutcome::StackObjectNoLongerPresent { target }
    } else {
        match txn.commit(
            ProposedEvent::CounterStackObject {
                target,
                countering: frame.stack_id,
                domain,
            },
            txn.instruction_cause(&frame, source_block)?,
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
    txn.finish_instruction(frame, outcome)
}
fn authorize_counter(txn: &RulesTxn, cause: &BatchCause, group: &EventGroup) -> Result<(), String> {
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
    let (frame, node, block) = match &txn.state.rules.frame {
        Frame::Resolve { frame } => {
            let (node, block) = txn.resolving_node(frame)?;
            (frame, node, block)
        }
        _ => txn.active_kernel_node()?,
    };
    let Node::Do(Verb::Counter { what }) = node else {
        return Err("counter requires a counter instruction".into());
    };
    let operand = txn.stack_operand(frame, *what)?;
    if *countering != frame.stack_id
        || operand.id != *target
        || operand.domain != *domain
        || txn
            .live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
            .is_none()
        || *cause != txn.instruction_cause(frame, block)?
    {
        return Err("counter occurrence does not match resolution".into());
    }
    Ok(())
}
fn validate_counter_outcome(
    txn: &RulesTxn,
    frame: &Resolving,
    cursor: u32,
    instruction: &Instruction,
    outcome: &InstructionOutcome,
) -> Result<(), String> {
    match outcome {
        InstructionOutcome::Kernel { outcomes } => {
            for outcome in outcomes {
                txn.validate_counter_outcome(frame, cursor, instruction, outcome)?;
            }
        }
        InstructionOutcome::CounterTransfer { receipt } => {
            let origin = &receipt.transfer.origin;
            let Instruction::Kernel { node, .. } = instruction;
            let Some(mtg_contracts::kir::Node::Do(Verb::TransferCounters {
                from,
                to,
                counter,
                amount,
            })) = node.at(&origin.path)
            else {
                return Err("missing retained transfer instruction".into());
            };
            let entry = txn.entry(frame.stack_id)?;
            let bound = |operand: &mtg_contracts::kir::Ref| match operand {
                mtg_contracts::kir::Ref::Source => entry.source,
                mtg_contracts::kir::Ref::Target { slot }
                    if frame.legal_targets.get(*slot as usize) == Some(&true) =>
                {
                    txn.bound_object_target(entry, *slot as usize).copied()
                }
                // CR 603.7c: the incarnation the trigger event named.
                mtg_contracts::kir::Ref::EventObject { role } => entry
                    .kind
                    .event_binding()
                    .ok()?
                    .captured_object_at_match(*role)
                    .ok()?,
                _ => None,
            };
            // CR 122.5, 608.2d: a fixed move has its one bound recipient.
            // CR 608.2d, 122.5: a divided move credits distinct recipients
            // other than its origin, each at least one. Its bound shares
            // are not saved, so credits are not compared with them.
            let credits = &receipt.transfer.credits;
            let recipients = match (to, amount) {
                (
                    mtg_contracts::kir::SetExpr::One { object },
                    mtg_contracts::kir::Amount::Fixed { value },
                ) => matches!(credits.as_slice(), [credit]
                    if bound(object) == Some(credit.object) && credit.amount == *value),
                (
                    mtg_contracts::kir::SetExpr::Pool { .. },
                    mtg_contracts::kir::Amount::Share { .. },
                ) => credits.iter().enumerate().all(|(index, credit)| {
                    credit.amount >= Quantity::from(1)
                        && credit.object != receipt.transfer.from
                        && credits[..index]
                            .iter()
                            .all(|seen| seen.object != credit.object)
                }),
                _ => false,
            };
            if !receipt.valid()
                || receipt.debit.occurrence.batch >= txn.state.rules.next_batch_id
                || origin.stack != frame.stack_id
                || origin.instruction != cursor
                || !recipients
                || bound(from) != Some(receipt.transfer.from)
                || matches!(counter,mtg_contracts::kir::CounterSelection::Named(kind) if credits.iter().any(|credit| credit.counter != *kind))
            {
                return Err("invalid retained transfer".into());
            }
        }
        InstructionOutcome::CounterPlacements { events } => {
            let Some(first) = events.first() else {
                return Ok(());
            };
            let batch = first.occurrence.batch;
            let simultaneous = !first.occurrence.path.is_empty();
            // Proliferate may put multiple counter kinds on one recipient.
            // Each recipient has one occurrence and consecutive actual
            // members. Replacement can erase all actuals for a recipient.
            let occurrences = events.chunk_by(|a, b| a.occurrence == b.occurrence);
            let mut next_path = 0;
            if batch >= txn.state.rules.next_batch_id
                || occurrences.enumerate().any(|(index, members)| {
                    let occurrence = &members[0].occurrence;
                    let valid_path = match occurrence.path.as_slice() {
                        [path] if simultaneous => {
                            let in_order = *path >= next_path;
                            next_path = path.saturating_add(1);
                            in_order && (*path as usize) < txn.event_group_limit()
                        }
                        [] => !simultaneous && index == 0,
                        _ => false,
                    };
                    index >= txn.event_group_limit()
                        || occurrence.batch != batch
                        || !valid_path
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
                    txn.stack_operand(frame, what)
                        .ok()
                        .filter(|operand| operand.id == *target && operand.legal)
                })
                .ok_or("snapshot counter outcome lacks its stack operand")?;
            let domain = operand.domain;
            let rules = &txn.state.rules;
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
                        let face = txn
                            .copiable_values(CopiableView::Spell {
                                original,
                                face_down: original_face_down,
                            })?
                            .face;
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
