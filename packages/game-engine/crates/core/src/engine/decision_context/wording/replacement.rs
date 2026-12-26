//! Replacement, entry, anchor-word, merge-placement, and damage-replacement wording.

use super::{PROMPT_LIMIT, Prompt, choices, offers, source_name};
use crate::engine::decision_context::{
    identified_candidate_object, object_candidate_text, player_name, sources,
};
use crate::engine::{
    Candidate, CandidateLabel, DamageEffectKind, Decision, DecisionContext, DecisionSource,
    DecisionSourceKind, EffectKey, Flag, Frame, MoveRule, ObjectHandle, ObjectId, PlayerId,
    PlayerTargetEntity, Reason, ReplacementKey, ReplacementOption, ResolutionChoice, Rules,
    RulesTxn, Shape, Things, Viewer, Zone, battlefield_entry, kir, merge,
    replacement::{self, QuantityOrder, ReplacementAnswer, ReplacementChoice},
};
use mtg_contracts::Quantity;
use mtg_contracts::kir::{ChoiceDomain, EntryChoice, EventChange, ValueDomain};
use std::borrow::Cow;
use std::collections::BTreeMap;

pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    mut name: Option<String>,
) -> Prompt {
    let viewer = d.player;
    let frame = &txn.state.rules.frame;
    let Reason::Replacement { affected } = &d.reason else {
        unreachable!("non-replacement reason routed to replacement::describe");
    };
    let (mut prompt, action) = replacement(frame);
    if let Some(asked) = instead_of(txn, d, frame, &mut ctx.candidates) {
        prompt = asked;
    }
    if let Some(recipient) = affected
        && let Some(hit) = damage(txn, viewer, recipient, &mut ctx.candidates)
    {
        prompt = hit;
    }
    if let Some(title) = arranging(txn, viewer, frame).or_else(|| entering(txn, viewer, frame)) {
        name = Some(title);
    }
    Prompt {
        heading: "Replacement",
        prompt: prompt.into(),
        name,
        commit: Some(Cow::Borrowed(action)),
        empty: Some("Don't copy"),
        verb: None,
        direction: None,
        place: None,
    }
}

/// CR 702.52a: the cards `effect`'s dredge mills, if it is a dredge.
pub(in crate::engine::decision_context) fn dredge(
    txn: &RulesTxn,
    effect: EffectKey,
) -> Option<Quantity> {
    let EffectKey::StaticAbility { ability } = effect else {
        return None;
    };
    txn.held_static(ability)
        .ok()??
        .ability
        .dredge_amount()
        .cloned()
}

/// CR 614.1a, 616.1: an offer of "you may \u{2026} instead" names the draw or the
/// life gain it replaces, in its question and in each answer.
fn instead_of(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    frame: &Frame,
    labels: &mut [CandidateLabel],
) -> Option<&'static str> {
    let ReplacementChoice::Order {
        detail, optional, ..
    } = request(frame)?
    else {
        return None;
    };
    let (mut prompt, kept, instead) = match detail {
        QuantityOrder::Draw => ("Replace your draw?", "Draw a card".into(), "drawing"),
        QuantityOrder::GainLife { amount, .. } => (
            "Replace your life gain?",
            format!("Gain {amount} life"),
            "gaining life",
        ),
        // CR 614.1a: no static may offer to replace another event.
        _ => return None,
    };
    let (mut may, mut dredges) = (false, true);
    for (candidate, label) in d.candidates.iter().zip(labels) {
        match candidate {
            Candidate::Flag {
                flag: Flag::Decline,
            } => label.text.clone_from(&kept),
            Candidate::Replacement {
                choice: ReplacementOption::Effect { effect, .. },
            } => {
                let effect = txn.resolve_effect_handle(d.player, effect).ok()?;
                let key = ReplacementKey::Effect { effect };
                let rule = replacement::applied_replacement(txn, &key)
                    .ok()??
                    .replacement;
                may |= rule.optional;
                if dredge(txn, effect).is_none() {
                    dredges = false;
                    if rule.optional {
                        label.text = match (&rule.change, &rule.then, detail) {
                            (EventChange::Nothing, None, QuantityOrder::Draw) => {
                                format!("{}: skip the draw", label.text)
                            }
                            _ => format!("{}: instead of {instead}", label.text),
                        };
                    }
                }
            }
            _ => {}
        }
    }
    // CR 616.1: beside one that must apply, only the order is asked.
    if !*optional {
        return (may && matches!(detail, QuantityOrder::Draw))
            .then_some("Which applies to your draw first?");
    }
    if dredges && matches!(detail, QuantityOrder::Draw) {
        prompt = "Draw, or dredge?";
    }
    Some(prompt)
}

pub(super) fn request(frame: &Frame) -> Option<&ReplacementChoice> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    Some(&order.request.as_ref()?.choice)
}

/// CR 616.1: where one of several move effects puts the object, and which
/// effect or rule that is.
pub(in crate::engine::decision_context) fn moved(
    txn: &RulesTxn,
    viewer: PlayerId,
    destination: Zone,
    rules_candidate: Option<&Candidate<Rules>>,
    source: Option<&DecisionSource>,
) -> String {
    let place = match destination {
        Zone::Exile => "Exile it",
        Zone::Hand { .. } => "Put it into hand",
        Zone::Command { .. } => "Put it in the command zone",
        Zone::Library { .. } => "Put it in the library",
        Zone::Graveyard { .. } => "Put it in the graveyard",
        Zone::Battlefield => "Put it onto the battlefield",
        Zone::Stack => "Put it on the stack",
    };
    let (rule, plays) = match (request(&txn.state.rules.frame), rules_candidate) {
        (Some(ReplacementChoice::Move { offer }), Some(Candidate::Replacement { choice })) => (
            offer.chosen(choice).and_then(|c| match c.key {
                ReplacementKey::Rule { rule } => Some(rule),
                ReplacementKey::Effect { .. } => None,
            }),
            matches!(
                choice,
                ReplacementOption::Move {
                    grants_play: true,
                    ..
                }
            ),
        ),
        _ => (None, false),
    };
    match rule {
        Some(MoveRule::Rebound { .. }) => format!("{place} with rebound"),
        Some(MoveRule::Inset {
            finish: mtg_contracts::Finish::ExileAndPlayFront,
            ..
        }) => format!("{place} on an adventure"),
        Some(MoveRule::Inset {
            finish: mtg_contracts::Finish::ShuffleOwner,
            ..
        }) => "Shuffle it into its owner’s library".into(),
        Some(MoveRule::Buyback { .. }) => format!("{place} (buyback)"),
        Some(MoveRule::Finality) => format!("{place} (finality counter)"),
        Some(MoveRule::StackDeparture { .. } | MoveRule::Commander) => place.into(),
        // CR 702.35a: the one static of a card that lets it be cast from
        // where it moves the card.
        None if plays => format!("{place} with madness"),
        None => match source.and_then(|source| effect_name(txn, viewer, source)) {
            Some(name) => format!("{place} ({name})"),
            None => place.into(),
        },
    }
}

/// The name of the object an effect comes from, or of its card once that
/// object has gone.
fn effect_name(txn: &RulesTxn, viewer: PlayerId, source: &DecisionSource) -> Option<String> {
    let live = source.object.as_ref().filter(|handle| {
        (txn.resolve_handle(viewer, handle).ok())
            .is_some_and(|id| identified_candidate_object(txn, viewer, id).is_some())
    });
    match live {
        Some(handle) => Some(object_candidate_text(txn, viewer, handle, false)),
        None => (txn.prepared.catalog)
            .definition_by_oracle_id(&source.oracle_id)
            .map(|card| card.name.clone()),
    }
}

/// CR 614.12c: an anchor-word option is labelled with its printed word.
pub(in crate::engine::decision_context) fn anchor_word(frame: &Frame, index: u8) -> Option<String> {
    if matches!(
        frame,
        Frame::ResolutionChoice {
            choice: ResolutionChoice::MergePlace,
            ..
        }
    ) {
        return merge::PLACES
            .get(usize::from(index))
            .map(|place| (*place).into());
    }
    let Some(ReplacementChoice::Entry { asked: choice }) = request(frame) else {
        return None;
    };
    choice.domain.words()?.get(usize::from(index)).cloned()
}

/// CR 614.12c: the printed line an anchor word marks, read from the card the
/// entrant enters as: its own, or the one it copies (CR 707.5). It names no
/// object, so the option stays a word and not a card.
pub(in crate::engine::decision_context) fn anchor_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: u8,
) -> Option<DecisionSource> {
    let frame = &txn.state.rules.frame;
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    let request = order.request.as_ref()?;
    let ReplacementChoice::Entry { asked: choice } = &request.choice else {
        return None;
    };
    entering(txn, viewer, frame)?;
    let holder = request.object()?;
    let copied = (order.answers.iter().rev())
        .filter(|answer| answer.request.object() == Some(holder))
        .find_map(|answer| match answer.chosen {
            ReplacementAnswer::EntryCopy { original } => original,
            _ => None,
        });
    let (card, definition) = match copied {
        Some(id) => {
            identified_candidate_object(txn, viewer, id)?;
            (id, txn.copiable_definition(id).ok()?)
        }
        None => (holder, txn.proposal_definition(holder, false).ok()?),
    };
    if !definition.entry_choices().any(|other| other == choice) {
        return None;
    }
    let word = choice.domain.words()?.get(usize::from(index))?;
    let marked = (definition.static_abilities.iter())
        .position(|ability| ability.effect.anchor() == Some((choice.link, word)))?;
    let labels = definition.source_labels.as_ref()?;
    Some(DecisionSource {
        kind: DecisionSourceKind::Effect,
        oracle_id: txn.visible_ability_oracle_id(card).ok()?.into(),
        object: None,
        ability: None,
        text: (labels.blocks)
            .get(*labels.statics.get(marked)? as usize)?
            .clone(),
    })
}

/// CR 731.3b: the card a merged permanent's order lists at `index`. A
/// face-down one is unnamed but to the player who may look at it (CR 708.5).
pub(in crate::engine::decision_context) fn arranged_card(
    txn: &RulesTxn,
    viewer: PlayerId,
    index: u8,
) -> Option<String> {
    let Frame::ReplacementOrder { order } = &txn.state.rules.frame else {
        return None;
    };
    let request = order.request.as_ref()?;
    let ReplacementChoice::Arrange { cards, .. } = &request.choice else {
        return None;
    };
    let id = *cards.get(usize::from(index))?;
    let permanent = txn.current(request.object()?).ok()?;
    if permanent.hides(id) && !txn.component_visible(viewer, permanent) {
        return Some("The face-down card".into());
    }
    Some(txn.physical_definition(id.card).ok()?.name.clone())
}

/// CR 731.3a-b: what a merged permanent's order is headed by: the spell or
/// ability moving it as `viewer` sees it, else where its cards go.
fn arranging(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let ReplacementChoice::Arrange { zone: to, .. } = request(frame)? else {
        return None;
    };
    Some(mover(txn, viewer, frame).unwrap_or_else(|| choices::zone(*to).into()))
}

/// The spell or ability whose move or token the suspended step makes, as
/// `viewer` sees it.
pub(super) fn mover(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    let mut frame = txn.saved_frame(order.resume).ok()?;
    loop {
        let stack_id = match frame {
            Frame::ManaAbility { activation } => {
                let source = txn.handle_for(viewer, activation.source).ok()?;
                return Some(object_candidate_text(txn, viewer, &source, false));
            }
            Frame::Resolve { frame } | Frame::ResolutionChoice { frame, .. } => {
                Some(frame.stack_id)
            }
            _ => frame.announcement().map(|cast| cast.stack_id),
        };
        if let Some(id) = stack_id {
            let entry = txn.entry(id).ok()?;
            return source_name(txn, viewer, &sources::entry_context(txn, viewer, entry));
        }
        frame = txn.saved_frame(frame.parent()?).ok()?;
    }
}

/// The object the question is about; a token doesn't exist yet.
pub(super) fn holder(frame: &Frame) -> Option<ObjectId> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    order.request.as_ref()?.object()
}

/// CR 614.12, 707.5: what an entry question is headed by: the entering card
/// where it still is, only when it is face up and `viewer` may identify it.
pub(super) fn entering(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let Frame::ReplacementOrder { order } = frame else {
        return None;
    };
    let request = order.request.as_ref()?;
    let (ReplacementChoice::EntryCopy { .. }
    | ReplacementChoice::Entry { .. }
    | ReplacementChoice::EntryQuestion {
        question:
            kir::EntryQuestion::Give { .. }
            | kir::EntryQuestion::Attack { .. }
            | kir::EntryQuestion::Counters { .. },
    }) = &request.choice
    else {
        return None;
    };
    // What it attacks is asked of the object it becomes; name it as it still is.
    let id = txn.state.rules.objects.get(&request.object()?.card)?.id;
    let entrant = identified_candidate_object(txn, viewer, id)?;
    if entrant.face_down.is_some() || entrant.exiled_face_down.is_some() {
        return None;
    }
    let handle = txn.handle_for(viewer, id).ok()?;
    Some(object_candidate_text(txn, viewer, &handle, false))
}

/// CR 508.4: the name of the token being created that asks what it attacks.
pub(super) fn entering_token(frame: &Frame) -> Option<&str> {
    match request(frame)? {
        ReplacementChoice::EntryQuestion {
            question: kir::EntryQuestion::Attack { token, .. },
        } => token.as_ref()?.name.as_deref(),
        _ => None,
    }
}

/// CR 614.12a: what is given for the entry the question is about.
pub(super) fn entry_gift(frame: &Frame) -> Option<&Things> {
    match request(frame)? {
        ReplacementChoice::EntryQuestion {
            question: kir::EntryQuestion::Give { cost, .. },
        } => Some(cost),
        _ => None,
    }
}

/// CR 702.140c: the question where the resolving spell merges, naming the
/// creature as `viewer` sees it.
pub(super) fn merging(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::MergePlace,
    } = frame
    else {
        return None;
    };
    let host = merge::merging(txn, frame).ok().flatten();
    let name = host
        .filter(|(_, host)| identified_candidate_object(txn, viewer, *host).is_some())
        .and_then(|(_, host)| txn.handle_for(viewer, host).ok())
        .map(|host| object_candidate_text(txn, viewer, &host, false));
    let asked = name.and_then(|name| {
        let short = name.split(',').next().unwrap_or_default();
        [name.as_str(), short]
            .map(|name| format!("Merge with {name}?"))
            .into_iter()
            .find(|prompt| prompt.chars().count() <= PROMPT_LIMIT)
    });
    Some(asked.unwrap_or_else(|| "Merge with this creature?".into()))
}

fn replacement(frame: &Frame) -> (&'static str, &'static str) {
    use ReplacementChoice::*;
    match request(frame) {
        Some(Move { .. }) => ("Where should it go?", "Move"),
        Some(Entry { asked: choice }) => (entry_choice(choice), "Choose"),
        // CR 731.3b: elsewhere the order is one of timestamps, with no top.
        Some(Arrange { zone, .. }) => (
            match zone {
                Zone::Library { .. } | Zone::Graveyard { .. } => "Order them, top card first",
                _ => "Order them",
            },
            "Set order",
        ),
        Some(EntryCopy { .. }) => ("Choose what to copy", "Copy"),
        // CR 616.1: regeneration or a shield counter replaces the destroy.
        Some(Destroy { .. }) => ("Which effect replaces the destroy?", "Apply"),
        _ => ("Which effect applies first?", "Apply"),
    }
}

fn entry_choice(choice: &EntryChoice) -> &'static str {
    match &choice.domain {
        ChoiceDomain::Value { kind } => match kind {
            ValueDomain::Colors { .. } => "Choose a colour",
            ValueDomain::CreatureType { .. } => "Choose a creature type",
            ValueDomain::CardType { .. } => "Choose a card type",
            ValueDomain::LandType { .. } => "Choose a land type",
            ValueDomain::Number { .. } => "Choose a number",
            ValueDomain::Parity => "Choose odd or even",
            ValueDomain::CardName { .. } => "Name a card",
            _ => "Choose one",
        },
        ChoiceDomain::Players { players, .. } if players.is_opponents_of_you() => {
            "Choose an opponent"
        }
        ChoiceDomain::Players { .. } => "Choose a player",
        _ => "Choose one",
    }
}

pub(super) fn entry(
    choice: battlefield_entry::EntryChoice,
    tapped: bool,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
) -> offers::Offer {
    use battlefield_entry::EntryChoice::*;
    match choice {
        Life(n) if tapped => offers::offer(
            "Still enters tapped",
            &format!("Pay {n} life"),
            "Pay nothing",
        ),
        Life(n) => offers::offer(
            &format!("Pay {n} life to enter untapped?"),
            &format!("Pay {n} life"),
            "Enter tapped",
        ),
        Reveal(_) if matches!(&d.shape,Shape::Pick{slots,..} if slots.first().is_some_and(|s|s.allowed.len()==1)) => {
            offers::offer("No card to reveal", "Reveal", "Enter tapped")
        }
        Reveal(_) if tapped => offers::offer("Still enters tapped", "Reveal", "Keep private"),
        Reveal(filter) => {
            let types =
                choices::reveal_types(&filter).unwrap_or_else(|| "a qualifying card".into());
            ctx.detail = Some(format!("Reveal {types} from your hand to enter untapped."));
            let prompt = format!("Reveal {types} → untapped");
            offers::offer(
                if prompt.chars().count() <= 36 {
                    &prompt
                } else {
                    "Reveal → enter untapped"
                },
                "Reveal",
                "Enter tapped",
            )
        }
    }
}

/// CR 616.1. One effect can apply to several hits, or several effects to
/// one hit. Only the damaging source gets a hit number on the battlefield.
fn damage(
    txn: &RulesTxn,
    viewer: PlayerId,
    recipient: &PlayerTargetEntity,
    labels: &mut [CandidateLabel],
) -> Option<&'static str> {
    let first = labels.first()?.hit.as_ref()?;
    let mut several_effects = false;
    let mut several_hits = false;
    let mut sources = BTreeMap::<String, Vec<ObjectHandle>>::new();
    let mut names = Vec::new();
    for label in labels.iter() {
        let hit = label.hit.as_ref()?;
        several_effects |= hit.effect != first.effect;
        several_hits |= hit.damage != first.damage;
        let source = &hit.damage_source;
        // CR 616.1: an effect that changes several hits at once names none.
        let (effect, damage) =
            (txn.resolve_damage_effect_pair(viewer, &hit.effect, &hit.damage)).ok()?;
        let pair = crate::DamageEffectCandidate { effect, damage };
        if crate::engine::damage::chosen_hits(txn, txn.pending_damage().ok()?, &pair)
            .ok()?
            .len()
            > 1
        {
            names.push(("all the damage".into(), 0));
            continue;
        }
        let name = source.current.as_ref().map_or_else(
            || hit.last_known_name.clone().unwrap_or_else(|| "Card".into()),
            |h| object_candidate_text(txn, viewer, h, false),
        );
        let group = sources.entry(name.clone()).or_default();
        let handle = source.current.as_ref().unwrap_or(&source.announced);
        let index = group.iter().position(|h| h == handle).unwrap_or_else(|| {
            group.push(handle.clone());
            group.len() - 1
        });
        names.push((name, index));
    }
    let prompt = match (several_effects, several_hits) {
        (true, true) => "Choose the effect and hit",
        (true, false) => "Which effect applies first?",
        _ if first.kind == DamageEffectKind::PreventDamage => "Which hit should be prevented?",
        _ => "Which hit should change?",
    };
    let to = match recipient {
        PlayerTargetEntity::Player { player } if *player == viewer => "you".into(),
        PlayerTargetEntity::Player { player } => player_name(*player),
        PlayerTargetEntity::Object { object } => object_candidate_text(txn, viewer, object, false),
    };
    for (label, (mut name, index)) in labels.iter_mut().zip(names) {
        let hit = label.hit.as_mut()?;
        if sources.get(&name).is_some_and(|group| group.len() > 1) {
            hit.source_ordinal = Some(index as u32 + 1);
            name.push_str(&format!(" {}", index + 1));
        }
        let effect = if several_effects {
            // CR 122.1c: an effect whose source is the affected object
            // (a shield counter) is named by its kind.
            let source = hit
                .effect_source
                .current
                .as_ref()
                .filter(
                    |h| !matches!(recipient, PlayerTargetEntity::Object { object } if object == *h),
                )
                .map(|h| object_candidate_text(txn, viewer, h, false))
                .or_else(|| hit.label.clone())
                .unwrap_or_else(|| label.text.clone());
            format!("{source} · ")
        } else {
            String::new()
        };
        let mut destination = to.clone();
        if let Some(after) = hit
            .recipient_after
            .as_ref()
            .and_then(|r| r.current.as_ref())
        {
            destination.push_str(&format!(
                " → {}",
                object_candidate_text(txn, viewer, after, false)
            ));
        }
        label.text = format!(
            "{effect}{name} · {} → {} to {destination}",
            hit.amount_before, hit.amount_after
        );
    }
    Some(prompt)
}
