//! Immediate tasks for the deciding seat. Only the projected shape can authorize an answer.
//!
//! Child modules:
//! - `casting`: casting offers, declared options, modal choices, play offers, and activations.
//! - `choices`: library search/order/partition, selection/value prompts, and movement/route helpers.
//! - `declaration`: combat prompts, attacker/blocker requirements, and declaration refusal reasons.
//! - `decline`: declining a move of an inspected card.
//! - `menu`: short menu labels for activated abilities and instruction choices.
//! - `nouns`: object and target filter descriptions in words.
//! - `offers`: resolution selection prompts and optional/yes-no/payment offers.
//! - `payment`: payment, mana, chosen-object cost, sacrifice, and mana-ability wording.
//! - `replacement`: replacement, entry, anchor-word, merge-placement, and damage-replacement wording.
//! - `targets`: target slot names, targeting/retargeting/attachment/division prompts, and originals.
//! - `turn`: priority, opening-hand setup, commander return, legend rule, untap, discard, and triggers.

use super::{identified_candidate_object, object_candidate_text};
use crate::engine::{
    Action, Answer, Candidate, CandidateLabel, CardKind, ChoiceGroup, Color, Decision,
    DecisionContext, Frame, KeywordAbility, OrderDirection, PlayerId, Reason, Rules, RulesTxn,
    Shape, Slot, SlotLabel, SlotRole, Viewer, Zone,
};
use mtg_contracts::kir::{CounterKind, Declaration, Destination, Node};
use mtg_view::ChooseValueKind;
use std::borrow::Cow;
use std::collections::BTreeMap;

mod casting;
mod choices;
mod declaration;
mod decline;
mod menu;
mod nouns;
mod offers;
mod payment;
mod replacement;
mod targets;
mod turn;

pub(in crate::engine::decision_context) use casting::{
    activation, alternative_total, given_option_source, land_permission_oracle_id, mode,
    offered_owner, picked_less, zone_cast_offer,
};
pub(in crate::engine) use casting::{declared_options, option_offer, plain_mana};
pub use declaration::refusal_reason;

/// The menu words for one instruction that has no target.
pub(in crate::engine) fn verb_words(verb: &mtg_contracts::kir::Verb) -> Option<String> {
    menu::verb_words(verb, &[], 36)
}
pub(in crate::engine) use menu::option_words;
pub(in crate::engine) use offers::answer_words;
pub(in crate::engine::decision_context) use payment::payment_order;
pub(in crate::engine::decision_context) use replacement::{
    anchor_source, anchor_word, arranged_card,
};

/// CR 608.2c, 614.1a: where a pending search or inspected pick is
/// instructed to go, never the result after replacements (CR 903.9b's
/// commander choice stays its own decision). A partial route (entry
/// counters or effects, attacking, face down, another controller) is absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickRoute<'a> {
    To(&'a Destination),
    /// CR 701.23a: the split's chosen land enters tapped, the other goes to hand.
    TappedRestHand,
}

impl RulesTxn {
    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn pick_route<S: crate::engine::Space>(
        &self,
        reason: &Reason<S>,
    ) -> Option<PickRoute<'_>> {
        pick_route_impl(self, reason)
    }
}

#[cfg(feature = "testkit")]
fn pick_route_impl<'txn, S: crate::engine::Space>(
    txn: &'txn RulesTxn,
    reason: &Reason<S>,
) -> Option<PickRoute<'txn>> {
    choices::pick_route(pending_node(txn), reason)
}

fn pending_node(txn: &RulesTxn) -> Option<&Node> {
    match &txn.state.rules.frame {
        Frame::Kernel { task } => txn.node_at(task).ok().map(|(n, _)| n),
        Frame::ResolutionChoice { frame, .. } => txn.resolving_node(frame).ok().map(|(n, _)| n),
        _ => None,
    }
}

/// Whether the payment being announced is "any amount of mana" (CR 107.3f).
fn pays_any(txn: &RulesTxn) -> bool {
    let Frame::ResolutionPayment { payment, .. } = &txn.state.rules.frame else {
        return false;
    };
    let Ok(Frame::Kernel { task }) = txn.saved_frame(payment.resume) else {
        return false;
    };
    (txn.node_at(task)).is_ok_and(|(node, _)| node.pays_any())
}

fn counted(verb: &str, n: u32, noun: &str) -> String {
    let plural = if n == 1 { "" } else { "s" };
    format!("{verb} {n} {noun}{plural}")
}

fn title(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn kind_name(kind: &CardKind) -> &'static str {
    match kind {
        CardKind::Land => "land",
        CardKind::Creature => "creature",
        CardKind::Instant => "instant",
        CardKind::Sorcery => "sorcery",
        CardKind::Enchantment => "enchantment",
        CardKind::Artifact => "artifact",
        CardKind::Planeswalker => "planeswalker",
        CardKind::Kindred => "kindred",
    }
}

/// Two sentences for one detail line, or the one there is.
fn both(first: Option<String>, then: Option<String>) -> Option<String> {
    match (first, then) {
        (Some(first), Some(then)) => Some(format!("{first} · {then}")),
        (first, then) => first.or(then),
    }
}

fn counter_name(counter: &CounterKind) -> String {
    match counter {
        CounterKind::Named { name } => name.clone(),
        CounterKind::Keyword { keyword } => keyword_name(keyword),
        CounterKind::PlusOnePlusOne => "+1/+1".into(),
        CounterKind::MinusOneMinusOne => "−1/−1".into(),
        _ => format!("{counter:?}").to_lowercase(),
    }
}

/// CR 702: a keyword as printed in rules text ("first strike", "protection from red").
pub(super) fn keyword_name(keyword: &KeywordAbility) -> String {
    use KeywordAbility::*;
    let protection = |color| format!("protection from {color}");
    match keyword {
        FirstStrike => "first strike".into(),
        DoubleStrike => "double strike".into(),
        ProtectionFromWhite => protection("white"),
        ProtectionFromBlue => protection("blue"),
        ProtectionFromBlack => protection("black"),
        ProtectionFromRed => protection("red"),
        ProtectionFromGreen => protection("green"),
        ProtectionFromEverything => protection("everything"),
        // Every other keyword is one word.
        _ => format!("{keyword:?}").to_lowercase(),
    }
}

pub(super) fn colour(color: &Color) -> &'static str {
    match color {
        Color::W => "White",
        Color::U => "Blue",
        Color::B => "Black",
        Color::R => "Red",
        Color::G => "Green",
        Color::C => "Colourless",
    }
}

fn slot_labels(
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    slots: &[Slot],
    labels: &[CandidateLabel],
) -> Vec<SlotLabel> {
    let mut names = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        let subject = slot.subject.map(|index| &labels[index as usize].text);
        let name = match slot.role {
            SlotRole::Target { spec } => {
                let role = match rules.map(|r| &r.reason) {
                    Some(Reason::Targets { specs }) => specs
                        .iter()
                        .find(|s| s.slot == spec)
                        .map(targets::target_name),
                    _ => None,
                }
                .unwrap_or_else(|| format!("Target {}", i + 1));
                match subject {
                    Some(seat) => format!("{seat} · {role}"),
                    None => role,
                }
            }
            SlotRole::Choice if matches!(d.reason, Reason::ChooseModes) => {
                if i == 0 { "Modes" } else { "Entwine" }.into()
            }
            SlotRole::Choice if matches!(d.reason, Reason::AdditionalCosts) => {
                if slot.min > 0 { "Required" } else { "Optional" }.into()
            }
            SlotRole::Choice if matches!(d.reason, Reason::ChosenObjectCost { .. }) => {
                subject.cloned().unwrap_or_else(|| "Generic".into())
            }
            SlotRole::Choice => match &d.reason {
                Reason::ChooseForEach { types, .. } => types.get(i).cloned(),
                _ => None,
            }
            .unwrap_or_else(|| format!("Choice {}", i + 1)),
        };
        let empty = (slot.min == 0).then(|| {
            match d.reason {
                Reason::AdditionalCosts => "No extras",
                Reason::Targets { .. } => "No target",
                Reason::ChosenObjectCost { .. } => "Pay normally",
                _ => "Choose none",
            }
            .into()
        });
        names.push(SlotLabel {
            name,
            empty,
            original: None,
            mode: None,
            requirement: None,
        });
    }
    names
}

/// CR 111.4: a token source keeps the name its stack row shows, which
/// `entry_context` read. CR 113.7a: any other source that has left (it keeps
/// no handle) is named by the printed card its published oracle id already
/// shows this viewer.
fn source_name(txn: &RulesTxn, viewer: PlayerId, context: &DecisionContext) -> Option<String> {
    if !context.name.is_empty() {
        return Some(context.name.clone());
    }
    let source = context.source.as_ref()?;
    let Some(handle) = source.object.as_ref() else {
        let card = txn
            .prepared
            .catalog
            .definition_by_oracle_id(&source.oracle_id)?;
        return Some(card.name.clone());
    };
    let id = txn.resolve_handle(viewer, handle).ok()?;
    identified_candidate_object(txn, viewer, id)?;
    Some(object_candidate_text(txn, viewer, handle, false))
}

// Group only unordered, permitted library choices. A group expands to the original indices.
// Equal names elsewhere still need distinct badges, including combat recipients and triggers.
fn distinguish(txn: &RulesTxn, d: &Decision<Viewer>, labels: &mut [CandidateLabel]) {
    let mut ties = BTreeMap::new();
    for (i, label) in labels.iter().enumerate() {
        // Priority menus are local to each card.
        let menu = match &d.candidates[i] {
            Candidate::Action {
                action: Action::ActivateAbility { object, .. },
            } => Some(object),
            _ if matches!(d.reason, Reason::Priority | Reason::Mana { .. }) => continue,
            _ => None,
        };
        ties.entry((menu, label.text.clone()))
            .or_insert_with(Vec::new)
            .push(i);
    }
    for indices in ties.values().filter(|indices| indices.len() > 1) {
        let identity = |i: usize| {
            let Candidate::Object { object } = &d.candidates[i] else {
                return None;
            };
            let id = txn.resolve_handle(d.player, object).ok()?;
            let o = identified_candidate_object(txn, d.player, id)?;
            (o.zone == Zone::Library { owner: d.player }
                && !txn.state.rules.commanders.records.contains_key(&id.card))
            .then(|| {
                txn.state
                    .rules
                    .cards
                    .get(&id.card)
                    .map(|c| (&c.oracle_id, id.face))
            })?
        };
        let grouped = matches!(d.reason, Reason::SearchLibrary)
            && identity(indices[0])
                .is_some_and(|first| indices.iter().all(|&i| identity(i) == Some(first)));
        for (n, &i) in indices.iter().enumerate() {
            labels[i].ordinal = Some(n as u32 + 1);
            if grouped {
                labels[i].group = Some(ChoiceGroup {
                    first: indices[0] as u32,
                    count: indices.len() as u32,
                });
            }
        }
    }
}

/// Payment publishes its own funding-dependent actions. Direct picks submit
/// on click; picks among cards off the table stage in a panel and always commit.
fn needs_commit(shape: &Shape, pairing: bool, library: bool) -> bool {
    match shape {
        Shape::Pick { slots, .. } => {
            pairing
                || library
                || slots.len() > 1
                || slots.iter().any(|s| s.max != 1 || s.min < s.max)
        }
        Shape::Declare(problem) => !problem.rows.is_empty(),
        Shape::Pay { .. } => false,
        Shape::Number { .. }
        | Shape::Order { .. }
        | Shape::Distribute { .. }
        | Shape::CombatDistribute { .. } => true,
    }
}

/// The longest question asked in full; a longer one moves to the detail.
const PROMPT_LIMIT: usize = 36;

struct Prompt {
    heading: &'static str,
    prompt: String,
    name: Option<String>,
    commit: Option<Cow<'static, str>>,
    empty: Option<&'static str>,
    verb: Option<&'static str>,
    direction: Option<OrderDirection>,
    place: Option<u32>,
}

fn cancel_label(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> String {
    let root = txn.underlying_mana_frame(frame).ok();
    match (root, root.and_then(Frame::announcement)) {
        (_, Some(cast)) if cast.origin.is_spell() => "Cancel cast",
        (_, Some(_)) => "Cancel ability",
        (Some(Frame::SpecialAction { .. }), _) => "Cancel action",
        (Some(Frame::ResolutionPayment { .. }), _) => "Don't pay",
        // CR 508.1, 509.1: the active player attacks; others block.
        (Some(Frame::DeclarationPayment { .. }), _) if txn.state.rules.active == Some(viewer) => {
            "Cancel attack"
        }
        (Some(Frame::DeclarationPayment { .. }), _) => "Cancel block",
        _ => "Cancel mana",
    }
    .into()
}

fn apply_candidate_verbs(
    d: &Decision<Viewer>,
    subject: Option<u32>,
    action: &str,
    candidates: &mut [CandidateLabel],
) {
    for (i, (c, label)) in d.candidates.iter().zip(candidates).enumerate() {
        if Some(i as u32) != subject
            && label.verb.is_none()
            && matches!(
                c,
                Candidate::Object { .. } | Candidate::Player { .. } | Candidate::Stack { .. }
            )
        {
            let declared = match &d.shape {
                Shape::Declare(problem) => (problem.rows.iter())
                    .any(|row| row.subject == i as u32)
                    .then_some(problem.act),
                _ => None,
            };
            label.verb = Some(
                match declared {
                    Some(Declaration::Attack) => "Attack with",
                    Some(Declaration::Block) => "Block with",
                    None => action,
                }
                .into(),
            );
        }
    }
}

fn is_library_pick(
    txn: &RulesTxn,
    viewer: PlayerId,
    d: &Decision<Viewer>,
    pile_choice: bool,
) -> bool {
    pile_choice
        || matches!(d.reason, Reason::ChooseInspected | Reason::SeparatePiles)
        || (!d.candidates.is_empty()
            && d.candidates.iter().all(|c| {
                matches!(c, Candidate::Object { object } if txn
                .resolve_handle(viewer, object)
                .ok()
                .and_then(|id| identified_candidate_object(txn, viewer, id))
                .is_some_and(|o| match o.zone {
                    Zone::Library { .. } => true,
                    Zone::Hand { owner } => owner != viewer,
                    _ => false,
                }))
            }))
}

#[allow(clippy::too_many_arguments)]
fn dispatch_reason(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    caption: Option<&'static str>,
    slots: &[Slot],
    one: Option<&Slot>,
    (min, n): (u32, u32),
    object: Option<crate::engine::ObjectId>,
    pile_choice: bool,
    name: Option<String>,
) -> Prompt {
    use Reason::*;
    let frame = &txn.state.rules.frame;
    match &d.reason {
        Priority
        | OpeningHand { .. }
        | BottomOpening
        | OpeningHandAction
        | CommanderReturn { .. }
        | LegendRule { .. }
        | StayTapped
        | UntapStep { .. }
        | Discard
        | ResolveDiscard
        | OrderTriggers => turn::describe(txn, d, rules, ctx, n, name),
        OptionalAttackCosts | Attackers | Blockers | AttackDestination | CombatDamage { .. } => {
            declaration::describe_combat(txn, d, ctx, object, name)
        }
        OrderLibraryTop
        | OrderLibraryBottom
        | LibraryPartition { .. }
        | SearchLibrary
        | SearchSplitBattlefield
        | OptionalEffect
        | OptionalResolution { .. }
        | ChooseForEach { .. }
        | ResolveObjectChoice
        | ResolveCardChoice
        | ChooseInspected
        | SeparatePiles
        | ChooseValue { .. } => choices::describe(
            txn,
            d,
            ctx,
            node,
            caption,
            one,
            (min, n),
            object,
            pile_choice,
            name,
        ),
        ResolveEntityChoice if !matches!(frame, Frame::ResolutionChoice { .. }) => {
            choices::describe(
                txn,
                d,
                ctx,
                node,
                caption,
                one,
                (min, n),
                object,
                pile_choice,
                name,
            )
        }
        Targets { .. } | EntryAttachment | ResolveEntityChoice | Divide => {
            targets::describe(txn, d, rules, ctx, node, slots, one, (min, n), object, name)
        }
        Replacement { .. } => replacement::describe(txn, d, ctx, name),
        AdditionalCosts | ChooseModes => casting::describe(txn, d, ctx, slots, one, (min, n), name),
        Sacrifice
        | ForcedSacrifice
        | SacrificeCost
        | OrderCosts
        | AnnounceX
        | CounterRemovalCost { .. }
        | ChosenObjectCost { .. }
        | ManaCostChoices
        | ManaAbility { .. }
        | ManaColor { .. }
        | Mana { .. }
        | SpendMana { .. } => payment::describe(txn, d, rules, ctx, node, n, name),
    }
}

fn overflow_prompt(reason: &Reason<Viewer>) -> &'static str {
    use Reason::*;
    match reason {
        CounterRemovalCost { .. } => "How many counters to remove?",
        CombatDamage { .. } => "Assign combat damage",
        UntapStep { .. } => "Choose the next untap",
        StayTapped => "Keep it tapped?",
        ChosenObjectCost { .. } => "Choose what pays the cost",
        OptionalEffect => "Use this effect?",
        _ => "Choose cards",
    }
}

pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
) {
    use Reason::*;
    let viewer = d.player;
    let frame = &txn.state.rules.frame;
    let node = pending_node(txn);
    let caption = choices::route_text(choices::pick_route(node, &d.reason));
    let slots: &[Slot] = match &d.shape {
        Shape::Pick { slots, .. } => slots,
        _ => &[],
    };
    let one = slots.first();
    let (min, n) = match &d.shape {
        Shape::Order { min, max, .. } => (*min, *max),
        _ => one.map_or((0, 0), |s| (s.min, s.max)),
    };
    let subject = one
        .and_then(|s| s.subject)
        .filter(|_| slots.len() == 1 && matches!(one.map(|s| s.role), Some(SlotRole::Choice)));
    let object = subject.and_then(|i| match &d.candidates[i as usize] {
        Candidate::Object { object } => txn
            .resolve_handle(viewer, object)
            .ok()
            .filter(|&id| identified_candidate_object(txn, viewer, id).is_some()),
        _ => None,
    });
    let name = object
        .and_then(|_| subject.map(|i| ctx.candidates[i as usize].text.clone()))
        .or_else(|| source_name(txn, viewer, ctx));
    let pile_choice = matches!(
        d.reason,
        ChooseValue {
            kind: ChooseValueKind::Instruction
        }
    ) && node.is_some_and(|n| n.pile_pair().is_some());

    let part = dispatch_reason(
        txn,
        d,
        rules,
        ctx,
        node,
        caption,
        slots,
        one,
        (min, n),
        object,
        pile_choice,
        name,
    );

    let heading = part.heading;
    let prompt = part.prompt;
    let name = part.name;
    let commit = part.commit.as_deref();
    let mut empty = part.empty;
    let verb = part.verb;
    let direction = part.direction;
    let place = part.place;

    if let Some(limit) = payment::outer_payment_limit(txn, frame, &d.shape) {
        ctx.detail = Some(limit);
    }
    let prompt = match frame {
        Frame::AdditionalCosts { .. } => casting::with_less(txn, prompt),
        _ => prompt,
    };
    ctx.name = name.unwrap_or_else(|| heading.into());
    ctx.prompt = if prompt.chars().count() <= PROMPT_LIMIT {
        prompt
    } else {
        let rest = ctx
            .detail
            .take()
            .filter(|_| matches!(d.reason, ChooseForEach { .. }));
        ctx.detail = both(Some(prompt), rest);
        overflow_prompt(&d.reason).into()
    };
    debug_assert!(!ctx.prompt.is_empty() && ctx.prompt.chars().count() <= PROMPT_LIMIT);
    ctx.direction = direction;
    ctx.depth = place;
    if d.cancel {
        ctx.cancel = Some(cancel_label(txn, viewer, frame));
    }
    let empty_answer = match &d.shape {
        Shape::Pick { .. } if empty.is_some() => Some(Answer::Pick {
            picks: vec![vec![]; slots.len()],
        }),
        Shape::Declare(problem) if empty.is_some() => Some(Answer::Pick {
            picks: vec![vec![]; problem.rows.len()],
        }),
        Shape::Order { min: 0, .. } => {
            empty = Some("Keep order");
            Some(Answer::Order { order: vec![] })
        }
        _ => None,
    };
    if empty_answer.is_some_and(|answer| d.check(&answer).is_ok()) {
        ctx.empty = empty.map(String::from);
    }
    if let Some(action) = verb.or(commit) {
        apply_candidate_verbs(d, subject, action, &mut ctx.candidates);
    }
    // One target per player is a pairing even with one subject left.
    // A choice about a card is still direct.
    let pairing = one.is_some_and(|s| s.subject.is_some())
        && !subject.is_some_and(|i| matches!(d.candidates[i as usize], Candidate::Object { .. }));
    // A pick among cards off the viewer's table (a library, another player's
    // hand, or cards looked at, CR 701.20e) is staged in a panel, so its
    // commit word is published.
    let library = is_library_pick(txn, viewer, d, pile_choice);
    if needs_commit(&d.shape, pairing, library) {
        // A question that lacks its word is a gap to fix here, never a reason
        // to refuse the view: without one the seat cannot play on.
        let word = commit.filter(|word| !word.trim().is_empty());
        debug_assert!(word.is_some(), "no commit word for {:?}", d.reason);
        ctx.submit = Some(word.or(verb).unwrap_or("Confirm").into());
    } else if matches!(d.shape, Shape::Pay { .. }) {
        ctx.submit = commit.map(String::from);
    }
    debug_assert!(ctx.candidates.iter().all(|c| !c.text.is_empty()));
    distinguish(txn, d, &mut ctx.candidates);
    let retarget =
        matches!(d.reason, ResolveEntityChoice) && matches!(frame, Frame::ResolutionChoice { .. });
    let shown = retarget
        || slots.len() > 1
        || one.is_some_and(|s| {
            matches!(s.role, SlotRole::Target { .. })
                || s.subject.is_some() && matches!(d.reason, ChosenObjectCost { .. })
        });
    if let Shape::Declare(problem) = &d.shape {
        let labels = declaration::declaration_labels(txn, d, problem, &ctx.candidates);
        if labels.len() > 1 || labels.iter().any(|label| label.requirement.is_some()) {
            ctx.slots = labels;
        }
    } else if shown {
        ctx.slots = slot_labels(d, rules, slots, &ctx.candidates);
        if retarget {
            targets::originals(txn, d, slots, ctx);
        }
    }
}
