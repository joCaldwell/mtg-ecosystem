//! Exact mana spending shared by the simulator policies and host search
//! rollouts: colored pips first, then generic in a fixed color order.
use mtg_contracts::ManaCost;

pub use mtg_contracts::mana_spend::{payment, spend};

/// Everything in the decision's pool may pay for that purchase. Prefer mana
/// with a rule and keep the rest for other payments.
pub fn pool_spend_answer(cost: &ManaCost, pool: &mtg_core::ManaPool) -> Option<mtg_core::Answer> {
    Some(mtg_core::Answer::Pay {
        pay: pool.spend(cost)?,
    })
}
