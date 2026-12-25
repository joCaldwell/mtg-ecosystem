//! Zone-change, entry, discard, mill, land-play, and sacrifice branch invariants.
use super::{Referents, branch_frozen, branch_identity};
use crate::engine::history_query;
use crate::engine::triggers::{TriggerEventWitness, cast_zone_holds, holds, identity_holds};
use crate::engine::{
    ActionDone, CardKind, EventId, MoveOutcome, ObjectBefore, ObjectId, PlayerId, Quantity, RulesTxn, Zone,
    tokens,
};
use crate::query::{PlayerView, player_in};
use mtg_contracts::kir::{Atom, EventPattern, Pred};

pub(super) fn valid_entry_subject(
    txn: &RulesTxn,
    entrant: &ObjectBefore,
    movement: Option<&MoveOutcome>,
) -> Result<bool, String> {
    txn.validate_fact_identity(entrant)?;
    let token = txn.state.rules.tokens.get(&entrant.object.card);
    let actual_entry = match movement {
        Some(m) => {
            token
                .is_none_or(|t| t.is_copy() && m.from == Zone::Stack && m.previous.incarnation == 0)
                && m.destination == Zone::Battlefield
                && match m.from {
                    Zone::Battlefield => false,
                    Zone::Stack | Zone::Exile => true,
                    Zone::Hand { owner }
                    | Zone::Library { owner }
                    | Zone::Command { owner }
                    | Zone::Graveyard { owner } => owner == entrant.owner,
                }
                && m.successor == entrant.object
                && m.previous.card == m.successor.card
                && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
        }
        None => {
            token.is_some_and(|t| t.form() == tokens::IdentityForm::Token)
                && entrant.object.incarnation == 0
                && entrant.default_controller == entrant.owner
        }
    };
    // The historical controller is a seat of this game, though that
    // player may since have left it (CR 800.4a).
    let seated = |p: PlayerId| txn.seating().has(p);
    Ok(actual_entry
        && seated(entrant.controller)
        && seated(entrant.default_controller)
        && entrant.marked_damage == Quantity::zero()
        && !entrant.deathtouch_damage
        && !entrant.attack_ready
        && txn
            .state
            .rules
            .cards
            .get(&entrant.object.card)
            .is_some_and(|c| c.owner == entrant.owner))
}

pub(super) fn validate_permanent_left_game(
    txn: &RulesTxn,
    source: Referents<'_>,
    pattern: &EventPattern,
    object: ObjectId,
    owner: PlayerId,
) -> bool {
    txn.state
        .rules
        .cards
        .get(&object.card)
        .is_some_and(|card| card.owner == owner)
        && !txn.is_live(owner)
        && matches!(pattern, EventPattern::LeavesBattlefield { object: pred, .. }
            if identity_holds(pred, object, &branch_identity(source, object)))
}

pub(super) fn validate_discarded(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    movement: &MoveOutcome,
    controller_at_match: PlayerId,
    (cycled, cause): (bool, Option<PlayerId>),
    card: Option<&ObjectBefore>,
) -> Result<bool, String> {
    let controller = players.you;
    if let Some(facts) = card {
        txn.validate_fact_identity(facts)?;
    }
    Ok(controller_at_match == controller
        && txn.seating().has(player)
        && movement.from == (Zone::Hand { owner: player })
        // CR 614.6, 701.9a: discarded wherever a replacement sent it.
        && matches!(pattern, EventPattern::Discards { player: expected, card: pred, cycled: cycle, cause: causing }
        if player_in(expected, Some(player), players)
            && (!*cycle || cycled)
            && causing.as_ref().is_none_or(|who| player_in(who, cause, players))
            // Accepted-input replay proves the cost that
            // discarded it and the frozen card facts.
            && match card {
                Some(facts) => pred.reads_characteristics()
                    && facts.object == movement.successor
                    && facts.owner == player
                    && holds(pred, Some(&branch_frozen(txn, facts)), players,
                        facts.object, &branch_identity(source, facts.object)),
                None => !pred.reads_characteristics()
                    && identity_holds(pred, movement.successor,
                        &branch_identity(source, movement.successor)),
            })
        && death_controller.is_none())
}

// CR 701.17a: the player's own library cards, one matching when the
// pattern reads characteristics (CR 701.17c).
pub(super) fn validate_milled(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    movements: &[MoveOutcome],
    controller_at_match: PlayerId,
    card: Option<&ObjectBefore>,
) -> Result<bool, String> {
    let controller = players.you;
    if let Some(facts) = card {
        txn.validate_fact_identity(facts)?;
    }
    Ok(controller_at_match == controller
        && txn.seating().has(player)
        && !movements.is_empty()
        && movements
            .iter()
            .all(|moved| moved.from == (Zone::Library { owner: player }))
        && matches!(pattern, EventPattern::Mills { player: expected, card: pred }
        if player_in(expected, Some(player), players)
            && match card {
                Some(facts) => pred.reads_characteristics()
                    && facts.owner == player
                    && movements.iter().any(|moved| moved.successor == facts.object)
                    && holds(pred, Some(&branch_frozen(txn, facts)), players,
                        facts.object, &branch_identity(source, facts.object)),
                None => !pred.reads_characteristics(),
            })
        && death_controller.is_none())
}

// CR 116.2a, 305.4: the owner played a nontoken card from a zone
// other than the battlefield onto it.
pub(super) fn validate_land_played(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    movement: &MoveOutcome,
    controller_at_match: PlayerId,
    land: Option<&ObjectBefore>,
) -> Result<bool, String> {
    let controller = players.you;
    let entered = match land {
        Some(facts) => txn.valid_entry_subject(facts, Some(movement))?,
        None => {
            movement.previous.card == movement.successor.card
                && movement.previous.incarnation.checked_add(1)
                    == Some(movement.successor.incarnation)
        }
    };
    Ok(entered
        && controller_at_match == controller
        && txn.seating().has(player)
        && !txn.state.rules.tokens.contains_key(&movement.previous.card)
        && txn
            .state
            .rules
            .cards
            .get(&movement.previous.card)
            .is_some_and(|card| card.owner == player)
        && movement.from != Zone::Battlefield
        && movement.destination == Zone::Battlefield
        && matches!(pattern, EventPattern::LandPlayed { player: expected, land: pred, from, not_from }
        if player_in(expected, Some(player), players)
            && cast_zone_holds(*from, *not_from, movement.from, controller)
            && match land {
                Some(facts) => pred.reads_characteristics()
                    && facts.owner == player
                    && holds(pred, Some(&branch_frozen(txn, facts)), players,
                        facts.object, &branch_identity(source, facts.object)),
                None => !pred.reads_characteristics()
                    && identity_holds(pred, movement.successor,
                        &branch_identity(source, movement.successor)),
            })
        && death_controller.is_none())
}

pub(super) fn validate_sacrificed(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    object: &ObjectBefore,
    during: Option<&ActionDone>,
    controller_at_match: PlayerId,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(object)?;
    if let Some(done) = during {
        txn.validate_fact_identity(&done.by)?;
    }
    Ok(controller_at_match == controller
        && object.zone == Zone::Battlefield
        && object.controller == player
        && txn.seating().has(player)
        && txn
            .state
            .rules
            .cards
            .get(&object.object.card)
            .is_some_and(|c| c.owner == object.owner)
        && matches!(pattern, EventPattern::Sacrifices { player: expected, object: pred, during: named }
            if named.as_ref().is_none_or(|named| during.is_some_and(|done| done.action == named.action
                && done.by.zone == Zone::Battlefield
                && holds(&named.by, Some(&branch_frozen(txn, &done.by)), players, done.by.object,
                    &branch_identity(source, done.by.object))))
                && player_in(expected, Some(player), players)
                && holds(pred, Some(&branch_frozen(txn, object)), players, object.object,
                    &branch_identity(source, object.object)))
        && death_controller.is_none())
}

pub(super) fn validate_token_entered(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    binds_object: bool,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    object: ObjectId,
) -> bool {
    let controller = players.you;
    txn.state
        .rules
        .tokens
        .get(&object.card)
        .is_some_and(|t| t.form() == tokens::IdentityForm::Token)
        && object.incarnation == 0
        && matches!(pattern, EventPattern::Enters { object: pred, from, created }
            if witness.entry_from_holds(*from, *created, controller)
                && !pred.reads_characteristics() && !binds_object
                && identity_holds(pred, object, &branch_identity(source, object)))
        && death_controller.is_none()
}

pub(super) fn validate_entered(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    binds_object: bool,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    entrant: &ObjectBefore,
    movement: Option<&MoveOutcome>,
) -> Result<bool, String> {
    let controller = players.you;
    Ok(death_controller.is_none()
        && txn.valid_entry_subject(entrant, movement)?
        && entrant.zone == Zone::Battlefield
        && matches!(pattern, EventPattern::Enters { object: pred, from, created }
            if witness.entry_from_holds(*from, *created, controller)
                && (pred.reads_characteristics() || binds_object)
                && source.controlled(entrant, controller)
                && holds(pred, Some(&branch_frozen(txn, entrant)), players, entrant.object,
                    &branch_identity(source, entrant.object))))
}

pub(super) fn validate_zone_change(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    binds_object: bool,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    member: &EventId,
    m: &MoveOutcome,
    card: Option<&ObjectBefore>,
    part: Option<ObjectId>,
) -> Result<bool, String> {
    let controller = players.you;
    // CR 603.2, 603.10a: a creature pattern reads the event object's type
    // as it last existed on the battlefield, which this event's history row
    // keeps (a transformed or face-down creature included, CR 708.2a).
    let creature_card = |pred: &Pred, member: &EventId, object: ObjectId| {
        !pred.0.contains(&Atom::Type {
            kind: CardKind::Creature,
        }) || txn
            .state
            .rules
            .history
            .departed_appearance(member)
            .is_some_and(|last| {
                last.object == Some(object) && last.characteristics.has_type(CardKind::Creature)
            })
    };
    if let Some(facts) = card {
        txn.validate_fact_identity(facts)?;
    }
    let arrival = witness.arrival();
    if part.is_some() && arrival.is_none() {
        return Err("snapshot trigger names no part of its move".into());
    }
    let subject = if witness.enters() {
        m.successor
    } else {
        m.previous
    };
    Ok(txn.state.rules.cards.contains_key(&m.previous.card)
        && m.successor.card == m.previous.card
        && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
        && (match pattern {
            EventPattern::Dies { object: pred } => {
                witness.dies()
                    && txn
                        .state
                        .rules
                        .cards
                        .get(&subject.card)
                        .is_some_and(|card| {
                            m.destination == (Zone::Graveyard { owner: card.owner })
                        })
                    && identity_holds(pred, subject, &branch_identity(source, subject))
                    && creature_card(pred, member, subject)
            }
            // CR 603.6c: replay proves the departed facts.
            EventPattern::LeavesBattlefield {
                object: pred,
                without_dying,
                to,
            } => {
                witness.leaves_to(*to, controller)
                    && !(*without_dying && witness.dies())
                    && identity_holds(pred, subject, &branch_identity(source, subject))
            }
            // CR 603.10a, 400.7e: replay proves the move; the
            // card's facts are retained when the pattern read them.
            EventPattern::Moves {
                object: pred,
                from,
                not_from,
                to,
            } => {
                let Some(arrival) = &arrival else {
                    return Err("snapshot trigger names no moved card".into());
                };
                let moved = if pattern.looks_back() {
                    arrival.previous
                } else {
                    arrival.successor
                };
                (witness.involves_graveyard() || witness.reaches_exile())
                    && cast_zone_holds(*from, *not_from, m.from, controller)
                    && to.is_none_or(|to| {
                        let reached = Some(arrival.destination);
                        history_query::zone_matches(to, reached, controller)
                    })
                    && match card {
                        Some(facts) => {
                            pred.reads_characteristics()
                                && facts.object == moved
                                && holds(
                                    pred,
                                    Some(&branch_frozen(txn, facts)),
                                    players,
                                    moved,
                                    &branch_identity(source, moved),
                                )
                        }
                        None => {
                            !pred.reads_characteristics()
                                && identity_holds(pred, moved, &branch_identity(source, moved))
                        }
                    }
            }
            // An entry whose pattern read characteristics
            // retains them as `Entered`.
            EventPattern::Enters {
                object: pred,
                from,
                created,
            } => {
                witness.enters()
                    && witness.entry_from_holds(*from, *created, controller)
                    && !pred.reads_characteristics()
                    && !binds_object
                    && identity_holds(pred, subject, &branch_identity(source, subject))
            }
            _ => false,
        }))
}
