use super::*;
use crate::kir::{Act, Cost, CostTerm, ManaPrice, Price};

/// CR 305.1, 601.2, 611.2: what a permission to play an exiled card allows.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PlayAction {
    /// Play a land or cast a spell (CR 305.1, 601.2).
    Play,
    /// Cast a spell only (CR 601.2).
    Cast,
}

/// CR 609.4b, 118.14: how freely mana pays for a spell cast this way.
/// Wider spending sorts later.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SpendAs {
    /// "As though it were mana of any color": {C} still needs colorless.
    AnyColor,
    /// "Mana of any type can be spent": {C} too (CR 106.1b).
    AnyType,
}

/// CR 118.8-9, 601.2f-h: what a cast pays that an effect or a permission lets
/// a player make. Any alternative excludes every other one (CR 118.9a);
/// additional costs and increases still apply (CR 118.9d), and an X is 0
/// unless its cost has one (CR 107.3b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayPrice {
    /// In place of the mana cost, or in addition to it.
    pub role: crate::CastRole,
    pub price: Price,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<crate::CastDeparture>,
}

impl PlayPrice {
    pub fn instead(price: impl Into<Price>) -> Self {
        Self {
            role: crate::CastRole::Instead,
            price: price.into(),
            then: None,
        }
    }

    /// "In addition to paying its other costs."
    pub fn extra(price: impl Into<Price>) -> Self {
        Self {
            role: crate::CastRole::Extra {
                required: true,
                repeat: false,
            },
            ..Self::instead(price)
        }
    }

    pub fn cost(&self) -> &Cost {
        self.price.first()
    }

    /// CR 118.9: it stands in place of the mana cost.
    pub fn replaces(&self) -> bool {
        self.role == crate::CastRole::Instead
    }

    /// CR 118.9: "equal to its mana cost".
    pub fn own_mana(&self) -> bool {
        self.replaces() && self.cost().own_mana()
    }

    /// CR 702.34a: the spell is exiled whenever it would leave the stack.
    pub fn exiles(&self) -> bool {
        self.then == Some(crate::CastDeparture::Exile)
    }

    /// CR 118.9, 601.2f-h: own or stated mana (no X, hybrid or {C}), or
    /// added terms only; then at most one positive life payment and one
    /// chosen sacrifice or discard, the terms such a cast pays. Only
    /// an alternative exiles the spell (CR 702.34a).
    pub(crate) fn valid(&self) -> bool {
        let Some(cost) = self.price.sole() else {
            return false;
        };
        let mana = match (&cost.mana, self.replaces()) {
            (None, false) => *self == Self::extra(cost.clone()) && !cost.terms.is_empty(),
            (Some(mana), true) if mana.own => *mana == ManaPrice::own(),
            (Some(mana), true) => {
                *mana == ManaPrice::from(mana.base.clone())
                    && !mana.base.generic.is_negative()
                    && !mana.base.colored.contains(&crate::Color::C)
            }
            _ => false,
        };
        let (mut life, mut chosen) = (0, 0);
        mana && self.then.is_none_or(|_| self.exiles())
            && cost.terms.iter().all(|term| match term {
                CostTerm::Life(n) => {
                    life += 1;
                    n.fixed().is_some_and(crate::Quantity::is_positive)
                }
                CostTerm::Things(things) => {
                    chosen += 1;
                    things.valid()
                        && !things.excludes_source()
                        && things.together.is_none()
                        && matches!(things.act, Act::Sacrifice | Act::Discard)
                }
                _ => false,
            })
            && life <= 1
            && chosen <= 1
    }

    /// CR 702.34a, 118.9: flashback for the recipient's own mana cost.
    pub fn granted_flashback() -> Self {
        Self {
            then: Some(crate::CastDeparture::Exile),
            ..Self::instead(ManaPrice::own())
        }
    }

    /// CR 118.9: "without paying its mana cost".
    pub fn free() -> Self {
        Self::instead(crate::ManaCost::default())
    }

    /// The mana paid in place of the mana cost, when that is all it states.
    pub fn stated_mana(&self) -> Option<&crate::ManaCost> {
        (self.price.fixed_mana()).filter(|_| self.replaces() && self.then.is_none())
    }

    /// CR 702.34a: the granted flashback, "equal to that card's mana cost".
    pub fn own_mana_flashback(&self) -> bool {
        *self == Self::granted_flashback()
    }
}

/// Who may play the cards a [`GrantPlay`](super::Verb::GrantPlay) names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayHolder {
    #[default]
    You,
    /// CR 701.65a: each card's own owner.
    Owner,
}

impl PlayHolder {
    pub fn is_you(&self) -> bool {
        *self == Self::You
    }
}

/// CR 400.7, 611.2: zone from which a play permission applies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayZone {
    #[default]
    Exile,
    OwnGraveyard,
    OwnLibraryTop,
}

/// CR 601.2i: an allowance is used when the authorized action completes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnUseLimit {
    pub maximum: u32,
    pub only_your_turn: bool,
}

impl PlayZone {
    pub fn is_exile(&self) -> bool {
        *self == Self::Exile
    }
}
