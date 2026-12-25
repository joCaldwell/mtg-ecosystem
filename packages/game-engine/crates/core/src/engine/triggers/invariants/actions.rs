//! Spell, ability, counter, mana, tap, status, turn, and keyword-action trigger-branch invariants.
use super::{Referents, branch_frozen, branch_identity};
use crate::engine::history_query;
use crate::engine::triggers::{
    ActivationOccurrence, CastOccurrence, CopyOccurrence, CreatureTypeSet, TriggerEventWitness,
    cast_spell_holds, copy_spell_holds, counter_pattern_holds, holds, produced_type_holds,
    spent_on, step_pattern_holds, tap_payment_holds, type_comparison_sets,
};
use crate::engine::{
    CardKind, CounterChange, CounterHolder, EventId, ManaProductionFacts, Mark, ObjectBefore,
    ObjectId, PlayerId, Quantity, RulesTxn, TriggeredAbility, TurnState, Zone, chosen_cost,
    spell_copy, tokens,
};
use crate::query::{PlayerView, player_in};
use mtg_contracts::kir::{self, EventPattern};
use mtg_view::Candidate;

/// CR 602.2: a completed activation by its player, from the zone its
/// history row records.
fn valid_activation_facts(
    txn: &RulesTxn,
    activation: &ActivationOccurrence,
) -> Result<bool, String> {
    txn.validate_fact_identity(&activation.source)?;
    let rules = &txn.state.rules;
    Ok(activation.stack_id.0 < rules.next_stack_id
        && rules.history.records.iter().any(|record| {
            record.id == history_query::HistoryId::Activation(activation.stack_id)
                && record.player == activation.player
                && matches!(record.fact, history_query::HistoryFact::Activated { from, .. } if from == activation.from)
        }))
}

/// CR 707.10: the copy was a spell copy on the stack under its copier,
/// made by this copy event; while it is still there, X is its copied X.
fn valid_copy_facts(txn: &RulesTxn, copy: &CopyOccurrence) -> Result<bool, String> {
    txn.validate_fact_identity(&copy.spell)?;
    let rules = &txn.state.rules;
    Ok(copy.stack_id.0 < rules.next_stack_id
        && txn.seating().has(copy.copier)
        && copy.spell.controller == copy.copier
        && copy.spell.zone == Zone::Stack
        && rules
            .tokens
            .get(&copy.spell.object.card)
            .is_some_and(|token| {
                matches!(token.spec, tokens::TokenTemplate::SpellCopy { stack_id, .. }
                if stack_id == copy.stack_id)
            })
        && rules
            .stack
            .iter()
            .chain(rules.detached.values())
            .find(|entry| entry.id == copy.stack_id)
            .is_none_or(|entry| entry.declaration.x == copy.x && entry.payment.paid.is_none()))
}

pub(super) fn valid_cast_facts(txn: &RulesTxn, cast: &CastOccurrence) -> Result<bool, String> {
    txn.validate_fact_identity(&cast.spell)?;
    Ok(txn
        .state
        .rules
        .history
        .cast(cast.stack_id)
        .is_some_and(|row| {
            *row.spell == history_query::HistoryAppearance::from(&cast.spell)
                && row.from == cast.cast_from
        })
        && cast.stack_id.0 < txn.state.rules.next_stack_id
        && txn.seating().has(cast.caster)
        && cast.spell.controller == cast.caster
        && txn.seating().has(cast.spell.default_controller)
        && cast.spell.zone == Zone::Stack
        // CR 707.12: a copy of a card is cast as a card is.
        && txn
            .state
            .rules
            .tokens
            .get(&cast.spell.object.card)
            .is_none_or(|t| {
                matches!(
                    t.form(),
                    tokens::IdentityForm::CardCopy | tokens::IdentityForm::PrepareCopy
                )
            })
        && !cast.spell.characteristics.has_type(CardKind::Land)
        && txn
            .state
            .rules
            .cards
            .get(&cast.spell.object.card)
            .is_some_and(|c| c.owner == cast.spell.owner)
        && (matches!(cast.cast_from, Zone::Hand { owner } | Zone::Command { owner } | Zone::Graveyard { owner } | Zone::Library { owner } if owner == cast.spell.owner)
            || cast.cast_from == Zone::Exile)
        && (!cast.priority_paid_exile || cast.cast_from == Zone::Exile)
        && cast.x.as_ref().is_none_or(|x| !x.is_negative())
        && cast
            .targets
            .iter()
            .all(|target| match target {
                Candidate::Object { object } => txn.state.rules.cards.contains_key(&object.card),
                _ => true,
            }))
}

pub(super) fn validate_counter_changed(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    pattern: &EventPattern,
    member: &EventId,
    change: &CounterChange,
    holder: &ObjectBefore,
    ordinal: Option<u32>,
) -> Result<bool, String> {
    txn.validate_fact_identity(holder)?;
    Ok(matches!(holder.zone, Zone::Battlefield | Zone::Exile)
        && ordinal.is_some() == pattern.matches_each_counter_placed()
        && matches!(change.holder, CounterHolder::Object { object, controller }
            if object == holder.object && txn.seating().has(controller)
                && (holder.zone != Zone::Exile || (controller == holder.owner && holder.controller == holder.owner && change.counter.admitted()))
                && (change.current > change.previous || controller == holder.controller))
        && !change.previous.is_negative()
        && !change.current.is_negative()
        && (change.current > change.previous) != change.placed_by.is_empty()
        && change.placed_by.is_sorted_by(|left, right| left < right)
        && change.placed_by.iter().all(|player| txn.seating().has(*player))
        // A counter stack's timestamp is an object timestamp,
        // issued by the timestamp clock, not a batch ID.
        && change
            .timestamp
            .is_none_or(|timestamp| txn.state.rules.timestamps.contains(timestamp))
        && change.with_entry.as_ref().is_none_or(|entry| {
            change.previous == Quantity::zero()
                && entry.occurrence == member.occurrence
                && entry.member < member.member
        })
        && counter_pattern_holds(
            pattern,
            change,
            &branch_frozen(txn, holder),
            players,
            &branch_identity(source, holder.object),
        ))
}

pub(super) fn validate_ability_activated(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    activation: &ActivationOccurrence,
) -> Result<bool, String> {
    let controller = players.you;
    Ok(valid_activation_facts(txn, activation)?
        && matches!(pattern, EventPattern::Activates { player, source: pred, from, sort }
            if player_in(player, Some(activation.player), players)
                && activation.is(*sort)
                && from.is_none_or(|from| history_query::zone_matches(from, Some(activation.from), controller))
                && holds(pred, Some(&branch_frozen(txn, &activation.source)), players, activation.source.object, &branch_identity(source, activation.source.object)))
        && death_controller.is_none())
}

pub(super) fn validate_card_drawn(
    txn: &RulesTxn,
    players: PlayerView,
    pattern: &EventPattern,
    player: PlayerId,
    controller_at_match: PlayerId,
) -> bool {
    let controller = players.you;
    controller_at_match == controller
        && txn.seating().has(player)
        && matches!(pattern, EventPattern::Draws { player: expected, .. }
            if player_in(expected, Some(player), players))
}

pub(super) fn validate_static_applied(
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    object: ObjectId,
    ability: u32,
    controller_at_match: PlayerId,
) -> bool {
    let controller = players.you;
    controller_at_match == controller
        && source.this == Some(object)
        && matches!(pattern, EventPattern::LinkedStaticApplied { ability: linked } if *linked == ability)
        && death_controller.is_none()
}

pub(super) fn validate_coin_flip(
    txn: &RulesTxn,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    won: bool,
    controller_at_match: PlayerId,
) -> bool {
    let controller = players.you;
    controller_at_match == controller
        && txn.seating().has(player)
        && matches!(pattern, EventPattern::CoinFlip { player: expected, won: printed }
            if *printed == won && player_in(expected, Some(player), players))
        && death_controller.is_none()
}

pub(super) fn validate_keyword_action(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    player: PlayerId,
    action: kir::KeywordAction,
    looked: Option<u32>,
    participant: Option<&ObjectBefore>,
    controller_at_match: PlayerId,
) -> Result<bool, String> {
    let controller = players.you;
    if let Some(facts) = participant {
        txn.validate_fact_identity(facts)?;
    }
    Ok(controller_at_match == controller
        && looked.is_some() == (action == kir::KeywordAction::Scry)
        && txn.seating().has(player)
        && matches!(pattern, EventPattern::KeywordAction { subject, action: printed }
        if *printed == action && match (subject, participant) {
            (kir::ActionSubject::Player(expected), None) => player_in(expected, Some(player), players),
            (kir::ActionSubject::Object(pred), Some(object)) => object.zone == Zone::Battlefield
                && holds(pred, Some(&branch_frozen(txn, object)), players, object.object, &branch_identity(source, object.object)),
            _ => false,
        })
        && death_controller.is_none())
}

pub(super) fn validate_attachment_changed(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    pattern: &EventPattern,
    (what, whom, was): (&ObjectBefore, &ObjectBefore, bool),
) -> Result<bool, String> {
    let EventPattern::AttachmentChanges {
        attachment,
        host,
        detached,
    } = pattern
    else {
        return Ok(false);
    };
    for facts in [what, whom] {
        txn.validate_fact_identity(facts)?;
    }
    let matched = |pred, facts: &ObjectBefore| {
        let identity = branch_identity(source, facts.object);
        facts.zone == Zone::Battlefield
            && holds(
                pred,
                Some(&branch_frozen(txn, facts)),
                players,
                facts.object,
                &identity,
            )
    };
    Ok(*detached == was
        && what.object != whom.object
        && matched(attachment, what)
        && matched(host, whom))
}

pub(super) fn validate_spell_cast(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    definition: &TriggeredAbility,
    pattern: &EventPattern,
    cast: &CastOccurrence,
) -> Result<bool, String> {
    let controller = players.you;
    for facts in &cast.target_facts {
        txn.validate_fact_identity(facts)?;
    }
    // The recorded facts are the announced targets still on the
    // battlefield as the spell became cast, in order (CR 115.9b),
    // and only for an observer that read them.
    let reads_targets =
        matches!(pattern, EventPattern::Cast { spell, .. } if spell.reads_targets());
    let mut announced = cast.targets.iter();
    Ok(txn.valid_cast_facts(cast)?
        && txn.validate_frozen_announcement(cast, spell_copy::freezes_announcement(definition))?
        && (reads_targets || cast.target_facts.is_empty())
        && cast.target_facts.iter().all(|f| {
            f.zone == Zone::Battlefield
                && announced.any(|t| *t == Candidate::Object { object: f.object })
        })
        && cast.comparison_types.iter().all(CreatureTypeSet::valid)
        && match pattern {
            // CR 106.6, 603.7e: the unit's own caster controls the
            // trigger; replay proves the unit was spent.
            EventPattern::ManaSpent { spell } => {
                controller == cast.caster
                    && cast.comparison_types.len() == type_comparison_sets(spell).count()
                    && spent_on(txn, spell, cast, controller)
            }
            EventPattern::Expends { player, amount } => {
                cast.comparison_types.is_empty()
                    && player_in(player, Some(cast.caster), players)
                    && txn.state.rules.history.expended(cast.stack_id, *amount)
            }
            _ => {
                cast.comparison_types.is_empty()
                    && matches!(pattern, EventPattern::Cast { .. })
                    && cast_spell_holds(
                        txn,
                        pattern,
                        cast,
                        players,
                        true,
                        &branch_identity(source, cast.spell.object),
                    )
            }
        }
        && death_controller.is_none())
}

pub(super) fn validate_spell_copied(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    copy: &CopyOccurrence,
) -> Result<bool, String> {
    Ok(valid_copy_facts(txn, copy)?
        && matches!(pattern, EventPattern::Copy { copier, spell }
            if player_in(copier, Some(copy.copier), players)
                && copy_spell_holds(txn, spell, copy, players, true, &branch_identity(source, copy.spell.object)))
        && death_controller.is_none())
}

pub(super) fn validate_step_began(
    txn: &RulesTxn,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
    turn: &TurnState,
    owner: PlayerId,
    active: Option<PlayerId>,
) -> bool {
    turn.number > 0
        && turn.number <= txn.state.rules.turn.number
        && txn.seating().has(owner)
        && active.is_none_or(|p| p == owner)
        && step_pattern_holds(pattern, witness, players)
        && death_controller.is_none()
}

pub(super) fn validate_day_night_changed(
    txn: &RulesTxn,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    to: kir::DayNight,
) -> bool {
    txn.state.rules.day_night.is_some()
        && matches!(pattern, EventPattern::DayNightChanged { to: named } if *named == to)
        && death_controller.is_none()
}

pub(super) fn validate_mana_produced(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    pattern: &EventPattern,
    member: &EventId,
    recipient: PlayerId,
    production: &ManaProductionFacts,
) -> Result<bool, String> {
    let Some(facts) = production.producer.as_deref() else {
        return Err("missing mana producer facts".into());
    };
    txn.validate_fact_identity(facts)?;
    Ok(facts.zone == Zone::Battlefield
        && (facts.tapped || !production.tapped())
        && facts.object == production.source
        && member.member == 0
        && member.occurrence.batch < txn.state.rules.next_batch_id
        && production.activation.as_ref().is_some_and(|evidence| {
            evidence.activator == recipient
                && evidence.source == facts.object
                && evidence.tap.as_ref().is_none_or(|tap| tap < member)
                && matches!(pattern, EventPattern::BecomesTapped {
                    object: pred, activator: Some(who), untapped: false, payment: None,
                    produced, any_ability,
                } if (*any_ability || production.tapped())
                    && player_in(who, Some(evidence.activator), players)
                    && produced_type_holds(*produced, production)
                    && holds(pred, Some(&branch_frozen(txn, facts)), players, facts.object,
                        &branch_identity(source, facts.object)))
        })
        && !production.units.is_empty())
}

pub(super) fn validate_tapped(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    object: &ObjectBefore,
    untapped: bool,
    payment: Option<&chosen_cost::contribution::TapWitness>,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(object)?;
    Ok(object.zone == Zone::Battlefield
        && object.tapped != untapped
        && source.controlled(object, controller)
        && txn.seating().has(object.controller)
        && matches!(pattern, EventPattern::BecomesTapped {
            object: pred, activator: None, untapped: expected, payment: required, produced: None, any_ability: false,
        } if *expected == untapped && tap_payment_holds(required.as_ref(), payment, |filter, facts| {
                holds(filter, Some(&branch_frozen(txn, facts)), players, facts.object, &branch_identity(source, facts.object))
            })
            && holds(pred, Some(&branch_frozen(txn, object)), players, object.object,
                &branch_identity(source, object.object)))
        && death_controller.is_none())
}

pub(super) fn validate_became_status(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    pattern: &EventPattern,
    status: kir::ObjectStatus,
    object: &ObjectBefore,
) -> Result<bool, String> {
    let controller = players.you;
    txn.validate_fact_identity(object)?;
    Ok(object.zone == Zone::Battlefield
        && source.controlled(object, controller)
        && (source.taken.is_some()
            || source.this == Some(object.object)
            || status.watched_by_others())
        && (status != kir::ObjectStatus::FaceUp || object.face_down.is_none())
        && txn.seating().has(object.controller)
        && matches!(pattern, EventPattern::BecomesStatus { object: pred, status: expected }
            if *expected == status
                && holds(pred, Some(&branch_frozen(txn, object)), players, object.object,
                    &branch_identity(source, object.object)))
        && death_controller.is_none())
}

pub(super) fn validate_mark_gained(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    pattern: &EventPattern,
    (object, player): (Option<&ObjectBefore>, Option<PlayerId>),
    (mark, by): (&Mark, PlayerId),
) -> Result<bool, String> {
    let EventPattern::MarkGained {
        subject,
        name,
        is,
        by: giver,
    } = pattern
    else {
        return Ok(false);
    };
    if let Some(object) = object {
        txn.validate_fact_identity(object)?;
    }
    let seated = |player| txn.seating().has(player);
    Ok(mark.formed()
        && mark.gained(*name, is.as_ref())
        && seated(by)
        && giver
            .as_ref()
            .is_none_or(|giver| player_in(giver, Some(by), players))
        && match (subject, object, player) {
            (kir::ActionSubject::Player(who), None, Some(player)) => {
                seated(player) && player_in(who, Some(player), players)
            }
            (kir::ActionSubject::Object(pred), Some(object), None) => {
                object.zone == Zone::Battlefield
                    && object.marks.contains(mark)
                    && holds(
                        pred,
                        Some(&branch_frozen(txn, object)),
                        players,
                        object.object,
                        &branch_identity(source, object.object),
                    )
            }
            _ => false,
        })
}
