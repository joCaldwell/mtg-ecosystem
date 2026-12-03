//! CR 106.1b/4, 106.7, 119.4, 302.6, 602.5a, 605.1a/3a-c, 702.10c, 733.1-2,
//! 903.4a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
mod activate;
mod query;
mod resolve;
use activation_payment::{BoundPayment, refresh_order, validate_order_representative};
use mtg_contracts::kir::{Amount, Node, Ref, SetExpr, Verb};

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManaSourceScope {
    Intrinsic,
    Mixed,
}

// Four Healers plus eight once-only sacrifice-draw artifact activations.
// Mana activations add no stack entries (605.3b). No recursion returns artifacts.

pub fn zero_mana_cost() -> ManaCost {
    ManaCost {
        generic: Quantity::zero(),
        colored: vec![],
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManaStage {
    /// CR 107.4e, 602.2b, 605.3a: hybrid symbols are announced before the
    /// nested payment.
    Hybrid,
    TapObject,
    Payment,
    Spend,
    Color,
    Order,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManaOrder {
    spending: BTreeMap<Color, Quantity>,
    restricted: Vec<RestrictedMana>,
    selected: Option<ObjectId>,
    order: Option<Vec<u8>>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaActivation {
    pub(super) player: PlayerId,
    pub source: ObjectId,
    /// CR 605.3a: which of the source's printed (or, when `granted`,
    /// granted) mana abilities this is.
    #[serde(default, skip_serializing_if = "is_zero")]
    index: u32,
    /// CR 113.10a: the ability is one a battlefield static grants the source.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    granted: bool,
    pub(super) ability: ManaAbility,
    /// CR 608.2c: the next rider to perform once the mana is added.
    #[serde(default, skip_serializing_if = "is_zero")]
    rider: u32,
    decision_id: u64,
    pub stage: ManaStage,
    /// The announced alternative of each printed hybrid symbol, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hybrid: Vec<HybridPayment>,
    pub(super) resume: FrameLink,
    receipts: Vec<ManaActivationUndo>,
    paid: Option<Box<PermanentManaUndo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    order: Option<ManaOrder>,
}
impl ManaActivation {
    /// CR 601.2f, 602.2b: the fixed mana cost plus each announced hybrid
    /// color.
    fn payment_cost(&self) -> Option<ManaCost> {
        if self.ability.hybrid_mana.is_empty() {
            return self.ability.costs.mana().cloned();
        }
        let mut cost = self.ability.costs.fixed_mana();
        for payment in &self.hybrid {
            payment.add_to(&mut cost);
        }
        Some(cost)
    }

    /// The announcement names one allowed alternative per printed symbol,
    /// and exists exactly after the hybrid stage.
    fn hybrid_bound(&self) -> bool {
        let symbols = &self.ability.hybrid_mana;
        if self.stage == ManaStage::Hybrid || symbols.is_empty() {
            return self.hybrid.is_empty()
                && (self.stage == ManaStage::Hybrid) != symbols.is_empty();
        }
        // CR 107.4e, 605.3a: only two-color hybrid is admitted on a mana
        // ability; any other alternative is an invariant failure.
        symbols.len() == self.hybrid.len()
            && symbols.iter().zip(&self.hybrid).all(|(symbol, payment)| {
                payment.color().is_some()
                    && symbol.colors.contains(payment)
                    && symbol.colors.iter().all(|c| c.color().is_some())
            })
    }

    /// The printed ability's index; none for a granted one.
    pub(crate) fn printed_index(&self) -> Option<u32> {
        (!self.granted).then_some(self.index)
    }
    fn slot(&self) -> ManaSlot {
        if self.granted {
            ManaSlot::Granted(self.index)
        } else {
            ManaSlot::Printed(self.index)
        }
    }

    /// CR 733.1: a player may reverse a legal mana ability, so reversal is
    /// offered only for an ability whose whole effect a receipt restores.
    /// Life payments and riders (damage, life gain) are kept.
    fn reversible(&self) -> bool {
        self.ability.riders.is_empty()
            && self.ability.costs.life().is_none()
            // CR 733.1: a chosen permanent may have entered its owner's
            // library instead of dying. The undo receipt has no inverse
            // for a departure of a chosen object.
            && !self.ability.costs.chosen().is_some_and(|cost| cost.action == ChosenCostAction::Sacrifice)
    }

    fn cause(&self) -> BatchCause {
        BatchCause::ManaActivation {
            decision_id: self.decision_id,
            player: self.player,
            source: self.source,
        }
    }
}

/// CR 113.10a, 605.3a: one of an object's current mana abilities: printed on
/// it, or granted by a battlefield static (in the granting effects'
/// timestamp order, CR 613.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ManaSlot {
    Printed(u32),
    Granted(u32),
}
impl ManaSlot {
    pub(crate) fn identity(self) -> ManaAbilityIdentity {
        match self {
            Self::Printed(index) => ManaAbilityIdentity::Printed { index },
            Self::Granted(index) => ManaAbilityIdentity::Granted { index },
        }
    }
}
/// CR 602.5b: restriction belongs to the ability on this incarnation, across
/// control changes, during each player's turn. Index zero reserves the eventual
/// selector without expanding the singleton public action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManaAbilityKind {
    Mana,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaAbilityUse {
    pub source: ObjectId,
    /// CR 712.18: the face whose ability was used; a transformed permanent's
    /// other face has different abilities.
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
    pub kind: ManaAbilityKind,
    pub index: u32,
    pub turn: u64,
}
testkit_fields! {
    /// A receipt describes only this activation's production, spending and source
    /// costs. Reverse in LIFO order so a Signet refunds its input before the land
    /// receipt subtracts that mana. Existing zero entries keep their exact shape.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct PermanentManaUndo {
        pub player: PlayerId,
        pub source: ObjectBefore,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub ability_use: Option<ManaAbilityUse>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub previously_used: bool,
        /// CR 602.5, 605.3a: printed mana ability `index` read its
        /// "Activate only if" condition as the activation began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub condition: Option<ManaConditionEvidence>,
        pub produced: BTreeMap<Color, Quantity>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub produced_restricted: Vec<RestrictedMana>,
        pub spent: BTreeMap<Color, Quantity>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub spent_restricted: Vec<RestrictedMana>,
        pub absent: BTreeSet<Color>,
        pub sacrificed: bool,
        /// The exact extra object the written tap cost used. It was untapped
        /// before the activation, and a reversal never follows its successor.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub tapped_other: Option<ObjectId>,
        /// CR 733.1: every actual its costs published. A reversal removes
        /// the triggers and watcher firings of exactly these occurrences.
        pub cost_events: Vec<EventId>,
        /// CR 733.1: the activation paid life or performed riders, so it is
        /// kept rather than reversed.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub kept: bool,
        /// CR 733.1: the ledger change its costs published, whose exact
        /// inverse a reversal applies.
        #[serde(default, skip_serializing_if = "LedgerDelta::is_empty")]
        pub ledger: LedgerDelta,
    }

}

/// The evidence a conditioned mana ability's receipt keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaConditionEvidence {
    pub index: u32,
    pub check: ConditionEvidence,
}

/// CR 733.1: whether every receipt can be reversed. A set with a kept
/// activation is kept whole, which the bounded keep-all/undo-all choice
/// allows: no reversed ability's mana was spent on a kept one.
pub(super) fn reversible_receipts(receipts: &[ManaActivationUndo]) -> bool {
    receipts
        .iter()
        .all(|r| r.permanent.as_ref().is_none_or(|p| !p.kept))
}
