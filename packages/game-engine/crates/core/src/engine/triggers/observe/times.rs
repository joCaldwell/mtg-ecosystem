//! CR 603.2d: how many times an event makes an ability trigger: more for each
//! additional-triggers static, and never when the event "doesn't cause
//! abilities to trigger".
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use super::Shown;
use crate::engine::deeds::{Bundle, Reader};
use mtg_contracts::kir::Rule;

/// The statics that change what events make trigger, as one game holds them:
/// the game just after an event, or before one that looks back (CR 603.10).
pub(in crate::engine::triggers) struct TriggerStatics<'a> {
    txn: &'a RulesTxn,
    rules: Vec<HeldRule<'a>>,
}

impl<'a> TriggerStatics<'a> {
    pub(in crate::engine::triggers) fn read(txn: &'a RulesTxn) -> Result<Self, String> {
        let rules = txn.static_rules(None, |rule| {
            matches!(
                rule,
                Rule::AdditionalTriggers { .. } | Rule::NoTriggers { .. }
            )
        })?;
        Ok(Self { txn, rules })
    }

    /// How many additional times `ability` of `object` triggers. A static
    /// counts when its scope holds `object` and its cause, if it names one,
    /// holds for what matched of `event`.
    pub(in crate::engine::triggers) fn extra(
        &self,
        object: &Object,
        ability: EffectiveTriggerAbility,
        event: Option<(Shown<'_>, &[&Bundle])>,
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
        for &HeldRule { maker, rule, .. } in &self.rules {
            let Rule::AdditionalTriggers {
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
                (Some(cause), Some((shown, matched))) => {
                    (matched.iter()).any(|bundle| causes(shown, maker, cause, bundle))
                }
            };
            if caused && self.txn.declaration_scope(affects, maker, object.id)? {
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
        shown: Shown<'_>,
        matched: &[&Bundle],
    ) -> Result<bool, String> {
        let mut stopping = vec![];
        for &HeldRule { maker, rule, .. } in &self.rules {
            let Rule::NoTriggers { cause, affects } = rule else {
                continue;
            };
            let reached = match (affects, object) {
                (None, _) => true,
                (Some(affects), Some(object)) => {
                    object.present_on_battlefield()
                        && self.txn.declaration_scope(affects, maker, object.id)?
                }
                (Some(_), None) => false,
            };
            if reached {
                stopping.push((maker, cause));
            }
        }
        let stopped = |bundle: &&Bundle| {
            (stopping.iter()).any(|&(maker, cause)| causes(shown, maker, cause, bundle))
        };
        Ok(!stopping.is_empty() && matched.iter().all(stopped))
    }
}

/// Whether what happened to one member is what `cause` of a static of `maker`
/// describes, under any name it goes by, with the static's controller as
/// "you". A cause names no source (`kir::check_trigger_cause`).
fn causes(shown: Shown<'_>, maker: Maker<'_>, cause: &EventPattern, member: &Bundle) -> bool {
    cause.happenings().any(|one| {
        let reader = Reader {
            game: if one.act.looks_back() {
                shown.before
            } else {
                shown.after
            },
            players: maker.you().into(),
            turn: None,
            restored: false,
            identity: &|_, _| None,
        };
        (member.deeds.iter()).any(|deed| reader.causes(one, deed))
    })
}
