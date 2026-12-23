//! Trigger occurrence identity, history-member provenance, and deduplication invariants.
use crate::engine::history_query::{self, HistoryFact, HistoryId};
use crate::engine::triggers::{
    EffectiveTriggerAbility, RandomOccurrenceId, TriggerEventWitness, TriggerMember,
    TriggerMovement, TriggerOccurrenceId, TriggerOccurrences, TriggerSubject, WitnessMember,
    grouping,
};
use crate::engine::{
    CompletedAction, EventId, ObjectId, OccurrenceId, PlayerId, Quantity, RulesTxn, TargetEntity,
    Zone, copiable_identity, random_outcomes, spell_copy,
};
use mtg_contracts::kir::{self, EventPattern};

/// The precision with which the state check can identify the triggering event.
pub(super) enum CheckedOccurrence {
    Occurrence,
    HistoryMember(u32),
}

pub(super) fn check_trigger_occurrence(
    txn: &RulesTxn,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
    source: Option<ObjectId>,
    ability: EffectiveTriggerAbility,
) -> Option<CheckedOccurrence> {
    let valid = match (event, witness) {
        // CR 603.8: a state trigger names the incarnation it triggered from.
        (TriggerOccurrenceId::State(id), TriggerEventWitness::State) => {
            source == Some(id.state_source)
        }
        (TriggerOccurrenceId::Random(RandomOccurrenceId { outcome }), TriggerEventWitness::CoinFlip { player, won, .. }) =>
            random_outcomes::matches_flip(txn, *outcome, *player, *won),
        (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) => {
            id.cast == cast.stack_id && id.cast.0 < txn.state.rules.next_stack_id
        }
        (TriggerOccurrenceId::ManaSpent(id), TriggerEventWitness::SpellCast { cast }) => {
            id.cast == cast.stack_id
                && txn
                    .state
                    .rules
                    .history
                    .cast(id.cast)
                    .and_then(|row| row.spend_trigger(id.unit))
                    .is_some_and(|unit| {
                        Some(unit.source) == source
                            && ability
                                == (EffectiveTriggerAbility::Intrinsic {
                                    index: unit.ability,
                                })
                    })
        }
        (
            TriggerOccurrenceId::Activation(id),
            TriggerEventWitness::AbilityActivated { activation },
        ) => {
            id.activation == activation.stack_id
                && id.activation.0 < txn.state.rules.next_stack_id
        }
        (TriggerOccurrenceId::Copy(id), TriggerEventWitness::SpellCopied { copy }) => {
            id.copy == copy.stack_id && id.copy.0 < txn.state.rules.next_stack_id
        }
        (
            TriggerOccurrenceId::Target(id),
            TriggerEventWitness::BecameTarget {
                target,
                actor,
                is_spell,
                ..
            },
        ) => {
            let target = TargetEntity::Object {
                object: target.object,
            };
            spell_copy::validate_target_occurrence(txn, id, target, *actor, *is_spell)
        }
        (
            TriggerOccurrenceId::Target(id),
            TriggerEventWitness::PlayerBecameTarget {
                player,
                actor,
                is_spell,
                ..
            },
        ) => {
            let target = TargetEntity::Player { player: *player };
            spell_copy::validate_target_occurrence(txn, id, target, *actor, *is_spell)
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::CardDrawn { player, member, .. }) => {
            return checked_history_occurrence(txn, id, member, *player, |fact| {
                matches!(fact, HistoryFact::Drew {})
            });
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::KeywordAction {
                player,
                action,
                participant,
                chosen,
                member,
                ..
            },
        ) => {
            return checked_history_occurrence(txn, id, member, *player, |fact| {
                matches!(fact, HistoryFact::KeywordAction { action: recorded,completion } if recorded == action && completion.as_deref().and_then(CompletedAction::chosen)==*chosen && completion.as_deref().and_then(CompletedAction::object).map(|p|p.object)==participant.as_ref().map(|p|p.object))
            });
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::LifeChanged {
                player,
                gain,
                member,
                amount,
                ..
            },
        ) => {
            return checked_history_occurrence(
                txn,
                id,
                member,
                *player,
                |fact| matches!(fact, HistoryFact::Life { gain: recorded, amount: total } if (recorded, total) == (gain, amount)),
            );
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::Discarded {
                player,
                member,
                cycled,
                ..
            },
        ) => {
            return checked_history_occurrence(
                txn,
                id,
                member,
                *player,
                |fact| matches!(fact, HistoryFact::Discarded { cycled: recorded, .. } if recorded == cycled),
            );
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::CounterChanged {
                member,
                change,
                holder,
                ordinal,
            },
        ) => {
            member.occurrence == *id
                && id.batch < txn.state.rules.next_batch_id
                && (change.current <= change.previous
                    || change.placed_by.iter().copied().any(|player| {
                        txn.history_member_matches(member, player, |fact| {
                            matches!(fact, HistoryFact::CountersPlaced {
                                change: recorded, holder: Some(facts), ..
                            } if recorded == change && facts == holder
                                && ordinal.is_none_or(|unit| Quantity::from(i64::from(unit)) < recorded.delta()))
                        })
                    }))
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::ZoneChange { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        // CR 116.2a: the played land's entry move.
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::StaticApplied { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Milled { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::LandPlayed { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Grouped { members, .. }) => {
            members
                .first()
                .is_some_and(|member| member.id.occurrence == *id)
                && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Tapped{payment:Some(proof),object,untapped})=>{
            !untapped && proof.valid(txn,id,object)
        }
        (TriggerOccurrenceId::Batch(id), w) => {
            !matches!(
                w,
                TriggerEventWitness::CoinFlip { .. }
                    | TriggerEventWitness::SpellCast { .. }
                    | TriggerEventWitness::SpellCopied { .. }
                    | TriggerEventWitness::AbilityActivated { .. }
                    | TriggerEventWitness::BecameTarget { .. }
                    | TriggerEventWitness::PlayerBecameTarget { .. }
            ) && id.batch < txn.state.rules.next_batch_id
        }
        _ => false,
    };
    valid.then_some(CheckedOccurrence::Occurrence)
}

fn checked_history_occurrence(
    txn: &RulesTxn,
    occurrence: &OccurrenceId,
    member: &EventId,
    player: PlayerId,
    predicate: impl Fn(&HistoryFact) -> bool,
) -> Option<CheckedOccurrence> {
    (member.occurrence == *occurrence && txn.history_member_matches(member, player, predicate))
        .then_some(CheckedOccurrence::HistoryMember(member.member))
}

pub(super) fn history_member_matches(
    txn: &RulesTxn,
    id: &EventId,
    player: PlayerId,
    predicate: impl Fn(&history_query::HistoryFact) -> bool,
) -> bool {
    id.occurrence.batch < txn.state.rules.next_batch_id
        && txn.state.rules.history.records.iter().any(|row| {
            matches!(&row.id, HistoryId::Actual(member) if member == id)
                && row.player == player
                && predicate(&row.fact)
        })
}

pub(super) fn validate_trigger_occurrence<'a>(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    (event, witness, checked, repeat): (
        &'a TriggerOccurrenceId,
        &TriggerEventWitness,
        CheckedOccurrence,
        u32,
    ),
    seen: &mut TriggerOccurrences<'a>,
) -> Result<(), String> {
    // CR 603.2d, 106.6a: only a printed or granted ability of a permanent
    // triggers an additional time, and never on a target or mana-spent
    // occurrence; a state trigger has no event to repeat (CR 603.8).
    // `repeat` is otherwise bounded only by the statics.
    if repeat > 0
        && (!matches!(
            ability,
            EffectiveTriggerAbility::Gained { .. }
                | EffectiveTriggerAbility::FaceDown { .. }
                | EffectiveTriggerAbility::Intrinsic { .. }
                | EffectiveTriggerAbility::Granted { .. }
        ) || matches!(
            event,
            TriggerOccurrenceId::Target(_)
                | TriggerOccurrenceId::ManaSpent(_)
                | TriggerOccurrenceId::State(_)
        ))
    {
        return Err("snapshot additional trigger outside a permanent's event".into());
    }
    if ability.followup().is_some() && !txn.has_definition(ability)? {
        return Ok(());
    }
    if let TriggerEventWitness::ManaProduced { member, .. } = witness
        && !matches!(event, TriggerOccurrenceId::Batch(id) if *id == member.occurrence)
    {
        return Err("snapshot mana witness occurrence invariant".into());
    }
    let subject = witness.subject();
    let occurrence_subject = match witness {
        // CR 122.6–7: settlement reports one balance change per holder and kind.
        TriggerEventWitness::CounterChanged {
            change,
            holder,
            ordinal,
            ..
        } => Some(TriggerSubject::Counter(
            holder.object,
            change.counter.clone(),
            *ordinal,
        )),
        TriggerEventWitness::DamagePrevented { ordinal, .. } => {
            Some(TriggerSubject::Prevention(*ordinal))
        }
        _ => match witness.block_pair() {
            Some(pair) => Some(TriggerSubject::BlockPair(pair)),
            None => subject.map(TriggerSubject::Object),
        },
    };
    let damage_member = match witness {
        TriggerEventWitness::DamageDealt { damage, .. } => Some(damage.id),
        _ => None,
    };
    let group_player = match witness {
        TriggerEventWitness::Grouped { player, .. } => *player,
        _ => None,
    };
    let group_source = match (source, witness) {
        (Some(_), TriggerEventWitness::Grouped { members, .. })
            if matches!(
                txn.effective_trigger(key, ability)?.condition.event(),
                Some(EventPattern::Grouped {
                    by: kir::EventGroupBy::Source,
                    ..
                })
            ) =>
        {
            members
                .first()
                .and_then(|member| grouping::witnessed_damage_source(&member.witness))
        }
        _ => None,
    };
    if !seen.members.insert(TriggerMember {
        source,
        key,
        ability,
        event,
        history_member: match checked {
            CheckedOccurrence::Occurrence => None,
            CheckedOccurrence::HistoryMember(member) => Some(member),
        },
        subject: occurrence_subject,
        damage: damage_member,
        group_player,
        group_source,
        attack_defender: witness.attack_defender_key(),
        repeat,
    }) {
        return Err("snapshot duplicate trigger occurrence".into());
    }
    // CR 603.2c: collapse alternate views of a member. Counter units remain
    // distinct only by the ordinal proved against their placement receipt.
    let single = witness.committed_member(|| retained_movement_member(txn, event, witness));
    let group = match witness {
        TriggerEventWitness::Grouped { members, .. } => members.as_slice(),
        _ => &[],
    };
    if single
        .into_iter()
        .chain(
            group
                .iter()
                .map(|member| WitnessMember::Actual(member.id.clone())),
        )
        .any(|member| !seen.insert_committed(event, (source, key), ability, member, repeat))
    {
        return Err("snapshot duplicate committed trigger member".into());
    }
    // CR 400.7, 603.2c: a particular incarnation enters once and dies
    // once, even if a saved trigger gives it a second occurrence ID.
    let movement = if witness.enters() {
        Some(TriggerMovement::Entry)
    } else if witness.dies() {
        Some(TriggerMovement::Death)
    } else {
        None
    };
    if let Some(movement) = movement
        && let Some(subject) = subject
        && let Some(source) = source
        && !seen
            .movements
            .insert((source, key, ability, subject, movement, repeat))
    {
        return Err("snapshot duplicate trigger movement".into());
    }
    Ok(())
}

fn retained_movement_member(
    txn: &RulesTxn,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Option<EventId> {
    let TriggerOccurrenceId::Batch(occurrence) = event else {
        return None;
    };
    let (object, enters) = match witness {
        TriggerEventWitness::Entered { entrant, .. } => (entrant.object, true),
        TriggerEventWitness::TokenEntered { object } => (*object, true),
        TriggerEventWitness::Sacrificed { object, .. } => (object.object, false),
        // Standalone damage already keys on its hit ID. Grouped hits keep
        // their committed member IDs and are checked together above.
        _ => return None,
    };
    txn.state
        .rules
        .history
        .records
        .iter()
        .find_map(|row| match (&row.id, &row.fact) {
            (
                HistoryId::Actual(member),
                HistoryFact::Moved {
                    from,
                    to,
                    appearance,
                    ..
                },
            ) if member.occurrence == *occurrence
                && appearance.object == Some(object)
                && *(if enters { to } else { from }) == Some(Zone::Battlefield) =>
            {
                Some(member.clone())
            }
            _ => None,
        })
}
