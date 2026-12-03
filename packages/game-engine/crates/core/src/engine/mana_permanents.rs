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
    /// CR 605.3a: which of the source's mana abilities this is.
    #[serde(default, skip_serializing_if = "ManaSlot::is_first_printed")]
    slot: ManaSlot,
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
        self.slot.printed()
    }
    fn slot(&self) -> ManaSlot {
        self.slot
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
/// it, or granted by a battlefield static and named by its grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSlot {
    Printed(u32),
    Granted(mtg_view::GrantedAbilityId<ObjectId>),
}
impl Default for ManaSlot {
    fn default() -> Self {
        Self::Printed(0)
    }
}
impl ManaSlot {
    pub(crate) fn identity(self) -> ManaAbilityIdentity<ObjectId> {
        match self {
            Self::Printed(index) => ManaAbilityIdentity::Printed { index },
            Self::Granted(grant) => ManaAbilityIdentity::Granted { grant },
        }
    }
    fn is_first_printed(&self) -> bool {
        *self == Self::Printed(0)
    }
    pub(crate) fn printed(self) -> Option<u32> {
        match self {
            Self::Printed(index) => Some(index),
            Self::Granted(_) => None,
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
        /// CR 602.2b, 605.3a: another permanent the written tap used, as
        /// the activation began; restore tests the cost's filter against it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub tapped_other_before: Option<Box<ObjectBefore>>,
        /// CR 605.3a: the ability this receipt's activation used.
        #[serde(default, skip_serializing_if = "ManaSlot::is_first_printed")]
        pub slot: ManaSlot,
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

impl RulesTxn {
    /// The printed ability the receipt names, read from the source's facts
    /// as the activation began; none for a granted one, or a source whose
    /// definition is gone.
    #[inline]
    fn mana_receipt_printed_ability(&self, receipt: &PermanentManaUndo) -> Option<ManaAbility> {
        mana_receipt_printed_ability(self, receipt)
    }

    /// CR 605.3a, 733.1: the receipt names exactly the ability it used:
    /// that ability's tap evidence and condition evidence hold. A granted
    /// ability has no written tap (`granted_mana_supported`).
    #[inline]
    fn validate_mana_receipt_ability(&self, receipt: &PermanentManaUndo) -> Result<(), String> {
        validate_mana_receipt_ability(self, receipt)
    }
}

fn mana_receipt_printed_ability(
    txn: &RulesTxn,
    receipt: &PermanentManaUndo,
) -> Option<ManaAbility> {
    let before = &receipt.source;
    let index = receipt.slot.printed()?;
    txn.fact_definition(before.object, before.transforms, before.face_down)
        .ok()?
        .mana_abilities
        .get(index as usize)
        .cloned()
}
fn validate_mana_receipt_ability(
    txn: &RulesTxn,
    receipt: &PermanentManaUndo,
) -> Result<(), String> {
    let named = match receipt.slot {
        ManaSlot::Granted(_) => {
            receipt.tapped_other.is_none() && receipt.tapped_other_before.is_none()
        }
        ManaSlot::Printed(index) => {
            let before = &receipt.source;
            match txn.fact_definition(before.object, before.transforms, before.face_down) {
                Ok(definition) => definition
                    .mana_abilities
                    .get(index as usize)
                    .is_some_and(|ability| txn.mana_receipt_tap_matches(ability, receipt)),
                // A ceased token keeps no definition to compare with.
                Err(_) => txn.current(before.object).is_err(),
            }
        }
    };
    // A use row and condition evidence name a printed ability only: no
    // admitted grant has an activation restriction or condition, so a
    // granted activation records neither.
    if !named
        || receipt
            .condition
            .as_ref()
            .is_some_and(|e| Some(e.index) != receipt.slot.printed())
        || receipt
            .ability_use
            .is_some_and(|k| Some(k.index) != receipt.slot.printed())
        || (receipt.previously_used && receipt.slot.printed().is_none())
    {
        return Err("mana receipt ability evidence".into());
    }
    Ok(())
}
