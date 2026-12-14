//! Replacement before commit: destruction shields, destination redirects and
//! static quantity changes to draws, life gain, tokens and counters (CR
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
use batch_settlement::RegenerationPermission;
use mtg_contracts::QuantityModification;
use mtg_contracts::kir::PlayerAction;
use mtg_contracts::kir::{
    CounterKind, CounterRecipients, EntryChoiceSpec, QuantityEvent, ReplacementOrigin, StaticRule,
};
mod movement;
pub use movement::MoveOffer;
pub(super) use movement::{entry_rules, paid_move_destination, settle_move};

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

fn shield_target(effect: &ResolvedEffect) -> Option<ObjectId> {
    match effect.kind {
        ResolvedEffectKind::RegenerationShield { target } => Some(target),
        _ => None,
    }
}

impl RulesTxn {
    /// Preserve the separate rule boundary for a wave with a live shield. No
    /// per-member choice needs storing because all shields on one object are
    /// equivalent and the batch will select from its common prior.
    #[inline]
    pub(super) fn destruction_wave_has_shield(
        &self,
        leaves: &[ProposedEvent],
    ) -> Result<bool, String> {
        destruction_wave_has_shield(self, leaves)
    }

    /// CR 616.1g: settle destruction before considering any replacement of
    /// the contained move. All admitted shields on this incarnation have
    /// the same result and expiry, so use the oldest equivalent instance.
    #[inline]
    pub(super) fn settle_destruction(
        &self,
        object: ObjectId,
        permission: Option<RegenerationPermission>,
        before: Option<&PreEventFacts>,
    ) -> Result<Option<EffectId>, String> {
        settle_destruction(self, object, permission, before)
    }

    /// CR 122.1c, 616.1: the effect that replaces an effect's destruction
    /// of `object`, or a request for its controller to choose one.
    #[inline]
    pub(super) fn destroy_replacement(
        &self,
        object: ObjectId,
        permission: Option<RegenerationPermission>,
        before: Option<&PreEventFacts>,
    ) -> Result<Option<EffectKey>, RuleError> {
        destroy_replacement(self, object, permission, before)
    }
}

fn destruction_wave_has_shield(txn: &RulesTxn, leaves: &[ProposedEvent]) -> Result<bool, String> {
    let targets: BTreeSet<_> = leaves
        .iter()
        .filter_map(regeneration::destruction_object)
        .collect();
    for object in txn.state.rules.effects.iter().filter_map(shield_target) {
        if targets.contains(&object)
            && txn.current(object)?.present_on_battlefield()
            && !txn.has_keyword(object, KeywordAbility::Indestructible)?
        {
            return Ok(true);
        }
    }
    // CR 122.1c: only an effect's destruction meets a shield counter;
    // state-based destruction (CR 704.5g, 704.5h) is no effect.
    for event in leaves {
        if let ProposedEvent::DestroyPermanent { object } = event
            && txn.current(*object).is_ok_and(|o| {
                o.present_on_battlefield()
                    && o.counter_count(&CounterKind::Shield) > Quantity::zero()
            })
            && !txn.has_keyword(*object, KeywordAbility::Indestructible)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn destroy_replacement(
    txn: &RulesTxn,
    object: ObjectId,
    permission: Option<RegenerationPermission>,
    before: Option<&PreEventFacts>,
) -> Result<Option<EffectKey>, RuleError> {
    let regeneration =
        settle_destruction(txn, object, permission, before)?.map(|id| EffectKey::Resolved { id });
    let subject = txn.current(object)?;
    // CR 701.19c: "can't be regenerated" withholds only the regeneration
    // shield; the shield counter's effect still applies.
    let counter = (subject.counter_count(&CounterKind::Shield) > Quantity::zero())
        .then_some(EffectKey::ShieldCounter { object });
    let (Some(regeneration), Some(counter)) = (regeneration, counter) else {
        return Ok(regeneration.or(counter));
    };
    let chooser = subject.controller;
    let request = OrderRequest {
        chooser,
        holder: TargetEntity::Object { object },
        shown: txn.handle_for(chooser, object).is_ok().then_some(object),
        choice: ReplacementChoice::Destroy {
            offered: vec![regeneration, counter],
        },
    };
    let ReplacementAnswer::Destroy { effect } = txn.replacement_answer(request)? else {
        return Err("expected a destruction replacement answer".into());
    };
    Ok(Some(effect))
}
fn settle_destruction(
    txn: &RulesTxn,
    object: ObjectId,
    permission: Option<RegenerationPermission>,
    before: Option<&PreEventFacts>,
) -> Result<Option<EffectId>, String> {
    let live = txn
        .state
        .rules
        .effects
        .iter()
        .find(|effect| shield_target(effect) == Some(object));
    let Some(live) = live else {
        return Ok(None);
    };
    if !permission
        .ok_or("regeneration requires its prepared destruction wave")?
        .allows()
    {
        return Ok(None);
    }
    let prior = before.ok_or("missing common-prior regeneration shield")?;
    let candidates = prior
        .effects
        .iter()
        .filter(|effect| shield_target(effect) == Some(object))
        .map(|effect| effect.id);
    let settled = next_replacement(candidates, &[], |id| *id, |_| Ok(0))?;
    if settled != Some(live.id) {
        return Err("missing common-prior regeneration shield".into());
    }
    Ok(settled)
}

#[derive(Clone, Copy, Debug)]
pub(super) enum QuantityMember<'a> {
    DrawCards {
        player: PlayerId,
        hand_size: usize,
    },
    DrawCard {
        player: PlayerId,
        first_in_draw_step: bool,
        empty: bool,
        inherited: &'a [ReplacementKey],
    },
    GainLife {
        player: PlayerId,
        source: Option<ObjectId>,
    },
    /// CR 108.4, 122.6: only permanents, including entrants, have a
    /// controller for a "permanent you control" replacement. `holder` is the incarnation that will hold
    /// them; `shown` is the object its controller can see while choosing.
    Counters {
        holder: ObjectId,
        controller: Option<PlayerId>,
        creature: bool,
        counter: &'a CounterKind,
        shown: Option<ObjectId>,
        damage_source: Option<ObjectId>,
    },
    /// CR 111.1: the tokens one event creates under `controller`'s control.
    Tokens {
        controller: PlayerId,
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
    Draw,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementChoice {
    Order {
        detail: QuantityOrder,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        applied: Vec<ReplacementKey>,
        offered: Vec<ReplacementKey>,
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
    /// CR 616.1: which of a regeneration shield and the permanent's shield
    /// counters (CR 122.1c) replaces its destruction.
    Destroy {
        offered: Vec<EffectKey>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementAnswer {
    Order { key: ReplacementKey },
    Entry { selection: EntrySelection },
    EntryCopy { original: Option<ObjectId> },
    Move { key: Option<MoveReplacementKey> },
    EntryQuestion { given: kir::EntryAnswer },
    Destroy { effect: EffectKey },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderAnswer {
    pub request: OrderRequest,
    pub chosen: ReplacementAnswer,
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

struct LiveRule<'a> {
    key: ReplacementKey,
    controller: PlayerId,
    event: &'a QuantityEvent,
    change: &'a QuantityModification,
}

fn applies(rule: &LiveRule<'_>, member: &QuantityMember<'_>, produced_by_effect: bool) -> bool {
    // CR 614.16: an effect-only clause matches what a resolving effect or
    // another replacement produces.
    let origin =
        |origin: &ReplacementOrigin| *origin == ReplacementOrigin::Any || produced_by_effect;
    match (rule.event, member) {
        (
            QuantityEvent::DrawCards { max_hand_size },
            QuantityMember::DrawCards { player, hand_size },
        ) => {
            *player == rule.controller
                && max_hand_size.is_none_or(|limit| *hand_size <= limit as usize)
        }
        (QuantityEvent::GainLife { player: who }, QuantityMember::GainLife { player, .. }) => {
            *who == mtg_contracts::kir::PlayerExpr::EachPlayer || *player == rule.controller
        }
        (
            QuantityEvent::DrawCard {
                except_first_in_draw_step,
            },
            QuantityMember::DrawCard {
                player,
                first_in_draw_step,
                ..
            },
        ) => *player == rule.controller && !(*except_first_in_draw_step && *first_in_draw_step),
        (QuantityEvent::DrawFromEmptyLibrary, QuantityMember::DrawCard { player, empty, .. }) => {
            *player == rule.controller && *empty
        }
        (QuantityEvent::CreateTokens { origin: o }, QuantityMember::Tokens { controller }) => {
            *controller == rule.controller && origin(o)
        }
        (QuantityEvent::ProduceMana, QuantityMember::Mana { activator, .. }) => {
            *activator == rule.controller
        }
        (
            QuantityEvent::PutCounters {
                counter,
                recipients,
                origin: o,
            },
            QuantityMember::Counters {
                controller,
                creature,
                counter: kind,
                ..
            },
        ) => {
            *controller == Some(rule.controller)
                && counter.as_ref().is_none_or(|c| c == *kind)
                // CR 614.1a: the replacement modifies only the event it describes; `creature`
                // says whether this member fits a printed "creature you control" recipient.
                && (*recipients == CounterRecipients::Permanents || *creature)
                && origin(o)
        }
        _ => false,
    }
}

impl RulesTxn {
    /// The functioning quantity replacements on the battlefield, in instance
    /// order (CR 604.1, 611.3a).
    #[inline]
    fn live_quantity_rules(&self) -> Result<Vec<LiveRule<'_>>, String> {
        live_quantity_rules(self)
    }

    #[inline]
    pub(super) fn has_quantity_rules(&self) -> Result<bool, String> {
        has_quantity_rules(self)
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
        replace_quantity(self, member, original, produced_by_effect, None)
    }

    /// CR 119.10: settle one source's positive gain against the prior and
    /// commit it once, with its actual amount and replacement lineage.
    #[inline]
    pub(super) fn replace_life_gain(
        &self,
        player: PlayerId,
        source: Option<ObjectId>,
        amount: &Quantity,
    ) -> Result<QuantityApplication, RuleError> {
        replace_life_gain(self, player, source, amount)
    }

    #[inline]
    pub(super) fn apply_life_gain(
        &mut self,
        application: QuantityApplication,
    ) -> Result<LifeChange, String> {
        apply_life_gain(self, application)
    }

    /// The recorded answer or a request to suspend the unwritten step.
    #[inline]
    fn replacement_answer(&self, request: OrderRequest) -> Result<ReplacementAnswer, RuleError> {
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

    /// The offered instances' permanents, which name them uniquely.
    #[inline]
    fn distinct_sources(offered: &[ReplacementKey]) -> Result<Vec<ObjectId>, String> {
        distinct_sources(offered)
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

fn live_quantity_rules(txn: &RulesTxn) -> Result<Vec<LiveRule<'_>>, String> {
    let mut rules = vec![];
    for holder in txn.battlefield_static_sources(None) {
        let abilities = &txn.copiable_definition(holder.id)?.static_abilities;
        if !abilities.iter().any(|a| {
            matches!(
                &a.effect,
                StaticEffect::Rule {
                    rule: StaticRule::ModifyQuantity { .. },
                    ..
                }
            )
        }) || txn.printed_abilities_lost(holder.id)?
        {
            continue;
        }
        for (index, ability) in abilities.iter().enumerate() {
            if let StaticEffect::Rule {
                rule: StaticRule::ModifyQuantity { event, change },
                condition: None,
            } = &ability.effect
                && ability.functioning_zone == FunctioningZone::Battlefield
            {
                rules.push(LiveRule {
                    key: ReplacementKey {
                        source: holder.id,
                        ability: u32::try_from(index).map_err(|_| "static ability index")?,
                    },
                    controller: holder.controller,
                    event,
                    change,
                });
            }
        }
    }
    rules.sort_by_key(|rule| rule.key);
    Ok(rules)
}
fn has_quantity_rules(txn: &RulesTxn) -> Result<bool, String> {
    Ok(!txn.live_quantity_rules()?.is_empty())
}
pub(super) fn replace_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
    entry_addition: Option<&Quantity>,
) -> Result<QuantityApplication, RuleError> {
    settle_quantity(
        txn,
        member,
        original,
        produced_by_effect,
        entry_addition,
        &mut [],
    )
}

/// CR 614.5, 614.16: one replacement decision per affected creator. Keep
/// the application on each part for occurrence evidence in proposal order.
pub(super) fn token_quantities(
    txn: &RulesTxn,
    events: &[ProposedEvent],
) -> Result<Vec<QuantityApplication>, RuleError> {
    let mut creators = BTreeMap::<PlayerId, Vec<usize>>::new();
    let mut rows = Vec::new();
    for (index, event) in events.iter().enumerate() {
        let ProposedEvent::CreateTokens {
            controller, count, ..
        } = event
        else {
            return Err("mixed token creation group".into());
        };
        creators.entry(*controller).or_default().push(index);
        let original = Quantity::from(i64::from(*count));
        rows.push(QuantityApplication {
            holder: None,
            player: None,
            counter: None,
            amount: original.clone(),
            original,
            applied: vec![],
        });
    }
    for (controller, indices) in creators {
        let mut total = Quantity::zero();
        let mut parts = Vec::with_capacity(indices.len());
        for &index in &indices {
            total.add(&rows[index].original);
            parts.push(rows[index].original.clone());
        }
        let application = settle_quantity(
            txn,
            QuantityMember::Tokens { controller },
            &total,
            true,
            None,
            &mut parts,
        )?;
        for (index, amount) in indices.into_iter().zip(parts) {
            rows[index].amount = amount;
            rows[index].applied.clone_from(&application.applied);
        }
    }
    Ok(rows)
}

fn settle_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
    entry_addition: Option<&Quantity>,
    token_parts: &mut [Quantity],
) -> Result<QuantityApplication, RuleError> {
    let mut amount = original.clone();
    let inherited = match member {
        QuantityMember::DrawCard { inherited, .. } => inherited,
        _ => &[],
    };
    let mut applied: Vec<ReplacementKey> = vec![];
    if *original > Quantity::zero() {
        let rules = txn.live_quantity_rules()?;
        // CR 616.1e: the placement already includes the external addition.
        // Refuse a real order choice until it can participate in the offer.
        if let Some(amount) = entry_addition {
            let add = QuantityModification::Add {
                amount: amount.clone(),
            };
            if rules.iter().any(|rule| {
                applies(rule, &member, produced_by_effect) && !rule.change.commutes_with(&add)
            }) {
                return Err("entry counter addition requires replacement ordering".into());
            }
        }
        loop {
            // CR 614.16: an effect-only rule can apply after another
            // replacement puts counters, even if the original event wasn't an effect.
            let effect = produced_by_effect || !applied.is_empty();
            let eligible = rules
                .iter()
                .filter(|rule| !inherited.contains(&rule.key) && applies(rule, &member, effect));
            let chosen = next_replacement(
                eligible,
                &applied,
                |rule| rule.key,
                |eligible| {
                    // CR 119.10: a gain replaced by nothing cannot be
                    // increased. Every order with a skip ends at zero.
                    if matches!(member, QuantityMember::GainLife { .. })
                        && let Some(skip) = eligible
                            .iter()
                            .position(|r| matches!(r.change, QuantityModification::Skip))
                    {
                        return Ok(skip);
                    }
                    if eligible
                        .iter()
                        .all(|rule| rule.change.commutes_with(eligible[0].change))
                    {
                        return Ok(0);
                    }
                    let (chooser, holder, shown, detail) = match member {
                        QuantityMember::Counters {
                            holder,
                            controller,
                            counter,
                            shown,
                            damage_source,
                            ..
                        } => (
                            controller.ok_or("replacement needs a controlled permanent")?,
                            TargetEntity::Object { object: holder },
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
                        QuantityMember::DrawCard { player, .. } => (
                            player,
                            TargetEntity::Player { player },
                            None,
                            QuantityOrder::Draw,
                        ),
                        _ => return Err("quantity replacements must commute for this event".into()),
                    };
                    let request = OrderRequest {
                        chooser,
                        holder,
                        shown,
                        choice: ReplacementChoice::Order {
                            detail,
                            applied: if inherited.is_empty() {
                                applied.clone()
                            } else {
                                inherited.to_vec()
                            },
                            offered: eligible.iter().map(|rule| rule.key).collect(),
                        },
                    };
                    let ReplacementAnswer::Order { key } = txn.replacement_answer(request)? else {
                        return Err("expected a replacement order answer".into());
                    };
                    eligible
                        .iter()
                        .position(|rule| rule.key == key)
                        .ok_or_else(|| "replacement answer outside its offer".into())
                },
            )?;
            let Some(chosen) = chosen else {
                break;
            };
            if matches!(member, QuantityMember::Tokens { .. }) {
                if !matches!(chosen.change, QuantityModification::Multiply { .. }) {
                    return Err("token creation requires a multiplicative replacement".into());
                }
                for count in &mut *token_parts {
                    *count = chosen.change.apply(count);
                }
            }
            amount = chosen.change.apply(&amount);
            applied.push(chosen.key);
            // CR 121.6b: the next event is a child draw, with its
            // own library and history, never a multiplied instruction.
            if amount == Quantity::zero() || matches!(member, QuantityMember::DrawCard { .. }) {
                break;
            }
        }
    }
    let (holder, counter, player) = match member {
        QuantityMember::Counters {
            holder, counter, ..
        } => (Some(holder), Some(counter.clone()), None),
        QuantityMember::Tokens { .. } => (None, None, None),
        QuantityMember::DrawCards { player, .. } | QuantityMember::DrawCard { player, .. } => {
            (None, None, Some(player))
        }
        QuantityMember::GainLife { player, source } => (source, None, Some(player)),
        QuantityMember::Mana {
            source, recipient, ..
        } => (Some(source), None, Some(recipient)),
    };
    Ok(QuantityApplication {
        holder,
        counter,
        player,
        original: original.clone(),
        amount,
        applied,
    })
}
fn replace_life_gain(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    amount: &Quantity,
) -> Result<QuantityApplication, RuleError> {
    // CR 119.7: a gain the player can't make doesn't happen and isn't an
    // event, so no replacement applies to it (CR 614.1) and nothing
    // triggers; the total stays as it was.
    if txn.player_restricted(player, PlayerAction::GainLife)? {
        return Ok(QuantityApplication {
            holder: source,
            player: Some(player),
            counter: None,
            original: amount.clone(),
            amount: Quantity::zero(),
            applied: vec![],
        });
    }
    txn.replace_quantity(QuantityMember::GainLife { player, source }, amount, false)
}
fn apply_life_gain(
    txn: &mut RulesTxn,
    application: QuantityApplication,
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
    Ok(change)
}
fn replacement_answer(
    txn: &RulesTxn,
    request: OrderRequest,
) -> Result<ReplacementAnswer, RuleError> {
    if let Some(answer) = txn
        .replacement_answers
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
        ReplacementChoice::Order { offered, .. } => RulesTxn::distinct_sources(offered)?
            .into_iter()
            .map(|object| Candidate::Replacement {
                choice: ReplacementOption::Source { object },
            })
            .collect(),
        ReplacementChoice::Move { offer } => offer
            .candidates
            .iter()
            .map(|candidate| Candidate::Replacement {
                choice: candidate.option(),
            })
            .collect(),
        ReplacementChoice::Entry {
            spec: spec @ EntryChoiceSpec::Color { .. },
        } => [Color::W, Color::U, Color::B, Color::R, Color::G]
            .into_iter()
            .filter(|&color| spec.admits_color(color))
            .map(|color| Candidate::Color { color })
            .collect(),
        ReplacementChoice::Entry {
            spec: EntryChoiceSpec::CreatureType,
        } => mtg_contracts::kir::CreatureType::all()
            .map(|kind| Candidate::CreatureType { kind })
            .collect(),
        // CR 614.12c: one candidate per printed anchor word, in print order.
        ReplacementChoice::Entry {
            spec: EntryChoiceSpec::Anchor { options },
        } => (0..options.len())
            .map(|index| u8::try_from(index).map(|index| Candidate::Instruction { index }))
            .collect::<Result<_, _>>()
            .map_err(|_| "too many anchor words")?,
        ReplacementChoice::Entry {
            spec: EntryChoiceSpec::Player { opponent },
        } => txn
            .apnap_seats()
            .filter(|&p| txn.is_live(p) && (!opponent || request.chooser != p))
            .map(|player| Candidate::Player { player })
            .collect(),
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
    })
}
fn distinct_sources(offered: &[ReplacementKey]) -> Result<Vec<ObjectId>, String> {
    let sources: Vec<ObjectId> = offered.iter().map(|k| k.source).collect();
    if sources.len() < 2 || sources.iter().collect::<BTreeSet<_>>().len() != sources.len() {
        return Err("replacement order candidates are not distinct permanents".into());
    }
    Ok(sources)
}
fn record_quantity(txn: &mut RulesTxn, application: QuantityApplication) {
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
        return Ok(Some(txn.commander_decision(
            request.object().ok_or("missing commander subject")?,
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
        Reason::Replacement {
            affected: match request.holder {
                TargetEntity::Player { .. } => Some(request.holder),
                TargetEntity::Object { .. } => {
                    request.shown.map(|object| TargetEntity::Object { object })
                }
            },
        },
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
                .then_some((answer.request.object()?, key.is_some()))
        })
        .collect()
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
    let chosen = match (&request.choice, input.one()?) {
        (
            ReplacementChoice::Order { offered, .. },
            Candidate::Replacement {
                choice: ReplacementOption::Source { object },
            },
        ) => {
            let key = *offered
                .iter()
                .find(|key| key.source == *object)
                .ok_or("replacement answer outside its offer")?;
            ReplacementAnswer::Order { key }
        }
        (ReplacementChoice::Move { offer }, Candidate::Replacement { choice })
            if !offer.commander_consent =>
        {
            let candidate = offer
                .candidates
                .iter()
                .find(|candidate| candidate.option::<Rules>() == *choice)
                .ok_or("move replacement answer outside its offer")?;
            ReplacementAnswer::Move {
                key: Some(candidate.key),
            }
        }
        (ReplacementChoice::Move { offer }, _) if offer.commander_consent => {
            let accept = input.flag(Flag::CommandZone)?;
            ReplacementAnswer::Move {
                key: accept.then_some(MoveReplacementKey::Commander),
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
        (ReplacementChoice::EntryQuestion { question }, _) => ReplacementAnswer::EntryQuestion {
            given: RulesTxn::entry_question_answer(question, input)?,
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
    txn.replacement_answers = order.answers.into();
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
    let rules = txn.live_quantity_rules()?;
    let live = |key: &ReplacementKey| rules.iter().any(|rule| rule.key == *key);
    order.answers.retain_mut(|answer| {
        let request = &mut answer.request;
        txn.is_live(request.chooser)
            && request
                .shown
                .is_none_or(|object| txn.current(object).is_ok())
            && match (&mut request.choice, &answer.chosen) {
                (
                    ReplacementChoice::Order {
                        offered, applied, ..
                    },
                    ReplacementAnswer::Order { key },
                ) => {
                    offered.retain(live);
                    applied.iter().all(live) && offered.contains(key)
                }
                (ReplacementChoice::Entry { .. }, ReplacementAnswer::Entry { .. }) => true,
                // CR 707.5: an original that left is asked about again.
                (
                    ReplacementChoice::EntryCopy { .. },
                    ReplacementAnswer::EntryCopy { original },
                ) => original.is_none_or(|object| txn.current(object).is_ok()),
                (ReplacementChoice::Move { .. }, ReplacementAnswer::Move { .. }) => request
                    .object()
                    .is_some_and(|object| txn.current(object).is_ok()),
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
    if !txn.state.rules.pending_concessions.is_empty() {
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
                ..
            } => {
                request.object().is_some()
                    && *amount > Quantity::zero()
                    && (damage_source.is_none() || *counter == CounterKind::MinusOneMinusOne)
            }
            ReplacementChoice::Order { detail, .. } => {
                request.holder
                    == (TargetEntity::Player {
                        player: request.chooser,
                    })
                    && request.shown.is_none()
                    && !matches!(detail, QuantityOrder::GainLife { amount, .. } if *amount <= Quantity::zero())
            }
            _ => request.object().is_some(),
        };
        if !valid || requests.contains(&request) {
            return Err("invalid or duplicate replacement request".into());
        }
        requests.push(request);
    }
    if let Some(request) = &order.request {
        let rules = txn.live_quantity_rules()?;
        if !txn.is_live(request.chooser) || txn.replacement_candidates(request)?.is_empty() {
            return Err("invalid replacement chooser or offer".into());
        }
        if let ReplacementChoice::Move { offer } = &request.choice
            && !offer.valid()
        {
            return Err("invalid move replacement offer".into());
        }
        if let ReplacementChoice::Order {
            offered, applied, ..
        } = &request.choice
            && (offered
                .iter()
                .chain(applied)
                .any(|key| !rules.iter().any(|rule| rule.key == *key))
                || offered.iter().any(|key| applied.contains(key)))
        {
            return Err("invalid replacement order".into());
        }
    } else if txn.state.rules.pending.is_some() {
        return Err("replacement replay has an unexpected answer".into());
    }
    for answer in &order.answers {
        let valid = match (&answer.request.choice, &answer.chosen) {
            (ReplacementChoice::Order { offered, .. }, ReplacementAnswer::Order { key }) => {
                offered.contains(key)
            }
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
