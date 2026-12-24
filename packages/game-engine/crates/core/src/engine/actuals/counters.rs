//! Committed counter-change accounting, damage-placement verification, and placement-route classification.
use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::{Keyword, KeywordAbility, Quantity};

use crate::engine::{
    BatchCause, CounterCost, DamageRecipient, DamageSettlement, FaceChange, FaceUpRoute, Object,
    ObjectId, OccurrenceResult, PlayerId, ProposedEvent, RulesTxn, Zone, counter_placement,
    face_down,
};

use super::{CounterChange, CounterHolder, CounterPlacementRoute, EventId};

impl RulesTxn {
    /// Read the settled balances exactly once, at the leaf's commit boundary.
    /// A zone change forgets old counters (CR 122.2), so only the entrant's
    /// initial counters count as changes. Reversal restores rows directly.
    #[inline]
    pub(in crate::engine) fn committed_counter_changes(
        &self,
        prior: &Self,
        cause: &BatchCause,
        occurrence: &OccurrenceResult,
    ) -> Result<Vec<CounterChange>, String> {
        committed_counter_changes(self, prior, cause, occurrence)
    }
}

#[derive(Default)]
struct DamageCounterTotal {
    amount: Quantity,
    placers: BTreeSet<PlayerId>,
}

/// CR 120.3a–e, 120.4c: join each placement to the damage-time source and
/// its final positive hits, including applications that settled at zero.
/// The accepted-input replay also re-derives these facts when trace is off.
fn committed_damage_placements(
    prior: &RulesTxn,
    occurrence: &OccurrenceResult,
    damage: &DamageSettlement,
) -> Result<BTreeMap<DamageRecipient, DamageCounterTotal>, String> {
    let hits: BTreeMap<_, _> = damage.hits.iter().map(|hit| (hit.id, hit)).collect();
    let mut applications = occurrence.counter_applications();
    let mut placed_hits = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let mut placements = BTreeMap::<_, DamageCounterTotal>::new();
    for placement in &damage.placements {
        let first = placement
            .hits
            .first()
            .and_then(|id| hits.get(id))
            .ok_or("damage placement has no hit")?;
        let recipient = first.recipient;
        let source = first.source.object;
        if !sources.insert((recipient, source, placement.toxic)) {
            return Err("duplicate damage placement group".into());
        }
        let mut original = Quantity::zero();
        for id in &placement.hits {
            let hit = hits.get(id).ok_or("damage placement names an absent hit")?;
            let appearance = occurrence
                .before
                .damage_sources
                .get(id.0 as usize)
                .ok_or("missing source for damage placement")?;
            let toxic = Keyword::total(&appearance.keywords, KeywordAbility::Toxic);
            if placement.toxic {
                // CR 120.3g: beside the damage's other results, once.
                original = toxic;
            } else if !placed_hits.insert(*id) {
                return Err("damage hit placed twice".into());
            } else {
                original.add(&hit.amount);
            }
            if hit.amount <= Quantity::zero()
                || hit.recipient != recipient
                || hit.source.object != source
                || appearance.object != source
                || appearance.controller != placement.placer
            {
                return Err("invalid damage placement hit".into());
            }
        }
        if placement.toxic && !matches!(recipient, DamageRecipient::Player { .. }) {
            return Err("toxic placement on a permanent".into());
        }
        let application = applications
            .next()
            .ok_or("missing damage placement application")?;
        let exact_holder = match recipient {
            DamageRecipient::Permanent { object } => {
                application.holder == Some(object)
                    && application.player.is_none()
                    && prior.is_battlefield_creature(object)?
            }
            DamageRecipient::Player { player } => {
                application.holder.is_none() && application.player == Some(player)
            }
        };
        if !exact_holder
            || application.counter != Some(recipient.damage_counter())
            || application.original != original
            || application.amount.is_negative()
        {
            return Err("invalid damage placement application".into());
        }
        if application.amount > Quantity::zero() {
            let total = placements.entry(recipient).or_default();
            total.placers.insert(placement.placer);
            total.amount.add(&application.amount);
        }
    }
    if applications.next().is_some() {
        return Err("unclaimed damage placement application".into());
    }

    let mut remaining: BTreeMap<_, Quantity> = BTreeMap::new();
    for hit in &damage.hits {
        let amount = remaining.entry(hit.recipient).or_default();
        if !placed_hits.contains(&hit.id) {
            amount.add(&hit.amount);
        }
    }
    let results: BTreeMap<_, _> = damage
        .results
        .iter()
        .map(|row| (row.recipient, row))
        .collect();
    if results.len() != damage.results.len()
        || results.keys().any(|key| !remaining.contains_key(key))
    {
        return Err("unexpected damage balance".into());
    }
    for (recipient, amount) in remaining {
        let result = results.get(&recipient);
        let Some((previous, expected)) = (match recipient {
            DamageRecipient::Permanent { object } if prior.is_battlefield_creature(object)? => {
                let previous = &prior.current(object)?.marked_damage;
                let mut expected = previous.clone();
                expected.add(&amount);
                Some((previous, expected))
            }
            DamageRecipient::Player { player } => {
                let previous = &prior.state.rules.players[player.0 as usize].life;
                let mut expected = previous.clone();
                // CR 120.3a: a replaced loss keeps its row.
                let replaced = (occurrence.quantities.iter()).find(|row| {
                    row.player == Some(player) && row.holder.is_none() && row.counter.is_none()
                });
                if let Some(row) = replaced {
                    if row.original != amount {
                        return Err("replaced life loss differs from the damage".into());
                    }
                    expected.subtract(&row.amount);
                } else if !prior
                    .player_restricted(player, mtg_contracts::kir::PlayerAction::LoseLife)?
                {
                    expected.subtract(&amount);
                }
                Some((previous, expected))
            }
            DamageRecipient::Permanent { .. } => None,
        }) else {
            if result.is_some() {
                return Err("marked damage balance on a noncreature".into());
            }
            continue;
        };
        if !result.is_some_and(|row| row.previous == *previous && row.current == expected) {
            return Err("unplaced damage differs from the settled balance".into());
        }
    }
    Ok(placements)
}

#[allow(clippy::too_many_arguments)]
fn object_counter_changes(
    txn: &RulesTxn,
    prior: &RulesTxn,
    occurrence: &OccurrenceResult,
    damage_placements: &BTreeMap<DamageRecipient, DamageCounterTotal>,
    putter: Option<PlayerId>,
    object: ObjectId,
    with_entry: Option<EventId>,
    changes: &mut Vec<CounterChange>,
) -> Result<(), String> {
    let outcome = &occurrence.actual;
    let quantities = &occurrence.quantities;
    let next = txn.current(object)?;
    let previous = if with_entry.is_some() {
        None
    } else {
        Some(prior.current(object)?)
    };
    let holder = CounterHolder::Object {
        object,
        controller: previous.unwrap_or(next).controller,
    };
    let kinds: BTreeSet<_> = next
        .counter_kinds()
        .chain(previous.into_iter().flat_map(Object::counter_kinds))
        .collect();
    for counter in kinds {
        let before = previous.map_or_else(Quantity::zero, |o| o.counter_count(&counter));
        let current = next.counter_count(&counter);
        let mut added = Quantity::zero();
        for row in quantities
            .iter()
            .filter(|row| row.holder == Some(object) && row.counter.as_ref() == Some(&counter))
        {
            if row.amount.is_negative() {
                return Err("negative counter addition receipt".into());
            }
            added.add(&row.amount);
        }
        if current > before || added > Quantity::zero() {
            let mut delta = current.clone();
            delta.subtract(&before);
            // All operations in one admitted (holder, kind) add.
            // A decrement in the same occurrence would break this join.
            if delta != added {
                return Err("counter addition differs from committed operation".into());
            }
        }
        if before != current {
            let row = if current > before {
                next
            } else {
                previous.unwrap_or(next)
            };
            let timestamp = row
                .counters
                .iter()
                .find(|stack| stack.kind == counter)
                .map(|stack| stack.timestamp);
            let placed_by = if current <= before {
                vec![]
            } else if with_entry.is_some() && next.zone == Zone::Battlefield {
                // CR 122.6a: intrinsic entry counters are put on by
                // the entering permanent's controller.
                vec![next.controller]
            } else if outcome.damage.is_some() {
                damage_placements
                    .get(&DamageRecipient::Permanent { object })
                    .ok_or("counter addition has no damage placement")?
                    .placers
                    .iter()
                    .copied()
                    .collect()
            } else {
                putter.into_iter().collect()
            };
            changes.push(CounterChange {
                holder,
                counter,
                previous: before,
                current,
                placed_by,
                timestamp,
                with_entry: with_entry.clone(),
            });
        }
    }
    Ok(())
}

fn player_counter_changes(
    txn: &RulesTxn,
    prior: &RulesTxn,
    occurrence: &OccurrenceResult,
    damage_placements: &BTreeMap<DamageRecipient, DamageCounterTotal>,
    putter: Option<PlayerId>,
    changes: &mut Vec<CounterChange>,
) -> Result<(), String> {
    let outcome = &occurrence.actual;
    let quantities = &occurrence.quantities;
    let mut counter_players = BTreeSet::new();
    if let ProposedEvent::GivePlayerCounters { player, .. }
    | ProposedEvent::RemovePlayerCounters { player, .. } = &occurrence.proposed
    {
        counter_players.insert(*player);
    }
    if let Some(damage) = &outcome.damage {
        counter_players.extend(damage.hits.iter().filter_map(|hit| match hit.recipient {
            DamageRecipient::Player { player } => Some(player),
            DamageRecipient::Permanent { .. } => None,
        }));
    }
    for player in counter_players {
        let previous = &prior.state.rules.players[player.0 as usize];
        let current = &txn.state.rules.players[player.0 as usize];
        for kind in mtg_contracts::kir::PlayerCounterKind::ALL {
            let (before, after) = (previous.counter_count(kind), current.counter_count(kind));
            let counter = kind.counter();
            let mut added = Quantity::zero();
            for row in quantities.iter().filter(|row| {
                row.holder.is_none()
                    && row.player == Some(player)
                    && row.counter.as_ref() == Some(&counter)
            }) {
                added.add(&row.amount);
            }
            if after > before || added > Quantity::zero() {
                let mut delta = after.clone();
                delta.subtract(&before);
                if delta != added {
                    return Err("player counter addition differs from committed operation".into());
                }
            }
            if before != after {
                let placed_by = if after <= before {
                    vec![]
                } else if outcome.damage.is_some() {
                    damage_placements
                        .get(&DamageRecipient::Player { player })
                        .ok_or("player counter addition has no damage placement")?
                        .placers
                        .iter()
                        .copied()
                        .collect()
                } else {
                    putter.into_iter().collect()
                };
                changes.push(CounterChange {
                    holder: CounterHolder::Player { player },
                    counter,
                    previous: before,
                    current: after,
                    placed_by,
                    timestamp: None,
                    with_entry: None,
                });
            }
        }
    }
    Ok(())
}

fn committed_counter_changes(
    txn: &RulesTxn,
    prior: &RulesTxn,
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
) -> Result<Vec<CounterChange>, String> {
    let OccurrenceResult {
        id,
        proposed,
        actual: outcome,
        quantities,
        ..
    } = occurrence;
    let damage_placements = outcome
        .damage
        .as_ref()
        .map(|damage| committed_damage_placements(prior, occurrence, damage))
        .transpose()?
        .unwrap_or_default();
    let putter = counter_placement::placer(prior, cause, proposed)?;
    let mut changes = vec![];
    let mut objects = BTreeSet::new();
    match proposed {
        ProposedEvent::PutCounters { object, .. }
        | ProposedEvent::PayCounterCost { object, .. }
        | ProposedEvent::RemoveCounters { object, .. }
        | ProposedEvent::ChangeFace {
            object,
            change: FaceChange::RevealFront,
            ..
        }
        | ProposedEvent::Untap { object } => {
            objects.insert(*object);
        }
        // CR 122.1c: a shield counter can prevent all of a hit, so every
        // permanent a settled hit named is read, not only damaged ones.
        ProposedEvent::Damage { group } => {
            let cancelled = outcome.damage.as_ref().map(|d| &d.cancelled);
            for entry in &group.entries {
                if cancelled.is_some_and(|c| c.contains(&entry.id)) {
                    continue;
                }
                for recipient in [entry.original_recipient, entry.recipient] {
                    if let DamageRecipient::Permanent { object } = recipient
                        && txn.current(object).is_ok()
                    {
                        objects.insert(object);
                    }
                }
            }
        }
        _ => {}
    }
    // CR 122.1c: a replacement may remove a counter instead of the event.
    if outcome.prevented
        && let Some(object) = outcome.object
        && txn.current(object).is_ok()
    {
        objects.insert(object);
    }
    for object in objects {
        object_counter_changes(
            txn,
            prior,
            occurrence,
            &damage_placements,
            putter,
            object,
            None,
            &mut changes,
        )?;
    }

    let entry = &mut |member: usize, object| {
        object_counter_changes(
            txn,
            prior,
            occurrence,
            &damage_placements,
            putter,
            object,
            Some(EventId {
                occurrence: id.clone(),
                member: u32::try_from(member).map_err(|_| "event member limit")?,
            }),
            &mut changes,
        )
    };
    if let Some(creation) = &outcome.creation {
        for (member, object) in creation.objects.iter().enumerate() {
            entry(member, *object)?;
        }
    } else {
        for (member, movement) in outcome.moves().enumerate() {
            for part in movement.arrivals() {
                if (movement.from != Zone::Battlefield && part.destination == Zone::Battlefield)
                    || part.destination == Zone::Exile
                {
                    entry(member, part.successor)?;
                }
            }
        }
    }

    player_counter_changes(
        txn,
        prior,
        occurrence,
        &damage_placements,
        putter,
        &mut changes,
    )?;
    if quantities.iter().any(|row| {
        row.holder
            .zip(row.counter.as_ref())
            .is_some_and(|(holder, kind)| {
                row.amount > Quantity::zero()
                    && !changes.iter().any(|change| {
                        matches!(change.holder, CounterHolder::Object { object, .. } if object == holder)
                            && change.counter == *kind
                            && change.current > change.previous
                    })
            })
    }) {
        return Err("committed counter operation has no addition".into());
    }
    for (recipient, total) in damage_placements {
        let counter = recipient.damage_counter();
        let change = changes.iter().find(|change| {
            let holder = match change.holder {
                CounterHolder::Object { object, .. } => DamageRecipient::Permanent { object },
                CounterHolder::Player { player } => DamageRecipient::Player { player },
            };
            recipient == holder && change.counter == counter
        });
        if !change.is_some_and(|change| change.delta() == total.amount) {
            return Err("damage placement differs from the committed counter delta".into());
        }
    }
    Ok(changes)
}

pub(super) fn counter_placement_route(
    before: &RulesTxn,
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
    change: &CounterChange,
) -> Result<CounterPlacementRoute, String> {
    use CounterPlacementRoute as Route;
    use mtg_contracts::kir::CounterKind;

    if let Some(entry) = &change.with_entry
        && let CounterHolder::Object { object, controller } = change.holder
        && entry.occurrence == occurrence.id
    {
        // CR 702.62a, 108.4a: the action or instruction puts the
        // counters on the new exiled object, which has no controller.
        if let Some(movement) = occurrence.actual.moves().nth(entry.member as usize)
            && movement
                .arrivals()
                .any(|part| part.destination == Zone::Exile && part.successor == object)
            && let BatchCause::Instruction { player, .. } | BatchCause::SpecialAction { player, .. } =
                cause
            && change.placed_by == [*player]
        {
            return Ok(Route::Entry);
        }
        // CR 122.6a, 306.5b, 715.3a: the admitted entry effects
        // have no printed placer. The entering controller puts them on.
        let member = entry.member as usize;
        let entrant = if let Some(creation) = &occurrence.actual.creation {
            creation.objects.get(member).copied()
        } else {
            occurrence
                .actual
                .moves()
                .nth(member)
                .filter(|m| m.from != Zone::Battlefield && m.destination == Zone::Battlefield)
                .map(|m| m.successor)
        };
        if entrant == Some(object) && change.placed_by == [controller] {
            return Ok(Route::Entry);
        }
    }
    if matches!(occurrence.proposed, ProposedEvent::Damage { .. })
        && occurrence.actual.damage.is_some()
        && !change.placed_by.is_empty()
        && change.with_entry.is_none()
    {
        // The occurrence's authenticated applications fixed these placers.
        return Ok(Route::Damage);
    }
    let (route, placer) = match (cause, &occurrence.proposed, change.holder) {
        (
            BatchCause::Instruction { player, .. },
            ProposedEvent::PutCounters { object, counters },
            CounterHolder::Object { object: holder, .. },
        ) if *object == holder && counters.iter().any(|row| row.counter == change.counter) => {
            if let Some(binding) = &occurrence.actual.placement_action {
                if binding.participant.object != holder {
                    return Err("keyword action placed on another object".into());
                }
                (Route::Instruction, binding.participant.controller)
            } else {
                let chooser = counter_placement::chosen_placer(before, &occurrence.proposed)?;
                (Route::Instruction, chooser.unwrap_or(*player))
            }
        }
        (
            BatchCause::Instruction { player, .. },
            ProposedEvent::GivePlayerCounters {
                player: recipient,
                counters,
            },
            CounterHolder::Player { player: holder },
        ) if *recipient == holder
            && matches!(&change.counter, CounterKind::Named { name }
            if counters.keys().any(|kind| name == kind.name())) =>
        {
            (Route::Instruction, *player)
        }
        (
            BatchCause::PrecombatMainLore,
            ProposedEvent::PutCounters { object, .. },
            CounterHolder::Object {
                object: holder,
                controller,
            },
        ) if *object == holder
            && change.counter == CounterKind::Lore
            && before.state.rules.active == Some(controller) =>
        {
            // CR 505.4, 703.4f, 715.3c.
            (Route::MainPhaseLore, controller)
        }
        (
            BatchCause::SpecialAction {
                player,
                object,
                kind:
                    face_down::SpecialActionKind::TurnFaceUp {
                        route: FaceUpRoute::Morph,
                    },
            },
            ProposedEvent::ChangeFace {
                object: subject,
                change: FaceChange::RevealFront,
                ..
            },
            CounterHolder::Object { object: holder, .. },
        ) if object == subject
            && *subject == holder
            && change.counter == CounterKind::PlusOnePlusOne =>
        {
            // CR 702.37b: the player taking the special action pays megamorph.
            (Route::Megamorph, *player)
        }
        (
            BatchCause::AbilityActivation { player, source, .. },
            ProposedEvent::PayCounterCost {
                object,
                cost: CounterCost::Loyalty { change: cost },
            },
            CounterHolder::Object { object: holder, .. },
        ) if source == object
            && *object == holder
            && *cost > Quantity::zero()
            && change.counter == CounterKind::Loyalty =>
        {
            // CR 606.4: the activating player puts the loyalty counters on it.
            (Route::Cost, *player)
        }
        (
            BatchCause::AbilityActivation { player, .. } | BatchCause::Payment { player, .. },
            ProposedEvent::PayCounterCost {
                object,
                cost: CounterCost::Place { counters },
            },
            CounterHolder::Object { object: holder, .. },
        ) if *object == holder && counters.counter == change.counter => (Route::Cost, *player),
        _ => return Err("unclassified committed counter addition".into()),
    };
    if change.placed_by != [placer] || change.with_entry.is_some() {
        return Err("committed counter placer differs from its operation".into());
    }
    Ok(route)
}
