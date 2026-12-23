//! Combat declaration, attack, and blocking trigger-branch invariants.
use super::{branch_frozen, branch_identity};
use crate::engine::triggers::{
    AttackDestination, DeclaredAttacker, TriggerEventWitness, attack_declaration_holds,
    attack_defender_holds, holds,
};
use crate::engine::{CardKind, ObjectBefore, ObjectId, PlayerId, RulesTxn, Zone};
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
    source: Option<ObjectId>,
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
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    attacker: &ObjectBefore,
    defender: AttackDestination,
    alone: bool,
    outpowered: bool,
) -> Result<bool, String> {
    let controller = players.you;
    // CR 603.3a: the controller of the attacking source at the
    // event controls its own attack trigger.
    if Some(attacker.object) == source && attacker.controller != controller {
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
        && match pattern {
            EventPattern::Attacks {
                attacker: pred,
                defender: test,
            } => {
                attack_defender_holds(test.as_ref(), defender, players)
                    && holds(
                        pred,
                        Some(&branch_frozen(txn, attacker)),
                        players,
                        attacker.object,
                        &branch_identity(source, attacker.object),
                    )
            }
            EventPattern::AttacksAlone { attacker: pred }
            | EventPattern::AttacksWithGreaterPower { attacker: pred } => {
                (if matches!(pattern, EventPattern::AttacksAlone { .. }) {
                    alone
                } else {
                    outpowered
                }) && holds(
                    pred,
                    Some(&branch_frozen(txn, attacker)),
                    players,
                    attacker.object,
                    &branch_identity(source, attacker.object),
                )
            }
            _ => false,
        }
        && death_controller.is_none())
}

pub(super) fn validate_attacker_unblocked(
    txn: &RulesTxn,
    source: Option<ObjectId>,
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
        && (Some(attacker.object) != source || attacker.controller == controller)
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
    source: Option<ObjectId>,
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

pub(super) fn validate_blocked(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    facts: &ObjectBefore,
    controller_at_match: PlayerId,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(facts)?;
    let matched = matches!(pattern, EventPattern::Blocks { blocker: pred }
        // CR 509.3a, 509.3c: block triggers name creatures.
        if facts.characteristics.has_type(CardKind::Creature)
            && holds(pred, Some(&branch_frozen(txn, facts)), players, facts.object, &branch_identity(source, facts.object)));
    Ok(matched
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

pub(super) fn validate_became_blocked(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    facts: &ObjectBefore,
    controller_at_match: PlayerId,
    defender: PlayerId,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(facts)?;
    if !txn.state.rules.original_seating.contains(&defender) || defender == facts.controller {
        return Err("snapshot blocked attacker defender invariant".into());
    }
    let matched = matches!(pattern, EventPattern::BecomesBlocked { attacker: pred }
        // CR 509.3a, 509.3c: block triggers name creatures.
        if facts.characteristics.has_type(CardKind::Creature)
            && holds(pred, Some(&branch_frozen(txn, facts)), players, facts.object, &branch_identity(source, facts.object)));
    Ok(matched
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
