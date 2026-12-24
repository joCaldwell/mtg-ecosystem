//! Restore and provenance invariants for resolution-created triggers.
use super::{
    CreatorProgram, Firing, Origin, ResolutionTrigger, ResolutionTriggerKey, creator_program,
    keyed_rows, taken,
};
use crate::engine::history_query::{HistoryFact, HistoryId};
use crate::engine::{
    ObjectId, PlayerId, RulesTxn, StackId, TriggerEventWitness, TriggerId, TriggerOccurrenceId,
    Zone, triggers,
};
use mtg_contracts::kir::{DelayedEvent, EventPattern, NamedTurn, Node, Take};
use std::collections::BTreeSet;

pub(super) fn validate_resolution_trigger_invocation(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
    source: Option<ObjectId>,
    controller: PlayerId,
    id: TriggerId,
    occurrence: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    let row = txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger origin")?;
    if row.retired
        || row.source() != source
        || row.controller != controller
        || !row.firing.as_ref().is_some_and(|f| {
            f.trigger == id && &f.occurrence == occurrence && &f.witness == witness
        })
    {
        return Err("resolution trigger firing provenance invariant".into());
    }
    Ok(())
}

pub(in crate::engine) fn valid_capture_incarnation(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.physical_definition(object.card)
        .ok()
        .and_then(|card| card.face(object.face))
        .is_some()
        && txn
            .state
            .rules
            .objects
            .get(&object.card)
            .is_none_or(|current| object.incarnation <= current.id.incarnation)
}

/// CR 603.7a–b, 707.10: replay proves the first matching cast after
/// registration. Its announcement receipt lasts only while in flight.
fn validate_cast_watch(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    event: &DelayedEvent,
) -> Result<(), String> {
    let Some(firing) = &row.firing else {
        return Ok(());
    };
    let (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) =
        (&firing.occurrence, &firing.witness)
    else {
        return Err("invalid delayed cast occurrence".into());
    };
    let rules = &txn.state.rules;
    if id.cast != cast.stack_id
        || id.cast.0 >= rules.next_stack_id
        || cast.caster != row.controller
        || cast.spell.controller != row.controller
        || cast.spell.zone != Zone::Stack
        || !valid_capture_incarnation(txn, cast.spell.object)
        || !cast.comparison_types.is_empty()
        || !cast.target_facts.is_empty()
        || cast.announcement.is_none()
    {
        return Err("delayed cast witness invariant".into());
    }
    // The ledger keeps the current and preceding turns. Retired rows
    // outlive both the announcement digest and eventually the ledger.
    if row.turn >= rules.turn.number.saturating_sub(1)
        && !rules.history.records.iter().any(|r| {
            r.id == HistoryId::Cast(id.cast) && r.turn == row.turn && r.player == row.controller
        })
    {
        return Err("delayed cast turn invariant".into());
    }
    if !row.retired
        && (!txn.valid_cast_facts(cast)?
            || !txn.validate_frozen_announcement(cast, true)?
            || !triggers::cast_spell_holds(
                txn,
                &event.pattern,
                cast,
                row.controller.into(),
                true,
                &|_| None,
            ))
    {
        return Err("delayed cast evidence invariant".into());
    }
    Ok(())
}

fn validate_death_watch(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    (event, take): (&DelayedEvent, &[Take]),
) -> Result<(), String> {
    let watched = (row.watched(event, take)).ok_or("delayed watch is missing its target")?;
    let rules = &txn.state.rules;
    let card = rules
        .cards
        .get(&watched.card)
        .ok_or("delayed watch target has no card identity")?;
    if let Some(firing) = &row.firing {
        let (
            TriggerOccurrenceId::Batch(occurrence),
            TriggerEventWitness::ZoneChange { member, change, .. },
        ) = (&firing.occurrence, &firing.witness)
        else {
            return Err("invalid delayed death occurrence".into());
        };
        // CR 400.7, 603.7c: the old and new identities belong to the same
        // committed departure. Accepted-input replay also proves the lookback facts.
        if occurrence.batch >= rules.next_batch_id
            || !row.observes_death((event, take), occurrence, &firing.witness, row.turn)
            || change.successor.card != watched.card
            || watched.incarnation.checked_add(1) != Some(change.successor.incarnation)
            || change.destination != (Zone::Graveyard { owner: card.owner })
            || (row.turn >= rules.turn.number.saturating_sub(1)
                && !rules.history.records.iter().any(|record| {
                    record.turn == row.turn
                        && matches!(&record.id, HistoryId::Actual(id) if id == member)
                        && matches!(&record.fact, HistoryFact::Moved { from, to, appearance, .. }
                            if *from == Some(change.from) && *to == Some(change.destination)
                                && appearance.object == Some(watched))
                }))
        {
            return Err("delayed death occurrence evidence invariant".into());
        }
    }
    Ok(())
}

fn validate_row_origin(
    txn: &RulesTxn,
    creator: StackId,
    row: &ResolutionTrigger,
    seated: impl Fn(PlayerId) -> bool,
) -> Result<(), String> {
    let rules = &txn.state.rules;
    if let Origin::Card(facts) = &row.origin {
        let source = facts.object;
        if row.emblem().is_some()
            || rules.objects.get(&source.card).is_some_and(|object| {
                object.id.incarnation < source.incarnation
                    || (object.id == source && object.zone != facts.zone)
            })
            || rules
                .cards
                .get(&source.card)
                .is_none_or(|card| card.owner != facts.owner)
            || !seated(facts.controller)
            || !seated(facts.default_controller)
            // CR 712.7: only a double-faced card changes face or count.
            || (row.source_transforms > 0 && !txn.physical_definition(source.card)?.transforms())
            || rules.objects.get(&source.card).is_some_and(|object| {
                object.id == source && object.transforms < row.source_transforms
            })
        {
            return Err("resolution trigger origin invariant".into());
        }
        txn.validate_fact_identity(facts)?;

        if matches!(
            row.creator_program,
            CreatorProgram::Spell { .. }
                | CreatorProgram::PermanentCompletion
                | CreatorProgram::SpellStatic
        ) && (facts.zone != Zone::Stack || facts.controller != row.controller)
        {
            return Err("resolution trigger spell controller invariant".into());
        }
        // CR 103.6b: a reveal row's source is the card in its revealer's
        // hand at registration, and no invocation holds its creator id.
        if row.creator_program == CreatorProgram::OpeningHand
            && (facts.zone
                != (Zone::Hand {
                    owner: row.controller,
                })
                || facts.owner != row.controller
                || row.cursor != 0
                || !row.taken.is_empty()
                || txn.entry(creator).is_ok())
        {
            return Err("resolution trigger opening-hand invariant".into());
        }
    } else if let Origin::Emblem(invocation) = &row.origin {
        let (grant, index) = row.emblem().ok_or("missing command-zone origin")?;
        if row.source_transforms != 0
            || row.source_key != grant.source.face()
            || txn
                .entry(creator)
                .is_ok_and(|entry| entry.kind != **invocation)
        {
            return Err("wrong emblem creator key".into());
        }
        txn.validate_emblem_registration(invocation, grant, index, row.controller)?;
    }
    Ok(())
}

fn validate_step_watch(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    event: &DelayedEvent,
    seated: impl Fn(PlayerId) -> bool,
) -> Result<(), String> {
    let rules = &txn.state.rules;
    if row.names.is_some() != (event.turn == Some(NamedTurn::That))
        || row.names.is_some_and(|id| id.0 >= rules.turn_order.next_id)
    {
        return Err("delayed trigger names no added turn".into());
    }
    if let Some(firing) = &row.firing {
        let (
            TriggerOccurrenceId::Batch(event_id),
            TriggerEventWitness::StepBegan {
                turn,
                owner,
                active,
            },
        ) = (&firing.occurrence, &firing.witness)
        else {
            return Err("invalid delayed trigger occurrence".into());
        };
        // Replay proves the occurrence was actually committed.
        // Check that this witness fits the registration and the
        // turn progress recorded in the restored state.
        if !seated(*owner)
            || active.is_some_and(|p| p != *owner)
            || (turn.number == rules.turn.number && *owner != rules.turn_owner)
            || turn.number > rules.turn.number
            || event_id.batch >= rules.next_batch_id
            || !row.observes_step(event, event_id, &firing.witness)
        {
            return Err("delayed trigger step evidence invariant".into());
        }
    }
    Ok(())
}

fn validate_reflexive_paid(txn: &RulesTxn, row: &ResolutionTrigger) -> Result<(), String> {
    let (_, payment, _) = txn
        .resolution_trigger_root(row)?
        .reflexive_payment()
        .ok_or("reflexive trigger without its payment")?;
    if !matches!(&row.firing,
        Some(Firing { occurrence: TriggerOccurrenceId::Batch(event), witness: TriggerEventWitness::ResolutionPaid { player, payment: paid }, .. })
        if event.path.is_empty() && event.batch.checked_add(1) == Some(row.first_batch)
            && *player == row.controller && paid.pays(payment))
    {
        return Err("reflexive trigger payment evidence invariant".into());
    }
    Ok(())
}

fn validate_reflexive_did(
    txn: &RulesTxn,
    row: &ResolutionTrigger,
    of: &mtg_contracts::kir::Past,
) -> Result<(), String> {
    let rules = &txn.state.rules;
    let Some(Firing {
        occurrence: TriggerOccurrenceId::Batch(event),
        witness: TriggerEventWitness::ResolutionPerformed { movement },
        ..
    }) = &row.firing
    else {
        return Err("reflexive trigger is missing performed evidence".into());
    };
    use mtg_contracts::kir::{Atom, EventObjectRole, EventPattern, Ref, SetExpr, Verb};
    // CR 603.12: the producer is the step just before the
    // trigger, so its last batch is the one just before the
    // trigger's registration.
    let program = creator_program(txn, row)?;
    let verb = (of.kept_id())
        .and_then(|id| crate::engine::kir::NamedStep::find(program, row.cursor, id))
        .ok_or("reflexive trigger without its producer")
        .and_then(|step| {
            mtg_contracts::kir::performed_producer(step.node)
                .map_err(|rejection| rejection.detail())
        })?;
    let reached = mtg_contracts::kir::performed_movement(verb);
    if event.batch.checked_add(1) != Some(row.first_batch)
        || movement.is_some() != reached.is_some()
    {
        return Err("reflexive trigger performed evidence invariant".into());
    }
    // CR 608.2c, 614.6: only a move reads where its object went;
    // its result already holds only objects that arrived there.
    let Some(movement) = movement else {
        return Ok(());
    };
    let Verb::Move {
        what: SetExpr::One { object },
        ..
    } = verb
    else {
        return Err("reflexive movement without its producer".into());
    };
    let expected = crate::engine::kir::result_zone(
        &reached.ok_or("reflexive movement without a result zone")?,
    )?;
    let matching_subject = match object {
        Ref::Source => movement.previous == row.card_source()?,
        Ref::EventObject {
            role: EventObjectRole::ZoneChangeSuccessor,
        } if let CreatorProgram::Triggered { index } = row.creator_program => {
            let definition = txn.face_definition(row.source_key()?)?;
            let origin = definition
                .triggered
                .get(index as usize)
                .ok_or("missing reflexive event source")?;
            match origin.condition.event() {
                Some(EventPattern::Dies { object })
                    if object.0.contains(&Atom::Is {
                        object: Ref::Source,
                    }) =>
                {
                    movement.previous.card == row.card_source()?.card
                        && row.card_source()?.incarnation.checked_add(1)
                            == Some(movement.previous.incarnation)
                        && matches!(movement.from, Zone::Graveyard { .. })
                }
                Some(EventPattern::Enters { object, .. })
                    if object.0.contains(&Atom::Is {
                        object: Ref::Source,
                    }) =>
                {
                    movement.previous == row.card_source()? && movement.from == Zone::Battlefield
                }
                // CR 603.8: a state trigger supplies no successor.
                None => false,
                Some(_) => true,
            }
        }
        _ => true,
    };
    if !matching_subject
        || movement.destination != expected
        || movement.redirect.as_ref().is_some_and(|redirect| {
            redirect.proposed_destination != expected || redirect.destination != expected
        })
        || movement.previous.card != movement.successor.card
        || movement.previous.incarnation.checked_add(1) != Some(movement.successor.incarnation)
        || movement.from == movement.destination
        || !rules.cards.contains_key(&movement.previous.card)
        || txn.current(movement.previous).is_ok()
        || rules
            .objects
            .get(&movement.successor.card)
            .is_some_and(|current| {
                current.id.incarnation < movement.successor.incarnation
                    || (current.id.incarnation == movement.successor.incarnation
                        && (current.id != movement.successor || current.zone != expected))
            })
    {
        return Err("reflexive trigger movement evidence invariant".into());
    }
    Ok(())
}

pub(super) fn validate_resolution_triggers(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let seated = |player| rules.original_seating.contains(&player);
    let in_flight = txn.resolution_triggers_in_flight();
    let mut consumed_ids = BTreeSet::new();
    if rules
        .resolution_triggers
        .values()
        .any(|rows| rows.is_empty() || !rows.is_sorted_by(|a, b| a.cursor < b.cursor))
    {
        return Err("resolution trigger rows must be keyed once in cursor order".into());
    }
    for (key, row) in keyed_rows(&rules.resolution_triggers) {
        let creator = key.creator;
        let expired = row.watch_expired(txn, rules.turn.number);
        if creator.0 >= rules.next_stack_id
            || row.first_batch > rules.next_batch_id
            || row.turn == 0
            || row.turn > rules.turn.number
            || !seated(row.controller)
            || (!row.retired
                // CR 603.7b: it triggers as soon as a step it waits for begins.
                && match (row.begun, row.begun_now(txn)?) {
                    (None, None) => false,
                    (Some(then), Some(now)) => (then < now) != row.firing.is_some(),
                    (Some(_), None) => row.firing.is_none(),
                    (None, Some(_)) => true,
                })
            || (row.firing.is_none() && row.retired != (expired || !txn.is_live(row.controller)))
            || in_flight.contains(&key) != (row.firing.is_some() && !row.retired)
        {
            return Err("resolution trigger time or retirement invariant".into());
        }
        validate_row_origin(txn, creator, row, seated)?;
        if let Ok(entry) = txn.entry(creator)
            && (entry.source != row.source()
                || entry.controller != row.controller
                || CreatorProgram::of(txn, entry)? != row.creator_program
                // CR 707.10: a copy was never cast or activated, so paid nothing.
                || (entry.payment.paid.is_none() && !txn.is_spell_copy(entry) && entry.copy_of.is_none())
                || !rules.resumes(creator))
        {
            return Err("resolution trigger creator invocation invariant".into());
        }
        if let Some(firing) = &row.firing
            && (firing.trigger.0 >= rules.next_trigger_id || !consumed_ids.insert(firing.trigger))
        {
            return Err("duplicate or invalid resolution trigger firing".into());
        }
        let node = txn.resolution_trigger_node(row)?;
        taken::validate_taken(txn, creator, row, node)?;
        match node {
            Node::Delayed { event, .. } if matches!(event.pattern, EventPattern::Cast { .. }) => {
                validate_cast_watch(txn, row, event)?;
            }
            Node::Delayed { event, take, .. } if event.watched_target().is_some() => {
                validate_death_watch(txn, row, (event, take))?;
            }
            Node::Delayed { event, .. } => {
                validate_step_watch(txn, row, event, seated)?;
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Paid,
                ..
            } => {
                validate_reflexive_paid(txn, row)?;
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Did { of, .. },
                ..
            } => {
                validate_reflexive_did(txn, row, of)?;
            }
            _ => return Err("invalid resolution trigger origin node".into()),
        }
    }
    Ok(())
}
