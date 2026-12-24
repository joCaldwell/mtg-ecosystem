//! CR 118: what something costs, one form for every place that asks for a
//! payment.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{Amount, PlayerCounterKind, PlayerExpr, Pred, Ref};
use crate::Quantity;
use crate::{ColorHybridSymbol, CostCardZone, ManaCost};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// CR 118.12: the payment a resolving instruction asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pay {
    pub who: PlayerExpr,
    pub price: Price,
    /// A player who can pay must start to.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub must: bool,
    /// CR 702.24a, 107.3f: how often it is paid, all or none, counted as it
    /// is offered (CR 608.2h); `X` is the payer's number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<CostN>,
    /// CR 118.12a: "unless any player pays": the first payment is enough. Else
    /// each player of `who` is asked in turn order (CR 101.4).
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub first: bool,
}

impl Pay {
    /// CR 118.12: `who` may pay `price`.
    pub fn may(who: PlayerExpr, price: impl Into<Price>) -> Self {
        Self {
            who,
            price: price.into(),
            must: false,
            times: None,
            first: false,
        }
    }

    /// CR 107.3f: a payment whose payer chooses its X as they start to pay.
    pub fn chooses_x(&self) -> bool {
        (self.price.0.iter()).any(|cost| matches!(cost.x, Some(CostX::Chosen { .. })))
    }

    /// CR 107.3f: `who` "may pay any amount of mana": {1} as often as they
    /// like, which only its number says anything about.
    pub fn any_mana(who: PlayerExpr) -> Self {
        let one = Cost {
            mana: Some(ManaCost::new(1, vec![]).into()),
            x: Some(CostX::Chosen { most: None }),
            terms: vec![],
        };
        Self {
            times: Some(CostN::X),
            ..Self::may(who, one)
        }
    }

    /// CR 107.3f: a payment of "any amount of mana".
    pub fn any_amount(&self) -> bool {
        !self.must && *self == Self::any_mana(self.who.clone())
    }

    /// CR 107.3f: a payment that asks for its number alone, where zero is
    /// not to pay.
    pub fn asks_amount(&self) -> bool {
        self.times == Some(CostN::X)
    }

    /// CR 107.3: whether its entry keeps an X, or how often it was paid.
    pub fn has_number(&self) -> bool {
        self.times == Some(CostN::X) || self.price.0.iter().any(|cost| cost.x.is_some())
    }
}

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

impl Act {
    /// The act and the zone of what a stated cost does.
    pub fn of(action: crate::ChosenCostAction) -> (Self, CostCardZone) {
        use crate::ChosenCostAction as Stated;
        match action {
            Stated::Discard => (Self::Discard, CostCardZone::Hand),
            Stated::Exile { from } => (Self::Exile, from),
            Stated::Reveal => (Self::Reveal, CostCardZone::Hand),
            Stated::ReturnToHand => (Self::Return, CostCardZone::Battlefield),
            Stated::Sacrifice => (Self::Sacrifice, CostCardZone::Battlefield),
            Stated::Tap => (Self::Tap, CostCardZone::Battlefield),
        }
    }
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

impl Price {
    /// The cost, when it is no choice of several.
    pub fn sole(&self) -> Option<&Cost> {
        match self.0.as_slice() {
            [cost] => Some(cost),
            _ => None,
        }
    }

    /// Mana whose amount is printed, and nothing else.
    pub fn fixed_mana(&self) -> Option<&ManaCost> {
        let Cost {
            mana: Some(mana),
            terms,
            x: None,
        } = self.sole()?
        else {
            return None;
        };
        (terms.is_empty() && *mana == ManaPrice::from(mana.base.clone())).then_some(&mana.base)
    }

    /// The one action that is the whole cost.
    pub fn sole_term(&self) -> Option<&CostTerm> {
        let cost = self.sole()?;
        match cost.terms.as_slice() {
            [term] if cost.mana.is_none() => Some(term),
            _ => None,
        }
    }
}

impl From<Cost> for Price {
    fn from(cost: Cost) -> Self {
        Self(vec![cost])
    }
}

impl From<ManaPrice> for Price {
    fn from(mana: ManaPrice) -> Self {
        Cost {
            mana: Some(mana),
            ..Cost::default()
        }
        .into()
    }
}

impl From<ManaCost> for Price {
    fn from(mana: ManaCost) -> Self {
        ManaPrice::from(mana).into()
    }
}

impl From<CostTerm> for Price {
    fn from(term: CostTerm) -> Self {
        Cost {
            terms: vec![term],
            ..Cost::default()
        }
        .into()
    }
}

impl CostTerm {
    /// How much of it the cost asks for.
    pub fn number(&self) -> Option<&CostN> {
        match self {
            Self::Life(n) | Self::Player { n, .. } => Some(n),
            Self::Things { what, .. } => match what {
                What::The(_) => None,
                What::Chosen { n, .. } => Some(n),
            },
        }
    }
}

impl CostN {
    /// The number printed.
    pub fn fixed(&self) -> Option<&Quantity> {
        match self {
            Self::Is(amount) => amount.as_fixed(),
            Self::X => None,
        }
    }

    /// The number read as it is asked for.
    pub fn amount(&self) -> Option<&Amount> {
        match self {
            Self::Is(amount) => Some(amount),
            Self::X => None,
        }
    }
}

impl From<ManaCost> for ManaPrice {
    fn from(base: ManaCost) -> Self {
        Self {
            base,
            ..Default::default()
        }
    }
}
