//! CR 118: what something costs, one form for every place that asks for a
//! payment.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{Amount, PlayerCounterKind, Pred, Ref};
use crate::{ColorHybridSymbol, CostCardZone, ManaCost};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// CR 118.12b, 601.2b: exactly one of these costs is paid, in printed order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Price(pub Vec<Cost>);

/// CR 118.1: mana and actions, all of which are paid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaPrice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<CostTerm>,
    /// CR 107.3: what gives the X its parts read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<CostX>,
}

/// CR 107.4, 118.5: the mana of a cost. {0} is a price too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaPrice {
    pub base: ManaCost,
    /// CR 107.4e: each is announced as one of its halves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<ColorHybridSymbol>,
    /// CR 107.3: how many {X} it has.
    #[serde(default, skip_serializing_if = "crate::is_zero_u8")]
    pub xs: u8,
    /// CR 608.2h: generic mana the text counts ("{2} for each card").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plus: Option<Amount>,
}

/// CR 107.3: who says what X is. No other part of a cost does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CostX {
    /// CR 107.3a, 107.3f: the payer, up to the printed `most`.
    Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most: Option<Amount>,
    },
    /// CR 107.3c, 608.2h: the text; read once, as the cost is offered.
    Is(Amount),
}

/// A number a cost asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostN {
    Is(Amount),
    X,
}

/// CR 118.1: one action of a cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CostTerm {
    /// CR 119.4.
    Life(CostN),
    /// CR 107.14: counters the payer has.
    Player {
        kind: PlayerCounterKind,
        n: CostN,
    },
    Things {
        act: Act,
        what: What,
    },
}

/// CR 701: what a cost does with the things it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Discard,
    Exile,
    Return,
    Reveal,
    Sacrifice,
    Tap,
}

/// The things an [`Act`] takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum What {
    /// CR 400.7: this object alone, on the battlefield.
    The(Ref),
    /// As many as `n`, each fitting one of the parts.
    Chosen {
        n: CostN,
        /// CR 701.9b: the game picks them.
        #[serde(default, skip_serializing_if = "crate::is_false")]
        random: bool,
        any_of: Vec<Part>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub filter: Pred,
    pub zone: CostCardZone,
    /// CR 109.1: not the source.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub another: bool,
}

impl From<ManaCost> for ManaPrice {
    fn from(base: ManaCost) -> Self {
        Self {
            base,
            ..Default::default()
        }
    }
}
