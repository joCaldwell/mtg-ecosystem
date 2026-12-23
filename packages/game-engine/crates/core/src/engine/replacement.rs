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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::QuantityModification;
use mtg_contracts::kir::PlayerAction;
use mtg_contracts::kir::{
    CounterKind, EntryChoiceSpec, EventChange, EventPlayerRole, ReplacedEvent, ReplacedKind,
    ReplacementOrigin, ReplacementUses, Scope,
};
pub mod body;
mod bound;
mod matching;
mod merged;
mod movement;
mod tokens;
pub use bound::{Bindings, Bound};
pub(super) use bound::{bind, installed};
pub(super) use matching::{
    ActiveReplacement, LiveRule, Reader, active_replacements, applied_replacement, binds_permanent,
    installed_replacements, live_replacements, live_rule, live_rules, unnamed_rest,
    watches_permanent,
};
pub(super) use merged::settle_merged;
pub use movement::MoveOffer;
pub(super) use movement::{EntryGiver, entry_rules, paid_move_destination, settle_move};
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
        spec: EntryChoiceSpec,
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
        selection: EntrySelection,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeferredOrderInput {
    journal_index: usize,
    input: PendingInput,
}

/// The lineage of one replaced member: its original and committed counts
/// and the instances applied in order (CR 614.5, 614.16).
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

/// How a counted event changes: by an amount, or to nothing.
fn quantity_change<'a>(rule: &ActiveReplacement<'a>) -> Option<Option<&'a QuantityModification>> {
    match &rule.replacement.change {
        EventChange::Amount { change } => Some(Some(change)),
        EventChange::Nothing => Some(None),
        _ => None,
    }
}

fn applies(
    txn: &RulesTxn,
    rule: &ActiveReplacement<'_>,
    member: &QuantityMember<'_>,
    produced_by_effect: bool,
) -> Result<bool, String> {
    let player_is = |who, player| rule.reader.player_in(txn, who, player);
    Ok(match (&rule.replacement.event, member) {
        (ReplacedEvent::GainLife { player: who }, QuantityMember::GainLife { player, .. })
        | (ReplacedEvent::LoseLife { player: who }, QuantityMember::LoseLife { player })
        | (ReplacedEvent::Mill { player: who }, QuantityMember::Mill { player }) => {
            player_is(who, *player)
        }
        (
            ReplacedEvent::DrawCard {
                player: who,
                except_first_in_draw_step,
            },
            QuantityMember::DrawCard {
                player,
                first_in_draw_step,
                ..
            },
        ) => player_is(who, *player) && !(*except_first_in_draw_step && *first_in_draw_step),
        (ReplacedEvent::ProduceMana, QuantityMember::Mana { activator, .. }) => {
            *activator == rule.reader.you()
        }
        (
            ReplacedEvent::PutCounters {
                counter,
                by,
                on,
                origin,
            },
            QuantityMember::Counters {
                holder,
                controller,
                placer,
                counter: kind,
                seen,
                ..
            },
        ) => {
            counter.as_ref().is_none_or(|c| c == *kind)
                // CR 614.16: an effect-only clause matches what a resolving
                // effect or another replacement produces.
                && (*origin == ReplacementOrigin::Any || produced_by_effect)
                && (by.as_ref())
                    .is_none_or(|by| placer.is_some_and(|placer| player_is(by, placer)))
                && match *holder {
                    TargetEntity::Player { player } => {
                        on.players.as_ref().is_some_and(|who| player_is(who, player))
                    }
                    TargetEntity::Object { object } => match &on.permanents {
                        Some(scope) if controller.is_some() => {
                            (rule.reader).permanent_now(seen.unwrap_or(txn), scope, object)?
                        }
                        _ => false,
                    },
                }
        }
        _ => false,
    })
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
    pub(super) fn entry_value(
        &self,
        holder: ObjectId,
        chooser: PlayerId,
        shown: Option<ObjectId>,
        spec: EntryChoiceSpec,
    ) -> Result<EntrySelection, RuleError> {
        entry_value(self, holder, chooser, shown, spec)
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

fn live_quantity_rules(txn: &RulesTxn) -> Result<Vec<ActiveReplacement<'_>>, String> {
    active_replacements(
        txn,
        &[
            ReplacedKind::GainLife,
            ReplacedKind::LoseLife,
            ReplacedKind::Mill,
            ReplacedKind::DrawCard,
            ReplacedKind::ProduceMana,
            ReplacedKind::PutCounters,
        ],
    )
}
/// The live effects the saved order `request` may offer.
fn live_order_keys(txn: &RulesTxn, request: &OrderRequest) -> Result<Vec<ReplacementKey>, String> {
    let mut keys = tokens::live_token_keys(txn)?;
    keys.extend(txn.live_quantity_rules()?.iter().map(|rule| rule.key));
    keys.extend(live_giver_keys(txn, request)?);
    Ok(keys)
}
/// CR 614.1d, 614.12: the live givers an order of a permanent's counters may
/// offer: its controller's, of that counter. No other order offers one.
fn live_giver_keys(txn: &RulesTxn, request: &OrderRequest) -> Result<Vec<ReplacementKey>, String> {
    let mut keys = vec![];
    let (
        TargetEntity::Object { .. },
        ReplacementChoice::Order {
            detail: QuantityOrder::Counters { counter, .. },
            ..
        },
    ) = (request.holder, &request.choice)
    else {
        return Ok(keys);
    };
    for source in txn.battlefield_static_sources(None) {
        if source.controller != request.chooser || txn.printed_abilities_lost(source.id)? {
            continue;
        }
        let abilities = &txn.copiable_definition(source.id)?.static_abilities;
        for (index, ability) in abilities.iter().enumerate() {
            if let StaticEffect::EntersWithCounters { affects, kind, .. } = &ability.effect
                && !matches!(affects, Scope::Source)
                && kind == counter
            {
                keys.push(ReplacementKey::static_ability(source.id, index as u32));
            }
        }
    }
    Ok(keys)
}
fn has_counter_rules(txn: &RulesTxn) -> Result<bool, String> {
    Ok(!active_replacements(txn, &[ReplacedKind::PutCounters])?.is_empty())
}
fn replace_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
) -> Result<QuantityApplication, RuleError> {
    replace_entry_quantity(txn, member, original, produced_by_effect, &[])
}
/// [`RulesTxn::replace_quantity`] for the counters a permanent enters with,
/// ordered with its `givers` of that counter.
pub(super) fn replace_entry_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
    givers: &[&EntryGiver],
) -> Result<QuantityApplication, RuleError> {
    let settled = settle_quantity(txn, member, original, produced_by_effect, givers)?;
    match settled.body {
        None => Ok(settled.application),
        Some(_) => Err("this event cannot be replaced by instructions".into()),
    }
}

/// CR 614.6, 616.1: whether every order of `eligible` has one outcome that
/// nobody declines, and which applies then.
fn free_choice(member: &QuantityMember<'_>, eligible: &[&ActiveReplacement<'_>]) -> Option<usize> {
    if (eligible.iter()).any(|rule| rule.replacement.then.is_some() || rule.replacement.optional) {
        return (eligible.len() == 1 && !eligible[0].replacement.optional).then_some(0);
    }
    // CR 119.10: a gain replaced by nothing cannot be increased. Every order
    // with a skip ends at zero.
    let skip = |rule: &&ActiveReplacement<'_>| rule.replacement.change == EventChange::Nothing;
    if matches!(member, QuantityMember::GainLife { .. })
        && let Some(skip) = eligible.iter().position(skip)
    {
        return Some(skip);
    }
    let first = quantity_change(eligible[0]);
    let commute = |rule: &&ActiveReplacement<'_>| match (quantity_change(rule), first) {
        (Some(Some(a)), Some(Some(b))) => a.commutes_with(b),
        (a, b) => a == b,
    };
    eligible.iter().all(commute).then_some(0)
}

/// One effect that can still change a counted event (CR 616.1).
#[derive(Clone, Copy)]
enum Pending<'a> {
    /// CR 614.1d: applies even where no counter would be put yet.
    Giver(&'a EntryGiver),
    Rule(&'a ActiveReplacement<'a>),
}

impl Pending<'_> {
    fn key(self) -> ReplacementKey {
        match self {
            Self::Giver(giver) => giver.key,
            Self::Rule(rule) => rule.key,
        }
    }

    fn step(self) -> Result<Step, String> {
        let change = match self {
            Self::Giver(giver) => Some(QuantityModification::Add {
                amount: giver.amount.clone(),
            }),
            Self::Rule(rule) => quantity_change(rule)
                .ok_or("a counted event changes its count")?
                .cloned(),
        };
        Ok(Step {
            change,
            from_zero: matches!(self, Self::Giver(_)),
        })
    }
}

/// What a [`Pending`] effect does to the count; without a change, it leaves
/// nothing.
#[derive(PartialEq)]
struct Step {
    change: Option<QuantityModification>,
    from_zero: bool,
}

impl Step {
    fn apply(&self, amount: &Quantity) -> Quantity {
        (self.change.as_ref()).map_or_else(Quantity::zero, |change| change.apply(amount))
    }
}

/// CR 616.1f, 616.2: every total that some order of `left`, how many of each
/// step remain, makes of `amount`. None if there are too many ways to follow.
fn reachable_totals(
    steps: &[Step],
    amount: Quantity,
    left: Vec<usize>,
) -> Option<BTreeSet<Quantity>> {
    const MOST: usize = 2_000;
    let mut totals = BTreeSet::new();
    let mut followed = 0;
    // Each round applies one more effect, so equal ways meet in one round.
    let mut round = BTreeSet::from([(amount, left)]);
    while !round.is_empty() {
        followed += round.len();
        if followed > MOST {
            return None;
        }
        let mut next = BTreeSet::new();
        for (amount, left) in round {
            let mut settled = true;
            for (index, step) in steps.iter().enumerate() {
                if left[index] > 0 && (step.from_zero || amount > Quantity::zero()) {
                    let mut left = left.clone();
                    left[index] -= 1;
                    next.insert((step.apply(&amount), left));
                    settled = false;
                }
            }
            if settled {
                totals.insert(amount);
            }
        }
        round = next;
    }
    Some(totals)
}

/// Whether the same totals can follow whichever of the first `eligible` of
/// `pending` applies to `amount` next, so that nobody needs to choose. Too
/// many ways to follow leave the choice to the player (CR 616.1).
fn choice_is_idle(
    amount: &Quantity,
    pending: &[Pending<'_>],
    eligible: usize,
) -> Result<bool, String> {
    let mut steps: Vec<Step> = vec![];
    let mut left: Vec<usize> = vec![];
    let mut first = vec![];
    for (index, effect) in pending.iter().enumerate() {
        let step = effect.step()?;
        match steps.iter().position(|other| *other == step) {
            Some(known) => left[known] += 1,
            None => {
                if index < eligible {
                    first.push(steps.len());
                }
                steps.push(step);
                left.push(1);
            }
        }
    }
    if first.len() < 2 {
        return Ok(true);
    }
    let mut after = first.into_iter().map(|index| {
        let mut left = left.clone();
        left[index] -= 1;
        reachable_totals(&steps, steps[index].apply(amount), left)
    });
    let one = after.next().flatten();
    Ok(one.is_some() && after.all(|other| other == one))
}

/// CR 616.1: who chooses among the effects on `member`, now of `amount`.
fn order_request(
    member: &QuantityMember<'_>,
    amount: &Quantity,
    applied: Vec<ReplacementKey>,
    eligible: &[Pending<'_>],
) -> Result<OrderRequest, String> {
    let (chooser, holder, shown, detail) = match *member {
        QuantityMember::Counters {
            holder,
            controller,
            counter,
            shown,
            damage_source,
            ..
        } => (
            controller.ok_or("replacement needs a controlled permanent")?,
            holder,
            shown,
            QuantityOrder::Counters {
                counter: counter.clone(),
                amount: amount.clone(),
                damage_source,
            },
        ),
        QuantityMember::GainLife { player, source } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::GainLife {
                amount: amount.clone(),
                source,
            },
        ),
        QuantityMember::LoseLife { player } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::LoseLife {
                amount: amount.clone(),
            },
        ),
        QuantityMember::Mill { player } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::Mill {
                amount: amount.clone(),
            },
        ),
        QuantityMember::DrawCard { player, .. } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::Draw,
        ),
        QuantityMember::Mana { .. } => {
            return Err("quantity replacements must commute for this event".into());
        }
    };
    Ok(OrderRequest {
        chooser,
        holder,
        shown,
        choice: ReplacementChoice::Order {
            detail,
            applied,
            offered: eligible.iter().map(|effect| effect.key()).collect(),
            optional: (eligible.iter())
                .all(|effect| matches!(effect, Pending::Rule(rule) if rule.replacement.optional)),
        },
    })
}

fn settle_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
    givers: &[&EntryGiver],
) -> Result<QuantitySettlement, RuleError> {
    let mut amount = original.clone();
    let mut body = None;
    let inherited = match member {
        QuantityMember::DrawCard { inherited, .. } => inherited,
        _ => &[],
    };
    let mut applied: Vec<ReplacementKey> = vec![];
    if *original > Quantity::zero() || !givers.is_empty() {
        let rules = txn.live_quantity_rules()?;
        loop {
            // CR 614.16: an effect-only rule can apply after another
            // replacement puts counters, even if the original event wasn't an effect.
            let effect = produced_by_effect || !applied.is_empty();
            // CR 614.5: what already changed this event or the one it is part of.
            let spent = || (body::lineage(txn).iter()).chain(inherited).chain(&applied);
            let unspent = |key| spent().all(|other| *other != key);
            let mut changing: Vec<&ActiveReplacement<'_>> = vec![];
            for rule in &rules {
                if unspent(rule.key)
                    && !changing.iter().any(|other| rule.interchangeable(other))
                    && applies(txn, rule, &member, effect)?
                {
                    changing.push(rule);
                }
            }
            // Givers come first: a chooser with no preference adds before
            // it multiplies.
            let mut pending: Vec<Pending<'_>> = (givers.iter())
                .filter(|giver| unspent(giver.key))
                .map(|giver| Pending::Giver(giver))
                .collect();
            let given = pending.len();
            pending.extend(changing.iter().map(|rule| Pending::Rule(rule)));
            // CR 616.2: the others need a count to change.
            let eligible = if amount > Quantity::zero() {
                &pending[..]
            } else {
                &pending[..given]
            };
            if eligible.is_empty() {
                break;
            }
            let free = if given == 0 {
                free_choice(&member, &changing)
            } else {
                choice_is_idle(&amount, &pending, eligible.len())?.then_some(0)
            };
            let chosen = match free {
                Some(index) => eligible[index],
                None => {
                    let request =
                        order_request(&member, &amount, spent().copied().collect(), eligible)?;
                    let ReplacementAnswer::Order { key } = txn.replacement_answer(request)? else {
                        return Err("expected a replacement order answer".into());
                    };
                    let Some(key) = key else {
                        break;
                    };
                    *(eligible.iter().find(|effect| effect.key() == key))
                        .ok_or("replacement answer outside its offer")?
                }
            };
            if let Pending::Rule(rule) = chosen {
                let before: Vec<_> = inherited.iter().chain(&applied).copied().collect();
                body = body::of_effect(txn, &rule.key, body::descent(txn, &before), |_| {
                    let (player, amount) = match member {
                        QuantityMember::DrawCard { player, .. } => {
                            ((EventPlayerRole::DrawingPlayer, player), None)
                        }
                        QuantityMember::GainLife { player, .. } => (
                            (EventPlayerRole::GainingPlayer, player),
                            Some(amount.clone()),
                        ),
                        _ => return Err("this event has no instructions instead".into()),
                    };
                    Ok(triggers::EventBinding::replaced(Some(player), [], amount))
                })?;
            }
            amount = chosen.step()?.apply(&amount);
            applied.push(chosen.key());
            // CR 121.6b: the next event is a child draw, with its
            // own library and history, never a multiplied instruction.
            if matches!(member, QuantityMember::DrawCard { .. }) {
                break;
            }
        }
    }
    let (holder, counter, player) = match member {
        QuantityMember::Counters {
            holder, counter, ..
        } => match holder {
            TargetEntity::Object { object } => (Some(object), Some(counter.clone()), None),
            TargetEntity::Player { player } => (None, Some(counter.clone()), Some(player)),
        },
        QuantityMember::DrawCard { player, .. }
        | QuantityMember::LoseLife { player }
        | QuantityMember::Mill { player } => (None, None, Some(player)),
        QuantityMember::GainLife { player, source } => (source, None, Some(player)),
        QuantityMember::Mana {
            source, recipient, ..
        } => (Some(source), None, Some(recipient)),
    };
    Ok(QuantitySettlement {
        application: QuantityApplication {
            holder,
            counter,
            player,
            original: original.clone(),
            amount,
            applied,
        },
        body,
    })
}
pub(super) fn replace_draw(
    txn: &RulesTxn,
    player: PlayerId,
    inherited: &[ReplacementKey],
) -> Result<QuantitySettlement, RuleError> {
    let rules = &txn.state.rules;
    let member = QuantityMember::DrawCard {
        player,
        first_in_draw_step: rules.turn.step == TurnStep::Draw
            && rules.active == Some(player)
            && !rules.history.drew_in_step(player),
        inherited,
    };
    settle_quantity(txn, member, &Quantity::from(1), false, &[])
}
fn replace_life_gain(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    amount: &Quantity,
) -> Result<QuantitySettlement, RuleError> {
    // CR 119.7: a gain the player can't make doesn't happen and isn't an
    // event, so no replacement applies to it (CR 614.1) and nothing
    // triggers; the total stays as it was.
    if txn.player_restricted(player, PlayerAction::GainLife)? {
        return Ok(QuantitySettlement {
            application: QuantityApplication {
                holder: source,
                player: Some(player),
                counter: None,
                original: amount.clone(),
                amount: Quantity::zero(),
                applied: vec![],
            },
            body: None,
        });
    }
    let member = QuantityMember::GainLife { player, source };
    settle_quantity(txn, member, amount, false, &[])
}
fn apply_life_gain(
    txn: &mut RulesTxn,
    QuantitySettlement { application, body }: QuantitySettlement,
) -> Result<LifeChange, String> {
    let player = application.player.ok_or("missing life gain recipient")?;
    let life = &mut txn.rules_mut().players[player.0 as usize].life;
    let previous = life.clone();
    life.add(&application.amount);
    let change = LifeChange {
        player,
        previous,
        current: life.clone(),
        source: application.holder,
    };
    txn.record_quantity(application);
    body::queue(txn, body)?;
    Ok(change)
}
fn replace_life_loss(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Quantity,
) -> Result<QuantityApplication, RuleError> {
    // CR 119.8: a loss the player can't take doesn't happen, so nothing
    // replaces it.
    if txn.player_restricted(player, PlayerAction::LoseLife)? {
        return Ok(QuantityApplication {
            holder: None,
            player: Some(player),
            counter: None,
            original: amount.clone(),
            amount: Quantity::zero(),
            applied: vec![],
        });
    }
    txn.replace_quantity(QuantityMember::LoseLife { player }, amount, false)
}
fn apply_life_loss(
    txn: &mut RulesTxn,
    application: QuantityApplication,
) -> Result<LifeChange, String> {
    let player = application.player.ok_or("missing life loss recipient")?;
    let (previous, current) =
        txn.rules_mut().players[player.0 as usize].lose_life(&application.amount);
    txn.record_quantity(application);
    Ok(LifeChange {
        player,
        previous,
        current,
        source: None,
    })
}
fn replacement_answer(
    txn: &RulesTxn,
    request: OrderRequest,
) -> Result<ReplacementAnswer, RuleError> {
    if let Some(answer) = txn
        .replacement_answers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|answer| answer.request == request)
    {
        return Ok(answer.chosen.clone());
    }
    if !txn.is_live(request.chooser) || txn.replacement_candidates(&request)?.is_empty() {
        return Err("unanswerable replacement order".into());
    }
    Err(RuleError::ReplacementOrder(Box::new(request)))
}
fn defer_replacement<T>(txn: &mut RulesTxn, result: Result<T, RuleError>) -> Result<T, String> {
    match result {
        Err(RuleError::ReplacementOrder(request)) => {
            txn.replacement_request = Some(request);
            Err("rule step awaits a replacement choice".into())
        }
        result => result.map_err(String::from),
    }
}
fn entry_value(
    txn: &RulesTxn,
    holder: ObjectId,
    chooser: PlayerId,
    shown: Option<ObjectId>,
    spec: EntryChoiceSpec,
) -> Result<EntrySelection, RuleError> {
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object { object: holder },
        shown,
        choice: ReplacementChoice::Entry { spec },
    };
    let ReplacementAnswer::Entry { selection } = txn.replacement_answer(request)? else {
        return Err("expected a replacement entry answer".into());
    };
    Ok(selection)
}
fn entry_copy(
    txn: &RulesTxn,
    holder: ObjectId,
    chooser: PlayerId,
    candidates: Vec<ObjectId>,
    optional: bool,
    copying: Option<ObjectId>,
) -> Result<Option<ObjectId>, RuleError> {
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object { object: holder },
        shown: None,
        choice: ReplacementChoice::EntryCopy {
            candidates,
            optional,
            copying,
        },
    };
    let ReplacementAnswer::EntryCopy { original } = txn.replacement_answer(request)? else {
        return Err("expected an entry copy answer".into());
    };
    Ok(original)
}
fn token_entry_request(
    holder: ObjectId,
    chooser: PlayerId,
    question: kir::EntryQuestion,
) -> OrderRequest {
    OrderRequest {
        chooser,
        holder: TargetEntity::Object { object: holder },
        shown: None,
        choice: ReplacementChoice::EntryQuestion { question },
    }
}
fn token_entry_answer(
    txn: &RulesTxn,
    holder: ObjectId,
    chooser: PlayerId,
    question: kir::EntryQuestion,
) -> Result<kir::EntryAnswer, RuleError> {
    let request = token_entry_request(holder, chooser, question);
    let ReplacementAnswer::EntryQuestion { given: answer } = txn.replacement_answer(request)?
    else {
        return Err("expected a card-entry answer".into());
    };
    Ok(answer)
}
fn recorded_token_entry_answer(
    txn: &RulesTxn,
    holder: ObjectId,
    chooser: PlayerId,
    question: kir::EntryQuestion,
) -> Option<kir::EntryAnswer> {
    let request = token_entry_request(holder, chooser, question);
    txn.replacement_answers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|answer| answer.request == request)
        .and_then(|answer| match &answer.chosen {
            ReplacementAnswer::EntryQuestion { given: answer } => Some(answer.clone()),
            _ => None,
        })
}
fn replacement_candidates(
    txn: &RulesTxn,
    request: &OrderRequest,
) -> Result<Vec<Candidate<Rules>>, String> {
    Ok(match &request.choice {
        ReplacementChoice::Order {
            offered, optional, ..
        } => offered
            .iter()
            .map(|key| offered_effect(txn, key))
            .chain(optional.then_some(Ok(Candidate::Flag {
                flag: Flag::Decline,
            })))
            .collect::<Result<_, _>>()?,
        ReplacementChoice::Move { offer } => offer
            .candidates
            .iter()
            .map(|candidate| Candidate::Replacement {
                choice: candidate.option(),
            })
            .collect(),
        ReplacementChoice::Entry {
            spec: EntryChoiceSpec::Player { opponent },
        } => txn
            .apnap_seats()
            .filter(|&p| txn.is_live(p) && (!opponent || request.chooser != p))
            .map(|player| Candidate::Player { player })
            .collect(),
        ReplacementChoice::Entry { spec } => {
            match ChoiceAsk::of(spec).ok_or("an entry choice has no listed answers")? {
                ChoiceAsk::Color { options } => options
                    .into_iter()
                    .map(|color| Candidate::Color { color })
                    .collect(),
                ChoiceAsk::CreatureType { options } => options
                    .into_iter()
                    .map(|kind| Candidate::CreatureType { kind })
                    .collect(),
                // CR 614.12c: one candidate per printed anchor word, in print order.
                ChoiceAsk::Word { options } => (0..options.len())
                    .map(|index| u8::try_from(index).map(|index| Candidate::Instruction { index }))
                    .collect::<Result<_, _>>()
                    .map_err(|_| "too many anchor words")?,
            }
        }
        ReplacementChoice::EntryCopy { candidates, .. } => candidates
            .iter()
            .map(|&object| Candidate::Object { object })
            .collect(),
        ReplacementChoice::EntryQuestion { question } => {
            txn.unshown_entry_question_decision(request.chooser, question.clone())
                .candidates
        }
        ReplacementChoice::Destroy { offered } => offered
            .iter()
            .map(|&effect| Candidate::Replacement {
                choice: ReplacementOption::Destroy { effect },
            })
            .collect(),
        ReplacementChoice::Arrange { cards, .. } => (0..cards.len())
            .map(|index| u8::try_from(index).map(|index| Candidate::Instruction { index }))
            .collect::<Result<_, _>>()
            .map_err(|_| "too many merged cards")?,
    })
}
fn offered_effect(txn: &RulesTxn, key: &ReplacementKey) -> Result<Candidate<Rules>, String> {
    let ReplacementKey::Effect { effect } = *key else {
        return Err("a counted event is replaced by an effect".into());
    };
    let source = match effect {
        EffectKey::Resolved { id } => installed_replacements(txn)
            .find(|(row, ..)| row.id == id)
            .map(|(row, ..)| row.origin.source),
        EffectKey::StaticAbility { source, .. } => Some(source),
        _ => None,
    };
    Ok(Candidate::Replacement {
        choice: ReplacementOption::Effect {
            effect,
            source: source.filter(|source| txn.current(*source).is_ok()),
        },
    })
}
fn record_quantity(txn: &mut RulesTxn, application: QuantityApplication) {
    // CR 614.11: "the next time" is used up.
    let used = |effect: &effects::ResolvedEffect| {
        let key = ReplacementKey::Effect {
            effect: EffectKey::Resolved { id: effect.id },
        };
        matches!(&effect.kind, ResolvedEffectKind::Replacement { replacement, .. }
            if replacement.uses == ReplacementUses::Next)
            && application.applied.contains(&key)
    };
    if txn.state.rules.effects.iter().any(used) {
        txn.rules_mut().effects.retain(|effect| !used(effect));
    }
    // Counter settlement checks the committed amount even if no quantity
    // replacement applied. The trace still projects replacement lineage.
    if application.counter.is_some() || !application.applied.is_empty() {
        txn.quantity_log.push(application);
    }
}
fn replacement_order_request(
    txn: &RulesTxn,
    order: &PendingOrder,
) -> Result<Option<Decision<Rules>>, String> {
    let Some(request) = &order.request else {
        return Ok(None);
    };
    if let ReplacementChoice::Move { offer } = &request.choice
        && offer.commander_consent
    {
        let permanent = request.object().ok_or("missing commander subject")?;
        return Ok(Some(txn.commander_decision(
            permanent,
            offer.component.unwrap_or(permanent).card,
            offer.proposed,
            commander_answers(order),
        )));
    }
    // CR 614.12a: the token doesn't exist yet, so no slot names it.
    if let ReplacementChoice::EntryQuestion { question } = &request.choice {
        return Ok(Some(txn.unshown_entry_question_decision(
            request.chooser,
            question.clone(),
        )));
    }
    let mut candidates = txn.replacement_candidates(request)?;
    let affected = match request.holder {
        TargetEntity::Player { .. } => Some(request.holder),
        TargetEntity::Object { .. } => request.shown.map(|object| TargetEntity::Object { object }),
    };
    if matches!(request.choice, ReplacementChoice::Arrange { .. }) {
        let count = candidates.len() as u32;
        let reason = Reason::Replacement { affected };
        return Ok(Some(txn.order(request.chooser, reason, candidates, count)));
    }
    let allowed = (0..candidates.len() as u32).collect();
    // CR 707.5: "you may" lets the chooser pick no original.
    let min = match request.choice {
        ReplacementChoice::EntryCopy { optional: true, .. } => 0,
        _ => 1,
    };
    let subject = request.shown.map(|object| {
        candidates.push(Candidate::Object { object });
        candidates.len() as u32 - 1
    });
    Ok(Some(txn.decision(
        request.chooser,
        Reason::Replacement { affected },
        candidates,
        Shape::Pick {
            slots: vec![Slot {
                role: SlotRole::Choice,
                subject,
                allowed,
                min,
                max: 1,
                repeat: false,
            }],
            rules: vec![],
        },
    )))
}
pub(super) fn commander_answers(order: &PendingOrder) -> Vec<(ObjectId, bool)> {
    order
        .answers
        .iter()
        .filter_map(|answer| {
            let (ReplacementChoice::Move { offer }, ReplacementAnswer::Move { key }) =
                (&answer.request.choice, &answer.chosen)
            else {
                return None;
            };
            offer
                .commander_consent
                .then_some((offer.component.or(answer.request.object())?, key.is_some()))
        })
        .collect()
}

/// Whether `order` holds each of `cards` once.
fn arranges(cards: &[ObjectId], order: &[ObjectId]) -> bool {
    let set: BTreeSet<_> = order.iter().collect();
    order.len() == cards.len() && set == cards.iter().collect()
}

fn order_answer(request: &OrderRequest, input: &PendingInput) -> Result<OrderAnswer, String> {
    if input.player != request.chooser {
        return Err("wrong replacement order chooser".into());
    }
    if let ReplacementChoice::EntryCopy {
        candidates,
        optional,
        ..
    } = &request.choice
    {
        let original = match input.objects()?.as_slice() {
            [] if *optional => None,
            [object] if candidates.contains(object) => Some(*object),
            _ => return Err("entry copy answer outside its offer".into()),
        };
        return Ok(OrderAnswer {
            request: request.clone(),
            chosen: ReplacementAnswer::EntryCopy { original },
        });
    }
    if let ReplacementChoice::Arrange { cards, .. } = &request.choice {
        let order = input.rows()?.into_iter().map(|row| match row {
            Candidate::Instruction { index } => cards.get(usize::from(*index)).copied(),
            _ => None,
        });
        let order: Vec<_> = order
            .collect::<Option<_>>()
            .ok_or("arranged card outside its offer")?;
        if !arranges(cards, &order) {
            return Err("invalid order of a merged permanent's cards".into());
        }
        return Ok(OrderAnswer {
            request: request.clone(),
            chosen: ReplacementAnswer::Arrange { order },
        });
    }
    if let ReplacementChoice::EntryQuestion { question } = &request.choice {
        let given = RulesTxn::entry_question_answer(question, input)?;
        return Ok(OrderAnswer {
            request: request.clone(),
            chosen: ReplacementAnswer::EntryQuestion { given },
        });
    }
    let chosen = match (&request.choice, input.one()?) {
        (
            ReplacementChoice::Order { offered, .. },
            Candidate::Replacement {
                choice: ReplacementOption::Effect { effect, .. },
            },
        ) if offered.contains(&ReplacementKey::Effect { effect: *effect }) => {
            ReplacementAnswer::Order {
                key: Some(ReplacementKey::Effect { effect: *effect }),
            }
        }
        (
            ReplacementChoice::Order { optional: true, .. },
            Candidate::Flag {
                flag: Flag::Decline,
            },
        ) => ReplacementAnswer::Order { key: None },
        (ReplacementChoice::Move { offer }, Candidate::Replacement { choice })
            if !offer.commander_consent =>
        {
            let candidate = offer
                .candidates
                .iter()
                .find(|candidate| candidate.option() == *choice)
                .ok_or("move replacement answer outside its offer")?;
            ReplacementAnswer::Move {
                key: Some(candidate.key),
            }
        }
        (ReplacementChoice::Move { offer }, _) if offer.commander_consent => {
            let accept = input.flag(Flag::CommandZone)?;
            ReplacementAnswer::Move {
                key: accept.then_some(movement::COMMANDER),
            }
        }
        (ReplacementChoice::Entry { spec }, Candidate::Color { color })
            if spec.admits_color(*color) =>
        {
            ReplacementAnswer::Entry {
                selection: EntrySelection::Color { color: *color },
            }
        }
        (
            ReplacementChoice::Entry {
                spec: EntryChoiceSpec::CreatureType,
            },
            Candidate::CreatureType { kind },
        ) => ReplacementAnswer::Entry {
            selection: EntrySelection::CreatureType { kind: *kind },
        },
        (
            ReplacementChoice::Entry {
                spec: EntryChoiceSpec::Player { opponent },
            },
            Candidate::Player { player },
        ) if !opponent || *player != request.chooser => ReplacementAnswer::Entry {
            selection: EntrySelection::Player { player: *player },
        },
        (
            ReplacementChoice::Entry {
                spec: EntryChoiceSpec::Anchor { options },
            },
            Candidate::Instruction { index },
        ) if usize::from(*index) < options.len() => ReplacementAnswer::Entry {
            selection: EntrySelection::Anchor {
                word: options[usize::from(*index)].word.clone(),
            },
        },
        (
            ReplacementChoice::Destroy { offered },
            Candidate::Replacement {
                choice: ReplacementOption::Destroy { effect },
            },
        ) if offered.contains(effect) => ReplacementAnswer::Destroy { effect: *effect },
        _ => return Err("invalid replacement answer".into()),
    };
    Ok(OrderAnswer {
        request: request.clone(),
        chosen,
    })
}
fn replacement_resume(txn: &mut RulesTxn, link: FrameLink) -> Result<Frame, RuleError> {
    if link.0.checked_add(1) != Some(txn.state.rules.frames.len()) {
        return Err("replacement order resume is not the top frame".into());
    }
    txn.rules_mut()
        .frames
        .pop()
        .ok_or_else(|| "missing replacement order resume".into())
}
fn replacement_order_step(txn: &mut RulesTxn, mut order: PendingOrder) -> Result<(), RuleError> {
    if let Some(request) = &order.request {
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing replacement order answer")?;
        order.answers.push(RulesTxn::order_answer(request, &input)?);
    }
    let resume = txn.replacement_resume(order.resume)?;
    txn.rules_mut().frame = resume.clone();
    if order.request.is_none()
        && let Some(input) = &order.deferred
        && txn.frame_decision()?.is_some()
        && txn.validate_pending(&input.input).is_err()
    {
        return Ok(());
    }
    txn.rules_mut().pending = order.deferred.map(|deferred| deferred.input);
    txn.replacement_answers = if order.answers.is_empty() {
        None
    } else {
        Some(order.answers.into())
    };
    txn.step_frame(resume)
}
fn revalidate_replacement_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::ReplacementOrder { order } = &txn.state.rules.frame else {
        return Ok(());
    };
    let mut order = (**order).clone();
    if let Some(request) = order.request.take()
        && let Some(input) = txn.rules_mut().pending.take()
    {
        order
            .answers
            .push(RulesTxn::order_answer(&request, &input)?);
    }
    let live = (order.answers.iter()).map(|answer| live_order_keys(txn, &answer.request));
    let mut live = live.collect::<Result<Vec<_>, _>>()?.into_iter();
    order.answers.retain_mut(|answer| {
        let rules = live.next().unwrap_or_default();
        let request = &mut answer.request;
        let holder = request.object();
        txn.is_live(request.chooser)
            && request
                .shown
                .is_none_or(|object| txn.current(object).is_ok())
            && match (&mut request.choice, &answer.chosen) {
                (
                    ReplacementChoice::Order {
                        offered, optional, ..
                    },
                    ReplacementAnswer::Order { key },
                ) => {
                    offered.retain(|key| rules.contains(key));
                    match key {
                        Some(key) => offered.contains(key),
                        None => *optional && !offered.is_empty(),
                    }
                }
                (ReplacementChoice::Entry { .. }, ReplacementAnswer::Entry { .. }) => true,
                // CR 707.5: an original that left is asked about again.
                (
                    ReplacementChoice::EntryCopy { .. },
                    ReplacementAnswer::EntryCopy { original },
                ) => original.is_none_or(|object| txn.current(object).is_ok()),
                (ReplacementChoice::Move { .. }, ReplacementAnswer::Move { .. })
                | (ReplacementChoice::Arrange { .. }, ReplacementAnswer::Arrange { .. }) => request
                    .object()
                    .is_some_and(|object| txn.current(object).is_ok()),
                // CR 616.1: a replacement that left is offered no more. With
                // one left, the replay applies it without asking.
                (ReplacementChoice::Destroy { offered }, ReplacementAnswer::Destroy { effect }) => {
                    holder.is_some_and(|object| {
                        let live = destruction::live_keys(txn, object).unwrap_or_default();
                        offered.retain(|key| live.contains(key));
                        offered.len() > 1 && offered.contains(effect)
                    })
                }
                // CR 303.4g: a chosen host or revealed card that left is
                // asked about again on the replay.
                (
                    ReplacementChoice::EntryQuestion { .. },
                    ReplacementAnswer::EntryQuestion { given: answer },
                ) => match answer {
                    kir::EntryAnswer::Attach {
                        host: AttachmentHost::Object(object),
                    }
                    | kir::EntryAnswer::Reveal { card: Some(object) } => {
                        txn.current(*object).is_ok()
                    }
                    kir::EntryAnswer::Attach {
                        host: AttachmentHost::Player { player },
                    } => txn.is_live(*player),
                    kir::EntryAnswer::Give { objects } => {
                        objects.iter().all(|object| txn.current(*object).is_ok())
                    }
                    // CR 508.4a: a chosen defender that left is asked about
                    // again on the replay.
                    kir::EntryAnswer::Attack { defender } => {
                        txn.is_live(defender.player)
                            && defender
                                .planeswalker
                                .is_none_or(|object| txn.current(object).is_ok())
                    }
                    _ => true,
                },
                _ => false,
            }
    });
    txn.rules_mut().frame = Frame::ReplacementOrder {
        order: Box::new(order),
    };
    Ok(())
}
fn suspend_for_replacement_order(
    txn: &mut RulesTxn,
    request: OrderRequest,
) -> Result<(), RuleError> {
    if txn.departs_next()?.is_some() {
        return Err("replacement order during a departure".into());
    }
    let mut order = match &txn.state.rules.frame {
        Frame::ReplacementOrder { order } => {
            let mut order = (**order).clone();
            if let Some(previous) = order.request.take() {
                let input = txn
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing replacement order answer")?;
                order
                    .answers
                    .push(RulesTxn::order_answer(&previous, &input)?);
            }
            order
        }
        frame => {
            let frame = frame.clone();
            let deferred = match txn.rules_mut().pending.take() {
                Some(input) => {
                    let journal = &txn.state.audit.journal;
                    let journal_index = journal
                        .len()
                        .checked_sub(1)
                        .filter(|&index| journal[index] == input.input)
                        .ok_or("replacement order input outside the journal")?;
                    Some(Box::new(DeferredOrderInput {
                        journal_index,
                        input,
                    }))
                }
                None => None,
            };
            PendingOrder {
                request: None,
                answers: vec![],
                resume: txn.save_frame(frame),
                deferred,
            }
        }
    };
    if order.answers.iter().any(|answer| answer.request == request) {
        return Err("replacement order asked twice".into());
    }
    order.request = Some(request);
    txn.rules_mut().frame = Frame::ReplacementOrder {
        order: Box::new(order),
    };
    let rules = txn.rules_mut();
    rules.rule_steps = rules
        .rule_steps
        .checked_add(1)
        .ok_or_else(|| RuleError::resource("execution boundary resource limit"))?;
    Ok(())
}
fn validate_replacement_order(txn: &RulesTxn) -> Result<(), String> {
    let Frame::ReplacementOrder { order } = &txn.state.rules.frame else {
        return Ok(());
    };
    if order.resume.0.checked_add(1) != Some(txn.state.rules.frames.len())
        || matches!(
            txn.saved_frame(order.resume)?,
            Frame::ReplacementOrder { .. }
        )
    {
        return Err("replacement order resume is not the top frame".into());
    }
    let mut requests = Vec::with_capacity(order.answers.len() + 1);
    for request in order
        .request
        .iter()
        .chain(order.answers.iter().map(|answer| &answer.request))
    {
        let valid = match &request.choice {
            ReplacementChoice::Order {
                detail:
                    QuantityOrder::Counters {
                        counter,
                        amount,
                        damage_source,
                    },
                offered,
                ..
            } => {
                let damaged = match request.holder {
                    TargetEntity::Player { player } => {
                        player == request.chooser
                            && request.shown.is_none()
                            && *counter == (DamageRecipient::Player { player }).damage_counter()
                    }
                    TargetEntity::Object { .. } => *counter == CounterKind::MinusOneMinusOne,
                };
                // CR 616.2: only givers can apply before there is a counter.
                let counted = *amount > Quantity::zero() || {
                    let givers = live_giver_keys(txn, request)?;
                    offered.iter().all(|key| givers.contains(key))
                };
                counted && (damage_source.is_none() || damaged)
            }
            ReplacementChoice::Order { detail, .. } => {
                request.holder
                    == (TargetEntity::Player {
                        player: request.chooser,
                    })
                    && request.shown.is_none()
                    && match detail {
                        QuantityOrder::GainLife { amount, .. }
                        | QuantityOrder::LoseLife { amount }
                        | QuantityOrder::Mill { amount } => *amount > Quantity::zero(),
                        _ => true,
                    }
            }
            ReplacementChoice::Destroy { offered } => match request.object() {
                Some(object) => destruction::offer_is_live(txn, object, offered)?,
                None => false,
            },
            ReplacementChoice::Arrange { cards, .. } => request
                .object()
                .and_then(|object| txn.current(object).ok())
                .is_some_and(|row| {
                    cards.len() > 1 && cards.iter().all(|card| row.merged.contains(card))
                }),
            _ => request.object().is_some(),
        };
        if !valid || requests.contains(&request) {
            return Err("invalid or duplicate replacement request".into());
        }
        requests.push(request);
    }
    if let Some(request) = &order.request {
        if !txn.is_live(request.chooser) || txn.replacement_candidates(request)?.is_empty() {
            return Err("invalid replacement chooser or offer".into());
        }
        if let ReplacementChoice::Move { offer } = &request.choice
            && !offer.valid()
        {
            return Err("invalid move replacement offer".into());
        }
        // CR 614.5: an effect that has applied may have left since.
        if let ReplacementChoice::Order {
            offered,
            applied,
            optional,
            ..
        } = &request.choice
        {
            let rules = live_order_keys(txn, request)?;
            let distinct = offered.iter().collect::<BTreeSet<_>>().len() == offered.len();
            if !distinct
                || offered.len() + usize::from(*optional) < 2
                || (offered.iter()).any(|key| !rules.contains(key) || applied.contains(key))
            {
                return Err("invalid replacement order".into());
            }
        }
    } else if txn.state.rules.pending.is_some() {
        return Err("replacement replay has an unexpected answer".into());
    }
    for answer in &order.answers {
        let valid = match (&answer.request.choice, &answer.chosen) {
            (
                ReplacementChoice::Order {
                    offered, optional, ..
                },
                ReplacementAnswer::Order { key },
            ) => key.map_or(*optional, |key| offered.contains(&key)),
            (ReplacementChoice::Move { offer }, ReplacementAnswer::Move { key }) => {
                offer.valid()
                    && key.map_or(offer.commander_consent, |key| {
                        offer
                            .candidates
                            .iter()
                            .any(|candidate| candidate.key == key)
                    })
            }
            (
                ReplacementChoice::Entry { spec },
                ReplacementAnswer::Entry {
                    selection: EntrySelection::Color { color },
                },
            ) => spec.admits_color(*color),
            (
                ReplacementChoice::Entry {
                    spec: EntryChoiceSpec::CreatureType,
                },
                ReplacementAnswer::Entry {
                    selection: EntrySelection::CreatureType { .. },
                },
            ) => true,
            (
                ReplacementChoice::Entry {
                    spec: EntryChoiceSpec::Anchor { options },
                },
                ReplacementAnswer::Entry {
                    selection: EntrySelection::Anchor { word },
                },
            ) => options.iter().any(|option| option.word == *word),
            (
                ReplacementChoice::Entry {
                    spec: EntryChoiceSpec::Player { opponent },
                },
                ReplacementAnswer::Entry {
                    selection: EntrySelection::Player { player },
                },
            ) => {
                txn.state.rules.players.get(player.0 as usize).is_some()
                    && (!opponent || *player != answer.request.chooser)
            }
            (
                ReplacementChoice::EntryCopy {
                    candidates,
                    optional,
                    ..
                },
                ReplacementAnswer::EntryCopy { original },
            ) => original.map_or(*optional, |object| candidates.contains(&object)),
            (
                ReplacementChoice::EntryQuestion { question },
                ReplacementAnswer::EntryQuestion { given: answer },
            ) => RulesTxn::entry_answer_offered(question, answer),
            (ReplacementChoice::Destroy { offered }, ReplacementAnswer::Destroy { effect }) => {
                offered.contains(effect)
            }
            (ReplacementChoice::Arrange { cards, .. }, ReplacementAnswer::Arrange { order }) => {
                arranges(cards, order)
            }
            _ => false,
        };
        if !valid {
            return Err("invalid recorded replacement answer".into());
        }
    }
    if let Some(deferred) = &order.deferred {
        // Recomputed offers can discard answers, but their journal
        // entries remain. The deferred input keeps its original ordinal.
        let journal = &txn.state.audit.journal;
        let index = deferred.journal_index;
        if index >= journal.len() || journal[index] != deferred.input.input {
            return Err("replacement order input disagrees with the journal".into());
        }
    }
    Ok(())
}
