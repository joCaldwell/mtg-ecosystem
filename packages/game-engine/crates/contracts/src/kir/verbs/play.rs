use super::*;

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

/// CR 118.9: the mana a permission's alternative cost pays instead of the
/// card's mana cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PermissionMana {
    /// "equal to that card's mana cost": the cast face's own mana cost.
    OwnManaCost,
    /// A stated cost; {0} when the alternative names only other terms.
    Cost(crate::ManaCost),
}

/// CR 118.9, 601.2f-h: what a cast from its owner's graveyard, library top or
/// exile, or a free one ([`PermissionCost::free`]), pays under a play permission. An
/// `alternative` replaces the mana cost; without one, `terms` are paid in
/// addition to it. CR 702.34a: `exile_on_leave` exiles the spell whenever it
/// would leave the stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermissionCost {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<PermissionMana>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terms: Vec<crate::CostTerm>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub exile_on_leave: bool,
}

impl PermissionCost {
    /// CR 118.9, 601.2f-h: own or stated mana (no X, hybrid or {C}), or
    /// added terms only; then at most one positive life payment and one
    /// chosen sacrifice or discard, the terms such a cast pays. Only
    /// an alternative exiles the spell (CR 702.34a).
    pub(crate) fn valid(&self) -> bool {
        let mana = match &self.alternative {
            None => !self.terms.is_empty() && !self.exile_on_leave,
            Some(PermissionMana::OwnManaCost) => true,
            Some(PermissionMana::Cost(mana)) => {
                !mana.generic.is_negative() && !mana.colored.contains(&crate::Color::C)
            }
        };
        let (mut life, mut chosen) = (0, 0);
        mana && self.terms.iter().all(|term| match term {
            crate::CostTerm::PayLife { amount } => {
                life += 1;
                *amount > crate::Quantity::zero()
            }
            crate::CostTerm::Object {
                cost: crate::ObjectCost::Chosen(cost),
            } => {
                chosen += 1;
                cost.valid()
                    && !cost.another
                    && cost.minimum_power.is_none()
                    && matches!(
                        cost.action,
                        crate::ChosenCostAction::Sacrifice | crate::ChosenCostAction::Discard
                    )
            }
            _ => false,
        }) && life <= 1
            && chosen <= 1
    }

    /// CR 702.34a, 118.9: flashback for the recipient's own mana cost.
    pub fn granted_flashback() -> Self {
        Self {
            alternative: Some(PermissionMana::OwnManaCost),
            terms: vec![],
            exile_on_leave: true,
        }
    }

    /// CR 118.9: "without paying its mana cost".
    pub fn free() -> Self {
        Self::mana(crate::ManaCost {
            generic: crate::Quantity::zero(),
            colored: vec![],
        })
    }

    /// CR 118.9: "for [mana] rather than its mana cost".
    pub fn mana(cost: crate::ManaCost) -> Self {
        Self {
            alternative: Some(PermissionMana::Cost(cost)),
            terms: vec![],
            exile_on_leave: false,
        }
    }

    /// The mana paid in place of the mana cost, when that is all it states.
    pub fn stated_mana(&self) -> Option<&crate::ManaCost> {
        match &self.alternative {
            Some(PermissionMana::Cost(mana)) if self.terms.is_empty() && !self.exile_on_leave => {
                Some(mana)
            }
            _ => None,
        }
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

/// CR 118.9, 601.2b, 601.2f: what a resolution cast pays in place of its
/// mana cost. Any alternative excludes every other alternative cost
/// (CR 118.9a); additional costs and increases still apply (CR 118.9d).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cost", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayCost {
    #[default]
    Printed,
    /// "Without paying its mana cost": X is 0 (CR 107.3b).
    Free,
    /// "By paying [mana] rather than its mana cost"; the alternative
    /// includes no X, so X is 0 (CR 107.3b).
    Alternative { mana: crate::ManaCost },
}

impl PlayCost {
    pub fn is_printed(&self) -> bool {
        *self == Self::Printed
    }

    pub fn is_free(&self) -> bool {
        *self == Self::Free
    }
}
