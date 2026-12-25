//! Zone-change, entry, Room-unlock, sacrifice, discard, mill, and land-play witness collection.
use super::observed;
use crate::engine::events::ActionDone;
use crate::engine::triggers::TriggerEventWitness;
use crate::engine::{
    Actual, AttachmentHost, BatchCause, Facet, FacetKind, Frame, Object, ObjectId,
    OccurrenceResult, RulesTxn, Zone, ZoneAction,
};
use mtg_contracts::kir::EventPattern;

pub(super) fn actual_witness(actual: &Actual) -> Option<TriggerEventWitness> {
    match actual.facet(FacetKind::Moved) {
        Some(Facet::Moved { change, .. }) => Some(TriggerEventWitness::ZoneChange {
            member: actual.id.clone(),
            change: change.clone(),
            card: None,
            part: None,
        }),
        Some(Facet::LeftGame {
            object,
            prior: Some(_),
            owner,
            ..
        }) => Some(TriggerEventWitness::PermanentLeftGame {
            object: *object,
            owner: *owner,
        }),
        Some(_) => None,
        None => actual
            .entrant()
            .map(|object| TriggerEventWitness::TokenEntered { object }),
    }
}

pub(super) fn collect_movements_and_unlocks(
    txn: &RulesTxn,
    members: &[Actual],
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    // Creation, entry and movement match their facets, never the
    // outcome or batch cause.
    // CR 731.3: a merged permanent leaves once, and each of its cards is
    // put into a graveyard.
    for whole in members.iter().filter_map(RulesTxn::actual_witness) {
        let parts = whole.parts();
        witnesses.push(whole);
        witnesses
            .extend((parts.into_iter()).filter(|w| w.involves_graveyard() || w.reaches_exile()));
    }
    // CR 709.5h: a Room entering with a door unlocked unlocks it then;
    // phasing in is no move and unlocks nothing.
    for member in members {
        if let Some(Facet::Moved { change, .. }) = member.facet(FacetKind::Moved)
            && change.destination == Zone::Battlefield
            && let Ok(entrant) = txn.current(change.successor)
        {
            for &half in &entrant.designations.unlocked {
                witnesses.extend(txn.status_witness(
                    mtg_contracts::kir::ObjectStatus::Designated(
                        mtg_contracts::kir::ObjectDesignation::Unlocked { half: half.into() },
                    ),
                    change.successor,
                )?);
            }
        }
    }
    Ok(())
}

/// CR 702.110b: the permanent whose keyword action the instruction is part
/// of, as it was just before the event; none once it has left.
fn performing(
    txn: &RulesTxn,
    before: &RulesTxn,
    cause: &BatchCause,
) -> Result<Option<Box<ActionDone>>, String> {
    let BatchCause::Instruction { stack_id, .. } = cause else {
        return Ok(None);
    };
    let binding = txn.state.rules.frames.iter().rev().find_map(|frame| {
        let Frame::Kernel { task } = frame else {
            return None;
        };
        (task.pending_action()).filter(|binding| binding.origin.stack == *stack_id)
    });
    let Some(binding) = binding else {
        return Ok(None);
    };
    let performer = binding.participant.object;
    if !(before.current(performer)).is_ok_and(Object::present_on_battlefield) {
        return Ok(None);
    }
    Ok(Some(Box::new(ActionDone {
        action: binding.action,
        by: before.object_before(performer)?,
    })))
}

pub(super) fn collect_zone_actions_and_land_plays(
    txn: &RulesTxn,
    before: &RulesTxn,
    members: &[Actual],
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    // CR 701.9a, 701.21a, 702.29d: the action and the move share
    // one member. Cycle and discard are two predicates on one witness.
    for member in members {
        match member.facet(FacetKind::ZoneAction) {
            Some(Facet::ZoneAction(ZoneAction::Sacrifice { player })) => {
                let (prior, _) = member.departure().ok_or("missing sacrifice prior")?;
                witnesses.push(TriggerEventWitness::Sacrificed {
                    player: *player,
                    object: Box::new(prior.clone()),
                    during: performing(txn, before, &member.cause)?,
                    controller_at_match: *player,
                });
            }
            Some(Facet::ZoneAction(ZoneAction::Discard { player, cycled })) => {
                witnesses.push(TriggerEventWitness::Discarded {
                    player: *player,
                    movement: member
                        .zone_change()
                        .ok_or("missing discard movement")?
                        .clone(),
                    controller_at_match: *player,
                    cycled: *cycled,
                    // CR 602.2b: the ability being paid for is on top.
                    x: match cycled {
                        true => txn.top()?.declaration.x.clone(),
                        false => None,
                    },
                    cause: match &member.cause {
                        BatchCause::Instruction { player, .. } => Some(*player),
                        _ => None,
                    },
                    card: None,
                    member: member.id.clone(),
                });
            }
            _ => {}
        }
        // CR 701.17a, 603.2c: a mill action that moved a card.
        if let Some(Facet::Mill { player, .. }) = member.facet(FacetKind::Mill) {
            let movements: Vec<_> = members
                .iter()
                .filter_map(|moved| moved.zone_change())
                .filter(|moved| moved.from == (Zone::Library { owner: *player }))
                .cloned()
                .collect();
            if !movements.is_empty() {
                witnesses.push(TriggerEventWitness::Milled {
                    player: *player,
                    movements,
                    controller_at_match: *player,
                    card: None,
                    member: member.id.clone(),
                });
            }
        }
    }
    // CR 116.2a, 305.4: the played land's own entry move is the play;
    // a land an effect puts onto the battlefield isn't played.
    for member in members {
        if let BatchCause::LandPlay { player, source, .. } = &member.cause
            && let Some(movement) = member.zone_change()
            && movement.previous.card == source.card
            && movement.previous.incarnation == source.incarnation
            && movement.destination == Zone::Battlefield
        {
            witnesses.push(TriggerEventWitness::LandPlayed {
                player: *player,
                movement: movement.clone(),
                controller_at_match: *player,
                land: None,
                member: member.id.clone(),
            });
        }
    }
    Ok(())
}

/// CR 701.3a, d, 603.10c: what this occurrence attached, and what it
/// unattached by moving the attachment or its host or by detaching it.
pub(super) fn collect_attachments(
    txn: &RulesTxn,
    before: &RulesTxn,
    occurrence: &OccurrenceResult,
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    let actual = &occurrence.actual;
    let watched = |game: &RulesTxn, off: bool| {
        observed(
            game,
            |event| matches!(event, EventPattern::AttachmentChanges { detached, .. } if *detached == off),
        )
    };
    let present = |game: &RulesTxn, id| game.current(id).is_ok_and(Object::present_on_battlefield);
    let mut ended: Vec<ObjectId> = vec![];
    if let Some(change) = &actual.attachment
        && change.previous != change.target
        && let Some(object) =
            (actual.object).or_else(|| actual.moves().next().map(|movement| movement.successor))
    {
        ended.extend(change.previous.map(|_| object));
        if let Some(AttachmentHost::Object(host)) = change.target
            && watched(txn, false)?
        {
            witnesses.push(TriggerEventWitness::AttachmentChanged {
                attachment: Box::new(txn.object_before(object)?),
                host: Box::new(txn.object_before(host)?),
                detached: false,
            });
        }
    }
    for left in actual.moves().filter(|left| left.from == Zone::Battlefield) {
        ended.push(left.previous);
        // The host's leaving frees each attachment that stays.
        let objects = &before.state.rules.objects;
        ended.extend(
            (objects.outside_libraries().iter())
                .filter_map(|card| objects.get(card))
                .filter(|object| {
                    object.attached_to == Some(AttachmentHost::Object(left.previous))
                        && present(txn, object.id)
                })
                .map(|object| object.id),
        );
    }
    let pairs: Vec<_> = (ended.into_iter())
        .filter_map(|id| {
            let attachment = before.current(id).ok()?;
            let host = attachment.attached_to.and_then(AttachmentHost::object)?;
            present(before, host).then_some((id, host))
        })
        .collect();
    if !pairs.is_empty() && watched(before, true)? {
        for (attachment, host) in pairs {
            witnesses.push(TriggerEventWitness::AttachmentChanged {
                attachment: Box::new(before.object_before(attachment)?),
                host: Box::new(before.object_before(host)?),
                detached: true,
            });
        }
    }
    Ok(())
}
