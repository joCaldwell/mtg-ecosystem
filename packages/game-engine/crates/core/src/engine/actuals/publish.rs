//! Settlement publication (`publish_actuals`), visibility ordering, and graveyard arrivals.
use std::collections::{BTreeMap, BTreeSet};

use crate::engine::history_query::{HistoryFact, HistoryId};
use crate::engine::{
    AttachmentHost, BatchCause, DamageKind, DamageRecipient, EntrySelection, Frame, MoveOutcome,
    ObjectBefore, ObjectId, OccurrenceResult, OwnKnowledgeAction, ProposedEvent, RulesTxn,
    TurnStep, Zone, publish,
};

use super::{Actual, CounterHolder, EventId, Facet, FacetKind, GroupId, LedgerDelta};

impl RulesTxn {
    /// The one publication of committed occurrences, in fixed order:
    /// last-known facts, history, control, triggers and watchers, then the
    /// step results. Every step runs whether or not anything matches, and
    /// none reads the trace.
    #[inline]
    pub fn publish_actuals(
        &mut self,
        before: &RulesTxn,
        cause: &BatchCause,
        group: Option<GroupId>,
        occurrences: &[OccurrenceResult],
        reconcile: bool,
    ) -> Result<(), String> {
        publish_actuals(self, before, cause, group, occurrences, reconcile)
    }
}

// CR 401.2, 402.3, 404.2, 406.3: the identities that become public in
// one unordered wave do not disclose their earlier hidden positions or IDs.
// Equal keys occupy interchangeable slots under the incarnation reset
// in CR 400.7. Public links such as a commander designation survive.
pub(in crate::engine) fn unordered_visibility_order(
    txn: &RulesTxn,
    objects: impl Iterator<Item = ObjectId>,
) -> Result<Vec<ObjectId>, String> {
    unordered_visibility_order_with(txn, objects.map(|id| (id, ())))
}

fn unordered_visibility_order_with<K: Copy + Ord>(
    txn: &RulesTxn,
    objects: impl Iterator<Item = (ObjectId, K)>,
) -> Result<Vec<ObjectId>, String> {
    let mut rows = objects
        .map(|(id, continuing_position)| {
            // A departed searcher can retain its found set in the saved
            // turn. Its members all left the game and still have card IDs.
            let object = txn.current(id).ok();
            let zone = object.map(|object| match object.zone {
                Zone::Battlefield => 0,
                Zone::Graveyard { .. } => 1,
                Zone::Exile => 2,
                Zone::Command { .. } => 3,
                Zone::Stack => 4,
                Zone::Hand { .. } => 5,
                Zone::Library { .. } => 6,
            });
            let card = &txn.state.rules.cards[&id.card];
            let commander = txn
                .state
                .rules
                .commanders
                .records
                .keys()
                .position(|card| *card == id.card);
            let selection = match object.and_then(|row| row.entry_selection.as_ref()) {
                Some(EntrySelection::Color { color }) => (Some(*color), None, None, None),
                Some(EntrySelection::CreatureType { kind }) => (None, Some(*kind), None, None),
                Some(EntrySelection::Player { player }) => (None, None, Some(*player), None),
                Some(EntrySelection::Anchor { word }) => (None, None, None, Some(word.clone())),
                None => (None, None, None, None),
            };
            // A generated definition's Oracle ID embeds an engine ID. Its
            // visible template has a name and public printed characteristics.
            let token = txn
                .state
                .rules
                .tokens
                .get(&id.card)
                .map(|_| txn.physical_definition(id.card))
                .transpose()?
                .map(|definition| {
                    let chars = &definition.characteristics;
                    (
                        definition.name.as_str(),
                        chars.kind,
                        &chars.additional_types,
                        &chars.subtypes,
                        &chars.colors,
                        chars.all_creature_types,
                        &chars.power,
                        &chars.toughness,
                        &definition.keywords,
                        &definition.protection_qualities,
                    )
                });
            let key = (
                card.owner,
                zone,
                token.is_none().then_some(card.oracle_id.as_str()),
                token,
                id.face,
                commander,
                object.map(|row| row.controller),
                selection,
                object.is_some_and(|row| row.tapped),
                object
                    .and_then(|row| row.attached_to)
                    .and_then(AttachmentHost::player),
                continuing_position,
            );
            Ok((key, id))
        })
        .collect::<Result<Vec<_>, String>>()?;
    rows.sort_by(|(a, _), (b, _)| a.cmp(b));
    Ok(rows.into_iter().map(|(_, successor)| successor).collect())
}

fn graveyard_arrivals<'a>(
    txn: &RulesTxn,
    before: &RulesTxn,
    movements: impl Iterator<Item = &'a MoveOutcome>,
) -> Result<Vec<ObjectId>, String> {
    // CR 731.3b: a merged permanent's cards keep the order their owner chose,
    // so they take one place among the others. A pile's top is last.
    let mut piles: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let mut slots = Vec::new();
    for movement in movements {
        let mut pile: Vec<_> = movement
            .arrivals()
            .filter(|part| matches!(part.destination, Zone::Graveyard { .. }))
            .map(|part| part.successor)
            .collect();
        pile.reverse();
        let Some(first) = pile.first().copied() else {
            continue;
        };
        // The ordered public zones can distinguish otherwise identical
        // predecessors. Cards in a hidden zone have no shared position.
        let position = match movement.from {
            Zone::Stack => before
                .state
                .rules
                .stack
                .iter()
                .position(|entry| entry.source == Some(movement.previous))
                .map(|slot| (0, slot)),
            Zone::Graveyard { owner } => before
                .graveyard(owner)
                .iter()
                .position(|id| *id == movement.previous)
                .map(|slot| (1, slot)),
            _ => None,
        };
        piles.insert(first, pile);
        slots.push((first, position));
    }
    Ok(unordered_visibility_order_with(txn, slots.into_iter())?
        .into_iter()
        .flat_map(|first| piles.remove(&first).unwrap_or_default())
        .collect())
}

fn reserve_public_arrivals(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    group: Option<&GroupId>,
    occurrences: &[OccurrenceResult],
) -> Result<(Vec<ObjectId>, Vec<ObjectId>), String> {
    let movements = || occurrences.iter().flat_map(|row| row.actual.moves());
    let hidden_departures = movements()
        .filter(|movement| matches!(movement.from, Zone::Hand { .. } | Zone::Library { .. }))
        .filter_map(|movement| txn.current(movement.successor).ok())
        .filter(|object| {
            matches!(
                object.zone,
                Zone::Battlefield | Zone::Graveyard { .. } | Zone::Exile | Zone::Command { .. }
            ) && object.face_down.is_none()
                && object.exiled_face_down.is_none()
        });
    // Reserve at the settlement boundary, before a trigger can capture a
    // successor and before general visibility walks the physical table.
    let public_order = unordered_visibility_order(txn, hidden_departures.map(|object| object.id))?;
    let battlefield = public_order
        .iter()
        .copied()
        .filter(|id| txn.zone(*id) == Some(Zone::Battlefield))
        .collect::<Vec<_>>();
    let reserve_per_seat = battlefield.len() > 1;
    for &object in &public_order {
        if !reserve_per_seat || txn.zone(object) != Some(Zone::Battlefield) {
            txn.capture_trigger_source_handles(object)?;
        }
    }
    // CR 404.1–3: append once per settled wave. Only actual graveyard
    // arrivals enter the pile, and simultaneous arrivals use public facts.
    for object in graveyard_arrivals(txn, before, movements())? {
        let Zone::Graveyard { owner } = txn.current(object)?.zone else {
            return Err("graveyard arrival changed zone before publication".into());
        };
        txn.capture_trigger_source_handles(object)?;
        txn.rules_mut().graveyards[usize::from(owner.0)].push(object);
    }
    // CR 402.3, 701.23: a simultaneous search result put into a hand
    // gives its owner those cards, without revealing their library order.
    // Draw attempts are separate proposals and keep their sequence.
    if group.is_some() {
        let found = occurrences
            .iter()
            .filter(|row| matches!(row.proposed, ProposedEvent::Move { .. }))
            .flat_map(|row| row.actual.moves())
            .filter(|movement| matches!(movement.from, Zone::Library { .. }))
            .filter_map(|movement| txn.current(movement.successor).ok())
            .filter(|object| matches!(object.zone, Zone::Hand { .. }));
        let hand_order = unordered_visibility_order(txn, found.map(|object| object.id))?;
        if hand_order.len() > 1 {
            for object in hand_order {
                if let Zone::Hand { owner } = txn.current(object)?.zone {
                    txn.reserve_object_handle(owner, object)?;
                }
            }
        }
    }
    Ok((public_order, battlefield))
}

fn record_settlement_history(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    occurrences: &[OccurrenceResult],
    actuals: &[Vec<Actual>],
) -> Result<LedgerDelta, String> {
    // 2. Declaration facts share the settlement identity. Each attack
    // and distinct blocker is one member of its declaration (CR 508–509).
    let mut delta = LedgerDelta::default();
    for (occurrence, members) in occurrences.iter().zip(actuals) {
        if let Some(change) = &occurrence.actual.turn {
            txn.rules_mut().history.draw_step =
                (change.current.step == TurnStep::Draw).then_some(occurrence.id.batch);
        }
        if occurrence.actual.turn.as_ref().is_some_and(|change| {
            change.current.step == TurnStep::BeginningCombat
                && change.previous.step != TurnStep::BeginningCombat
        }) || (txn.state.rules.history.combat.is_none()
            && (!occurrence.actual.attacks.is_empty() || !occurrence.declared_blocks().is_empty()))
        {
            txn.rules_mut().history.combat = Some(occurrence.id.batch);
        }
        delta.merge(&txn.reduce_history(members)?);
        let mut declaration =
            |role, participant: ObjectBefore, defender, counterparts| -> Result<(), String> {
                let member = u32::try_from(delta.records.len())
                    .map_err(|_| "history declaration member limit")?;
                delta.records.push(txn.history_record(
                    HistoryId::Declaration(EventId {
                        occurrence: occurrence.id.clone(),
                        member,
                    }),
                    participant.controller,
                    HistoryFact::Declared {
                        role,
                        participant: Box::new((&participant).into()),
                        defender,
                        counterparts,
                    },
                ));
                Ok(())
            };
        use mtg_contracts::kir::HistoryCombatRole::{Attacker, Blocker};
        for (attacker, defender, planeswalker) in &occurrence.actual.attacks {
            declaration(
                Attacker,
                before.object_before(*attacker)?,
                planeswalker.is_none().then_some(*defender),
                vec![],
            )?;
        }
        let mut attackers_by_blocker = BTreeMap::<_, BTreeSet<_>>::new();
        for (blocker, attacker) in occurrence.declared_blocks() {
            attackers_by_blocker
                .entry(*blocker)
                .or_default()
                .insert(*attacker);
        }
        // Keep the existing first-seen row order and declaration IDs.
        for (blocker, _) in occurrence.declared_blocks() {
            if let Some(attackers) = attackers_by_blocker.remove(blocker) {
                let counterparts = attackers
                    .into_iter()
                    .map(|attacker| Ok((&before.object_before(attacker)?).into()))
                    .collect::<Result<_, String>>()?;
                declaration(Blocker, before.object_before(*blocker)?, None, counterparts)?;
            }
        }
    }
    if !delta.is_empty() {
        delta.apply(&mut txn.rules_mut().history);
    }
    for member in actuals.iter().flatten() {
        if let Some(Facet::Damage {
            kind: DamageKind::Combat,
            hit,
            ..
        }) = member.facet(FacetKind::Damage)
            && let DamageRecipient::Player { player } = hit.recipient
        {
            // CR 903.10a tracks the physical commander through zone,
            // face and controller changes; CR 903.3c: a merged permanent is
            // each of its commanders.
            for card in txn.commander_cards(hit.source.components()) {
                txn.rules_mut()
                    .commanders
                    .record_damage(card, player, true, &hit.amount)?;
            }
        }
        if let Some(Facet::Mill { player, count }) = member.facet(FacetKind::Mill) {
            txn.remember_library_action(*player, OwnKnowledgeAction::Milled { count: *count })?;
        }
    }
    Ok(delta)
}

fn publish_counter_history(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    actuals: &[Vec<Actual>],
) -> Result<(), String> {
    for actual in actuals.iter().flatten() {
        if let Some(route) = actual.placement_route {
            let change = actual.counters().ok_or("placement has no counter change")?;
            let holder = match change.holder {
                CounterHolder::Object { object, .. } => Some(Box::new(txn.object_before(object)?)),
                CounterHolder::Player { .. } => None,
            };
            for placer in &change.placed_by {
                let record = txn.history_record(
                    HistoryId::Actual(actual.id.clone()),
                    *placer,
                    HistoryFact::CountersPlaced {
                        change: Box::new(change.clone()),
                        holder: holder.clone(),
                        action: match &before.state.rules.frame {
                            Frame::CounterPlacement { transaction } => transaction.action.clone(),
                            _ => None,
                        },
                        route,
                    },
                );
                txn.rules_mut().history.push(record);
            }
        }
    }
    Ok(())
}

fn publish_actuals(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    cause: &BatchCause,
    group: Option<GroupId>,
    occurrences: &[OccurrenceResult],
    reconcile: bool,
) -> Result<(), String> {
    let (public_order, battlefield) =
        reserve_public_arrivals(txn, before, group.as_ref(), occurrences)?;
    let reserve_per_seat = battlefield.len() > 1;
    let actuals = occurrences
        .iter()
        .map(|o| txn.occurrence_actuals(before, cause, group.as_ref(), o))
        .collect::<Result<Vec<_>, _>>()?;
    // 1. CR 603.10a, 702.15c/702.2e: simultaneous departures keep the
    // common prior layer-6 view, even if a granting source happened to
    // be applied first by deterministic event order.
    if group.is_some() {
        for o in before
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == Zone::Battlefield)
        {
            if txn.current(o.id).is_err() {
                txn.retain_source_facts(&before.object_before(o.id)?, true);
            }
        }
    }
    let delta = record_settlement_history(txn, before, occurrences, &actuals)?;
    // 3. CR 611.2b: "as long as" durations end or start, read from the
    // committed group. CR 110.2, 800.4a: control follows both.
    let durations = txn.end_durations()?;
    if reconcile || durations {
        txn.reconcile_controllers()?;
    }
    txn.grant_ascend()?;
    if reserve_per_seat {
        publish::visibility::reserve_battlefield_arrivals(txn, &battlefield)?;
    }
    // 4. Trigger matching and delayed watchers read the facets.
    publish_counter_history(txn, before, &actuals)?;
    let trigger_order = if public_order.len() > 1 {
        public_order.as_slice()
    } else {
        &[]
    };
    if let Some(events) = &mut txn.table_events {
        events.settled(before, cause, occurrences, &actuals);
    }
    txn.collect_triggers(before, occurrences, &actuals, trigger_order)?;
    // CR 603.8: a state trigger checks after every settled batch, even one
    // in the middle of a resolution.
    txn.collect_state_triggers()?;
    txn.collect_linked_returns();
    // 5. Bounded procedures and the resolving counter step bind the
    // members from this publication.
    if let Some(journal) = txn.actual_journal.as_deref_mut() {
        for (occurrence, members) in occurrences.iter().zip(&actuals) {
            if members.is_empty() {
                journal.events.push(EventId {
                    occurrence: occurrence.id.clone(),
                    member: 0,
                });
            }
            journal.events.extend(members.iter().map(|a| a.id.clone()));
            journal.actuals.extend(members.iter().cloned());
        }
        journal.ledger.merge(&delta);
    }
    if matches!(&txn.state.rules.frame, Frame::CounterPlacement { transaction }
            if &transaction.cause == cause)
    {
        txn.finish_counter_batch(occurrences, actuals.iter().flatten())?;
    }
    Ok(())
}
