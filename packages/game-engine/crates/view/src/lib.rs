//! Player-permitted observation and decision wire contracts.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
use mtg_contracts::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod model;
pub use model::*;
mod shape;
pub use shape::*;
mod check;
pub use check::{
    Unmet, subtract_restricted_mana, subtract_selected_mana, validate_selected_mana_cost,
};
mod visible;
pub use visible::*;
mod effects;
pub use effects::*;
#[cfg(feature = "test-intents")]
mod intent;
#[cfg(feature = "test-intents")]
pub use intent::TestRulesSpace;
mod assignment;
pub mod declare;
pub use assignment::{free_assignment, maximum_weight};
mod pick_search;
pub use pick_search::{first_legal_pick, pick_feasible, pick_permits};
mod pay_options;
mod pay_staged;
mod payment_choices;
pub use pay_options::equivalent_payments;
pub use pay_staged::{
    ManaAmount, PaymentProgress, PlannedMana, StagedPayment, only_spend, staged_payment,
};
pub use payment_choices::distinct_payment_choices;
