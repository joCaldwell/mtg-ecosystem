//! Damage, prevention, and life-gain trigger-branch invariants.
use super::{branch_frozen, branch_identity};
use crate::engine::triggers::{grouping, holds};
use crate::engine::{
    ActualDamage, CardKind, DamageKind, DamageRecipient, DamageTransactionId, ObjectBefore,
    ObjectId, PlayerId, Quantity, RulesTxn, Zone,
};
use crate::query::{PlayerView, player_in};
use mtg_contracts::kir::EventPattern;

pub(super) fn validate_damage_dealt(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    kind: DamageKind,
    transaction: DamageTransactionId,
    damage: &ActualDamage,
    match_source: Option<&ObjectBefore>,
    match_recipient: Option<&ObjectBefore>,
) -> Result<bool, String> {
    let controller = players.you;
    let fact = &damage.source;
    txn.validate_fact_identity(fact)?;
    if let Some(appearance) = match_source {
        txn.validate_fact_identity(appearance)?;
        if appearance.object != fact.object
            || appearance.zone != Zone::Battlefield
            || appearance.zone != fact.zone
            || appearance.owner != fact.owner
            || appearance.default_controller != fact.default_controller
            || appearance.controller.0 >= 4
            || appearance.default_controller.0 >= 4
            || appearance.marked_damage.is_negative()
        {
            return Err("snapshot damage match appearance invariant".into());
        }
    }
    if let Some(recipient) = match_recipient {
        txn.validate_fact_identity(recipient)?;
        if recipient.zone != Zone::Battlefield
            || damage.recipient
                != (DamageRecipient::Permanent {
                    object: recipient.object,
                })
        {
            return Err("snapshot damage recipient appearance invariant".into());
        }
    }
    Ok(transaction.0 < txn.state.rules.next_damage_transaction_id
        && (damage.id.0 as usize) < txn.damage_limit()
        && damage.amount > Quantity::zero()
        // CR 120.2, 510.1: combat damage comes from battlefield
        // creatures; noncombat damage may also come from a
        // resolving instant or sorcery on the stack. A permanent
        // spell deals no damage there (CR 608.3).
        && (fact.zone == Zone::Battlefield
            || (kind != DamageKind::Combat
                && fact.zone == Zone::Stack
                && (fact.characteristics.has_type(CardKind::Instant)
                    || fact.characteristics.has_type(CardKind::Sorcery))))
        // CR 510.1: only creatures deal combat damage.
        && (kind != DamageKind::Combat || fact.characteristics.has_type(CardKind::Creature))
        && (kind != DamageKind::Combat || fact.controller == damage.controller)
        && fact.controller.0 < 4
        && damage.controller.0 < 4
        && controller.0 < 4
        && fact.default_controller.0 < 4
        && txn
            .state
            .rules
            .cards
            .get(&fact.object.card)
            .is_some_and(|c| c.owner == fact.owner)
        && match damage.recipient {
            DamageRecipient::Player { player } => {
                txn.state.rules.original_seating.contains(&player)
            }
            DamageRecipient::Permanent { object } => {
                txn.state.rules.cards.contains_key(&object.card)
                    && txn
                        .state
                        .rules
                        .objects
                        .get(&object.card)
                        .is_none_or(|current| object.incarnation <= current.id.incarnation)
            }
        }
        && matches!(
            pattern,
            EventPattern::DealsDamage {
                permanent_recipient: Some(_),
                ..
            }
        ) == match_recipient.is_some()
        && grouping::damage_holds(
            pattern,
            kind,
            damage,
            (
                match_source.map(|f| branch_frozen(txn, f)),
                match_recipient.map(|f| branch_frozen(txn, f)),
            ),
            players,
            &branch_identity(source, fact.object),
        )
        && death_controller.is_none())
    // No live source/recipient or current combat requirement. CR
    // 113.7a/800.4 preserve a surviving controller's invocation.
    // Accepted-input replay proves actual member/kind/final amount
    // and the separately frozen match appearance, including coherent
    // rehashed lies that satisfy these guards.
}

// CR 119.9: replay proves the actual gain and its turn count.
pub(super) fn validate_life_gained(
    txn: &RulesTxn,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    amount: &Quantity,
    controller_at_match: PlayerId,
) -> bool {
    let controller = players.you;
    controller_at_match == controller
        && *amount > Quantity::zero()
        && txn.state.rules.original_seating.contains(&player)
        && matches!(pattern, EventPattern::GainsLife { player: expected, .. }
            if player_in(expected, Some(player), players))
        && death_controller.is_none()
}

// CR 615.13: an effect that prevents nothing raises no event.
pub(super) fn validate_damage_prevented(
    txn: &RulesTxn,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    amount: &Quantity,
    controller_at_match: PlayerId,
) -> bool {
    let controller = players.you;
    controller_at_match == controller
        && *amount > Quantity::zero()
        && txn.state.rules.original_seating.contains(&player)
        && matches!(pattern, EventPattern::DamagePrevented { recipient: Some(who), .. }
            if player_in(who, Some(player), players))
        && death_controller.is_none()
}

pub(super) fn validate_permanent_damaged(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    kind: DamageKind,
    facts: &ObjectBefore,
    controller_at_match: PlayerId,
    amount: &Quantity,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(facts)?;
    if *amount <= Quantity::zero() {
        return Err("snapshot damaged permanent amount invariant".into());
    }
    let matched = matches!(
        pattern,
        EventPattern::IsDealtDamage {
            object: pred,
            combat,
        } if (!*combat || kind == DamageKind::Combat)
            && holds(
                pred,
                Some(&branch_frozen(txn, facts)),
                players,
                facts.object,
                &branch_identity(source, facts.object),
            )
    );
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
