//! Trigger occurrence identity, history-member provenance, and deduplication invariants.
use crate::engine::deeds::{Deed, DeedKey, Proof};
use crate::engine::history_query::{self, HistoryFact, HistoryId};
use crate::engine::triggers::{
    EffectiveTriggerAbility, TriggerOccurrenceId, TriggerOccurrences, TriggeredOn,
};
use crate::engine::{
    CompletedAction, EventId, ObjectId, PlayerId, Quantity, RulesTxn, TargetEntity,
    copiable_identity, random_outcomes, spell_copy,
};
use mtg_contracts::kir::{EventAct, Turned};

/// Whether `deed` is what `event` was, for an ability of `source`.
pub(super) fn check_trigger_occurrence(
    txn: &RulesTxn,
    event: &TriggerOccurrenceId,
    deed: &Deed,
    source: Option<ObjectId>,
    ability: EffectiveTriggerAbility,
) -> bool {
    let rules = &txn.state.rules;
    let cast = deed.cast().map(|cast| cast.stack_id);
    match event {
        // CR 603.8: a state trigger names the incarnation it triggered from.
        TriggerOccurrenceId::State(id) => {
            source == Some(id.state_source) && *deed == Deed::default()
        }
        TriggerOccurrenceId::Random(id) => match (&deed.proof, deed.who) {
            (Proof::Turned(turned), Some(player)) if deed.is(EventAct::FlipsCoin) => {
                random_outcomes::matches_flip(txn, id.outcome, player, *turned == Turned::Won)
            }
            _ => false,
        },
        TriggerOccurrenceId::Cast(id) => {
            cast == Some(id.cast) && id.cast.0 < rules.next_stack_id
        }
        TriggerOccurrenceId::ManaSpent(id) => {
            cast == Some(id.cast)
                && (rules.history.cast(id.cast))
                    .and_then(|row| row.spend_trigger(id.unit))
                    .is_some_and(|unit| {
                        Some(unit.source) == source
                            && ability
                                == (EffectiveTriggerAbility::Intrinsic {
                                    index: unit.ability,
                                })
                    })
        }
        TriggerOccurrenceId::Activation(id) => {
            matches!(&deed.proof, Proof::Activation(row) if row.stack_id == id.activation)
        }
        TriggerOccurrenceId::Copy(id) => matches!(deed.proof, Proof::Copy(copy) if copy == id.copy),
        TriggerOccurrenceId::Target(id) => {
            let target = match (deed.subject(), deed.whom) {
                (Some(object), None) => TargetEntity::Object { object },
                (None, Some(player)) => TargetEntity::Player { player },
                _ => return false,
            };
            match (&deed.proof, deed.who) {
                (Proof::Target { is_spell, .. }, Some(actor)) => {
                    spell_copy::validate_target_occurrence(txn, id, target, actor, *is_spell)
                }
                _ => false,
            }
        }
        TriggerOccurrenceId::Batch(id) => {
            let elsewhere = matches!(
                deed.proof,
                Proof::Cast(_) | Proof::Copy(_) | Proof::Activation(_) | Proof::Target { .. }
            ) || deed.is(EventAct::FlipsCoin);
            let member = deed.each().first().and_then(|deed| deed.member.as_ref());
            !elsewhere
                && id.batch < rules.next_batch_id
                && member.is_none_or(|member| member.occurrence == *id)
                && recorded(txn, deed)
        }
    }
}

/// CR 603.2: whether the turn's history has what `deed` says of a kind of
/// event it keeps.
fn recorded(txn: &RulesTxn, deed: &Deed) -> bool {
    let Some(act) = deed.act.filter(|_| deed.members().is_empty()) else {
        return true;
    };
    let fact = |predicate: &dyn Fn(&HistoryFact) -> bool| {
        (deed.member.as_ref().zip(deed.who))
            .is_some_and(|(member, player)| txn.history_member_matches(member, player, predicate))
    };
    let much = deed.much.as_ref();
    match (act, &deed.proof) {
        (EventAct::Draws, _) => fact(&|fact| matches!(fact, HistoryFact::Drew {})),
        (EventAct::GainsLife | EventAct::LosesLife, _) => fact(&|fact| {
            matches!(fact, HistoryFact::Life { gain, amount }
                if *gain == (act == EventAct::GainsLife) && Some(amount) == much)
        }),
        (EventAct::Discards, Proof::Discard { cycled, .. }) => fact(&|fact| {
            matches!(fact, HistoryFact::Discarded { cycled: recorded, .. } if recorded == cycled)
        }),
        (_, Proof::Counters { change, ordinal }) => {
            let in_history = |player: PlayerId| {
                let same = |fact: &HistoryFact| {
                    matches!(fact, HistoryFact::CountersChanged {
                        change: recorded, holder: Some(holder), ..
                    } if recorded == change && Some(&**holder) == deed.facts()
                        && ordinal.is_none_or(|unit| Quantity::from(i64::from(unit)) < recorded.delta()))
                };
                (deed.member.as_ref())
                    .is_some_and(|member| txn.history_member_matches(member, player, same))
            };
            act == EventAct::CountersRemoved || change.placed_by.iter().copied().any(in_history)
        }
        (act, proof) if act.is_action() => {
            let chosen = match proof {
                Proof::Chose(object) => Some(*object),
                _ => None,
            };
            fact(&|fact| {
                matches!(fact, HistoryFact::Did { action, completion }
                    if *action == act
                        && completion.as_deref().and_then(CompletedAction::chosen) == chosen
                        && (completion.as_deref().and_then(CompletedAction::object))
                            .map(|object| object.object) == deed.subject())
            })
        }
        _ => true,
    }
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

pub(super) fn validate_trigger_occurrence(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    (event, deed, repeat): (&TriggerOccurrenceId, &Deed, u32),
    seen: &mut TriggerOccurrences,
) -> Result<(), String> {
    // CR 603.2d, 106.6a: only a printed or granted ability of a permanent
    // triggers an additional time, and never on a mana-spent occurrence; a
    // state trigger has no event to repeat (CR 603.8).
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
            TriggerOccurrenceId::ManaSpent(_) | TriggerOccurrenceId::State(_)
        ))
    {
        return Err("snapshot additional trigger outside a permanent's event".into());
    }
    if ability.followup().is_some() && !txn.has_definition(ability)? {
        return Ok(());
    }
    for one in deed.each() {
        // CR 603.2c: one member however it is called.
        let on = match one.key() {
            Some(key) if !matches!(key, DeedKey::Pair { .. }) => TriggeredOn::Member(key),
            key => TriggeredOn::Part {
                event: event.clone(),
                act: one.act,
                subject: one.subject(),
                whom: one.whom,
                defender: one.defender_key(),
                key,
                ordinal: match one.proof {
                    Proof::Prevented(ordinal) => Some(ordinal),
                    _ => None,
                },
            },
        };
        // CR 400.7, 603.2c: a particular incarnation enters once and dies
        // once, even if a saved trigger gives it a second occurrence ID.
        let dies = one.is(EventAct::Dies);
        let moved = (one.subject())
            .filter(|_| (one.enters() || dies) && source.is_some())
            .map(|object| TriggeredOn::Moved { object, dies });
        for on in std::iter::once(on).chain(moved) {
            if !(seen.committed).insert((source, key, ability, on, repeat)) {
                return Err("snapshot duplicate trigger occurrence".into());
            }
        }
    }
    Ok(())
}
