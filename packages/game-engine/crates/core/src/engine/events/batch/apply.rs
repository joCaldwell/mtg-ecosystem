//! Execution of committed batches, event groups, and individual leaf occurrences.

use std::collections::BTreeMap;

use mtg_contracts::KeywordAbility;
use mtg_view::PlayerLossReason;

use super::super::{
    BatchAuthority, BatchCause, CommittedBatch, EventGroup, MoveContext, OccurrenceId,
    OccurrenceResult, PreEventFacts, changes_control_inputs,
};
use crate::engine::{
    ActivatedAbilityIdentity, EventFacts, GroupId, ManaAbilityIdentity, ManaUnits, PreEvent,
    ProposedEvent, RuleError, RulesTxn, Shared, ZoneAction, counter_placement, replacement,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::events) fn apply_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        before: Shared<PreEventFacts>,
        batch_id: u64,
        next_batch: u64,
        authority: BatchAuthority<'_>,
    ) -> Result<CommittedBatch, String> {
        apply_batch(self, cause, group, before, batch_id, next_batch, authority)
    }

    #[inline]
    pub(in crate::engine::events) fn apply_group(
        &mut self,
        group: &EventGroup,
        arg1: (u64, &BatchCause),
        path: &mut Vec<u32>,
        out: &mut Vec<OccurrenceResult>,
        prepared: Option<&Shared<PreEventFacts>>,
        authority: BatchAuthority<'_>,
    ) -> Result<(), String> {
        apply_group(self, group, arg1, path, out, prepared, authority)
    }

    #[inline]
    pub(in crate::engine::events) fn apply_leaf(
        &mut self,
        proposed: &ProposedEvent,
        arg1: (u64, &[u32], &BatchCause),
        before: Shared<PreEventFacts>,
        out: &mut Vec<OccurrenceResult>,
        authority: BatchAuthority<'_>,
        arg5: (&Self, Option<&Self>, Option<replacement::TokenRow>),
    ) -> Result<(), String> {
        apply_leaf(self, proposed, arg1, before, out, authority, arg5)
    }
}

fn apply_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    before: Shared<PreEventFacts>,
    batch_id: u64,
    next_batch: u64,
    authority: BatchAuthority<'_>,
) -> Result<CommittedBatch, String> {
    txn.rules_mut_preserving_layers().next_batch_id = next_batch;
    if let Some(events) = &mut txn.table_events {
        events.open_batch();
    }
    let event_start = txn.table_events.as_ref().map(|events| events.pending.len());
    let mut occurrences = vec![];
    let applied = txn.apply_group(
        &group,
        (batch_id, &cause),
        &mut vec![],
        &mut occurrences,
        Some(&before),
        authority,
    );
    if let Some(events) = &mut txn.table_events {
        events.close_batch();
    }
    applied?;
    if let (Some(events), Some(start)) = (&mut txn.table_events, event_start) {
        events.finish_batch(start, &group);
    }
    txn.forget_batched_library_entrants(&occurrences);
    let result = CommittedBatch {
        batch_id,
        rules: cause.rules(),
        cause,
        group,
        before,
        occurrences,
    };
    txn.record_batch(&result)?;
    txn.state_token = crate::engine::next_identity_token();
    Ok(result)
}

fn apply_simultaneous_group(
    txn: &mut RulesTxn,
    occurrences: &[ProposedEvent],
    (batch, cause): (u64, &BatchCause),
    path: &mut Vec<u32>,
    out: &mut Vec<OccurrenceResult>,
    authority: BatchAuthority<'_>,
) -> Result<(), String> {
    // Validate every leaf against the same pre-state. Collection
    // checks independence and any explicit append authority.
    let common = txn.fork();
    let offset = out.len();
    let mut facts = vec![];
    let mut orders = BTreeMap::new();
    // CR 614.5, 614.16: settle the complete list before allocating
    // identities, even if multiple parts have the same creator. CR
    // 608.2f: rows a replacement adds are leaves of this group,
    // created in the same staged pass after the proposals.
    let (mut creations, added) = if matches!(
        occurrences.first(),
        Some(ProposedEvent::CreateTokens { .. })
    ) {
        let rows = txn.defer_replacement(replacement::token_quantities(&common, occurrences))?;
        let requested = rows.iter().fold(0u32, |sum, row| {
            sum.saturating_add(row.application.amount.to_u32().unwrap_or(u32::MAX))
        });
        txn.check_token_capacity(requested)?;
        let (proposed, added): (Vec<_>, Vec<_>) =
            rows.into_iter().partition(|row| row.proposal.is_some());
        (proposed.into_iter(), added)
    } else {
        (Vec::new().into_iter(), Vec::new())
    };
    for (index, event) in occurrences.iter().enumerate() {
        let before = common.facts(&[event], authority)?;
        // CR 111.1, 608.2f: stage creations once below. Independent
        // forks would reuse the first ID for every entry choice.
        if matches!(event, ProposedEvent::CreateTokens { .. }) {
            facts.push(before);
            continue;
        }
        let mut validation = common.fork();
        path.push(u32::try_from(index).map_err(|_| "event path resource limit")?);
        let movement = MoveContext::for_leaf(batch, path, cause, Some(&common));
        let result =
            validation.apply_occurrence_with_entry_state(event, Some(&before), authority, movement);
        path.pop();
        if let Err(error) = result {
            if let Some(request) = validation.replacement_request.take() {
                // CR 616.1, 101.4: pick the next chooser in APNAP
                // order, keeping the first member for each player.
                orders.entry(request.chooser).or_insert(request);
                continue;
            }
            // The validation branch is discarded, but its typed
            // resource failure must reach the enclosing atomic
            // transaction just as an application failure does.
            txn.rules_mut().typed_fault = validation.state.rules.typed_fault.clone();
            return Err(error);
        }
        facts.push(before);
    }
    if !orders.is_empty() {
        let request = common
            .apnap_seats()
            .find_map(|player| orders.remove(&player))
            .ok_or("replacement order chooser outside turn order")?;
        return txn.defer_replacement(Err(RuleError::ReplacementOrder(request)));
    }
    for (i, (event, before)) in occurrences.iter().zip(facts).enumerate() {
        path.push(u32::try_from(i).map_err(|_| "event path resource limit")?);
        txn.apply_leaf(
            event,
            (batch, path, cause),
            Shared::new(before),
            out,
            authority,
            (&common, Some(&common), creations.next()),
        )?;
        path.pop();
    }
    for (i, row) in (occurrences.len()..).zip(added) {
        let event = row.event.clone();
        let before = Shared::new(common.facts(&[&event], authority)?);
        path.push(u32::try_from(i).map_err(|_| "event path resource limit")?);
        txn.apply_leaf(
            &event,
            (batch, path, cause),
            before,
            out,
            authority,
            (&common, Some(&common), Some(row)),
        )?;
        path.pop();
    }
    if let (BatchAuthority::BoundPayment(terms), [term]) = (authority, path.as_slice())
        && let Some(Some(proof)) = terms.get(*term as usize)
    {
        proof.bind_contributions(&common, cause, &mut out[offset..])?;
    }
    let group = GroupId {
        batch,
        path: path.clone(),
    };
    txn.publish_actuals(
        &common,
        cause,
        Some(group),
        &out[offset..],
        occurrences.iter().any(changes_control_inputs),
    )?;
    Ok(())
}

fn apply_group(
    txn: &mut RulesTxn,
    group: &EventGroup,
    (batch, cause): (u64, &BatchCause),
    path: &mut Vec<u32>,
    out: &mut Vec<OccurrenceResult>,
    prepared: Option<&Shared<PreEventFacts>>,
    authority: BatchAuthority<'_>,
) -> Result<(), String> {
    match group {
        EventGroup::Occurrence { proposed } => {
            let before_event: PreEvent = txn.pre_event();
            let offset = out.len();
            let before = match prepared {
                Some(before) => before.clone(),
                None => Shared::new(txn.facts(&[proposed], authority)?),
            };
            txn.apply_leaf(
                proposed,
                (batch, path, cause),
                before,
                out,
                authority,
                (&before_event, None, None),
            )?;
            txn.publish_actuals(
                &before_event,
                cause,
                None,
                &out[offset..],
                changes_control_inputs(proposed),
            )?;
        }
        EventGroup::Ordered { children } => {
            for (i, child) in children.iter().enumerate() {
                if path.is_empty()
                    && let BatchAuthority::BoundPayment(terms) = authority
                    && let Some(term) = &terms[i]
                {
                    term.check(txn, child)?;
                }
                path.push(u32::try_from(i).map_err(|_| "event path resource limit")?);
                txn.apply_group(child, (batch, cause), path, out, None, authority)?;
                path.pop();
            }
        }
        EventGroup::Simultaneous { occurrences } => {
            apply_simultaneous_group(txn, occurrences, (batch, cause), path, out, authority)?;
        }
    }
    Ok(())
}

fn verify_mana_activation(
    txn: &RulesTxn,
    proposed: &ProposedEvent,
    (batch, path, cause): (u64, &[u32], &BatchCause),
    out: &[OccurrenceResult],
    authority: BatchAuthority<'_>,
) -> Result<Option<Box<super::super::ObjectBefore>>, String> {
    let ProposedEvent::AddMana {
        player,
        source,
        activation: Some(evidence),
        ..
    } = proposed
    else {
        return Ok(None);
    };
    let BatchCause::ManaActivation {
        player: actor,
        source: activated,
        ..
    } = cause
    else {
        return Err("mana activation evidence requires its activation".into());
    };
    if source != activated
        || *actor != evidence.activator
        || *player != *actor
        || *source != evidence.source
    {
        return Err("mana production activation changed".into());
    }
    // CR 106.12a–b: the permanent's own mana ability has a {T} cost on
    // this activation. An intrinsic tap is the preceding committed member.
    match (authority, evidence.ability) {
        (BatchAuthority::ActivateMana(None), ManaAbilityIdentity::Intrinsic { .. })
            if evidence.tap.as_ref().is_some_and(|tap| {
                tap.member == 0
                    && tap.occurrence.batch == batch
                    && tap.occurrence.path == [0]
                    && path == [1]
                    && out.last().is_some_and(|row| {
                        row.id == tap.occurrence
                            && row.proposed == (ProposedEvent::Tap { object: *source })
                            && row
                                .before
                                .objects
                                .iter()
                                .any(|object| object.object == *source && !object.tapped)
                            && row.actual.object == Some(*source)
                            && row.actual.tapped == Some(true)
                    })
            }) =>
        {
            Ok(Some(Box::new(txn.object_before(*source)?)))
        }
        (BatchAuthority::ActivateMana(Some(paid)), ability)
            if paid.ability == ability
                && paid.player == *actor
                && paid.source.object == *source
                && paid.own_tap.as_ref() == evidence.tap.as_ref()
                && evidence.tap.as_ref().is_none_or(|tap| {
                    tap.occurrence.batch < batch && paid.cost_events.contains(tap)
                }) =>
        {
            Ok(paid.own_tap_facts.clone())
        }
        _ => Err("unproved mana activation".into()),
    }
}

fn replace_leaf_event(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    has_producer: bool,
    creation: Option<replacement::TokenRow>,
) -> Result<
    (
        Option<ProposedEvent>,
        Option<crate::engine::copiable_identity::ValuesKey>,
    ),
    String,
> {
    let mut replaced_by = None;
    let replaced = if let ProposedEvent::CreateTokens { controller, .. } = proposed {
        let row = creation.ok_or("missing token group settlement")?;
        replaced_by = row.replaced_by;
        if !matches!(&row.event, ProposedEvent::CreateTokens { controller: settled, .. } if settled == controller)
        {
            return Err("token settlement changed the creator".into());
        }
        txn.record_quantity(row.application);
        Some(row.event)
    } else if has_producer
        && let ProposedEvent::AddMana {
            player,
            source,
            units,
            activation: Some(evidence),
        } = proposed
    {
        // CR 614.15, 616.1f: printed self-replacement has already selected
        // the base bundle. Every external multiplier applies once per kind.
        let mut made = ManaUnits::new();
        let member = replacement::QuantityMember::Mana {
            source: *source,
            activator: evidence.activator,
            recipient: *player,
        };
        for unit in units {
            let application = txn.replace_quantity(member, &unit.amount, false);
            let application = txn.defer_replacement(application)?;
            made.add(unit.kind.clone(), &application.amount);
            txn.record_quantity(application);
        }
        Some(ProposedEvent::AddMana {
            player: *player,
            source: *source,
            units: made,
            activation: Some(evidence.clone()),
        })
    } else {
        None
    };
    Ok((replaced, replaced_by))
}

fn mark_cycled_discard(
    prior: &RulesTxn,
    cause: &BatchCause,
    actual: &mut EventFacts,
) -> Result<(), String> {
    // CR 702.29a, d, f: cycling (including typecycling) is a discard
    // paying the discarded card's own cycling cost.
    if let (
        EventFacts {
            movements,
            action: Some(ZoneAction::Discard { cycled, .. }),
            ..
        },
        BatchCause::AbilityActivation {
            source, ability, ..
        },
    ) = (actual, cause)
        && movements
            .first()
            .is_some_and(|movement| movement.previous == *source)
    {
        *cycled = match *ability {
            ActivatedAbilityIdentity::Printed { index } => prior
                .copiable_definition(*source)?
                .activated
                .get(index as usize)
                .is_some_and(|ability| ability.counts_as(KeywordAbility::Cycling)),
            // Grants and copy exceptions reach only battlefield
            // permanents, so such an ability never discards its source
            // from hand.
            ActivatedAbilityIdentity::Granted { .. }
            | ActivatedAbilityIdentity::Exception { .. }
            | ActivatedAbilityIdentity::Gained { .. } => false,
        };
    }
    Ok(())
}

fn apply_leaf(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    (batch, path, cause): (u64, &[u32], &BatchCause),
    before: Shared<PreEventFacts>,
    out: &mut Vec<OccurrenceResult>,
    authority: BatchAuthority<'_>,
    (prior, common, creation): (&RulesTxn, Option<&RulesTxn>, Option<replacement::TokenRow>),
) -> Result<(), String> {
    // A procedure outside a batch (setup) records no lineage.
    txn.quantity_log.clear();
    // CR 702.26: only a resolving instruction (or a test board) phases
    // permanents out.
    if matches!(proposed, ProposedEvent::PhaseOut { .. })
        && !matches!(cause, BatchCause::Instruction { .. } | BatchCause::Fixture)
    {
        return Err("phase-out requires an instruction batch".into());
    }
    // CR 104.3e: only a resolving instruction makes a player lose by effect.
    if matches!(
        proposed,
        ProposedEvent::Lose {
            reason: PlayerLossReason::Effect,
            ..
        }
    ) && !matches!(cause, BatchCause::Instruction { .. })
    {
        return Err("an effect loss requires an instruction batch".into());
    }
    let producer = verify_mana_activation(txn, proposed, (batch, path, cause), out, authority)?;
    let (replaced, replaced_by) = replace_leaf_event(txn, proposed, producer.is_some(), creation)?;
    let mut actual = txn.apply_occurrence_with_entry_state(
        replaced.as_ref().unwrap_or(proposed),
        Some(&before),
        authority,
        MoveContext {
            placer: counter_placement::placer(prior, cause, proposed)?,
            settled: match authority {
                BatchAuthority::Inset(redirect)
                    if matches!(proposed, ProposedEvent::Move { .. }) =>
                {
                    Some(redirect)
                }
                _ => None,
            },
            ..MoveContext::for_leaf(batch, path, cause, common)
        },
    )?;
    if let Some(key) = replaced_by {
        txn.stamp_token_replacement(&actual, key)?;
    }
    if let Some(production) = actual
        .mana
        .as_mut()
        .and_then(|change| change.production.as_mut())
    {
        production.producer = producer.or_else(|| match authority {
            BatchAuthority::ActivateMana(Some(paid)) => Some(Box::new(paid.source.clone())),
            _ => None,
        });
    }
    mark_cycled_discard(prior, cause, &mut actual)?;
    let quantities = std::mem::take(&mut txn.quantity_log);
    let id = OccurrenceId {
        batch,
        path: path.to_vec(),
    };
    let mut occurrence = OccurrenceResult {
        id,
        before,
        proposed: proposed.clone(),
        actual,
        counter_changes: vec![],
        quantities,
    };
    occurrence.counter_changes = txn.committed_counter_changes(prior, cause, &occurrence)?;
    let damage = occurrence.actual.damage.is_some();
    occurrence
        .quantities
        .retain(|row| !row.applied.is_empty() || (damage && row.counter.is_some()));
    out.push(occurrence);
    Ok(())
}
