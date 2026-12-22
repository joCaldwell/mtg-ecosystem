//! CR 106.1b/4, 106.7, 119.4, 302.6, 602.5a, 605.1a/3a-c, 702.10c, 734.1-2,
//! 903.4a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
mod activate;
mod cancel;
mod children;
mod chosen_sacrifice;
mod options;
pub(super) use children::ManaChildren;
use chosen_sacrifice::ChosenSacrifice;
pub(in crate::engine) use options::{bound_spend_rule, rider_effect};
mod query;
pub(in crate::engine) use query::mana_root;
mod resolve;
use activation_payment::{BoundPayment, refresh_order, validate_order_representative};
use mtg_contracts::CounterMana;
use mtg_contracts::kir::{Amount, Node, Ref, SetExpr, Verb};
pub(super) use resolve::tap_mana_amount;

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
    /// CR 601.2b, 602.2b, 605.3a: announce the counter quantity before paying.
    CounterCount,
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
    selected: Vec<ObjectId>,
    order: Option<Vec<u8>>,
}
#[mtg_de::via_value]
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
    /// CR 605.4a: children match at production and wait through the riders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) children: Vec<PendingTrigger>,
    decision_id: u64,
    pub stage: ManaStage,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chosen_prefix: Vec<ObjectId>,
    /// The announced alternative of each printed hybrid symbol, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    hybrid: Vec<HybridPayment>,
    /// CR 601.2b, 602.2b: the announced number of counters to remove, from
    /// the counter announcement on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    counter_count: Option<Quantity>,
    /// CR 601.2f, 602.2b, 605.1a: the statics' changes to a priced ability,
    /// locked as the activation begins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost_lock: Option<costs::CostLock>,
    pub(super) resume: FrameLink,
    receipts: Vec<ManaActivationReceipt>,
    paid: Option<Box<ManaActivationReceipt>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    order: Option<ManaOrder>,
    /// CR 605.3b: the production named with the activation, used at the
    /// Color stage while it is still offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    preset: Option<Vec<Color>>,
}
impl ManaActivation {
    /// CR 605.3: bind the selected subjects and announced quantities at the order choice.
    pub(super) fn order_payment(&self, txn: &RulesTxn) -> Result<BoundPayment, String> {
        txn.bound_mana_payment(self, self.order.as_ref().ok_or("missing mana cost order")?)
    }

    /// CR 601.2h: objects chosen of the locked count, only at the tap stage.
    pub(super) fn tap_progress(&self) -> Option<(usize, u32)> {
        let cost = self.ability.costs.chosen()?;
        (self.stage == ManaStage::TapObject).then_some(())?;
        Some((self.chosen_prefix.len(), cost.locked_count().ok()?))
    }

    /// CR 601.2f, 602.2b: the fixed mana cost plus each announced hybrid
    /// color, after the locked changes; none for an ability without mana.
    fn payment_cost(&self) -> Result<Option<ManaCost>, String> {
        if self.ability.hybrid_mana.is_empty() && self.ability.costs.mana().is_none() {
            return Ok(None);
        }
        let mut cost = self.ability.costs.fixed_mana();
        for payment in &self.hybrid {
            payment.add_to(&mut cost);
        }
        costs::locked_activation_total(cost, self.cost_lock.as_ref()).map(Some)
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

    /// The source as its paid receipt kept it, once the costs are paid.
    pub(crate) fn paid_source(&self) -> Option<&ObjectBefore> {
        self.paid.as_deref().map(|paid| &paid.source)
    }

    /// The printed ability's index on [`Self::borrowed_from`] or the source;
    /// none for a quoted or intrinsic one.
    pub(crate) fn printed_index(&self) -> Option<u32> {
        self.slot.printed()
    }
    /// CR 607.2a: the exiled card this ability is borrowed from.
    pub(crate) fn borrowed_from(&self) -> Option<ObjectId> {
        self.slot.borrowed_from()
    }
    fn slot(&self) -> ManaSlot {
        self.slot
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
    Granted(ability_layers::GrantKey),
}
impl Default for ManaSlot {
    fn default() -> Self {
        Self::Printed(0)
    }
}
impl ManaSlot {
    pub(crate) fn identity(self) -> ManaAbilityIdentity<ObjectId, crate::EffectKey> {
        match self {
            Self::Printed(index) => ManaAbilityIdentity::Printed { index },
            Self::Granted(grant) => ManaAbilityIdentity::Granted { grant },
        }
    }
    fn is_first_printed(&self) -> bool {
        *self == Self::Printed(0)
    }
    /// The index of a printed ability, the source's own or borrowed.
    pub(crate) fn printed(self) -> Option<u32> {
        printed_mana_index(&self.identity())
    }
    fn borrowed_from(self) -> Option<ObjectId> {
        match self {
            Self::Granted(ability_layers::GrantKey::Borrowed { member, .. }) => Some(member),
            Self::Printed(_) | Self::Granted(_) => None,
        }
    }
}
/// CR 113.7a, 607.2a: the index of a printed mana ability on its own face:
/// the source's, or that of the exiled card it is borrowed from.
fn printed_mana_index(ability: &ManaAbilityIdentity<ObjectId, crate::EffectKey>) -> Option<u32> {
    match *ability {
        ManaAbilityIdentity::Printed { index }
        | ManaAbilityIdentity::Granted {
            grant:
                ability_layers::GrantKey::Borrowed {
                    position: mtg_view::BorrowedPosition::Mana { index },
                    ..
                },
        } => Some(index),
        ManaAbilityIdentity::Intrinsic { .. } | ManaAbilityIdentity::Granted { .. } => None,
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
    /// CR 113.7a, 712.15: the values whose ability was used; a transformed
    /// permanent's other face, or a copy, has different abilities.
    pub key: copiable_identity::ValuesKey,
    pub kind: ManaAbilityKind,
    pub index: u32,
    pub turn: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaidCounterRemoval {
    pub count: Quantity,
    pub event: Option<EventId>,
}

testkit_fields! {
    /// A receipt describes only this activation's production, spending and source
    /// costs. Reverse in LIFO order so a Signet refunds its input before the land
    /// receipt subtracts that mana. Existing zero entries keep their exact shape.
    #[mtg_de::via_value]
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct ManaActivationReceipt {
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
        pub credits: Vec<ManaCredit>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub pending_triggers: Vec<TriggerId>,
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        pub child_uses: BTreeSet<triggers::TriggerUse>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub own_tap: Option<EventId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub own_tap_facts: Option<Box<ObjectBefore>>,
        pub spent: BTreeMap<Color, Quantity>,
        /// CR 106.4, 734.1: the units of `spent` that were kept until end
        /// of turn, whose mark a reversal restores.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        pub spent_kept: BTreeMap<Color, Quantity>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub spent_restricted: Vec<RestrictedMana>,
        pub sacrificed: bool,
        /// Per-seat aliases already issued for the sacrificed incarnation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub sacrifice_handles: Option<Box<[Option<publish::StoredObjectHandle>; 4]>>,
        /// CR 701.21a, 734.1: the committed departure of a chosen permanent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub chosen_sacrifice: Option<Box<ChosenSacrifice>>,
        /// CR 602.2b, 605.3a: the exact simultaneous written tap payment.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub written_taps: Vec<WrittenTap>,
        /// CR 118.3, 605.3b: production reads the exact settled cost.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub counter_removal: Option<PaidCounterRemoval>,
        /// CR 107.14, 734.1. The payer and ability slot belong to this receipt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub energy_payment: Option<PaidEnergy>,
        /// CR 605.3a: the ability this receipt's activation used.
        pub ability: ManaAbilityIdentity<ObjectId, crate::EffectKey>,
        /// CR 734.1: every actual its costs published. A reversal removes
        /// the triggers and watcher firings of exactly these occurrences.
        pub cost_events: Vec<EventId>,
        /// CR 614.6, 734.1: what replaced one of its costs' events did
        /// something else, which no inverse undoes.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub replaced: bool,
        /// CR 734.1: the settled activation includes a change without an
        /// exact inverse, so reversal keeps the whole payment set.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        pub kept: bool,
        /// CR 734.1: the ledger change its costs published, whose exact
        /// inverse a reversal applies.
        #[serde(default, skip_serializing_if = "LedgerDelta::is_empty")]
        pub ledger: LedgerDelta,
    }

}

testkit_fields! {
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct PaidEnergy {
        pub amount: Quantity,
        pub event: EventId,
    }
}

testkit_fields! {
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct WrittenTap {
        pub object: ObjectId,
        pub event: EventId,
        /// The source already has its own frozen row in the receipt.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub before: Option<Box<ObjectBefore>>,
    }
}

/// The credited buckets and pool shape immediately before this occurrence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaCredit {
    pub occurrence: OccurrenceId,
    pub player: PlayerId,
    pub buckets: Vec<ManaBucket>,
    pub absent: BTreeSet<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child: Option<TriggerId>,
}

impl ManaActivationReceipt {
    // CR 701.21a, 734.1: the cost was a sacrifice even if a replacement
    // diverted its move. The published departure records the actual zone.
    fn sacrifice_destination(&self) -> Result<Option<Zone>, String> {
        if self.chosen_sacrifice.is_some() {
            return Ok(None);
        }
        let mut departures = self.ledger.records.iter().filter_map(|record| {
            if let (
                history_query::HistoryId::Actual(event),
                history_query::HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    to: Some(destination),
                    appearance,
                    ..
                },
            ) = (&record.id, &record.fact)
                && self.cost_events.contains(event)
                && record.player == self.player
                && appearance.controller == self.player
                && appearance.object == Some(self.source.object)
            {
                return Some(*destination);
            }
            None
        });
        let destination = departures.next();
        if departures.next().is_some() || self.sacrificed != destination.is_some() {
            return Err("mana receipt source sacrifice evidence".into());
        }
        if destination.is_some_and(|zone| {
            zone != Zone::Exile
                && zone
                    != Zone::Graveyard {
                        owner: self.source.owner,
                    }
        }) {
            return Err("mana receipt source sacrifice destination".into());
        }
        Ok(destination)
    }

    fn sacrificed_object(&self) -> Option<ObjectId> {
        self.chosen_sacrifice
            .as_deref()
            .map(|paid| paid.object)
            .or_else(|| self.sacrificed.then_some(self.source.object))
    }

    fn keeps_payment(&self, ability: &ManaAbility) -> bool {
        ability.costs.life().is_some()
            || !ability.riders.is_empty()
            || self.replaced
            // CR 731.3a: its cards were put in an order.
            || self.sacrificed && !self.source.merged.is_empty()
            || self
                .chosen_sacrifice
                .as_ref()
                .is_some_and(|paid| paid.keeps_departure(self))
    }

    fn printed_index(&self) -> Option<u32> {
        printed_mana_index(&self.ability)
    }

    pub(super) fn retain_pending(&mut self, pending: &[PendingTrigger]) {
        self.pending_triggers = pending
            .iter()
            .filter(|trigger| self.affects_trigger(trigger))
            .map(|trigger| trigger.id)
            .collect();
    }

    fn affects_trigger(&self, trigger: &PendingTrigger) -> bool {
        trigger.caused_by_any(&self.cost_events)
            || self
                .credits
                .iter()
                .any(|credit| trigger.caused_by(&credit.occurrence))
    }

    pub(super) fn retain_production(
        &mut self,
        row: &OccurrenceResult,
        child: Option<TriggerId>,
    ) -> Result<(), String> {
        let production = row
            .actual
            .mana
            .as_ref()
            .and_then(|m| m.production.as_ref())
            .ok_or("missing committed mana production")?;
        let player = row
            .actual
            .player
            .ok_or("mana production has no recipient")?;
        let previous = row
            .before
            .players
            .iter()
            .find(|p| p.player == player)
            .ok_or("missing prior mana pool")?;
        let absent = production
            .buckets
            .iter()
            .filter(|bucket| {
                bucket.restriction.is_none() && !previous.mana.contains_key(&bucket.color)
            })
            .map(|bucket| bucket.color)
            .collect();
        self.credits.push(ManaCredit {
            occurrence: row.id.clone(),
            player,
            buckets: production.buckets.clone(),
            absent,
            child,
        });
        Ok(())
    }
}
/// The evidence a conditioned mana ability's receipt keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManaConditionEvidence {
    pub index: u32,
    pub check: ConditionEvidence,
}

impl RulesTxn {
    /// The printed ability the receipt names, read from the source's facts
    /// as the activation began; none for a granted one, or a source whose
    /// definition is gone.
    #[inline]
    fn mana_receipt_printed_ability(&self, receipt: &ManaActivationReceipt) -> Option<ManaAbility> {
        mana_receipt_printed_ability(self, receipt)
    }

    /// CR 605.3a, 734.1: the receipt names exactly the ability it used:
    /// that ability's tap evidence and condition evidence hold. A granted
    /// ability pays its own tap (`granted_mana_supported`).
    #[inline]
    fn validate_mana_receipt_ability(&self, receipt: &ManaActivationReceipt) -> Result<(), String> {
        validate_mana_receipt_ability(self, receipt)
    }
}

/// CR 113.7a: the face a receipt's printed ability is on: its source's as
/// it was activated, or that of the exiled card it is borrowed from.
fn mana_receipt_face<'txn>(
    txn: &'txn RulesTxn,
    receipt: &ManaActivationReceipt,
) -> Result<&'txn Definition, String> {
    match receipt.ability {
        ManaAbilityIdentity::Granted {
            grant: ability_layers::GrantKey::Borrowed { member, .. },
        } => txn.face_definition(copiable_identity::ValuesKey::of_card(member)),
        _ => txn.fact_definition(&receipt.source),
    }
}
fn mana_receipt_printed_ability(
    txn: &RulesTxn,
    receipt: &ManaActivationReceipt,
) -> Option<ManaAbility> {
    let index = receipt.printed_index()?;
    mana_receipt_face(txn, receipt)
        .ok()?
        .mana_abilities
        .get(index as usize)
        .cloned()
}
fn validate_mana_receipt_ability(
    txn: &RulesTxn,
    receipt: &ManaActivationReceipt,
) -> Result<(), String> {
    let printed = txn.mana_receipt_printed_ability(receipt);
    if receipt.energy_payment.as_ref().map(|p| &p.amount)
        != printed.as_ref().and_then(|a| a.costs.energy())
        || receipt.energy_payment.as_ref().is_some_and(|paid| {
            receipt.player != receipt.source.controller
                || receipt.source.tapped
                || receipt.cost_events.len() != 2
                || !receipt.cost_events.contains(&paid.event)
                || receipt.own_tap.as_ref().is_none_or(|tap| {
                    tap.occurrence == paid.event.occurrence
                        || tap.occurrence.batch != paid.event.occurrence.batch
                })
        })
    {
        return Err("mana receipt energy payment mismatch".into());
    }
    let named = match receipt.ability {
        ManaAbilityIdentity::Intrinsic { color } => {
            receipt.source.characteristics.has_type(CardKind::Land)
                && receipt
                    .source
                    .characteristics
                    .subtypes
                    .iter()
                    .any(|kind| basic_land_color(kind) == Some(color))
                && receipt.own_tap.is_some()
                && !receipt.sacrificed
                && receipt.counter_removal.is_none()
                && receipt.written_taps.is_empty()
                && receipt.chosen_sacrifice.is_none()
        }
        ManaAbilityIdentity::Printed { index }
        | ManaAbilityIdentity::Granted {
            grant:
                ability_layers::GrantKey::Borrowed {
                    position: mtg_view::BorrowedPosition::Mana { index },
                    ..
                },
        } => {
            match mana_receipt_face(txn, receipt) {
                Ok(definition) => {
                    definition
                        .mana_abilities
                        .get(index as usize)
                        .is_some_and(|ability| {
                            ability.taps_source() == receipt.own_tap.is_some()
                                && ability
                                    .costs
                                    .has_source_object_cost(ChosenCostAction::Sacrifice)
                                    == receipt.sacrificed
                                && txn.mana_receipt_tap_matches(ability, receipt)
                                && counter_removal_receipt_matches(ability, receipt)
                                && if let Some(paid) = &receipt.chosen_sacrifice {
                                    paid.matches_ability(txn, ability, receipt)
                                } else {
                                    ability.costs.chosen().is_none_or(|cost| {
                                        cost.action != ChosenCostAction::Sacrifice
                                    })
                                }
                                && receipt.kept == receipt.keeps_payment(ability)
                        })
                }
                // A ceased token keeps no definition to compare with.
                Err(_) => txn.current(receipt.source.object).is_err(),
            }
        }
        // CR 113.7a, 602.2: the grant read from its grantor, never from the
        // holder, which a sacrifice cost may have moved. A grantor that left
        // since keeps no definition to compare the holder's sacrifice with.
        ManaAbilityIdentity::Granted { grant } => {
            let granted = ability_layers::grant_origin(txn, grant).and_then(|(key, grant)| {
                crate::query::granted_ability(txn.face_definition(key)?, &grant)
            });
            let sacrifice = match granted {
                Ok(ability_layers::GrantedRef::Mana(ability)) => Some(
                    ability
                        .costs
                        .has_source_object_cost(ChosenCostAction::Sacrifice),
                ),
                _ => None,
            };
            let grantor_left = grant.grantor().is_some_and(|g| txn.current(*g).is_err());
            sacrifice.map_or(grantor_left, |sacrifice| sacrifice == receipt.sacrificed)
                && receipt.own_tap.is_some()
                && receipt.counter_removal.is_none()
                && receipt.written_taps.is_empty()
                && receipt.chosen_sacrifice.is_none()
        }
    };
    // A use row and condition evidence name a printed ability only: no
    // admitted quote has an activation restriction or condition, so a
    // quoted ability records neither.
    if !named
        || receipt
            .condition
            .as_ref()
            .is_some_and(|e| Some(e.index) != receipt.printed_index())
        || receipt
            .ability_use
            .is_some_and(|k| Some(k.index) != receipt.printed_index())
        || (receipt.previously_used && receipt.printed_index().is_none())
    {
        return Err("mana receipt ability evidence".into());
    }
    Ok(())
}

/// The order determines which balance the tap could see. Exact cost events,
/// forward balances and credited amounts are also authenticated by replay,
/// including external mana replacements and any triggered mana children.
/// The paid count, cost events, forward balance and credited colors agree
/// with the ability's chosen counter removal (CR 601.2b, 601.2h, 602.2b).
/// With `{T}` the tap's facts see the balance the removal left, if the
/// removal came first; with a fixed mana cost the spent mana is one more
/// cost event.
fn counter_removal_receipt_matches(ability: &ManaAbility, receipt: &ManaActivationReceipt) -> bool {
    let (Some(cost), Some(paid)) = (
        ability.costs.chosen_counter_removal(),
        &receipt.counter_removal,
    ) else {
        return ability.costs.chosen_counter_removal().is_none()
            && receipt.counter_removal.is_none();
    };
    let Some(colors) = ability.production.counter_removal_colors() else {
        return false;
    };
    let tap = match (
        ability.taps_source(),
        &receipt.own_tap,
        &receipt.own_tap_facts,
    ) {
        (true, Some(tap), Some(facts)) => Some((tap, facts)),
        (false, None, None) => None,
        _ => return false,
    };
    let pays_mana = ability.costs.mana().is_some();
    let spent = !receipt.spent.is_empty() || !receipt.spent_restricted.is_empty();
    let mut balance = receipt.source.counter_balance(Some(&cost.kind));
    if paid.count < *cost.amount.minimum()
        || paid.count > balance
        || receipt.source.controller != receipt.player
        || receipt.source.zone != Zone::Battlefield
        || (tap.is_some() && receipt.source.tapped)
        || (spent && !pays_mana)
    {
        return false;
    }
    let fixed_events = usize::from(tap.is_some()) + usize::from(spent);
    let valid = match &paid.event {
        None => {
            paid.count == Quantity::zero()
                && receipt.credits.is_empty()
                && receipt.cost_events.len() == fixed_events
        }
        Some(event) => {
            if paid.count == Quantity::zero()
                || tap.is_some_and(|(tap, _)| {
                    event.occurrence == tap.occurrence
                        || event.occurrence.batch != tap.occurrence.batch
                })
                || !receipt.cost_events.contains(event)
                || receipt.cost_events.len() != fixed_events + 1
            {
                return false;
            }
            if tap.is_some_and(|(tap, _)| event < tap) {
                balance.subtract(&paid.count);
            }
            // A split or one-color count waits uncredited for its choice.
            receipt.credits.first().map_or(
                matches!(
                    ability.production,
                    ManaProduction::Combination { .. } | ManaProduction::Choose { .. }
                ),
                |credit| {
                    let mut buckets = credit.buckets.iter().map(|b| b.color);
                    let first = buckets.clone().next();
                    !credit.buckets.is_empty()
                        && buckets.all(|color| {
                            colors.colors().contains(&color)
                                && (matches!(colors, CounterMana::EachOf(_))
                                    || Some(color) == first)
                        })
                },
            )
        }
    };
    valid && tap.is_none_or(|(_, facts)| facts.counter_balance(Some(&cost.kind)) == balance)
}
