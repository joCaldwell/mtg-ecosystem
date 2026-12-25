//! Static effect and resolved-effect readers over the current game state.
//!
//! - `predicates`: `Holder`, `StaticObject`, `static_predicate`, and declaration/scope matching.
//! - `counts`: `static_members`, devotion, and entry readers.
//! - `changes`: battlefield static enumeration, rule gating, and per-layer continuous changes.
//! - `rules`: untap step set, activation bans, player restrictions/keywords, hand size, land plays, and skips.
//! - `spells`: spell and activation static rules (cost changes, uncounterable, split-second, flash).
use super::*;
use crate::query::PlayerView;

mod changes;
mod counts;
mod predicates;
mod rules;
mod spells;

pub(in crate::engine) use changes::live_battlefield_rules;
pub(crate) use predicates::Holder;
pub(in crate::engine) use predicates::{Facts, ReadAt};
pub(in crate::engine) use rules::UntapStepSet;

impl RulesTxn {
    /// CR 613.7m: the APNAP rank a static source's timestamp was given.
    #[inline]
    pub(in crate::engine) fn source_rank(&self, source: ability_layers::StaticSource) -> u8 {
        source_rank(self, source)
    }

    /// CR 611.2c, 400.7: each change of a resolved continuous effect on
    /// `object`, with the effect's timestamp, while `object` is the captured
    /// incarnation on the battlefield.
    #[inline]
    pub(in crate::engine) fn resolved_changes(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (u64, &ResolvedChange)> {
        resolved_changes(self, object)
    }

    /// `resolved_changes` with each change's effect and its position in
    /// the effect's changes.
    #[inline]
    pub(in crate::engine) fn resolved_effect_changes(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (&ResolvedEffect, u32, &ResolvedChange)> {
        resolved_effect_changes(self, object)
    }

    #[inline]
    pub(in crate::engine) fn static_player(
        &self,
        expr: &PlayerExpr,
        view: impl Into<PlayerView>,
        player: PlayerId,
    ) -> bool {
        static_player(self, expr, view.into(), player)
    }
}

fn resolved_changes(
    txn: &RulesTxn,
    object: ObjectId,
) -> impl Iterator<Item = (u64, &ResolvedChange)> {
    resolved_effect_changes(txn, object).map(|(effect, _, change)| (effect.timestamp, change))
}

fn source_rank(txn: &RulesTxn, source: ability_layers::StaticSource) -> u8 {
    // An emblem's timestamp is its own (CR 613.7a), so it ties nothing.
    source
        .object()
        .ok()
        .and_then(|source| txn.current(source).ok())
        .map_or(0, |o| o.keyword_rank)
}

fn resolved_effect_changes(
    txn: &RulesTxn,
    object: ObjectId,
) -> impl Iterator<Item = (&ResolvedEffect, u32, &ResolvedChange)> {
    // CR 611.2c, 400.7a: a resolved change reaches a spell it named.
    let present = txn.current(object).is_ok_and(|o| {
        o.present_on_battlefield()
            || o.zone == Zone::Stack
            || (o.zone == Zone::Exile && o.exiled_face_down.is_none())
    });
    txn.state
        .rules
        .effects
        .iter()
        .filter_map(move |effect| match &effect.kind {
            ResolvedEffectKind::Continuous {
                targets, changes, ..
            } if present && targets.contains(&object) => Some((effect, changes)),
            _ => None,
        })
        .flat_map(|(effect, changes)| {
            (0u32..)
                .zip(changes)
                .map(move |(index, change)| (effect, index, change))
        })
}

fn static_player(txn: &RulesTxn, expr: &PlayerExpr, view: PlayerView, player: PlayerId) -> bool {
    let controller = view.you;
    match expr {
        PlayerExpr::EachPlayer => txn.is_live(player),
        expr if let Some(chosen) = view.chosen(expr) => chosen == Some(player),
        // CR 102.2-102.3: with no teams, each other player is each opponent.
        expr if expr.is_opponents_of_you() || expr.is_each_other_than_you() => {
            player != controller && txn.is_live(player)
        }
        PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        } => view.enchanted_player == Some(player),
        _ => *expr == PlayerExpr::static_controller() && player == controller,
    }
}

/// CR 614.12: the entrant's own statics can affect the entrant during
/// lookahead; they are not yet in effect for other objects.
fn enters_apart(txn: &RulesTxn, source: &Object, target: &Object) -> bool {
    (txn.prospective_entry.as_ref()).is_some_and(|entry| entry.entrant == source.id)
        && source.id != target.id
}
