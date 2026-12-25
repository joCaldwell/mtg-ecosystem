//! CR 603.2d: how many times an event makes an ability trigger: more for each
//! additional-triggers static, and never when the event "doesn't cause
//! abilities to trigger".
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::matching::*;
use super::super::*;
use super::pattern::pattern_holds;
use super::{EventReads, EventSeen, Observer};
use mtg_contracts::kir::StaticRule;

/// The statics that change what events make trigger, as one game holds them:
/// the game just after an event, or before one that looks back (CR 603.10).
pub(in crate::engine::triggers) struct TriggerStatics<'a> {
    txn: &'a RulesTxn,
    rules: Vec<(&'a Object, &'a StaticRule)>,
}

impl<'a> TriggerStatics<'a> {
    pub(in crate::engine::triggers) fn read(txn: &'a RulesTxn) -> Result<Self, String> {
        let rules = live_battlefield_rules(txn, None, |rule| {
            matches!(
                rule,
                StaticRule::AdditionalTriggers { .. } | StaticRule::NoTriggers { .. }
            )
        })?;
        Ok(Self { txn, rules })
    }

    /// How many additional times `ability` of `object` triggers. A static
    /// counts when its scope holds `object` and its cause, if it names one,
    /// holds for the witness of `event`.
    pub(in crate::engine::triggers) fn extra(
        &self,
        object: &Object,
        ability: EffectiveTriggerAbility,
        event: Option<(&EventSeen<'_>, &TriggerEventWitness)>,
    ) -> Result<u32, String> {
        // CR 110.1: only a permanent's ability; a spell's own (storm,
        // cascade) is not one, and an emblem or a created trigger never is.
        if self.rules.is_empty()
            || !object.present_on_battlefield()
            || !matches!(
                ability,
                EffectiveTriggerAbility::Gained { .. }
                    | EffectiveTriggerAbility::FaceDown { .. }
                    | EffectiveTriggerAbility::Intrinsic { .. }
                    | EffectiveTriggerAbility::Granted { .. }
            )
        {
            return Ok(0);
        }
        let mut extra = 0u32;
        for &(source, rule) in &self.rules {
            let StaticRule::AdditionalTriggers {
                affects,
                cause,
                count,
            } = rule
            else {
                continue;
            };
            let caused = match (cause, event) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(cause), Some((seen, matched))) => {
                    let mut caused = false;
                    for witness in occurred(matched) {
                        caused |= causes(seen, source, cause, witness)?;
                    }
                    caused
                }
            };
            if caused && self.txn.declaration_scope(affects, source, object.id)? {
                extra = extra
                    .checked_add(*count)
                    .ok_or("additional trigger count outside stack capacity")?;
            }
        }
        Ok(extra)
    }

    /// CR 603.2: whether nothing in `matched` may cause an ability of
    /// `object`, or of no permanent, to trigger. Of a group, the rest still
    /// may.
    pub(super) fn stops(
        &self,
        object: Option<&Object>,
        seen: &EventSeen<'_>,
        matched: &TriggerEventWitness,
    ) -> Result<bool, String> {
        let mut stopping = vec![];
        for &(source, rule) in &self.rules {
            let StaticRule::NoTriggers { cause, affects } = rule else {
                continue;
            };
            let reached = match (affects, object) {
                (None, _) => true,
                (Some(affects), Some(object)) => {
                    object.present_on_battlefield()
                        && self.txn.declaration_scope(affects, source, object.id)?
                }
                (Some(_), None) => false,
            };
            if reached {
                stopping.push((source, cause));
            }
        }
        if stopping.is_empty() {
            return Ok(false);
        }
        for witness in occurred(matched) {
            let mut stopped = false;
            for &(source, cause) in &stopping {
                stopped |= causes(seen, source, cause, witness)?;
            }
            if !stopped {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// What occurred: each member of a grouped occurrence, or the one event.
fn occurred(matched: &TriggerEventWitness) -> Vec<&TriggerEventWitness> {
    match matched {
        TriggerEventWitness::Grouped { members, .. } => {
            members.iter().map(|member| &member.witness).collect()
        }
        single => vec![single],
    }
}

/// Whether `witness` is what `cause` of a static of `source` describes, read
/// by the one matcher with the static's controller as "you". A cause names no
/// source (`kir::check_trigger_cause`).
fn causes(
    seen: &EventSeen<'_>,
    source: &Object,
    cause: &EventPattern,
    witness: &TriggerEventWitness,
) -> Result<bool, String> {
    let subject = witness.subject();
    let dying = if witness.dies() || witness.leaves() {
        (seen.dying.filter(|dying| Some(dying.id) == subject))
            .or_else(|| seen.observers.current(subject?).ok())
    } else {
        None
    };
    let one = EventSeen {
        // CR 603.6a: one move can both leave a graveyard and enter.
        observers: if witness.enters() {
            seen.after
        } else {
            seen.observers
        },
        after: seen.after,
        witness,
        look_back: seen.look_back,
        enters: witness.enters(),
        subject,
        dying,
    };
    let observer = Observer {
        object: Some(source),
        players: source.controller.into(),
        entered_role: false,
    };
    let mut reads = EventReads::default();
    for alternative in cause.alternatives() {
        let caused = match (alternative, witness) {
            // CR 508.3a, 508.3d: attacking creatures cause "whenever you
            // attack" too.
            (
                EventPattern::Attacks { attacker, .. },
                TriggerEventWitness::AttackDeclared {
                    attackers,
                    unblocked: false,
                    ..
                },
            ) => attackers.iter().any(|row| {
                let facts = seen.observers.frozen_event_fact(&row.attacker);
                let object = row.attacker.object;
                holds(attacker, Some(&facts), observer.players, object, &|_| None)
            }),
            _ => pattern_holds(&one, &mut reads, None, alternative, &observer, &|_| None)?.0,
        };
        if caused {
            return Ok(true);
        }
    }
    Ok(false)
}
