//! CR 705, 706: the public record of resolved random instructions. Each coin
//! flip or die roll instruction appends one entry with a game-unique id, the
//! turn it happened in, its flipper or roller, its source as each seat was
//! permitted to know it then, and its coins or dice. Every seat sees the same entries; only the source follows
//! the viewer's permission. As a turn begins, entries older than the
//! previous turn are dropped, so a flip with no later stop in its own turn
//! still reaches one observation (a cleanup-step flip gets no priority,
//! CR 514.3a). The record grants no rules permission and no rule reads it.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_view::{DecisionSourceKind, FlippedCoin, RandomOutcome, RandomOutcomeSource, RolledDie};
use publish::StoredObjectHandle;

/// One resolved random instruction (CR 705: one flip instruction; CR 706:
/// one roll instruction).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomOutcomeRecord {
    id: u64,
    turn: u64,
    player: PlayerId,
    source: CapturedSource,
    outcome: RecordedOutcome,
}

/// What one random instruction produced.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum RecordedOutcome {
    Coin { coins: Vec<FlippedCoin> },
    Dice { dice: Vec<RolledDie> },
}

/// A source's last-known public identity as the outcome happened, with the
/// handle each seat then knew it by.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CapturedSource {
    kind: DecisionSourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    oracle_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ability: Option<u32>,
    handles: Seats<Option<StoredObjectHandle>>,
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

    /// Records the die `player` rolled for the resolving instruction.
    #[inline]
    pub(in crate::engine) fn record_die_roll(
        &mut self,
        player: PlayerId,
        die: RolledDie,
    ) -> Result<(), String> {
        record_die_roll(self, player, die)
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

#[inline]
fn record_coin_flip(txn: &mut RulesTxn, player: PlayerId, coin: FlippedCoin) -> Result<(), String> {
    let won = coin.won;
    let outcome = record_random_outcome(txn, player, RecordedOutcome::Coin { coins: vec![coin] })?;
    // CR 705.2: a heads/tails instruction has no winner or loser.
    if let Some(won) = won {
        txn.collect_flip_triggers(outcome, player, won)?;
    }
    Ok(())
}

/// CR 705.2: check a pending trigger against its own retained flip.
pub(super) fn matches_flip(txn: &RulesTxn, id: u64, player: PlayerId, won: bool) -> bool {
    let outcomes = &txn.state.rules.random_outcomes;
    outcomes
        .binary_search_by_key(&id, |row| row.id)
        .is_ok_and(|i| {
            let row = &outcomes[i];
            row.player == player
                && matches!(&row.outcome, RecordedOutcome::Coin { coins }
            if matches!(coins.as_slice(), [coin] if coin.won == Some(won)))
        })
}

#[inline]
fn record_die_roll(txn: &mut RulesTxn, player: PlayerId, die: RolledDie) -> Result<(), String> {
    record_random_outcome(txn, player, RecordedOutcome::Dice { dice: vec![die] }).map(drop)
}

/// The resolving instruction's source as each seat is permitted to know it
/// now (DecisionSource's rule); its kind, ability and identity do not
/// depend on the viewer, its handle does.
pub(super) fn capture_source(txn: &RulesTxn) -> Result<CapturedSource, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let described: Seats<Option<mtg_view::DecisionSource>> = txn
        .seating()
        .seats(|seat| txn.stack_description(seat, entry));
    let any = described.iter().flatten().next();
    Ok(CapturedSource {
        kind: match any {
            Some(described) => described.kind.clone(),
            None if entry.kind.is_spell() => DecisionSourceKind::Spell,
            None => match entry.kind {
                StackKind::Triggered { .. } => DecisionSourceKind::Triggered,
                StackKind::Body {
                    by: BodyCause::ManaAbility { .. },
                    ..
                } => DecisionSourceKind::ManaAbility,
                StackKind::Body {
                    by: BodyCause::ManaTrigger { .. },
                    ..
                } => DecisionSourceKind::Triggered,
                StackKind::Body { .. } => DecisionSourceKind::Effect,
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
    })
}

fn record_random_outcome(
    txn: &mut RulesTxn,
    player: PlayerId,
    outcome: RecordedOutcome,
) -> Result<u64, String> {
    let source = capture_source(txn)?;
    let rules = txn.rules_mut();
    let id = rules.next_random_outcome;
    rules.next_random_outcome = id.checked_add(1).ok_or("random outcome id limit")?;
    let turn = rules.turn.number;
    rules.random_outcomes.push(RandomOutcomeRecord {
        id,
        turn,
        player,
        source,
        outcome,
    });
    Ok(id)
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
            let source = public_source(txn, &entry.source, viewer);
            let (id, turn, player) = (entry.id, entry.turn, entry.player);
            Ok(match &entry.outcome {
                RecordedOutcome::Coin { coins } => RandomOutcome::Coin {
                    id,
                    turn,
                    player,
                    source,
                    coins: coins.clone(),
                },
                RecordedOutcome::Dice { dice } => RandomOutcome::Dice {
                    id,
                    turn,
                    player,
                    source,
                    dice: dice.clone(),
                },
            })
        })
        .collect()
}

/// A captured source as `viewer` sees it now.
pub(super) fn public_source(
    txn: &RulesTxn,
    source: &CapturedSource,
    viewer: PlayerId,
) -> RandomOutcomeSource {
    let handle = source.handles[usize::from(viewer.0)].as_ref();
    let object = handle.map(mtg_view::ObjectHandle::from);
    // TriggerSourceRef's rule: gone once the handle names no current
    // object this viewer sees under that handle.
    let gone = object.as_ref().is_some_and(|object| {
        txn.resolve_handle(viewer, object)
            .ok()
            .is_none_or(|id| txn.object_handle_id(viewer, id).ok() != handle)
    });
    RandomOutcomeSource {
        kind: source.kind.clone(),
        oracle_id: source.oracle_id.clone(),
        object,
        ability: source.ability,
        gone,
    }
}

fn validate_random_outcomes(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let mut next = 0;
    for entry in &rules.random_outcomes {
        let outcome_valid = match &entry.outcome {
            RecordedOutcome::Coin { coins } => {
                !coins.is_empty()
                    && coins.iter().all(|coin| {
                        let landed = if coin.heads {
                            mtg_view::CoinFace::Heads
                        } else {
                            mtg_view::CoinFace::Tails
                        };
                        coin.won == coin.call.map(|call| call == landed)
                    })
            }
            // CR 706.1a: a die shows one of its sides, numbered 1 to sides.
            RecordedOutcome::Dice { dice } => {
                !dice.is_empty()
                    && dice
                        .iter()
                        .all(|die| die.sides >= 2 && (1..=die.sides).contains(&die.natural))
            }
        };
        if entry.id < next
            || entry.id >= rules.next_random_outcome
            || entry.turn > rules.turn.number
            || entry.turn.saturating_add(1) < rules.turn.number
            || usize::from(entry.player.0) >= rules.players.len()
            || !outcome_valid
        {
            return Err("random outcome record invariant".into());
        }
        next = entry.id + 1;
    }
    Ok(())
}
