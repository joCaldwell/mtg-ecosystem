//! P6.9 finite sacrifice programs. Pinned CR 118.8, 601.2c/h, 602.2b,
//! 603.2c/10a, 608.2h, 700.4, 701.21a, 101.4, 800.4a and 509.1b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Pred;
impl RulesTxn {
    #[inline]
    pub(crate) fn sacrifice_candidates(&self, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
        sacrifice_candidates(self, player, filter)
    }

    /// CR 109.1, 701.21a: the permanents `player` could sacrifice for a
    /// cost, excluding `source` when the cost says "another".
    #[inline]
    pub(crate) fn sacrifice_cost_candidates(
        &self,
        player: PlayerId,
        filter: &Pred,
        another_than: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        sacrifice_cost_candidates(self, player, filter, another_than)
    }
}

fn sacrifice_candidates(txn: &RulesTxn, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| {
            let facts = txn.object_facts(o);
            crate::query::is_controlled_permanent(&facts, player)
                && crate::query::matches_battlefield_pred(&facts, player, filter).is_yes()
        })
        .map(|o| o.id)
        .collect()
}
fn sacrifice_cost_candidates(
    txn: &RulesTxn,
    player: PlayerId,
    filter: &Pred,
    another_than: Option<ObjectId>,
) -> Vec<ObjectId> {
    let mut candidates = txn.sacrifice_candidates(player, filter);
    if let Some(source) = another_than {
        candidates.retain(|id| id.card != source.card);
    }
    candidates
}
impl RulesTxn {
    #[inline]
    pub(super) fn validate_sacrificed_fact(
        &self,
        fact: &ObjectBefore,
        filter: &Pred,
    ) -> Result<(), String> {
        validate_sacrificed_fact(self, fact, filter)
    }
}

fn validate_sacrificed_fact(
    txn: &RulesTxn,
    fact: &ObjectBefore,
    filter: &Pred,
) -> Result<(), String> {
    if fact.zone != Zone::Battlefield
        || fact.phased_out.is_some()
        || txn
            .state
            .rules
            .cards
            .get(&fact.object.card)
            .is_none_or(|card| card.owner != fact.owner)
    {
        return Err("snapshot sacrificed cost facts invariant".into());
    }
    txn.validate_fact_identity(fact)?;
    // CR 608.2h: read the permanent's characteristics just before
    // payment moved it. Token identity survives in the registry.
    let frozen = txn.frozen_event_fact(fact);
    if !crate::query::matches_battlefield_pred(&frozen, fact.controller, filter).is_yes() {
        return Err("snapshot sacrificed cost predicate invariant".into());
    }
    Ok(())
}
