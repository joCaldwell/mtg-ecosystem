//! CR 705: the public record of resolved random instructions. Each coin flip
//! instruction appends one entry with a game-unique id, the turn it happened
//! in, its flipper, its source as each seat was permitted to know it then,
//! and its coins. Every seat sees the same entries; only the source follows
//! the viewer's permission. As a turn begins, entries older than the
//! previous turn are dropped, so a flip with no later stop in its own turn
//! still reaches one observation (a cleanup-step flip gets no priority,
//! CR 514.3a). The record grants no rules permission and no rule reads it.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_view::{DecisionSourceKind, FlippedCoin, RandomOutcome, RandomOutcomeSource};
use publish::StoredObjectHandle;

/// One resolved random instruction (CR 705: one flip instruction).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomOutcomeRecord {
    id: u64,
    turn: u64,
    player: PlayerId,
    source: CapturedSource,
    coins: Vec<FlippedCoin>,
}

/// A source's last-known public identity as the outcome happened, with the
/// handle each seat then knew it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CapturedSource {
    kind: DecisionSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ability: Option<u32>,
    handles: [Option<StoredObjectHandle>; 4],
}

impl RulesTxn {
    /// Records the coin `player` flipped for the resolving instruction.
    #[inline]
    pub(in crate::engine) fn record_coin_flip(
        &mut self,
        player: PlayerId,
        coin: FlippedCoin,
    ) -> Result<(), String> {
        record_coin_flip(self, player, coin)
    }

    /// As turn `number` begins, keeps only this turn's and the previous
    /// turn's entries.
    #[inline]
    pub(in crate::engine) fn retire_random_outcomes(&mut self, number: u64) {
        retire_random_outcomes(self, number)
    }

    #[inline]
    pub(in crate::engine) fn random_outcomes(
        &self,
        viewer: PlayerId,
    ) -> Result<Vec<RandomOutcome>, String> {
        random_outcomes(self, viewer)
    }

    #[inline]
    pub(in crate::engine) fn validate_random_outcomes(&self) -> Result<(), String> {
        validate_random_outcomes(self)
    }
}

fn record_coin_flip(txn: &mut RulesTxn, player: PlayerId, coin: FlippedCoin) -> Result<(), String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    // The permitted description each seat would get of the resolving
    // instruction now (DecisionSource's rule); its kind, ability and
    // identity do not depend on the viewer, its handle does.
    let described: [Option<mtg_view::DecisionSource>; 4] =
        std::array::from_fn(|seat| txn.stack_description(PlayerId(seat as u8), entry));
    let any = described.iter().flatten().next();
    let source = CapturedSource {
        kind: match any {
            Some(described) => described.kind.clone(),
            None if entry.kind.is_spell() => DecisionSourceKind::Spell,
            None => match entry.kind {
                StackKind::Triggered { .. } => DecisionSourceKind::Triggered,
                _ => DecisionSourceKind::Activated,
            },
        },
        // CR 708.2: a face-down source has no Oracle identity to publish.
        oracle_id: any
            .map(|described| described.oracle_id.clone())
            .filter(|oracle_id| !oracle_id.is_empty()),
        ability: any.and_then(|described| described.ability),
        handles: described.map(|described| {
            described
                .and_then(|described| described.object)
                .map(|object| StoredObjectHandle::from(&object))
        }),
    };
    let rules = txn.rules_mut();
    let id = rules.next_random_outcome;
    rules.next_random_outcome = id.checked_add(1).ok_or("random outcome id limit")?;
    let turn = rules.turn.number;
    rules.random_outcomes.push(RandomOutcomeRecord {
        id,
        turn,
        player,
        source,
        coins: vec![coin],
    });
    Ok(())
}

fn retire_random_outcomes(txn: &mut RulesTxn, number: u64) {
    if txn
        .state
        .rules
        .random_outcomes
        .iter()
        .any(|entry| entry.turn.saturating_add(1) < number)
    {
        txn.rules_mut()
            .random_outcomes
            .retain(|entry| entry.turn.saturating_add(1) >= number);
    }
}

fn random_outcomes(txn: &RulesTxn, viewer: PlayerId) -> Result<Vec<RandomOutcome>, String> {
    txn.state
        .rules
        .random_outcomes
        .iter()
        .map(|entry| {
            let handle = entry.source.handles[usize::from(viewer.0)].as_ref();
            let object = handle.map(mtg_view::ObjectHandle::from);
            // TriggerSourceRef's rule: gone once the handle names no
            // current object this viewer sees under that handle.
            let gone = object.as_ref().is_some_and(|object| {
                txn.resolve_handle(viewer, object)
                    .ok()
                    .is_none_or(|id| txn.object_handle_id(viewer, id).ok() != handle)
            });
            Ok(RandomOutcome::Coin {
                id: entry.id,
                turn: entry.turn,
                player: entry.player,
                source: RandomOutcomeSource {
                    kind: entry.source.kind.clone(),
                    oracle_id: entry.source.oracle_id.clone(),
                    object,
                    ability: entry.source.ability,
                    gone,
                },
                coins: entry.coins.clone(),
            })
        })
        .collect()
}

fn validate_random_outcomes(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let mut next = 0;
    for entry in &rules.random_outcomes {
        let coins_valid = !entry.coins.is_empty()
            && entry.coins.iter().all(|coin| {
                let landed = if coin.heads {
                    mtg_view::CoinFace::Heads
                } else {
                    mtg_view::CoinFace::Tails
                };
                coin.won == coin.call.map(|call| call == landed)
            });
        if entry.id < next
            || entry.id >= rules.next_random_outcome
            || entry.turn > rules.turn.number
            || entry.turn.saturating_add(1) < rules.turn.number
            || usize::from(entry.player.0) >= rules.players.len()
            || !coins_valid
        {
            return Err("random outcome record invariant".into());
        }
        next = entry.id + 1;
    }
    Ok(())
}
