//! Registration, collection, firing, and retirement of resolution-created triggers.
use super::{
    CreatorProgram, Firing, Origin, ResolutionTrigger, ResolutionTriggerKey, insert_row,
    keyed_rows, row_mut, taken,
};
use crate::engine::kir::Taken;
use crate::engine::{
    CommittedBatch, EffectiveTriggerAbility, MoveOutcome, ObjectBefore, ObjectId, OccurrenceId,
    PaidResolutionCost, PlayerId, Resolving, RulesTxn, StackId, StackKind, TriggerEventWitness,
    TriggerOccurrenceId, Zone, copiable_identity, publish, stored_history, triggers,
};
use mtg_contracts::kir::{DelayedEvent, NamedTurn, Node, Take};
use std::collections::BTreeSet;

pub(super) fn register_resolution_trigger(
    txn: &mut RulesTxn,
    frame: &Resolving,
    taken: Vec<Taken>,
) -> Result<ResolutionTriggerKey, String> {
    let key = ResolutionTriggerKey {
        creator: frame.stack_id,
        cursor: frame.cursor,
    };
    let entry = txn.entry(frame.stack_id)?;
    if !txn.is_live(entry.controller) {
        return Ok(key);
    }
    // CR 608.2h, 702.26b: use the creating invocation's last-known
    // appearance when its source has left or phased out.
    let creator_program = CreatorProgram::of(txn, entry)?;
    let (origin, source_key, source_transforms) = match creator_program {
        CreatorProgram::Emblem { grant, .. } => (
            Origin::Emblem(Box::new(entry.kind.clone())),
            grant.source.face(),
            0,
        ),
        _ => (
            Origin::Card(Box::new(txn.source_facts(entry)?)),
            Some(entry.program_key()?),
            txn.current(entry.source_id()?).map_or(0, |o| o.transforms),
        ),
    };
    let mut row = ResolutionTrigger {
        origin,
        source_key,
        source_transforms,
        controller: entry.controller,
        creator_program,
        cursor: frame.cursor,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        begun: None,
        names: None,
        taken,
        firing: None,
        retired: false,
    };
    // The instruction just before added that turn
    // (`tiers::executes::programs::validate_resolution_followups`).
    if matches!(txn.resolution_trigger_node(&row)?, Node::Delayed { event, .. }
        if event.turn == Some(NamedTurn::That))
    {
        row.names = txn.state.rules.turn_order.last_added();
    }
    insert_row(txn, frame.stack_id, row)?;
    txn.check_history_capacity()?;
    Ok(key)
}

pub(super) fn register_spell_departure(
    txn: &mut RulesTxn,
    creator: StackId,
    controller: PlayerId,
    source_facts: ObjectBefore,
    movement: MoveOutcome,
) -> Result<(), String> {
    if !txn.is_live(controller) {
        return Ok(());
    }
    // CR 702.109a, 702.88a, 603.7d: dash's and rebound's stack-functioning
    // static abilities are the admission fence's static exceptions. The
    // resolved spell and its controller supply the delayed ability's source
    // and controller.
    let creator_program = if movement.destination == Zone::Exile {
        CreatorProgram::SpellStatic
    } else {
        CreatorProgram::PermanentCompletion
    };
    let row = ResolutionTrigger {
        source_key: Some(copiable_identity::ValuesKey::of_spell(source_facts.object)),
        source_transforms: 0,
        controller,
        creator_program,
        cursor: 0,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        begun: None,
        names: None,
        taken: vec![Taken::became(0, &movement, controller)],
        origin: Origin::Card(Box::new(source_facts)),
        firing: None,
        retired: false,
    };
    insert_row(txn, creator, row)?;
    txn.check_history_capacity()?;
    Ok(())
}

pub(super) fn reveal_opening_hand_card(
    txn: &mut RulesTxn,
    player: PlayerId,
    object: ObjectId,
) -> Result<(), String> {
    if txn.zone(object) != Some(Zone::Hand { owner: player }) || opening_hand_revealed(txn, object)
    {
        return Err("invalid opening-hand reveal".into());
    }
    // CR 103.6b: the revealed card is the source and still in hand, so no source handle.
    let hand = Zone::Hand { owner: player };
    publish::table_events::push_reveal(
        txn,
        crate::engine::kir::Shown::All,
        player,
        hand,
        &[object],
        None,
    )?;
    txn.remember_revealed_hand_cards(player, &[object])?;
    let creator = StackId(txn.state.rules.next_stack_id);
    txn.rules_mut().next_stack_id = creator.0.checked_add(1).ok_or("stack ID resource limit")?;
    let source_facts = txn.object_before(object)?;
    let row = ResolutionTrigger {
        source_key: Some(txn.values_key(object)?),
        source_transforms: source_facts.transforms,
        controller: player,
        creator_program: CreatorProgram::OpeningHand,
        cursor: 0,
        first_batch: txn.state.rules.next_batch_id,
        turn: txn.state.rules.turn.number,
        begun: None,
        names: None,
        origin: Origin::Card(Box::new(source_facts)),
        taken: vec![],
        firing: None,
        retired: false,
    };
    insert_row(txn, creator, row)?;
    txn.check_history_capacity()?;
    Ok(())
}

pub(super) fn opening_hand_revealed(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.state
        .rules
        .resolution_triggers
        .values()
        .flatten()
        .any(|row| {
            row.creator_program == CreatorProgram::OpeningHand && row.source() == Some(object)
        })
}

pub(super) fn start_named_turn_watches(txn: &mut RulesTxn) {
    let begins: Vec<_> = keyed_rows(&txn.state.rules.resolution_triggers)
        .filter(|(_, row)| !row.retired && row.begun.is_none())
        .filter_map(|(key, row)| Some((key, row.begun_now(txn).ok()??)))
        .collect();
    if begins.is_empty() {
        return;
    }
    let rows = &mut txn.rules_mut().resolution_triggers;
    for (key, begun) in begins {
        row_mut(rows, key)
            .expect("collected from the same table")
            .begun = Some(begun);
    }
}

pub(super) fn create_delayed_trigger(
    txn: &mut RulesTxn,
    frame: &Resolving,
    take: &[Take],
) -> Result<(), String> {
    let (entries, found) = taken::take_entries(txn, frame, take)?;
    if found {
        let key = txn.register_resolution_trigger(frame, entries)?;
        if let Some(row) = txn.resolution_trigger_row(key) {
            let trigger = txn.resolution_trigger_node(row)?;
            taken::validate_taken(txn, key.creator, row, trigger)?;
        }
    }
    Ok(())
}

/// CR 603.12: the controller's payment `batch` of `payment` creates the
/// final reflexive trigger, whatever replacement changed the paid action's
/// result (CR 118.12).
pub(super) fn collect_reflexive_payment(
    txn: &mut RulesTxn,
    payment: &mtg_contracts::kir::ResolutionCost,
    batch: &CommittedBatch,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let controller = txn.entry(frame.stack_id)?.controller;
    let [occurrence] = batch.occurrences.as_slice() else {
        return Err("reflexive payment must have one occurrence".into());
    };
    let paid = PaidResolutionCost::of(controller, occurrence)
        .filter(|paid| paid.pays(payment))
        .ok_or("reflexive trigger requires actual payment")?;
    let entries = taken::take_reflexive(txn, &frame)?;
    let key = txn.register_resolution_trigger(&frame, entries)?;
    let witness = TriggerEventWitness::ResolutionPaid {
        player: controller,
        payment: paid,
    };
    // CR 603.12, 608.2h: the body reads a sacrificed permanent as it last
    // existed on the battlefield.
    let binding =
        triggers::EventBinding::from_witness(&witness, None, txn, txn, &batch.before.objects)?;
    txn.fire_resolution_trigger(
        key,
        TriggerOccurrenceId::Batch(occurrence.id.clone()),
        witness,
        binding,
    )
}

/// CR 603.12, 603.12a: the controller's action, whose first occurrence is
/// `event`, was performed; the trigger fires once for it.
pub(super) fn collect_reflexive_performed(
    txn: &mut RulesTxn,
    event: OccurrenceId,
    movement: Option<MoveOutcome>,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    if !txn.is_live(txn.entry(frame.stack_id)?.controller) {
        return Ok(());
    }
    let entries = taken::take_reflexive(txn, &frame)?;
    let key = txn.register_resolution_trigger(&frame, entries)?;
    // Day and night may have turned permanents since (CR 702.145c), so the
    // row names the batch after its event, not the next one.
    if let Some(row) = row_mut(&mut txn.rules_mut().resolution_triggers, key) {
        row.first_batch = event
            .batch
            .checked_add(1)
            .ok_or("batch ID resource limit")?;
    }
    let witness = TriggerEventWitness::ResolutionPerformed { movement };
    let binding = txn.followup_event_binding(&witness)?;
    txn.fire_resolution_trigger(key, TriggerOccurrenceId::Batch(event), witness, binding)
}

pub(super) fn collect_delayed_triggers(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Result<(), String> {
    if !matches!(
        witness,
        TriggerEventWitness::StepBegan { .. } | TriggerEventWitness::SpellCast { .. }
    ) && !witness.dies()
    {
        return Ok(());
    }
    let observes =
        |row: &ResolutionTrigger, watch: &DelayedEvent, take: &[Take]| match (event, witness) {
            (TriggerOccurrenceId::Batch(id), _) => {
                row.observes_step(watch, id, witness)
                    || row.observes_death((watch, take), id, witness, txn.state.rules.turn.number)
            }
            // CR 603.7a–b: cast collection runs synchronously at payment.
            // A response cast before the creator resolves sees no such watch.
            (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) => {
                id.cast == cast.stack_id
                    && row.turn == txn.state.rules.turn.number
                    && triggers::cast_spell_holds(
                        txn,
                        &watch.pattern,
                        cast,
                        row.controller.into(),
                        true,
                        &|_| None,
                    )
            }
            _ => false,
        };
    let mut ready = Vec::new();
    let unreserved = txn.remaining_stack_slots();
    let mut overflow = false;
    for (key, row) in keyed_rows(&txn.state.rules.resolution_triggers) {
        if row.retired || row.firing.is_some() || !txn.is_live(row.controller) {
            continue;
        }
        if let Node::Delayed {
            event: pattern,
            take,
            ..
        } = txn.resolution_trigger_node(row)?
            && observes(row, pattern, take)
        {
            if ready.len() == unreserved {
                overflow = true;
                break;
            }
            ready.push(key);
        }
    }
    if overflow {
        return txn.preflight_trigger_emission(ready.len() + 1);
    }
    if ready.is_empty() {
        return Ok(());
    }
    txn.preflight_trigger_emission(ready.len())?;
    let frozen;
    let witness = if let TriggerEventWitness::SpellCast { cast } = witness {
        // CR 707.10: the spell may leave the stack before the copy resolves.
        let entry = txn.top()?;
        if entry.id != cast.stack_id {
            return Err("delayed cast announcement stack identity invariant".into());
        }
        let mut cast = cast.clone();
        cast.announcement = Some(txn.freeze_spell_announcement(entry)?);
        frozen = TriggerEventWitness::SpellCast { cast };
        &frozen
    } else {
        witness
    };
    let binding = triggers::EventBinding::from_witness(witness, None, before, txn, &[])?;
    for key in ready {
        txn.fire_resolution_trigger(key, event.clone(), witness.clone(), binding.clone())?;
    }
    Ok(())
}

pub(super) fn fire_resolution_trigger(
    txn: &mut RulesTxn,
    key: ResolutionTriggerKey,
    occurrence: TriggerOccurrenceId,
    witness: TriggerEventWitness,
    binding: triggers::EventBinding,
) -> Result<(), String> {
    let row = txn
        .resolution_trigger_row(key)
        .ok_or("missing resolution trigger")?;
    if row.firing.is_some() || row.retired {
        return Err("resolution trigger already fired".into());
    }
    let (controller, source_facts) = (row.controller, row.facts().cloned());
    let source_key = match &source_facts {
        Some(facts) if txn.fact_has_values(facts, Some(row.source_key()?))? => row.source_key,
        Some(facts) => txn.fact_key(facts)?,
        // An emblem's trigger has no source to key.
        None => None,
    };
    let id = txn.enqueue_trigger(
        (
            EffectiveTriggerAbility::Followup {
                creator: key.creator,
                cursor: key.cursor,
            },
            source_key,
        ),
        controller.into(),
        source_facts,
        None,
        None,
        None,
        (occurrence.clone(), witness.clone(), binding, 0),
    )?;
    row_mut(&mut txn.rules_mut().resolution_triggers, key)
        .ok_or("missing resolution trigger")?
        .firing = Some(Firing {
        trigger: id,
        occurrence,
        witness,
    });
    txn.check_history_capacity()?;
    Ok(())
}

pub(super) fn resolution_triggers_in_flight(txn: &RulesTxn) -> BTreeSet<ResolutionTriggerKey> {
    let creator = EffectiveTriggerAbility::followup;
    let rules = &txn.state.rules;
    rules
        .pending_triggers
        .iter()
        .filter_map(|trigger| creator(trigger.ability))
        .chain(
            rules
                .stack
                .iter()
                .chain(rules.detached.values())
                .filter_map(|entry| match entry.kind {
                    StackKind::Triggered { ability, .. } => creator(ability),
                    _ => None,
                }),
        )
        .collect()
}

pub(super) fn retire_resolution_triggers(txn: &mut RulesTxn) {
    if txn.state.rules.resolution_triggers.is_empty() {
        return;
    }
    let in_flight = txn.resolution_triggers_in_flight();
    let retired: Vec<_> = keyed_rows(&txn.state.rules.resolution_triggers)
        .filter_map(|(id, row)| {
            (!row.retired
                && (row.firing.is_some()
                    || !txn.is_live(row.controller)
                    || row.watch_expired(txn, txn.state.rules.turn.number))
                && !in_flight.contains(&id))
            .then_some(id)
        })
        .collect();
    if !retired.is_empty() {
        let rows = &mut txn.rules_mut().resolution_triggers;
        for id in retired {
            row_mut(rows, id)
                .expect("collected from the same table")
                .retired = true;
        }
    }
}

pub(super) fn resolution_trigger_history_charge(txn: &RulesTxn) -> usize {
    txn.state
        .rules
        .resolution_triggers
        .values()
        .flatten()
        .fold(0usize, |total, row| {
            total.saturating_add(stored_history::payload_charge(row))
        })
}
