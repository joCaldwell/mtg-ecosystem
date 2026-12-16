//! The layered derivation (CR 613): one CR 613.8 dependency sorter shared
//! by every layer that orders its effects by dependency, and the CR 613.7m
//! check that refuses a state one controller's simultaneous timestamps
//! would decide. Layer 2 (control) and layer 4 (types) each own a module;
//! layers 5-7 stay with their readers until a consumer needs them here.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(in crate::engine) mod control;
pub(in crate::engine) mod types;

use super::ability_layers::StaticKey;
use super::*;
use mtg_contracts::kir::{Change, Layer};

/// CR 613.8b-c: apply `effects`, given in timestamp order, so that each
/// applies only after every remaining effect it depends on, outside its own
/// dependency loop; re-evaluate after each application. A loop applies in
/// timestamp order. Effect `i` depends on effect `j` (CR 613.8a) when
/// applying `j` changes what `i` applies to or does, read as its
/// `application` in the working state; an inert effect (empty application)
/// changes nothing. `order_matters` reports a CR 613.7m tie between two
/// ready effects; the result is whether any was found.
pub(in crate::engine) fn apply_in_dependency_order<E, S: Clone, A: PartialEq>(
    mut effects: Vec<E>,
    state: &mut S,
    application: impl Fn(&E, &S) -> Result<A, String>,
    inert: impl Fn(&A) -> bool,
    apply: impl Fn(&E, &A, &mut S) -> Result<(), String>,
    order_matters: impl Fn(&[E], usize, usize, &[A], &S) -> Result<bool, String>,
) -> Result<bool, String> {
    let mut ambiguous = false;
    while !effects.is_empty() {
        let apps = effects
            .iter()
            .map(|e| application(e, state))
            .collect::<Result<Vec<_>, _>>()?;
        let n = effects.len();
        let mut depends = vec![vec![false; n]; n];
        for j in 0..n {
            if inert(&apps[j]) {
                continue;
            }
            let mut after = state.clone();
            apply(&effects[j], &apps[j], &mut after)?;
            for i in (0..n).filter(|i| *i != j) {
                depends[i][j] = application(&effects[i], &after)? != apps[i];
            }
        }
        // Transitive closure; i is ready when everything it reaches
        // reaches it back (its loop is a sink).
        let mut reach = depends.clone();
        for k in 0..n {
            let via = reach[k].clone();
            for row in &mut reach {
                if row[k] {
                    for (cell, through) in row.iter_mut().zip(&via) {
                        *cell |= *through;
                    }
                }
            }
        }
        let ready: Vec<usize> = (0..n)
            .filter(|&i| (0..n).all(|j| !reach[i][j] || reach[j][i]))
            .collect();
        let pick = *ready.first().ok_or("dependency order is empty")?;
        for &other in &ready[1..] {
            if order_matters(&effects, pick, other, &apps, state)? {
                ambiguous = true;
            }
        }
        let effect = effects.remove(pick);
        apply(&effect, &apps[pick], state)?;
    }
    Ok(ambiguous)
}

impl RulesTxn {
    /// CR 613.7m: the relative timestamps of one controller's simultaneous
    /// objects are that player's choice. The engine asks no such choice, so a
    /// state where that order would decide a layer-4 or layer-6 result is
    /// rejected; objects of different controllers go in APNAP order.
    #[inline]
    pub(in crate::engine) fn reject_simultaneous_timestamp_order(&self) -> Result<(), String> {
        reject_simultaneous_timestamp_order(self)
    }
}

fn reject_simultaneous_timestamp_order(txn: &RulesTxn) -> Result<(), String> {
    const REJECT: &str =
        "simultaneous timestamps of one controller would decide a continuous effect (CR 613.7m)";
    if txn.global_types()?.ambiguous || txn.alive_removals_ordered(None)?.1 {
        return Err(REJECT.into());
    }
    let alive = txn.alive_removals(None)?;
    let summary = txn.static_summary();
    let has_remove_keywords = if !summary.unresolved {
        summary.remove_keywords
    } else {
        txn.any_static_change(None, |c| matches!(c, Change::RemoveKeywords { .. }))
    };
    if alive.is_empty() && !has_remove_keywords {
        return Ok(());
    }
    // CR 613.7m: one rank at one timestamp is one controller's tie.
    let rank = |key: StaticKey| {
        let source = key.source.object().ok()?;
        txn.current(source).map(|o| o.keyword_rank).ok()
    };
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield())
    {
        let rows = txn.static_changes_keyed(object.id, Layer::Ability, None)?;
        for (time, removing, _, removal) in &rows {
            let removed: Option<&[KeywordAbility]> = match removal {
                Change::RemoveAllAbilities { .. } => None,
                Change::RemoveKeywords { keywords } => Some(keywords),
                _ => continue,
            };
            for (other, granting, _, grant) in &rows {
                let overlaps = match (grant, removed) {
                    (grant, None) if grant.grants_keywords() => true,
                    (Change::GrantAbility { .. }, None) => true,
                    (grant, Some(removed)) if grant.grants_keywords() => grant
                        .possible_keywords()
                        .iter()
                        .any(|k| removed.contains(k)),
                    _ => false,
                };
                if overlaps
                    && other == time
                    && granting.source != removing.source
                    && rank(*granting) == rank(*removing)
                {
                    return Err(REJECT.into());
                }
            }
        }
    }
    Ok(())
}
