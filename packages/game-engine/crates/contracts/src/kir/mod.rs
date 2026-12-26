//! Kernel IR v1: one orthogonal algebra for what a resolving spell or ability
//! does.
//!
//! A legacy `Instruction` variant fuses a verb with one recipient shape and one
//! amount shape, so every new combination needs a new variant, a validation
//! arm, a schema branch and a core dispatch arm. The kernel separates them:
//!
//! * a [`Ref`] names an object, player or number the invocation can see;
//! * a [`PlayerExpr`], [`SetExpr`] or [`Amount`] builds players, object sets
//!   and quantities from references and [`Pred`] filters;
//! * a [`Verb`] is one game action over those operands;
//! * a [`Node`] sequences, guards and repeats verbs.
//!
//! [`check`] is the only admission decision for a node. It proves every
//! reference is in scope and of the right kind (CR 608.2b-c, 608.2h), refuses
//! to count a filtered hidden zone (CR 400.2, 401.2, 402.3), and checks
//! operand classes against the verb’s signature or a native procedure’s
//! typed constraints. An operand class has the same meaning wherever a slot
//! accepts it. Unsupported operands and contexts reject with
//! [`KirError::Unaudited`]. The evaluator and native rule procedures preserve
//! the scope and exact incarnation proved by the checker during recovery.
//!
//! The walk derives the capabilities of each leaf and the continuation
//! surface it uses. The node's wire shape is derived from its Rust type.
//!
//! There are no builtin permits. Proliferate (CR 701.34a) is a choice of
//! counter holders followed by adding their existing counters. Cascade
//! (CR 702.85a), demonstrate (CR 702.144a), and hideaway (CR 702.75a) describe
//! sequences of triggers, choices, and effects. Any future `BuiltinId`
//! variant needs a `/// Non-decomposable (CR ...): ...` declaration citing
//! the rule and explaining why general operations cannot express it.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{
    Capability, CardKind, CastOption, CastOptionKey, Color, Keyword, KeywordAbility, KeywordList,
    PaidOptions, Quantity, TargetRoute, TargetSpec, TokenRecipe,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt};

fn is_false(value: &bool) -> bool {
    !*value
}

/// An internally tagged unit variant carries no operands. Serde's default
/// unit visitor ignores extra fields; the IR rejects them.
fn no_operands<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct NoOperands {}
    NoOperands::deserialize(deserializer).map(|_| ())
}

mod acting;
mod acts;
mod activation;
mod amount;
mod answers;
mod check;
mod condition;
mod described;
mod events;
mod given;
mod history;
mod lasting;
mod nodes;
pub mod nouns;
mod numbers;
mod permit;
mod places;
mod pred;
mod price;
mod readings;
mod reads;
pub use acting::Acting;
pub use acts::*;
pub(crate) use described::{Compared, Knows, Members, Plain, described, everyone};
pub(crate) use places::FoundOn;
mod refs;
mod rules;
mod signatures;
mod statics;
mod steps;
pub(crate) mod tiers;
mod verbs;

pub use crate::marks::{MAX_SPEED, Mark, MarkEnd, MarkForm, MarkIs, MarkName, Marks};
pub use amount::*;
pub use answers::*;
pub use check::*;
pub use condition::{Answer, Asker, Fact, check_trigger_gate};
pub(crate) use condition::{asked, denied};
pub use events::*;
pub use given::{activated_apart, mana_apart};
pub use history::*;
pub use lasting::{Fixed, Lasting, Lasts, Open};
pub use nodes::*;
pub(crate) use numbers::{Announcing, numbered};
pub use numbers::{Ask, Held, Math, OfPlayer, OfThing, OfThings, Row};
pub use permit::*;
pub use places::{Place, StackPlace, TargetKind};
pub use pred::*;
pub use price::*;
pub(in crate::kir) use readings::Site;
pub use readings::{Moment, Needs};
pub(crate) use reads::Read;
pub use reads::Unseen;
pub use refs::*;
pub use rules::*;
pub use signatures::*;
pub use statics::*;
pub use steps::*;
pub use tiers::*;
pub(crate) use tiers::{inspect_executable_source, validate_detached};
pub use verbs::*;
mod creature_types;
mod subtype_plural;
pub use creature_types::{
    CreatureType, LandType, basic_land_types, is_basic_land_type, is_creature_subtype,
    is_land_subtype, land_subtype_named, nonbasic_land_types, subtype_card_type,
};
pub use subtype_plural::subtype_plural;

// ---------------------------------------------------------------------------
// Constructors
// ---------------------------------------------------------------------------

/// The kind of stack object a node resolves in (CR 113.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Context {
    Spell,
    Activated,
    Triggered,
}

impl Context {
    /// CR 109.5: whose "you" a reference in this context means.
    pub fn controller_role(self) -> ControllerRole {
        match self {
            Self::Spell => ControllerRole::SpellController,
            Self::Activated | Self::Triggered => ControllerRole::AbilityController,
        }
    }
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

/// Pattern for the [`crate::Instruction::verb`] of an instruction that is one
/// verb, whether or not a later step names it: `kernel!(Draw { .. })`.
#[macro_export]
macro_rules! kernel {
    ($verb:ident { $($fields:tt)* }) => {
        Some($crate::kir::Verb::$verb { $($fields)* })
    };
    ($verb:ident ( $($fields:tt)* )) => {
        Some($crate::kir::Verb::$verb($($fields)*))
    };
}

/// Pattern for "you" in any controller role.
#[macro_export]
macro_rules! you {
    () => {
        $crate::kir::PlayerExpr::Is {
            who: $crate::kir::Ref::Controller { .. },
        }
    };
}

/// Pattern for the player announced as target `slot`.
#[macro_export]
macro_rules! target_player {
    () => {
        $crate::kir::PlayerExpr::Is {
            who: $crate::kir::Ref::Target { .. },
        }
    };
    ($slot:pat) => {
        $crate::kir::PlayerExpr::Is {
            who: $crate::kir::Ref::Target { slot: $slot, .. },
        }
    };
}

/// Pattern for the trigger's event player in any role.
#[macro_export]
macro_rules! event_player {
    () => {
        $crate::kir::PlayerExpr::Is {
            who: $crate::kir::Ref::EventPlayer { .. },
        }
    };
}

/// Pattern for the single object announced as target `slot`.
#[macro_export]
macro_rules! target_object {
    () => {
        $crate::kir::SetExpr::One {
            object: $crate::kir::Ref::Target { .. },
        }
    };
    ($slot:pat) => {
        $crate::kir::SetExpr::One {
            object: $crate::kir::Ref::Target { slot: $slot, .. },
        }
    };
}

/// Pattern for the exact source object.
#[macro_export]
macro_rules! source_object {
    () => {
        $crate::kir::SetExpr::One {
            object: $crate::kir::Ref::Source,
        }
    };
}

/// Pattern for the single object a trigger event names (CR 603.10).
#[macro_export]
macro_rules! event_object {
    () => {
        $crate::kir::SetExpr::One {
            object: $crate::kir::Ref::EventObject { .. },
        }
    };
}

/// Pattern for the announced X (CR 107.3).
#[macro_export]
macro_rules! announced_x {
    () => {
        $crate::kir::Amount::Var {
            of: $crate::kir::Ref::AnnouncedX,
        }
    };
}

/// Pattern for a fixed amount.
#[macro_export]
macro_rules! fixed {
    ($value:pat) => {
        $crate::kir::Amount::Fixed { value: $value }
    };
}
