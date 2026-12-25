//! Stats of a measured object, and an earlier step's objects one by one.

use mtg_contracts::kir::{Side, Stat};

use super::super::super::Task;
use super::measured_member;
use crate::engine::{ObjectBefore, Quantity, RulesTxn};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn stat_of(&self, facts: &ObjectBefore, stat: Stat) -> Quantity {
        stat_of(self, facts, stat)
    }
}

/// CR 608.2h: the facts of each object the step kept as `id` acted on; none
/// for a step that wasn't performed or an object nobody saw.
pub(in crate::engine) fn kept_members(
    txn: &RulesTxn,
    task: &Task,
    id: u32,
    side: Option<Side>,
) -> Result<Vec<ObjectBefore>, String> {
    let Some(result) = txn.kept_result(task, id)? else {
        return Ok(vec![]);
    };
    let members = result.objects.iter();
    let facts = members.map(|member| measured_member(txn, member, side).transpose());
    facts.flatten().collect()
}

/// The one read of a measured object's stat, for kernel and evaluated amounts.
fn stat_of(txn: &RulesTxn, facts: &ObjectBefore, stat: Stat) -> Quantity {
    match stat {
        Stat::Power => facts.characteristics.power.clone().unwrap_or_default(),
        Stat::Toughness => facts.characteristics.toughness.clone().unwrap_or_default(),
        Stat::ManaValue => txn.mana_value_of(facts.object, &facts.characteristics),
    }
}
