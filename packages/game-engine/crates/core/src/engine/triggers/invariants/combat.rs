//! Combat declaration, attack, and blocking trigger-branch invariants.
use super::{Referents, branch_frozen, branch_identity};
use crate::engine::triggers::{
    AttackDestination, DeclaredAttacker, TriggerEventWitness, attack_declaration_holds,
    combatant_holds, holds,
};
use crate::engine::{CardKind, ObjectBefore, PlayerId, RulesTxn, Zone};
use crate::query::PlayerView;
use mtg_contracts::kir::{self, EventPattern};
use std::collections::BTreeSet;

/// CR 508.1b, 508.5: the frozen plane's controller and a directly
/// attacked player are both seats. Neither needs a present-day object or
/// player. Replay proves exactly which destination the input chose.
fn valid_attack_destination(
    txn: &RulesTxn,
    defender: AttackDestination,
    attacker: &ObjectBefore,
) -> bool {
    let player = defender.defending_player();
    player != attacker.controller
        && txn.state.rules.original_seating.contains(&player)
        && match defender {
            AttackDestination::Player { .. } => true,
            AttackDestination::Planeswalker { object, .. } => {
                object.card != attacker.object.card
                    && txn.state.rules.cards.contains_key(&object.card)
                    && txn
                        .state
                        .rules
                        .objects
                        .get(&object.card)
                        .is_none_or(|current| object.incarnation <= current.id.incarnation)
            }
        }
}

pub(super) fn validate_attack_declared(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    player: PlayerId,
    attackers: &[DeclaredAttacker],
    per_defender: bool,
) -> Result<bool, String> {
    let mut distinct = BTreeSet::new();
    let group = attackers.first().map(|row| row.defender);
    for DeclaredAttacker { attacker, defender } in attackers {
        txn.validate_fact_identity(attacker)?;
        // CR 508.1k: only the declaring player's actual creatures
        // are members. A per-destination group has one exact destination.
        if attacker.zone != Zone::Battlefield
            || attacker.controller != player
            || !attacker.characteristics.has_type(CardKind::Creature)
            || !distinct.insert(attacker.object)
            || (per_defender && Some(*defender) != group)
            || !valid_attack_destination(txn, *defender, attacker)
        {
            return Err("snapshot attack declaration member invariant".into());
        }
    }
    Ok(!attackers.is_empty()
        && txn.state.rules.original_seating.contains(&player)
        && death_controller.is_none()
        && attack_declaration_holds(pattern, witness, players, |attacker, pred| {
            holds(
                pred,
                Some(&branch_frozen(txn, attacker)),
                players,
                attacker.object,
                &branch_identity(source, attacker.object),
            )
        }))
}

pub(super) fn validate_creature_attacked(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    attacker: &ObjectBefore,
    defender: AttackDestination,
) -> Result<bool, String> {
    let controller = players.you;
    // CR 603.3a: the controller of the attacking source at the
    // event controls its own attack trigger.
    if !source.controlled(attacker, controller) {
        return Err("snapshot invalid self-attack trigger controller".into());
    }
    txn.validate_fact_identity(attacker)?;
    // CR 508.1a, k: payment can change the original attack
    // eligibility and tap state. Replay proves the legal choice
    // and its actual destination, including a departed planeswalker.
    Ok(attacker.zone == Zone::Battlefield
        && txn
            .state
            .rules
            .original_seating
            .contains(&attacker.controller)
        && txn
            .state
            .rules
            .original_seating
            .contains(&attacker.default_controller)
        && txn
            .state
            .rules
            .cards
            .get(&attacker.object.card)
            .is_some_and(|c| c.owner == attacker.owner)
        && attacker.characteristics.has_type(CardKind::Creature)
        && valid_attack_destination(txn, defender, attacker)
        && combatant_matched(txn, source, players, pattern, witness)
        && death_controller.is_none())
}

pub(super) fn validate_attacker_unblocked(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    pattern: &EventPattern,
    attacker: &ObjectBefore,
    defender: PlayerId,
    controller_at_match: PlayerId,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(attacker)?;
    // CR 509.1h: an attacking creature with no blockers becomes unblocked.
    Ok(controller_at_match == controller
        && attacker.zone == Zone::Battlefield
        && attacker.characteristics.has_type(CardKind::Creature)
        && txn.state.rules.original_seating.contains(&defender)
        && txn
            .state
            .rules
            .original_seating
            .contains(&attacker.controller)
        && txn
            .state
            .rules
            .original_seating
            .contains(&attacker.default_controller)
        && defender != attacker.controller
        && source.controlled(attacker, controller)
        && txn
            .state
            .rules
            .cards
            .get(&attacker.object.card)
            .is_some_and(|card| card.owner == attacker.owner)
        && matches!(pattern, EventPattern::AttacksUnblocked { attacker: pred }
            if holds(pred, Some(&branch_frozen(txn, attacker)), players, attacker.object, &branch_identity(source, attacker.object))))
}

pub(super) fn validate_blocking_pair(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    blocker: &ObjectBefore,
    attacker: &ObjectBefore,
    controller_at_match: PlayerId,
    blocker_side: bool,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(blocker)?;
    txn.validate_fact_identity(attacker)?;
    let (source_facts, other_facts, pred, other) = match pattern {
        EventPattern::BlockingPair {
            subject: kir::BlockingSubject::Blocker,
            blocker: pred,
            attacker: other,
        } if blocker_side => (blocker, attacker, pred, other),
        EventPattern::BlockingPair {
            subject: kir::BlockingSubject::Attacker,
            attacker: pred,
            blocker: other,
        } if !blocker_side => (attacker, blocker, pred, other),
        _ => return Err("snapshot blocking pair witness mismatch".into()),
    };
    // CR 509.1g-h: a blocker and the attacker it blocks are creatures.
    let seated = |facts: &ObjectBefore| {
        facts.zone == Zone::Battlefield
            && facts.characteristics.has_type(CardKind::Creature)
            && txn.state.rules.original_seating.contains(&facts.controller)
            && txn
                .state
                .rules
                .original_seating
                .contains(&facts.default_controller)
            && txn
                .state
                .rules
                .cards
                .get(&facts.object.card)
                .is_some_and(|card| card.owner == facts.owner)
    };
    // Accepted-input replay proves the declaration itself.
    Ok(controller_at_match == controller
        && seated(blocker)
        && seated(attacker)
        && blocker.object != attacker.object
        && blocker.controller != attacker.controller
        && holds(
            pred,
            Some(&branch_frozen(txn, source_facts)),
            players,
            source_facts.object,
            &branch_identity(source, source_facts.object),
        )
        && holds(
            other,
            Some(&branch_frozen(txn, other_facts)),
            players,
            other_facts.object,
            &branch_identity(source, other_facts.object),
        )
        && death_controller.is_none())
}

fn combatant_matched(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
) -> bool {
    combatant_holds(pattern, witness, players, |facts, pred| {
        holds(
            pred,
            Some(&branch_frozen(txn, facts)),
            players,
            facts.object,
            &branch_identity(source, facts.object),
        )
    })
}

/// CR 509.3a, 509.3c, 509.3e: a creature that blocked or became blocked,
/// and the creatures on the other side that the text asks about.
pub(super) fn validate_blocked(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    facts: &ObjectBefore,
    others: &[ObjectBefore],
    controller_at_match: PlayerId,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(facts)?;
    for other in others {
        txn.validate_fact_identity(other)?;
    }
    Ok(facts.characteristics.has_type(CardKind::Creature)
        && (others.iter()).all(|other| other.characteristics.has_type(CardKind::Creature))
        && combatant_matched(txn, source, players, pattern, witness)
        && controller_at_match == controller
        && facts.zone == Zone::Battlefield
        && txn.state.rules.original_seating.contains(&facts.controller)
        && txn
            .state
            .rules
            .cards
            .get(&facts.object.card)
            .is_some_and(|c| c.owner == facts.owner)
        && death_controller.is_none())
}

/// CR 506.2, 702.130a: the player a blocked creature was attacking.
pub(super) fn validate_blocked_defender(
    txn: &RulesTxn,
    attacker: &ObjectBefore,
    defender: PlayerId,
) -> Result<(), String> {
    if !txn.state.rules.original_seating.contains(&defender) || defender == attacker.controller {
        return Err("snapshot blocked attacker defender invariant".into());
    }
    Ok(())
}
