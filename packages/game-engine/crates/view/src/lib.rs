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
pub use check::{Broken, Closing, Requirement, Unmet, validate_selected_mana_cost};
mod visible;
pub use visible::*;
mod effects;
pub use effects::*;
#[cfg(feature = "test-intents")]
mod intent;
#[cfg(feature = "test-intents")]
pub use intent::TestRulesSpace;
pub mod declare;
mod pick_search;
pub use pick_search::{first_legal_pick, greedy, pick_feasible, pick_permits};
mod pay_options;
mod pay_reads;
mod pay_split;
mod pay_staged;
mod payment_choices;
pub use pay_options::equivalent_payments;
pub use pay_reads::SpentWish;
pub use pay_split::ManaRun;
pub use pay_staged::{
    Around, AskedMana, Debt, FundedSource, MadeMana, ManaFrom, ManaUse, ManaUses, PaidMana,
    PaymentProgress, PickedMana, PlannedMana, ReservePick, StagedPayment, Staging, SureMana,
    UsableMana, WaitingSource, made_by, only_spend, wanted_colors,
};
pub use payment_choices::distinct_payment_choices;
