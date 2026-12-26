//! Batch capacity/authority validation, transaction staging, and batch commit entry points.

use mtg_view::Zone;

use super::super::{
    BatchAuthority, BatchCause, BoundBatch, CommittedBatch, EntryOverride, EventGroup, collect,
    entry_gift,
};
use crate::engine::{
    Frame, ManaActivationReceipt, ObjectId, ProposedEvent, RuleFault, RulesTxn, Shared,
    batch_settlement, capacities, kir, payment,
};

impl RulesTxn {
    // CR 700.1: grouping is explicit. Ordinary trigger matching consumes the
    // actual outcomes and group observer views. General replacement/prevention
    // consumers remain outside these closed profiles.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn commit_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
    ) -> Result<CommittedBatch, String> {
        commit_batch(self, cause, group)
    }

    /// A performing step's batch: its checks read the step's bindings.
    #[inline]
    pub(in crate::engine) fn commit_step_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        task: &kir::Task,
    ) -> Result<CommittedBatch, String> {
        commit_step_batch(self, cause, group, task)
    }

    #[inline]
    pub(in crate::engine) fn commit_activated_mana(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        paid: Option<&ManaActivationReceipt>,
    ) -> Result<CommittedBatch, String> {
        commit_activated_mana(self, cause, group, paid)
    }

    /// Only a checked retained batch can authorize a transformed occurrence.
    #[inline]
    pub(in crate::engine) fn commit_settled_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        settlement: Option<batch_settlement::SettlementAuthority>,
    ) -> Result<CommittedBatch, String> {
        commit_settled_batch(self, cause, group, settlement)
    }

    #[inline]
    pub(in crate::engine) fn commit_entry_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        entries: &[(ObjectId, EntryOverride)],
    ) -> Result<CommittedBatch, String> {
        commit_entry_batch(self, cause, group, entries)
    }

    #[inline]
    pub(in crate::engine) fn commit_ordered_payment_batch(
        &mut self,
        cause: BatchCause,
        children: Vec<EventGroup>,
        payment: &[Option<payment::BoundCostTerm>],
    ) -> Result<CommittedBatch, String> {
        commit_ordered_payment_batch(self, cause, children, payment)
    }

    #[inline]
    fn commit_batch_inner(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        entry_override: &[(ObjectId, EntryOverride)],
        settlement: Option<batch_settlement::SettlementAuthority>,
        bound: BoundBatch<'_>,
    ) -> Result<CommittedBatch, String> {
        commit_batch_inner(self, cause, group, entry_override, settlement, bound)
    }
}

#[inline]
fn commit_activated_mana(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    paid: Option<&ManaActivationReceipt>,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::Mana(paid))
}

fn commit_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::None)
}

fn commit_step_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    task: &kir::Task,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::Step(task))
}

fn commit_settled_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    settlement: Option<batch_settlement::SettlementAuthority>,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], settlement, BoundBatch::None)
}

fn commit_entry_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    entries: &[(ObjectId, EntryOverride)],
) -> Result<CommittedBatch, String> {
    if entries.is_empty() {
        return Err("an entry batch names its entrants".into());
    }
    txn.commit_batch_inner(cause, group, entries, None, BoundBatch::None)
}

fn commit_ordered_payment_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    children: Vec<EventGroup>,
    payment: &[Option<payment::BoundCostTerm>],
) -> Result<CommittedBatch, String> {
    let group = EventGroup::Ordered { children };
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::Payment(payment))
}

fn check_and_collect_batch<'a>(
    txn: &mut RulesTxn,
    cause: &BatchCause,
    group: &'a EventGroup,
    entry_override: &[(ObjectId, EntryOverride<'_>)],
    performing: Option<&kir::Task>,
) -> Result<Vec<&'a ProposedEvent>, String> {
    let mut events = vec![];
    {
        fn members(g: &EventGroup, depth: u32) -> Result<usize, u32> {
            if depth > capacities::EVENT_GROUP_DEPTH {
                return Err(depth);
            }
            Ok(match g {
                EventGroup::Occurrence { .. } => 1,
                EventGroup::Simultaneous { occurrences } => occurrences.len(),
                EventGroup::Ordered { children } => {
                    let mut total = 0usize;
                    for child in children {
                        total = total.saturating_add(members(child, depth + 1)?);
                    }
                    total
                }
            })
        }
        let requested = match members(group, 0) {
            Ok(n) => n,
            Err(requested) => {
                return Err(
                    txn.capacity_error(RuleFault::EventGroupDepthCapacityExceeded {
                        capacity: capacities::EVENT_GROUP_DEPTH,
                        requested,
                    }),
                );
            }
        };
        if requested > txn.event_group_limit() {
            return Err(txn.capacity_error(RuleFault::EventGroupCapacityExceeded {
                capacity: txn.event_group_limit(),
                requested,
            }));
        }
    }
    collect(
        group,
        txn,
        0,
        txn.event_group_limit(),
        &mut events,
        false,
        (cause, entry_override),
    )?;
    if *cause == BatchCause::StateBased {
        for event in &events {
            if let ProposedEvent::Sacrifice { object, .. } = event
                && txn.saga_sacrifice(txn.current(*object)?, None)?.as_ref() != Some(*event)
            {
                return Err("state-based sacrifice requires a finished Saga".into());
            }
        }
    }
    if events
        .iter()
        .any(|e| matches!(e, ProposedEvent::CreateTokens { .. }))
    {
        txn.validate_token_group(
            performing.ok_or("creation outside a resolving step")?,
            cause,
            group,
        )?;
    }
    Ok(events)
}

fn check_source_counter_cost(
    cause: &BatchCause,
    events: &[&ProposedEvent],
    payment: &[Option<payment::BoundCostTerm>],
) -> Result<(), String> {
    if let Some(term) = payment
        .iter()
        .flatten()
        .find(|term| term.pays_source_counters())
    {
        let source = match cause {
            &(BatchCause::AbilityActivation { source, .. }
            | BatchCause::ManaActivation { source, .. }) => source,
            // CR 118.12: what a resolving ability asks for.
            _ => term.subject()?,
        };
        if events
            .iter()
            .filter_map(|event| match event {
                ProposedEvent::PayCounterCost { object, .. } => Some(*object),
                _ => None,
            })
            .ne(std::iter::once(source))
        {
            return Err("counter cost must pay once from its source".into());
        }
    }
    Ok(())
}

fn check_departed_mana_producer(
    txn: &RulesTxn,
    cause: &BatchCause,
    events: &[&ProposedEvent],
) -> Result<(), String> {
    // CR 113.7a, 608.2h: a departed producer is still the exact
    // source of this resolving instruction.
    let (frame, _, block) = txn.active_kernel_node()?;
    let &BatchCause::Instruction {
        source: Some(source),
        ..
    } = cause
    else {
        return Err("departed mana producer requires an instruction cause".into());
    };
    let recipient = txn.resolving_mana_recipient()?;
    if *cause != txn.instruction_cause(frame, block)?
        || events.iter().any(|event| {
            !matches!(event, ProposedEvent::AddMana { player, source: producer, .. }
                if *player == recipient && *producer == source)
        })
    {
        return Err("mana occurrence does not match its resolving instruction".into());
    }
    Ok(())
}

fn resolve_batch_authority<'a>(
    txn: &RulesTxn,
    cause: &BatchCause,
    group: &EventGroup,
    events: &[&ProposedEvent],
    entry_override: &'a [(ObjectId, EntryOverride<'a>)],
    settlement: Option<batch_settlement::SettlementAuthority>,
    bound: BoundBatch<'a>,
) -> Result<BatchAuthority<'a>, String> {
    let payment = match bound {
        BoundBatch::Payment(payment) => payment,
        _ => &[],
    };
    let placing = matches!(&txn.state.rules.frame, Frame::CounterPlacement { transaction } if transaction.cause == *cause);
    let land = match cause {
        BatchCause::LandPlay {
            player,
            source,
            face,
            ..
        } => Some((*source, *player, *face)),
        _ => None,
    };
    // CR 107.3m: the source of a completing permanent spell carries
    // its announced X even when an entry replacement also chose modifiers.
    let resolving_spell = match cause {
        BatchCause::SpellCompletion {
            stack_id, source, ..
        } if matches!(events,
                    [ProposedEvent::Move { object, destination: Zone::Battlefield }] if object == source) =>
        {
            let spell = txn.entry(*stack_id)?;
            if spell.source != Some(*source) || !spell.kind.is_spell() {
                return Err("permanent spell completion source mismatch".into());
            }
            Some((*source, *stack_id))
        }
        _ => None,
    };
    check_source_counter_cost(cause, events, payment)?;
    // CR 601.2h, 605.3. Each debit must be the bound member of this
    // activation. Ordered settlement also checks its position and balance.
    let mut debits = events.iter().filter_map(|event| match event {
        ProposedEvent::RemovePlayerCounters {
            player,
            counter,
            amount,
        } => Some((*player, *counter, amount)),
        _ => None,
    });
    let debit = debits.next();
    let mut terms = payment
        .iter()
        .flatten()
        .filter_map(|term| term.player_debit());
    let authority = if let Some((payer, object, kind, amount)) = terms.next() {
        if terms.next().is_some()
            || debits.next().is_some()
            || debit != Some((payer, kind, amount))
            || !(matches!(cause, BatchCause::Instruction { .. })
                || matches!(cause, BatchCause::AbilityActivation { player, source, .. } | BatchCause::ManaActivation { player, source, .. } if *player == payer && Some(*source) == object))
        {
            return Err("unbound player counter payment".into());
        }
        BatchAuthority::BoundPayment(payment)
    } else if debit.is_some()
        && matches!(bound, BoundBatch::None)
        && txn.active_kernel_node().is_ok_and(|(_, node, _)| {
            matches!(
                node.verb(),
                Some(mtg_contracts::kir::Verb::RemovePlayerCounters { .. })
            )
        })
    {
        txn.authorize_player_counter_removal(cause, group)?;
        BatchAuthority::RemovePlayerCounters
    } else if debit.is_some() {
        return Err("unbound resolution counter payment".into());
    } else if let BoundBatch::Mana(paid) = bound {
        BatchAuthority::ActivateMana(paid)
    } else if !payment.is_empty() {
        BatchAuthority::BoundPayment(payment)
    } else if !entry_override.is_empty() || land.is_some() || resolving_spell.is_some() {
        BatchAuthority::BattlefieldEntry {
            entries: entry_override,
            land,
            resolving_spell,
        }
    } else if *cause == BatchCause::PrecombatMainLore {
        if txn.main_phase_lore_group()?.as_ref() != Some(group) {
            return Err("unauthorized precombat main lore placement".into());
        }
        BatchAuthority::PlaceMainPhaseLore
    } else if matches!(&txn.state.rules.frame, Frame::CounterPlacement { transaction } if transaction.transfer.is_some())
    {
        txn.authorize_counter_batch(cause, group)?;
        BatchAuthority::TransferCounters
    } else if placing
        || events.iter().any(|e| {
            matches!(
                e,
                ProposedEvent::PutCounters { .. } | ProposedEvent::GivePlayerCounters { .. }
            )
        })
    {
        txn.authorize_counter_batch(cause, group)?;
        BatchAuthority::PlaceCounters
    } else if *cause != BatchCause::StateBased
        && events
            .iter()
            .any(|event| matches!(event, ProposedEvent::RemoveCounters { .. }))
    {
        txn.authorize_counter_removal(cause, group)?;
        BatchAuthority::RemoveCounters
    } else if events
        .iter()
        .any(|event| matches!(event, ProposedEvent::CounterStackObject { .. }))
    {
        txn.authorize_counter(cause, group)?;
        BatchAuthority::CounterStackObject
    } else if events.iter().any(|event| {
        matches!(event, ProposedEvent::AddMana { source, .. } if txn.current(*source).is_err()
            && txn.state.rules.cards.get(&source.card).is_some_and(|card| txn.is_live(card.owner)))
    }) {
        check_departed_mana_producer(txn, cause, events)?;
        BatchAuthority::ResolveManaProduction
    } else if let Some(authority) = settlement {
        BatchAuthority::Settlement(authority)
    } else if let (
        BatchCause::Casting {
            player,
            source,
            face,
            face_down,
            ..
        },
        EventGroup::Occurrence {
            proposed:
                ProposedEvent::Move {
                    object,
                    destination: Zone::Stack,
                },
        },
    ) = (cause, group)
        && source == object
    {
        BatchAuthority::SpellToStack {
            player: *player,
            face: *face,
            face_down: *face_down,
        }
    } else {
        BatchAuthority::Ordinary
    };
    Ok(authority)
}

fn commit_batch_inner(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    entry_override: &[(ObjectId, EntryOverride)],
    settlement: Option<batch_settlement::SettlementAuthority>,
    bound: BoundBatch<'_>,
) -> Result<CommittedBatch, String> {
    let performing = match bound {
        BoundBatch::Step(task) => Some(task),
        _ => None,
    };
    let events = check_and_collect_batch(txn, &cause, &group, entry_override, performing)?;
    let authority = resolve_batch_authority(
        txn,
        &cause,
        &group,
        &events,
        entry_override,
        settlement,
        bound,
    )?;
    if txn.in_rule_step {
        // The enclosing rule-step staging owns rollback. No intermediate
        // state is observable, and every failed batch aborts that step.
        return settle_batch(txn, cause, &group, &events, authority);
    }
    let mut staged = txn.fork();
    match settle_batch(&mut staged, cause, &group, &events, authority) {
        Ok(result) => {
            txn.commit_staged_state(staged);
            txn.state_token = crate::engine::next_identity_token();
            Ok(result)
        }
        Err(error) => {
            txn.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
            txn.replacement_request = staged.replacement_request.take();
            Err(error)
        }
    }
}

/// Commits what the batch's entrants are given, then the batch.
fn settle_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: &EventGroup,
    events: &[&ProposedEvent],
    authority: BatchAuthority<'_>,
) -> Result<CommittedBatch, String> {
    // CR 616.1, 721.3d: settle the original departure once, before the
    // applied keys determine whether a shuffle belongs to this batch.
    let ordered;
    let expanded;
    let redirect;
    let (group, events, authority) = if let (
        BatchCause::SpellCompletion {
            stack_id,
            source,
            resolved: true,
            ..
        },
        EventGroup::Occurrence {
            proposed:
                ProposedEvent::Move {
                    object,
                    destination: destination @ Zone::Graveyard { owner },
                },
        },
        BatchAuthority::Ordinary,
    ) = (&cause, group, authority)
        && source == object
        && txn.entry(*stack_id)?.source == Some(*object)
        && txn.inset_finish(txn.entry(*stack_id)?)?.is_some()
    {
        let context =
            super::super::MoveContext::for_leaf(txn.state.rules.next_batch_id, &[], &cause, None);
        let proposal =
            crate::engine::replacement::settle_move(txn, *object, *destination, context, None);
        redirect = txn
            .defer_replacement(proposal)?
            .ok_or("inset completion was not settled")?;
        let settled = BatchAuthority::Inset(&redirect);
        if redirect
            .applied
            .contains(&crate::engine::ReplacementKey::Rule {
                rule: crate::engine::MoveRule::Inset {
                    stack: *stack_id,
                    finish: mtg_contracts::Finish::ShuffleOwner,
                },
            })
        {
            if txn.state.rules.cards[&object.card].owner != *owner {
                return Err("shuffle library does not belong to the spell's owner".into());
            }
            ordered = EventGroup::move_and_shuffle(*object, *destination, *owner);
            expanded = check_and_collect_batch(txn, &cause, &ordered, &[], None)?;
            (&ordered, expanded.as_slice(), settled)
        } else {
            (group, events, settled)
        }
    } else {
        (group, events, authority)
    };
    entry_gift::settle_moves(txn, &cause, events, authority)?;
    let before = Shared::new(txn.facts(events, authority)?);
    let batch_id = txn.state.rules.next_batch_id;
    let next_batch = batch_id.checked_add(1).ok_or("batch ID resource limit")?;
    txn.apply_batch(
        cause,
        group.clone(),
        before,
        batch_id,
        next_batch,
        authority,
    )
}
