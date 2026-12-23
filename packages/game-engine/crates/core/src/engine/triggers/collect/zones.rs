//! Zone-change, entry, Room-unlock, sacrifice, discard, mill, and land-play witness collection.
use crate::engine::triggers::TriggerEventWitness;
use crate::engine::{Actual, BatchCause, Facet, FacetKind, RulesTxn, Zone, ZoneAction};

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
        witnesses.extend(parts.into_iter().filter(|w| w.involves_graveyard()));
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

pub(super) fn collect_zone_actions_and_land_plays(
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
