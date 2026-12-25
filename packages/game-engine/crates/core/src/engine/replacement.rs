//! Replacement before commit: destruction shields, destination redirects and
//! static quantity changes to draws, life, mills, tokens and counters (CR
//! 119.10, 121.2a, 614.1a, 614.5, 614.6, 614.16, 616.1, 701.19, 702.84a).
//! The proposal (the instruction's count, a permanent's entry counters, a
//! cost's loyalty) stays the original fact. Each leaf reads the live
//! replacement instances on the common prior battlefield, applies each
//! eligible instance once (CR 614.5), recomputes eligibility after every
//! application (CR 616.1f, 616.2) and commits the transformed count in the
//! same atomic group, recording the applied instances as lineage. Nothing is
//! repaired after commit.
//!
//! When the eligible effects do not commute (an addition and a
//! multiplication), the affected player or controller chooses which applies
//! next (CR 616.1, 616.1e). Simultaneous choosers act in APNAP order (CR
//! 101.4, 616.1). The rule step that reached the choice is
//! discarded unwritten; a `Frame::ReplacementOrder` asks the question and,
//! once answered, replays that same step with every answer given so far.
//! Effects of one kind commute and leave the same effects eligible afterward,
//! so they apply in instance order without a question.
//!
//! Modules:
//! - `body`: execution of replacement-effect instruction bodies.
//! - `bound`: bound permanent and player references for installed replacements.
//! - `invariants`: restore invariants for suspended replacement-order frames.
//! - `matching`: active replacement enumeration, rule readers, and permanent matching.
//! - `merged`: merged-permanent zone departure ordering.
//! - `movement`: zone-move replacement offers, entry rules, and move settlement.
//! - `order`: replacement-order suspension, decision building, answer parsing, and replay.
//! - `quantity`: counted-event replacement settlement (draws, life, mills, counters, mana).
//! - `tokens`: token-creation replacement settlement.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{CounterKind, EntryChoice, EventChange, ReplacedEvent, ReplacedKind};
pub mod body;
mod bound;
mod invariants;
mod matching;
mod merged;
mod movement;
mod order;
mod quantity;
mod tokens;
pub use bound::{Bindings, Bound};
pub(super) use bound::{bind, installed};
use invariants::validate_replacement_order;
pub(super) use matching::{
    ActiveReplacement, LiveRule, Reader, active_replacements, applied_replacement, binds_permanent,
    installed_replacements, live_replacements, live_rule, live_rules, unnamed_rest,
    watches_permanent,
};
pub(super) use merged::settle_merged;
pub use movement::MoveOffer;
pub(super) use movement::{EntryGiver, entry_rules, paid_move_destination, settle_move};
pub(super) use order::commander_answers;
use order::{
    chosen_on_entry, defer_replacement, entry_copy, order_answer, recorded_token_entry_answer,
    replacement_answer, replacement_candidates, replacement_order_request, replacement_order_step,
    replacement_resume, revalidate_replacement_departure, suspend_for_replacement_order,
    token_entry_answer,
};
use quantity::{
    apply_life_gain, apply_life_loss, has_counter_rules, live_quantity_rules, record_quantity,
    replace_life_gain, replace_life_loss, replace_quantity,
};
pub(super) use quantity::{replace_draw, replace_entry_quantity};
pub(super) use tokens::{TokenRow, token_quantities};

/// Choose one of the effects eligible for this member of the event (CR
/// 614.5, 616.1e). The caller offers the applicable effects for the current
/// state and invokes this again after applying the chosen effect (616.1f).
pub(super) fn next_replacement<C, K: PartialEq>(
    candidates: impl IntoIterator<Item = C>,
    applied: &[K],
    key: impl Fn(&C) -> K,
    choose: impl FnOnce(&[C]) -> Result<usize, RuleError>,
) -> Result<Option<C>, RuleError> {
    let mut eligible = candidates
        .into_iter()
        .filter(|candidate| !applied.contains(&key(candidate)))
        .peekable();
    let Some(first) = eligible.next() else {
        return Ok(None);
    };
    if eligible.peek().is_none() {
        return Ok(Some(first));
    }
    let mut eligible: Vec<_> = std::iter::once(first).chain(eligible).collect();
    let index = choose(&eligible)?;
    if index >= eligible.len() {
        return Err("replacement answer outside its offer".into());
    }
    Ok(Some(eligible.swap_remove(index)))
}

#[derive(Clone, Copy)]
pub(super) enum QuantityMember<'a> {
    DrawCard {
        player: PlayerId,
        first_in_draw_step: bool,
        inherited: &'a [ReplacementKey],
    },
    GainLife {
        player: PlayerId,
        source: Option<ObjectId>,
    },
    LoseLife {
        player: PlayerId,
    },
    Mill {
        player: PlayerId,
    },
    /// CR 122.6: `holder` is the player or the incarnation that will hold
    /// them, and `shown` the object its controller can see while choosing.
    Counters {
        holder: TargetEntity,
        /// CR 108.4: who controls the permanent, or the player themself;
        /// absent for a card outside the battlefield.
        controller: Option<PlayerId>,
        /// CR 122.6a: the player who puts them there.
        placer: Option<PlayerId>,
        counter: &'a CounterKind,
        shown: Option<ObjectId>,
        damage_source: Option<ObjectId>,
        /// CR 614.12: the state that shows the holder as it will exist, if
        /// not the current one.
        seen: Option<&'a RulesTxn>,
    },
    /// A positive bucket from a proved own-tap mana activation (CR 106.12).
    Mana {
        source: ObjectId,
        activator: PlayerId,
        recipient: PlayerId,
    },
}

/// A pending replacement choice (CR 616.1) or an entry question (CR 614.12).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderRequest {
    pub chooser: PlayerId,
    pub holder: TargetEntity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<ObjectId>,
    pub choice: ReplacementChoice,
}

impl OrderRequest {
    pub(super) fn object(&self) -> Option<ObjectId> {
        match self.holder {
            TargetEntity::Object { object } => Some(object),
            TargetEntity::Player { .. } => None,
        }
    }
}

/// CR 616.1: distinguish simultaneous gains by source, just as for
/// damage counters. A draw is always a single event for its chooser.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "member", rename_all = "snake_case", deny_unknown_fields)]
pub enum QuantityOrder {
    Counters {
        counter: CounterKind,
        amount: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        damage_source: Option<ObjectId>,
    },
    GainLife {
        amount: Quantity,
        source: Option<ObjectId>,
    },
    LoseLife {
        amount: Quantity,
    },
    Mill {
        amount: Quantity,
    },
    Draw,
    /// CR 111.1: one creation's tokens, ordered by their creator.
    Tokens,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementChoice {
    Order {
        detail: QuantityOrder,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        applied: Vec<ReplacementKey>,
        offered: Vec<ReplacementKey>,
        /// CR 616.1: each of them is a "you may", so none need apply.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        optional: bool,
    },
    Entry {
        asked: EntryChoice,
    },
    /// CR 707.5, 614.1c: which permanent the entrant enters as a copy of,
    /// among `candidates` (the matching permanents on the battlefield before
    /// the entry); with `optional`, none. `copying`: the original whose
    /// copied "enters as a copy" rule asks, once the entrant is a copy of it
    /// (CR 614.12); none for the entrant's own rule.
    EntryCopy {
        candidates: Vec<ObjectId>,
        optional: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copying: Option<ObjectId>,
    },
    Move {
        offer: MoveOffer,
    },
    /// CR 303.4f, 614.12a: a card-entry question about a token being
    /// created, asked with the move loop's questions.
    EntryQuestion {
        question: kir::EntryQuestion,
    },
    /// CR 616.1: which of a regeneration shield, the permanent's shield
    /// counters (CR 122.1c) and the static rules protecting it (CR 701.19b,
    /// 702.89a) replaces its destruction.
    Destroy {
        offered: Vec<EffectKey>,
    },
    /// CR 731.3a-b: the order in which `zone` takes the cards that were one
    /// merged permanent.
    Arrange {
        cards: Vec<ObjectId>,
        zone: Zone,
    },
}

impl ReplacementChoice {
    /// The replacement effects the player chooses among.
    pub(super) fn offered_effects(&self) -> Vec<EffectKey> {
        let effect = |key: &ReplacementKey| match key {
            ReplacementKey::Effect { effect } => Some(*effect),
            ReplacementKey::Rule { .. } => None,
        };
        match self {
            Self::Order { offered, .. } => offered.iter().filter_map(effect).collect(),
            Self::Move { offer } => (offer.candidates.iter())
                .filter_map(|candidate| effect(&candidate.key))
                .collect(),
            Self::Destroy { offered } => offered.clone(),
            _ => vec![],
        }
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementAnswer {
    /// None when the player lets the event happen as it is.
    Order {
        key: Option<ReplacementKey>,
    },
    Entry {
        picked: kir::Picked,
    },
    EntryCopy {
        original: Option<ObjectId>,
    },
    Move {
        key: Option<ReplacementKey>,
    },
    EntryQuestion {
        given: kir::EntryAnswer,
    },
    Destroy {
        effect: EffectKey,
    },
    /// First on top.
    Arrange {
        order: Vec<ObjectId>,
    },
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderAnswer {
    pub request: OrderRequest,
    pub chosen: ReplacementAnswer,
}

impl OrderRequest {
    /// Its possible answers, in the order offered. None are listed for the
    /// choices made as a permanent enters, which no payment waits for.
    pub(super) fn answers(&self) -> Vec<ReplacementAnswer> {
        match &self.choice {
            ReplacementChoice::Order {
                offered, optional, ..
            } => (offered.iter().copied().map(Some))
                .chain(optional.then_some(None))
                .map(|key| ReplacementAnswer::Order { key })
                .collect(),
            ReplacementChoice::Move { offer } if offer.commander_consent => {
                [Some(movement::COMMANDER), None]
                    .map(|key| ReplacementAnswer::Move { key })
                    .into()
            }
            ReplacementChoice::Move { offer } => (offer.candidates.iter())
                .map(|candidate| ReplacementAnswer::Move {
                    key: Some(candidate.key),
                })
                .collect(),
            ReplacementChoice::Destroy { offered } => (offered.iter())
                .map(|&effect| ReplacementAnswer::Destroy { effect })
                .collect(),
            ReplacementChoice::Arrange { cards, .. } => vec![ReplacementAnswer::Arrange {
                order: cards.clone(),
            }],
            ReplacementChoice::Entry { .. }
            | ReplacementChoice::EntryCopy { .. }
            | ReplacementChoice::EntryQuestion { .. } => vec![],
        }
    }
}

/// The suspended choice and the step it replays. `deferred` is the
/// authorized input that step had consumed; it is journaled already and is
/// handed back to the replayed step unchanged.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingOrder {
    /// Absent after a departure until replay derives the next live offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<OrderRequest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<OrderAnswer>,
    pub resume: FrameLink,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deferred: Option<Box<DeferredOrderInput>>,
}

impl PendingOrder {
    /// The input the step it replays had taken.
    pub(super) fn input(&self) -> Option<&PendingInput> {
        self.deferred.as_ref().map(|deferred| &deferred.input)
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeferredOrderInput {
    journal_index: usize,
    input: PendingInput,
}

/// The lineage of one replaced member: its original and committed counts
/// and the instances applied in order (CR 614.5, 614.16).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuantityApplication {
    /// The receiving incarnation for counters, or the source of a life gain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<ObjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter: Option<CounterKind>,
    pub original: Quantity,
    pub amount: Quantity,
    pub applied: Vec<ReplacementKey>,
}

/// A counted event as its replacements leave it, before it is committed.
pub(super) struct QuantitySettlement {
    pub(super) application: QuantityApplication,
    /// CR 614.6: what the effect that replaced it by nothing does instead.
    pub(super) body: Option<StackInstance>,
}

impl RulesTxn {
    /// The functioning quantity replacements on the battlefield, in instance
    /// order (CR 604.1, 611.3a).
    #[inline]
    fn live_quantity_rules(&self) -> Result<Vec<ActiveReplacement<'_>>, String> {
        live_quantity_rules(self)
    }

    /// Whether anything live replaces life gain.
    pub(super) fn life_gain_replaced(&self) -> Result<bool, String> {
        Ok(!active_replacements(self, &[ReplacedKind::GainLife])?.is_empty())
    }

    /// Whether a static replaces the placing of counters.
    #[inline]
    pub(super) fn has_counter_rules(&self) -> Result<bool, String> {
        has_counter_rules(self)
    }

    /// CR 614.5, 616.1: fold every eligible instance over `original`, once
    /// each, recomputing eligibility after each application. A member
    /// produced by an effect or by another replacement (CR 614.16) is
    /// `produced_by_effect`; after any application it is.
    #[inline]
    pub(super) fn replace_quantity(
        &self,
        member: QuantityMember<'_>,
        original: &Quantity,
        produced_by_effect: bool,
    ) -> Result<QuantityApplication, RuleError> {
        replace_quantity(self, member, original, produced_by_effect)
    }

    /// CR 119.10: settle one source's positive gain against the prior and
    /// commit it once, with its actual amount and replacement lineage.
    #[inline]
    pub(super) fn replace_life_gain(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        amount: &Quantity,
    ) -> Result<QuantitySettlement, RuleError> {
        replace_life_gain(self, player, source, amount)
    }

    #[inline]
    pub(super) fn apply_life_gain(
        &mut self,
        settled: QuantitySettlement,
    ) -> Result<LifeChange, String> {
        apply_life_gain(self, settled)
    }

    /// CR 119.4, 120.3a: settle one player's life loss against the prior,
    /// then commit it with its replacement lineage.
    #[inline]
    pub(super) fn replace_life_loss(
        &self,
        player: PlayerId,
        amount: &Quantity,
    ) -> Result<QuantityApplication, RuleError> {
        replace_life_loss(self, player, amount)
    }

    #[inline]
    pub(super) fn apply_life_loss(
        &mut self,
        settled: QuantityApplication,
    ) -> Result<LifeChange, String> {
        apply_life_loss(self, settled)
    }

    /// The recorded answer or a request to suspend the unwritten step.
    #[inline]
    pub(super) fn replacement_answer(
        &self,
        request: OrderRequest,
    ) -> Result<ReplacementAnswer, RuleError> {
        replacement_answer(self, request)
    }

    /// Some rule routines still return text on failure. Carry the request on
    /// their private stage while the error unwinds; it is never game state.
    /// Callers propagate this error out of the stage immediately.
    #[inline]
    pub(super) fn defer_replacement<T>(
        &mut self,
        result: Result<T, RuleError>,
    ) -> Result<T, String> {
        defer_replacement(self, result)
    }

    /// CR 707.5: the permanent `holder` enters as a copy of, or a request
    /// to suspend for the choice.
    #[inline]
    pub(super) fn entry_copy(
        &self,
        holder: ObjectId,
        chooser: PlayerId,
        candidates: Vec<ObjectId>,
        optional: bool,
        copying: Option<ObjectId>,
    ) -> Result<Option<ObjectId>, RuleError> {
        entry_copy(self, holder, chooser, candidates, optional, copying)
    }

    #[inline]
    pub(super) fn chosen_on_entry(
        &self,
        holder: ObjectId,
        chooser: PlayerId,
        shown: Option<ObjectId>,
        choice: EntryChoice,
    ) -> Result<kir::Picked, RuleError> {
        chosen_on_entry(self, holder, chooser, shown, choice)
    }

    /// CR 614.12a: the answer to one card-entry question about the token
    /// `holder` as it is created, or a request to suspend for it.
    #[inline]
    pub(super) fn token_entry_answer(
        &self,
        holder: ObjectId,
        chooser: PlayerId,
        question: kir::EntryQuestion,
    ) -> Result<kir::EntryAnswer, RuleError> {
        token_entry_answer(self, holder, chooser, question)
    }

    /// The answer already given to that question while this step replays.
    #[inline]
    pub(super) fn recorded_token_entry_answer(
        &self,
        holder: ObjectId,
        chooser: PlayerId,
        question: kir::EntryQuestion,
    ) -> Option<kir::EntryAnswer> {
        recorded_token_entry_answer(self, holder, chooser, question)
    }

    #[inline]
    fn replacement_candidates(
        &self,
        request: &OrderRequest,
    ) -> Result<Vec<Candidate<Rules>>, String> {
        replacement_candidates(self, request)
    }

    /// The member's counts and instances, recorded for the committing leaf.
    #[inline]
    pub(super) fn record_quantity(&mut self, application: QuantityApplication) {
        record_quantity(self, application)
    }

    /// CR 616.1: the affected player or controller picks the next instance.
    /// Only a visible affected object is shown in the choice slot.
    #[inline]
    pub(super) fn replacement_order_request(
        &self,
        order: &PendingOrder,
    ) -> Result<Option<Decision<Rules>>, String> {
        replacement_order_request(self, order)
    }

    #[inline]
    fn order_answer(request: &OrderRequest, input: &PendingInput) -> Result<OrderAnswer, String> {
        order_answer(request, input)
    }

    #[inline]
    fn replacement_resume(&mut self, link: FrameLink) -> Result<Frame, RuleError> {
        replacement_resume(self, link)
    }

    /// Replay the suspended step with the answers and input it still owns.
    #[inline]
    pub(super) fn replacement_order_step(&mut self, order: PendingOrder) -> Result<(), RuleError> {
        replacement_order_step(self, order)
    }

    /// CR 800.4a, 616.1: leaving removes objects and can end control effects.
    /// Replay the unwritten step against that battlefield before offering any
    /// further choices. Preserve answers whose remaining offer still matches.
    #[inline]
    pub(super) fn revalidate_replacement_departure(&mut self) -> Result<(), String> {
        revalidate_replacement_departure(self)
    }

    /// The installing half of a suspension: on the committed state, keep the
    /// step's frame and input and ask `request`.
    #[inline]
    pub(in crate::engine) fn suspend_for_replacement_order(
        &mut self,
        request: OrderRequest,
    ) -> Result<(), RuleError> {
        suspend_for_replacement_order(self, request)
    }

    /// A suspended order names live, distinct battlefield instances and a
    /// deferred input the journal already holds (CR 616.1).
    #[inline]
    pub(super) fn validate_replacement_order(&self) -> Result<(), String> {
        validate_replacement_order(self)
    }
}
