//! Permitted descriptions copied from offline compiler labels and the current frame.
//! Descriptions grant no legality, numeric bound, payment plan or rules permission.
//!
//! Child modules:
//! - `candidates`: candidate label dispatch and per-candidate-kind formatters.
//! - `reminders`: what a triggered keyword does, for a line that only names it.
//! - `sources`: `DecisionSource`, instruction lines, and frame/effect provenance.
//! - `stopped`: which held cards a rule forbids to cast, and which rule.
//! - `triggers`: trigger source labels, trigger ordering labels, and trigger candidates.
//! - `wording`: decision prompts, buttons, slots, and per-domain wording.

use crate::engine::{
    Candidate, CandidateLabel, CardFace, CardKind, Decision, DecisionContext, DecisionSource,
    DecisionSourceKind, Definition, DepartedObject, EffectKey, EffectiveTriggerAbility, Frame,
    ManaCost, Object, ObjectBefore, ObjectHandle, ObjectId, PendingTrigger, PlayerId, Quantity,
    Reason, Rules, RulesTxn, StackInstance, Viewer, Zone, ability_layers, copiable_identity,
    costs::OpenCut, face_down, rooms, tokens,
};
use mtg_contracts::ClauseAt;

mod candidates;
mod reminders;
mod sources;
mod stopped;
mod triggers;
mod wording;

#[cfg(feature = "testkit")]
pub(super) use wording::declared_options;
pub use wording::refusal_reason;
pub(crate) use wording::verb_words;
pub(in crate::engine) use wording::{
    answer_words, cost_words, counter_name, option_offer, option_words, plain_mana,
};

impl RulesTxn {
    /// A replacement effect's source object, when this viewer can see it.
    #[inline]
    pub(in crate::engine) fn effect_source_handle(
        &self,
        viewer: PlayerId,
        effect: &EffectKey,
    ) -> Option<ObjectHandle> {
        sources::effect_source_handle(self, viewer, effect)
    }

    /// `key`: the values the trigger came from (CR 113.7a, 712.15);
    /// `own`: a granted trigger was granted by the object that has it.
    #[inline]
    pub(crate) fn trigger_source_label(
        &self,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
        own: bool,
    ) -> Option<std::borrow::Cow<'_, str>> {
        triggers::trigger_source_label(self, key, ability, own)
    }

    #[inline]
    pub(in crate::engine) fn trigger_order_source_label(
        &self,
        viewer: PlayerId,
        trigger: &PendingTrigger,
    ) -> CandidateLabel {
        triggers::trigger_order_source_label(self, viewer, trigger)
    }

    /// CR 602.5: the rules that forbid activating abilities `object` has.
    #[inline]
    pub(in crate::engine) fn visible_activation_bans(
        &self,
        object: ObjectId,
        statics: Option<&[crate::CardId]>,
    ) -> Result<Vec<mtg_view::VisibleActivationBan>, String> {
        stopped::activation_bans(self, object, statics)
    }

    #[inline]
    pub(super) fn described_source(
        &self,
        viewer: PlayerId,
        object: ObjectId,
        kind: DecisionSourceKind,
        ability: Option<u32>,
    ) -> Option<DecisionSource> {
        sources::described_source(self, viewer, object, kind, ability)
    }

    /// `definition` overrides the object's live copiable values with the
    /// moment the caller names: the face an ability was activated or
    /// triggered from, or a departed source as it was.
    #[inline]
    fn described_face_source(
        &self,
        viewer: PlayerId,
        object: ObjectId,
        definition: Option<&Definition>,
        kind: DecisionSourceKind,
        ability: Option<u32>,
    ) -> Option<DecisionSource> {
        sources::described_face_source(self, viewer, object, definition, kind, ability)
    }

    /// The granting static's printed line, named by its source unless
    /// `own` (the object that has it granted it).
    #[inline]
    pub(in crate::engine) fn granted_line(
        &self,
        grant: ability_layers::GrantKey,
        key: Option<copiable_identity::ValuesKey>,
        own: bool,
    ) -> Option<String> {
        sources::granted_line(self, grant, key, own)
    }

    /// The line an ability on the stack shows, read only from the values it
    /// saved as it was put there, so it never changes while it waits (CR
    /// 113.7a). None for a spell or a gained ability.
    #[inline]
    pub(in crate::engine) fn stack_ability_line(
        &self,
        entry: &StackInstance,
    ) -> Option<std::borrow::Cow<'_, str>> {
        sources::stack_ability_line(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn stack_description(
        &self,
        viewer: PlayerId,
        entry: &StackInstance,
    ) -> Option<DecisionSource> {
        sources::stack_description(self, viewer, entry)
    }

    #[inline]
    pub(crate) fn permitted_decision_context(
        &self,
        viewer: PlayerId,
        request: Option<&Decision<Viewer>>,
    ) -> Option<DecisionContext> {
        permitted_decision_context(self, viewer, request)
    }

    #[inline]
    pub(crate) fn policy_decision_context(
        &self,
        viewer: PlayerId,
        request: Option<&Decision<Viewer>>,
    ) -> Option<DecisionContext> {
        policy_decision_context(self, viewer, request)
    }

    #[inline]
    fn candidate_label(
        &self,
        viewer: PlayerId,
        candidate: &Candidate<Viewer>,
        rules_candidate: Option<&Candidate<Rules>>,
    ) -> CandidateLabel {
        candidates::candidate_label(self, viewer, candidate, rules_candidate)
    }

    #[inline]
    pub(crate) fn effect_decision_context(
        &self,
        viewer: PlayerId,
        effect: &EffectKey,
    ) -> Option<DecisionContext> {
        sources::effect_decision_context(self, viewer, effect)
    }
}

/// CR 603.7, 113.10: the text a label shows for `block`: the clause at
/// `at` the face recorded, else the block's line.
pub(super) fn block_line(
    labels: &mtg_contracts::SourceLabels,
    at: Option<ClauseAt>,
    block: u32,
) -> Option<&str> {
    at.and_then(|at| labels.clause(at))
        .or_else(|| labels.blocks.get(block as usize).map(String::as_str))
}

fn policy_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    request: Option<&Decision<Viewer>>,
) -> Option<DecisionContext> {
    let decision = request.filter(|d| d.player == viewer)?;
    if matches!(decision.reason, Reason::Priority) {
        return None;
    }
    sources::provenance(txn, viewer, &decision.reason)
}

fn permitted_decision_context(
    txn: &RulesTxn,
    viewer: PlayerId,
    request: Option<&Decision<Viewer>>,
) -> Option<DecisionContext> {
    let decision = request.filter(|d| d.player == viewer)?;
    let rules = txn.decision_for(viewer).ok().flatten();
    let mut context = sources::provenance(txn, viewer, &decision.reason).unwrap_or_default();
    context.candidates = decision
        .candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let rc = rules.as_ref().and_then(|r| r.candidates.get(i));
            txn.candidate_label(viewer, c, rc)
        })
        .collect();
    let prices = (rules.as_ref()).and_then(|rules| txn.target_prices(rules).ok());
    for (label, (total, open)) in context
        .candidates
        .iter_mut()
        .zip(prices.unwrap_or_default())
    {
        label.price_open = open > OpenCut::Rise;
        label.mana = (!label.price_open).then_some(total);
    }
    let asking = txn.active_kernel_task().and_then(|task| task.asking());
    context.vote = asking.and_then(|asking| asking.vote);
    wording::describe(txn, decision, rules.as_ref(), &mut context);
    context.among = play_pool(txn, viewer);
    if matches!(decision.reason, Reason::Priority) {
        context.stopped = stopped::rows(txn, viewer, decision).unwrap_or_default();
    }
    context.waiting = triggers::waiting(txn)
        .and_then(|n| n.try_into().ok())
        .unwrap_or(0);
    context.progress = match &txn.state.rules.frame {
        Frame::Kernel { task } => task.repeat_progress(txn),
        _ => None,
    };
    Some(context)
}

/// CR 608.2g, 701.20e: the cards the chooser's open play offer is over, as far
/// as the chooser may identify them.
fn play_pool(txn: &RulesTxn, chooser: PlayerId) -> Vec<ObjectHandle> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return vec![];
    };
    if task.play_chooser() != Some(chooser) {
        return vec![];
    }
    let mut pool: Vec<_> = (task.play_pool().iter())
        .filter(|&&id| identified_candidate_object(txn, chooser, id).is_some())
        .filter_map(|&id| txn.handle_for(chooser, id).ok())
        .collect();
    // The step keeps its cards by internal id, which this seat must not learn.
    pool.sort();
    pool
}

fn identified_candidate_object(txn: &RulesTxn, viewer: PlayerId, id: ObjectId) -> Option<&Object> {
    // An old source may have a handle even after departure. A new incarnation
    // of the same card supplies neither the old source nor its visibility.
    let object = txn.current(id).ok()?;
    (txn.visible_to(viewer, object) && txn.object_identity_visible(viewer, object))
        .then_some(object)
}

/// The one name core text gives a player: the seat it sits in.
fn player_name(player: PlayerId) -> String {
    format!("Seat {}", player.0 + 1)
}

fn source_text(source: &Option<DecisionSource>, fallback: &str) -> String {
    source
        .as_ref()
        .map_or_else(|| fallback.to_owned(), |s| s.text.clone())
}

/// CR 116.2a, 601.2a, 903.8: name a priority play's origin only for an
/// identified card. The only library offer is the viewer's top card (CR 401.2).
fn zone_words(txn: &RulesTxn, viewer: PlayerId, handle: &ObjectHandle) -> &'static str {
    if !matches!(txn.state.rules.frame, Frame::Priority) {
        return "";
    }
    let object = txn
        .resolve_handle(viewer, handle)
        .ok()
        .and_then(|id| identified_candidate_object(txn, viewer, id));
    match object.map(|o| o.zone) {
        Some(Zone::Graveyard { .. }) => " from your graveyard",
        Some(Zone::Library { .. }) => " from the top of your library",
        Some(Zone::Exile) => " from exile",
        Some(Zone::Command { .. }) => " from the command zone",
        _ => "",
    }
}

/// The token a departed appearance was, unless it is a copy of a card.
fn departed_token<'t>(
    txn: &'t RulesTxn,
    facts: &ObjectBefore,
) -> Option<&'t tokens::TokenIdentity> {
    txn.state.rules.tokens.get(&facts.object.card).filter(|t| {
        !matches!(
            t.form(),
            tokens::IdentityForm::CardCopy | tokens::IdentityForm::PrepareCopy
        )
    })
}

/// CR 701.50b, 707.2: the last known name of a departed object and the
/// printed card that gives it; none for one that left with no name to give.
fn departed_name(txn: &RulesTxn, facts: &ObjectBefore) -> Option<(String, Option<String>)> {
    let card = facts.object.card;
    // CR 708.9, 712.12a: only a permanent leaving face down reveals its
    // actual front here. A face-down token has no printing (CR 708.2).
    let key = if facts.face_down.is_some() {
        (facts.zone == Zone::Battlefield && departed_token(txn, facts).is_none())
            .then(|| copiable_identity::ValuesKey::printed(card, CardFace::Front))
    } else if facts.exiled_face_down.is_some() {
        None
    } else {
        txn.fact_key(facts).ok().flatten()
    };
    // CR 731.2a: a merged permanent had its topmost component's name.
    let top = facts.components()[0];
    let merged = (facts.face_down.is_none() && !facts.merged.is_empty())
        .then(|| txn.fact_definition(facts).ok())
        .flatten();
    let name = &(key.and_then(|key| txn.face_definition(key).ok()))
        .or(merged)?
        .name;
    let oracle_id = match merged {
        Some(d) => (!d.oracle_id.starts_with("token:")).then(|| d.oracle_id.clone()),
        None => key.and_then(|key| txn.key_oracle_id(key).ok().flatten()),
    };
    Some((rooms::label(txn, top, name), oracle_id))
}

/// What every seat may read of an object that has left (CR 608.2h, 708.9);
/// none for a card last in a hidden zone.
pub(super) fn departed_object(txn: &RulesTxn, facts: &ObjectBefore) -> Option<DepartedObject> {
    if matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. }) {
        return None;
    }
    let (name, oracle_id) = departed_name(txn, facts)?;
    let values = &facts.characteristics;
    let creature = facts.zone == Zone::Battlefield && values.has_type(CardKind::Creature);
    let size = |value: &Option<Quantity>| value.clone().filter(|_| creature);
    Some(DepartedObject {
        name,
        oracle_id,
        power: size(&values.power),
        toughness: size(&values.toughness),
    })
}

/// The label of a departed candidate.
fn departed_label(txn: &RulesTxn, facts: &ObjectBefore) -> CandidateLabel {
    let (text, departed_oracle_id) =
        departed_name(txn, facts).unwrap_or_else(|| ("Face-down permanent".into(), None));
    CandidateLabel {
        departed_creator_oracle_id: departed_token(txn, facts)
            .filter(|_| facts.zone == Zone::Battlefield && facts.face_down.is_none())
            .and_then(|t| txn.token_creator_oracle_id(t).ok().flatten()),
        text,
        departed_oracle_id,
        ..Default::default()
    }
}

fn object_candidate_text(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &ObjectHandle,
    back: bool,
) -> String {
    let Ok(id) = txn.resolve_handle(viewer, handle) else {
        return "Card".into();
    };
    let definition = identified_candidate_object(txn, viewer, id).and_then(|object| {
        if back {
            txn.card_definition(id.card).ok()?.face(CardFace::Back)
        } else if object.face_down.is_some() || object.exiled_face_down.is_some() {
            txn.physical_definition(id.card)
                .ok()
                .and_then(|card| card.face(object.face()))
        } else {
            txn.copiable_definition(id).ok()
        }
    });
    if let Some(definition) = definition {
        return rooms::label(txn, id, &definition.name);
    }
    match txn.current(id).ok().map(|object| object.zone) {
        Some(Zone::Battlefield) => "Face-down permanent",
        Some(Zone::Stack) => face_down::SPELL_LABEL,
        Some(Zone::Exile) => "the face-down card",
        _ => "Card",
    }
    .into()
}

/// CR 207.2c, 702.138a: a keyword route or ability word names the card it
/// works from as the viewer's zone shows it, on the face the action casts
/// (CR 702.127a: Aftermath names its half).
fn keyword_text(
    txn: &RulesTxn,
    viewer: PlayerId,
    word: &str,
    handle: &ObjectHandle,
    back: bool,
) -> String {
    format!(
        "{word} {}",
        object_candidate_text(txn, viewer, handle, back)
    )
}

/// Whether two costs ask for the same mana, in whatever order each lists it.
fn same_mana(a: &ManaCost, b: &ManaCost) -> bool {
    let sorted = |cost: &ManaCost| {
        let mut cost = cost.clone();
        cost.colored.sort();
        cost.parts.sort_by_key(|part| (part.by, part.reducible));
        cost
    };
    sorted(a) == sorted(b)
}

/// Printed symbol text for a mana cost, generic first; empty for no mana.
/// "{1}{U} and 2 life": what a permission asks for a cast; empty if free.
pub(super) fn price_words(price: &mtg_contracts::kir::PlayPrice) -> String {
    let cost = price.cost();
    let mana = Some(cost.base_mana()).filter(|mana| !mana.is_zero() || cost.xs() > 0);
    let mana = mana.map(|mana| "{X}".repeat(cost.xs().into()) + &mana_symbols(&mana));
    let life = (cost.terms.computed_life()).map(|_| "life equal to its mana value".to_owned());
    let terms = mtg_contracts::kir::LockedCost {
        mana: None,
        terms: cost.terms.fixed(),
    };
    let terms = Some(wording::cost_words(&terms)).filter(|words| !words.is_empty());
    let parts: Vec<_> = (mana.into_iter().chain(life))
        .chain(terms.map(|words| words[..1].to_lowercase() + &words[1..]))
        .collect();
    parts.join(" and ")
}

pub(super) fn mana_symbols(mana: &ManaCost) -> String {
    mana.symbols()
}
