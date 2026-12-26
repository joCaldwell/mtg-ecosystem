//! Occurrence-to-actuals construction (`occurrence_actuals`) and replacement lineage.
use std::collections::BTreeSet;

use mtg_contracts::Quantity;

use crate::engine::{
    BatchCause, CompletedAction, CounterCost, DamageKind, DamageRecipient, DamageSettlement,
    EventFacts, ManaChange, ObjectId, OccurrenceResult, PlayerId, ProposedEvent, RulesTxn,
    StaticAt, Zone,
};

use super::counters::counter_placement_route;
use super::{
    Actual, CostOf, CounterHolder, DrawStatus, EventId, Facet, FacetKind, GroupId, LifeChange,
    Lineage, MoveKind, Origin, ReplacementKey, Root, ZoneAction,
};

impl RulesTxn {
    #[inline]
    fn entered_facet(&self, object: ObjectId) -> Result<Facet, String> {
        entered_facet(self, object)
    }

    /// The single writer of creation, entry, movement and counter facts: the actual
    /// members of one committed occurrence, read against its prior.
    #[inline]
    pub(crate) fn occurrence_actuals(
        &self,
        before: &RulesTxn,
        cause: &BatchCause,
        group: Option<&GroupId>,
        occurrence: &OccurrenceResult,
    ) -> Result<Vec<Actual>, String> {
        occurrence_actuals(self, before, cause, group, occurrence)
    }

    /// CR 614.5, 614.16: the replacements applied to a created token or a
    /// counter member, checked against the committed count.
    #[inline]
    fn member_lineage(
        occurrence: &OccurrenceResult,
        facets: &[Facet],
    ) -> Result<Option<Lineage>, String> {
        member_lineage(occurrence, facets)
    }
}

fn entered_facet(txn: &RulesTxn, object: ObjectId) -> Result<Facet, String> {
    let current = txn.current(object)?;
    Ok(Facet::Entered {
        object,
        controller: current.controller,
        tapped: current.tapped,
        token: txn.state.rules.tokens.contains_key(&object.card),
        attached_to: current.attached_to,
        face: current.face(),
    })
}

fn movement_and_creation_members(
    txn: &RulesTxn,
    before: &RulesTxn,
    cause: &BatchCause,
    origin: Origin,
    occurrence: &OccurrenceResult,
    members: &mut Vec<Vec<Facet>>,
) -> Result<(), String> {
    let created = |object: &ObjectId, creator: PlayerId| -> Result<Vec<Facet>, String> {
        let recipe = txn
            .state
            .rules
            .tokens
            .get(&object.card)
            .ok_or("created token has no recipe")?
            .spec
            .clone();
        Ok(vec![
            Facet::Created {
                creator,
                recipe: Box::new(recipe),
                invocation: origin.invocation,
            },
            txn.entered_facet(*object)?,
        ])
    };
    if let Some(creation) = &occurrence.actual.creation {
        for object in &creation.objects {
            members.push(created(object, creation.controller)?);
        }
    } else if let ProposedEvent::LeaveGame {
        object,
        departing_owner,
    } = &occurrence.proposed
    {
        let current = before.current(*object)?;
        members.push(vec![Facet::LeftGame {
            object: *object,
            prior: current
                .present_on_battlefield()
                .then(|| before.object_before(*object).map(Box::new))
                .transpose()?,
            from: current.zone,
            owner: *departing_owner,
        }]);
    } else {
        for m in occurrence.actual.moves() {
            let prior = before
                .current(m.previous)
                .is_ok_and(|o| o.present_on_battlefield())
                .then(|| before.object_before(m.previous).map(Box::new))
                .transpose()?;
            let how = match cause {
                BatchCause::SpellCompletion {
                    stack_id, source, ..
                } if m.from == Zone::Stack && *source == m.previous => MoveKind::Resolved {
                    stack_id: *stack_id,
                },
                _ => MoveKind::Put,
            };
            let mut facets = vec![Facet::Moved {
                change: m.clone(),
                prior,
                how,
            }];
            // CR 603.6a: a move onto the battlefield is an entry and
            // never a creation, so a resolving permanent-spell copy
            // enters as a token without a creation facet (CR 111.13).
            if m.from != Zone::Battlefield && m.destination == Zone::Battlefield {
                facets.push(txn.entered_facet(m.successor)?);
            }
            // CR 603.11, 607.2a: the moved object's own static replaced
            // the move (CR 702.35a); the event names its new object.
            if let Some(StaticAt::Printed { index }) = m
                .redirect
                .as_ref()
                .filter(|redirect| {
                    redirect
                        .applied
                        .iter()
                        .filter_map(ReplacementKey::as_static)
                        .any(|key| key.source.object() == Some(m.previous))
                })
                .and_then(|redirect| Some(redirect.printed?.at))
            {
                facets.push(Facet::StaticApplied {
                    object: m.successor,
                    ability: index,
                });
            }
            members.push(facets);
        }
    }
    Ok(())
}

fn damage_members(
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
    settlement: &DamageSettlement,
    members: &mut Vec<Vec<Facet>>,
) -> Result<(), String> {
    let DamageSettlement {
        transaction,
        hits: actual,
        results,
        life_gains,
        placements,
        ..
    } = settlement;
    let ProposedEvent::Damage { group: tx } = &occurrence.proposed else {
        return Err("damage result without damage proposal".into());
    };
    if tx.id != *transaction {
        return Err("damage transaction identity changed".into());
    }
    let mut seen = BTreeSet::new();
    for hit in actual {
        let entry = tx
            .entries
            .get(hit.id.0 as usize)
            .filter(|entry| entry.id == hit.id)
            .and_then(|entry| tx.combined(entry, None))
            .ok_or("missing prior damage member")?;
        if !seen.insert(hit.id)
            || hit.amount <= Quantity::zero()
            || entry.source != hit.source
            || entry.controller != hit.controller
            || entry.recipient != hit.recipient
            || entry.amount != hit.amount
        {
            return Err("invalid settled damage member".into());
        }
        let resolving_source = if tx.kind == DamageKind::Noncombat
            && matches!(cause, BatchCause::Instruction { .. })
            && hit.source.zone == Zone::Battlefield
        {
            let facts = occurrence
                .before
                .damage_sources
                .get(hit.id.0 as usize)
                .filter(|facts| {
                    facts.object == hit.source.object && facts.zone == Zone::Battlefield
                })
                .ok_or("missing settled battlefield damage source appearance")?;
            Some(Box::new(facts.clone()))
        } else {
            None
        };
        members.push(vec![Facet::Damage {
            transaction: *transaction,
            kind: tx.kind,
            hit: Box::new(hit.clone()),
            resolving_source,
            assigned: entry.original_amount.clone(),
            replacements: entry.applied.clone(),
            // CR 702.164c: toxic's counters come beside the damage's results.
            counters: (placements.iter()).any(|p| !p.toxic && p.hits.contains(&hit.id)),
        }]);
    }
    for result in results {
        if let DamageRecipient::Player { player } = result.recipient
            && result.previous != result.current
        {
            members.push(vec![Facet::Life(LifeChange {
                player,
                previous: result.previous.clone(),
                current: result.current.clone(),
                source: None,
            })]);
        }
    }
    for gain in life_gains {
        members.push(vec![Facet::Life(LifeChange {
            player: gain.player,
            previous: gain.previous.clone(),
            current: gain.current.clone(),
            source: Some(gain.source),
        })]);
    }
    Ok(())
}

fn event_fact_members(
    before: &RulesTxn,
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
    members: &mut Vec<Vec<Facet>>,
) -> Result<(), String> {
    match &occurrence.actual {
        EventFacts {
            action: Some(action),
            ..
        } => match action {
            ZoneAction::Discard { .. } | ZoneAction::Sacrifice { .. } => {
                // CR 122.6, 701.9c: a card put onto the battlefield instead of
                // being discarded may have entered with counters.
                let placed = occurrence.counter_changes.len();
                let [member, rest @ ..] = members.as_mut_slice() else {
                    return Err("a zone action moved no card".into());
                };
                if rest.len() != placed {
                    return Err("single-card zone action must move one card".into());
                }
                member.push(Facet::ZoneAction(*action));
            }
            ZoneAction::Mill { player } => {
                members.push(vec![Facet::Mill {
                    player: *player,
                    count: members.len(),
                }]);
            }
        },
        EventFacts {
            object: Some(object),
            tapped: Some(tapped),
            ..
        } => {
            members.push(vec![Facet::TapStatus {
                object: *object,
                tapped: *tapped,
                before: Box::new(before.object_before(*object)?),
            }]);
        }
        EventFacts { attacks, .. } if !attacks.is_empty() => {
            for (object, _, _) in attacks {
                // CR 508.1f: the declaration may have tapped this
                // object before its mana window. A distinct mana tap
                // of a vigilant attacker is already its own occurrence.
                if before.declaration_tap_recorded(*object) {
                    members.push(vec![Facet::TapStatus {
                        object: *object,
                        tapped: true,
                        before: Box::new(before.object_before(*object)?),
                    }]);
                }
            }
        }
        EventFacts {
            player: Some(recipient),
            mana:
                Some(ManaChange {
                    production: Some(production),
                    ..
                }),
            ..
        } => {
            members.push(vec![Facet::ManaProduced {
                recipient: *recipient,
                production: Box::new(production.clone()),
            }]);
        }
        EventFacts {
            life: Some(change), ..
        } => {
            members.push(vec![Facet::Life(change.clone())]);
        }
        EventFacts {
            damage: Some(settlement),
            ..
        } => damage_members(cause, occurrence, settlement, members)?,
        _ => {}
    }
    Ok(())
}

fn draw_and_action_members(
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
    members: &mut Vec<Vec<Facet>>,
) -> Result<(), String> {
    // CR 701.25c-d: the completed keyword action, after any moves it made.
    if let EventFacts {
        keyword_action: Some(action),
        player: Some(player),
        ..
    } = &occurrence.actual
    {
        let completion = occurrence.actual.completion.clone();
        // CR 607.2h: the static ability whose offered cost this paid.
        let applied = match completion.as_deref() {
            Some(CompletedAction::Paid {
                object,
                ability: Some(ability),
                ..
            }) => Some(Facet::StaticApplied {
                object: object.object,
                ability: *ability,
            }),
            _ => None,
        };
        let action = Facet::KeywordAction {
            player: *player,
            action: *action,
            completion,
        };
        members.push([action].into_iter().chain(applied).collect());
    }
    if let ProposedEvent::DrawInstruction { player, amount } = &occurrence.proposed {
        let count = match occurrence.quantities.as_slice() {
            [] => amount.clone(),
            [application]
                if application.player == Some(*player) && application.original == *amount =>
            {
                application.amount.clone()
            }
            _ => return Err("draw count differs from its replaced quantity".into()),
        };
        members.push(vec![Facet::DrawInstruction {
            player: *player,
            count,
        }]);
    }
    if let ProposedEvent::DrawAttempt { player, .. } = occurrence.proposed {
        match (&occurrence.actual, members.as_mut_slice()) {
            (
                EventFacts {
                    movement: Some(movement),
                    ..
                },
                [member],
            ) => {
                let status = if movement.destination == (Zone::Hand { owner: player }) {
                    DrawStatus::Completed
                } else {
                    DrawStatus::Replaced
                };
                member.push(Facet::Draw { player, status });
            }
            (EventFacts { movement: None, .. }, []) => {
                let status = match occurrence.quantities.as_slice() {
                    [] => DrawStatus::Failed,
                    [application]
                        if application.player == Some(player)
                            && application.original == Quantity::from(1)
                            && application.amount != Quantity::from(1)
                            && !application.amount.is_negative()
                            && application.applied.len() == 1 =>
                    {
                        DrawStatus::Replaced
                    }
                    _ => return Err("draw attempt differs from its replacement".into()),
                };
                members.push(vec![Facet::Draw { player, status }]);
            }
            _ => return Err("draw actual settlement mismatch".into()),
        }
    }
    // CR 702.94a, 603.11: the reveal the card's own static allowed.
    if let (
        BatchCause::RevealAsDrawn {
            object, ability, ..
        },
        ProposedEvent::RevealFromHand { .. },
    ) = (cause, &occurrence.proposed)
    {
        members.push(vec![Facet::StaticApplied {
            object: *object,
            ability: *ability,
        }]);
    }
    Ok(())
}

fn occurrence_actuals(
    txn: &RulesTxn,
    before: &RulesTxn,
    cause: &BatchCause,
    group: Option<&GroupId>,
    occurrence: &OccurrenceResult,
) -> Result<Vec<Actual>, String> {
    let mut origin = Origin::of(cause, before);
    if matches!(
        occurrence.proposed,
        ProposedEvent::PayCounterCost {
            cost: CounterCost::Loyalty { .. },
            ..
        }
    ) {
        origin.root = Root::Cost(CostOf::Loyalty);
    }
    let mut members: Vec<Vec<Facet>> = vec![];
    movement_and_creation_members(txn, before, cause, origin, occurrence, &mut members)?;
    let counter_group = !occurrence.counter_changes.is_empty()
        && members.len() + occurrence.counter_changes.len() > 1;
    members.extend(
        occurrence
            .counter_changes
            .iter()
            .cloned()
            .map(|change| vec![Facet::Counters(change)]),
    );
    let existing_members = members.len();
    event_fact_members(before, cause, occurrence, &mut members)?;
    draw_and_action_members(cause, occurrence, &mut members)?;
    let group = group.cloned().or_else(|| {
        (counter_group || (existing_members != members.len() && members.len() > 1)).then(|| {
            GroupId {
                batch: occurrence.id.batch,
                path: occurrence.id.path.clone(),
            }
        })
    });
    members
        .into_iter()
        .enumerate()
        .map(|(member, facets)| {
            let lineage = RulesTxn::member_lineage(occurrence, &facets)?;
            let placement_route = match facets.iter().find_map(|facet| match facet {
                Facet::Counters(change) if change.current > change.previous => Some(change),
                _ => None,
            }) {
                Some(change) => Some(counter_placement_route(before, cause, occurrence, change)?),
                None => None,
            };
            Ok(Actual {
                id: EventId {
                    occurrence: occurrence.id.clone(),
                    member: u32::try_from(member).map_err(|_| "event member limit")?,
                },
                group: group.clone(),
                cause: cause.clone(),
                origin,
                lineage,
                facets,
                placement_route,
            })
        })
        .collect()
}

fn member_lineage(
    occurrence: &OccurrenceResult,
    facets: &[Facet],
) -> Result<Option<Lineage>, String> {
    if let Some(Facet::Moved { change, .. }) = facets.iter().find(|f| f.kind() == FacetKind::Moved)
        && let Some(redirect) = &change.redirect
    {
        if change.destination != redirect.destination
            || redirect.proposed_destination == redirect.destination
            || redirect.applied.is_empty()
        {
            return Err("zone-change replacement disagrees with the settled move".into());
        }
        return Ok(Some(Lineage {
            proposal: occurrence.id.clone(),
            original: Box::new(occurrence.proposed.clone()),
            applied: redirect.applied.clone(),
            resolved_effect: None,
        }));
    }
    // Only a resolved effect is named. A static regeneration or an Aura's
    // static rule replaces the destruction with no lineage: the receipt says
    // what happened to the permanent, and nothing reads which static did it.
    if let EventFacts {
        replacement: Some(effect),
        prevented: true,
        ..
    } = &occurrence.actual
    {
        return Ok(Some(Lineage {
            proposal: occurrence.id.clone(),
            original: Box::new(occurrence.proposed.clone()),
            applied: vec![],
            resolved_effect: Some(*effect),
        }));
    }
    let application = facets.iter().find_map(|facet| match facet {
        Facet::Created { .. } => occurrence
            .quantities
            .iter()
            .find(|q| q.holder.is_none() && q.player.is_none()),
        Facet::DrawInstruction { player, .. } => occurrence
            .quantities
            .iter()
            .find(|q| q.player == Some(*player)),
        Facet::Draw {
            player,
            status: DrawStatus::Replaced,
        } => occurrence
            .quantities
            .iter()
            .find(|q| q.player == Some(*player)),
        Facet::Life(change) => occurrence.quantities.iter().find(|q| {
            q.player == Some(change.player) && q.holder == change.source && q.counter.is_none()
        }),
        Facet::Mill { player, .. } => occurrence
            .quantities
            .iter()
            .find(|q| q.player == Some(*player)),
        // All buckets share one replacement sequence. The facet and the
        // original proposal retain the per-bucket amounts (CR 614.5, 616.1f).
        Facet::ManaProduced {
            recipient,
            production,
        } => occurrence
            .quantities
            .iter()
            .find(|q| q.player == Some(*recipient) && q.holder == Some(production.source)),
        // A damage balance can join multiple replacement paths. Those
        // paths are kept on the occurrence alongside the placement groups.
        Facet::Counters(change) if occurrence.actual.damage.is_none() => {
            let (holder, player) = match change.holder {
                CounterHolder::Object { object, .. } => (Some(object), None),
                CounterHolder::Player { player } => (None, Some(player)),
            };
            occurrence.quantities.iter().find(|q| {
                q.holder == holder
                    && q.player == player
                    && q.counter.as_ref() == Some(&change.counter)
            })
        }
        _ => None,
    });
    let Some(application) = application else {
        return Ok(None);
    };
    if let Some(Facet::Counters(change)) = facets.iter().find(|f| f.kind() == FacetKind::Counters)
        && change.delta() != application.amount
    {
        return Err("counter change differs from its replaced quantity".into());
    }
    if let Some(Facet::Life(change)) = facets.iter().find(|f| f.kind() == FacetKind::Life)
        && change.amount() != application.amount
    {
        return Err("life change differs from its replaced quantity".into());
    }
    Ok(Some(Lineage {
        proposal: occurrence.id.clone(),
        original: Box::new(occurrence.proposed.clone()),
        applied: application.applied.clone(),
        resolved_effect: None,
    }))
}
