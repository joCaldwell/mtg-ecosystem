//! Payment, mana, chosen-object cost, sacrifice, and mana-ability decision wording.

use super::nouns::{Noun, article, cost_noun, object_noun};
use super::{
    PROMPT_LIMIT, Prompt, casting, choices, counted, counter_name, menu, pending_node, replacement,
    source_name,
};
use crate::engine::decision_context::{
    identified_candidate_object, object_candidate_text, sources,
};
use crate::engine::{
    Action, Candidate, ChosenCostAction, ChosenObjectCost, CostChoiceAction, CostQuantity,
    CounterPlacementSubject, Decision, DecisionContext, DeclarationProduction, Frame, JointRule,
    KeywordAbility, ManaAbilityIdentity, ManaEffect, ManaHint, ObjectCost, OrderDirection, PayStep,
    PlayerId, Quantity, Reason, Rules, RulesTxn, Shape, Viewer, activation_payment,
    battlefield_entry, face_down, payments,
};
use mtg_contracts::{
    CostCardZone, CostTerm,
    kir::{CounterKind, Node, Pred, SetExpr, StaticEffect, Verb},
};
use std::borrow::Cow;

/// What a payment pays for, in the words its action was offered with. A mana
/// ability used inside a payment keeps the outer action's title; the other
/// payments (an attack, a block, a resolution) have none.
fn payment_title(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let root = txn.underlying_mana_frame(frame).ok()?;
    let action = if let Frame::SpecialAction { payment } = root {
        use face_down::SpecialActionKind;
        let object = txn.handle_for(viewer, payment.object).ok()?;
        match payment.kind {
            SpecialActionKind::TurnFaceUp { route } => Action::TurnFaceUp { object, route },
            SpecialActionKind::ExileFromHand => Action::ExileFromHand { card: object },
            SpecialActionKind::Unlock { half } => Action::UnlockDoor {
                permanent: object,
                half: half.into(),
            },
        }
    } else {
        let entry = txn.entry(root.announcement()?.stack_id).ok()?;
        if !entry.kind.is_spell() {
            let ability = txn.entry_activated(entry).ok()?;
            let context = sources::entry_context(txn, viewer, entry);
            let holder = || source_name(txn, viewer, &context);
            return Some(casting::activation(
                ability,
                holder,
                context.source.as_ref(),
            ));
        }
        let spell = entry.source?;
        let card = txn.handle_for(viewer, spell).ok()?;
        if txn.is_face_down(spell) {
            Action::CastFaceDown { card }
        } else {
            Action::Cast { card }
        }
    };
    let offer = Candidate::Action { action };
    Some(txn.candidate_label(viewer, &offer, None).text)
}

/// CR 702.82a: what each object given to an entrant is worth to it.
fn each_given(txn: &RulesTxn, frame: &Frame) -> Option<String> {
    replacement::entry_gift(frame)?;
    let entrant = txn.current(replacement::holder(frame)?).ok()?;
    let definition = battlefield_entry::entry_definition(txn, entrant, None).ok()?;
    let each = (definition.static_abilities.iter()).find_map(|ability| match &ability.effect {
        StaticEffect::GiveToEnter {
            each: Some(each), ..
        } => Some(each),
        _ => None,
    })?;
    let noun = format!("{} counter", counter_name(&each.counter));
    let counters = Noun::plain(&noun).counted(each.amount.as_fixed()?.to_u32(), false);
    Some(format!(
        "It enters with {counters} for each one you sacrifice"
    ))
}

fn describe_sacrifice(
    txn: &RulesTxn,
    viewer: PlayerId,
    frame: &Frame,
    node: Option<&Node>,
    n: u32,
    mut name: Option<String>,
) -> Prompt {
    let asked = match frame {
        Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. } => txn.asked_term().ok(),
        _ => None,
    };
    let cost = match (frame, node) {
        (Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. }, _) => {
            asked.as_ref().and_then(CostTerm::chosen_object)
        }
        (Frame::ManaAbility { activation }, _) => activation.ability.costs.chosen(),
        (Frame::ReplacementOrder { .. }, _) => replacement::entry_gift(frame),
        (_, Some(Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. })) => {
            payment.chosen_object()
        }
        _ => None,
    };
    // CR 107.1c: any number, or at most `n`.
    let mut picked = None;
    let (filter, another) = if let Some(cost) = cost {
        (Some(&cost.filter), cost.another)
    } else if let Some(Node::Do(Verb::Sacrifice {
        what: SetExpr::Matching { filter, .. },
        count,
        up_to,
        ..
    })) = node
    {
        picked = up_to.then_some(count.as_ref().map(|_| n));
        (Some(filter), false)
    } else {
        (None, false)
    };
    let commit = Some("Sacrifice");
    name = replacement::entering(txn, viewer, frame).or(name);
    let asked = match cost {
        Some(cost) if cost.picked_count() => object_cost_words(cost, None),
        _ => match picked {
            None => sacrifice(n, filter, another),
            Some(None) => format!(
                "Sacrifice any number of {}",
                sacrificed(filter, false).plural()
            ),
            Some(Some(most)) => format!(
                "Sacrifice {}",
                sacrificed(filter, most == 1).between(0, most)
            ),
        },
    };
    Prompt {
        heading: "Sacrifice",
        prompt: asked,
        name,
        commit: commit.map(Cow::Borrowed),
        empty: None,
        verb: None,
        direction: None,
        place: None,
    }
}

pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    n: u32,
    mut name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let frame = &txn.state.rules.frame;
    if matches!(d.reason, Sacrifice | ForcedSacrifice | SacrificeCost) {
        ctx.detail = each_given(txn, frame).or(ctx.detail.take());
        return describe_sacrifice(txn, viewer, frame, node, n, name);
    }
    let mut commit = None;
    let mut empty = None;
    let mut verb = None;
    let mut direction = None;
    let (heading, prompt) = match &d.reason {
        OrderCosts => {
            direction = Some(OrderDirection::PaidFirst);
            ("Costs", "Choose payment order".into())
        }
        // CR 107.3f: "may pay any amount of mana" names no X.
        AnnounceX if super::resolution_payment(txn).is_some_and(Node::pays_any) => {
            commit = Some("Set amount");
            ("Cost", "How much mana to pay?".into())
        }
        // CR 107.3f: "may pay {G} up to three times" names no X either.
        AnnounceX if super::resolution_payment(txn).is_some_and(Node::pays_times) => {
            commit = Some("Set number");
            ("Cost", "How many times to pay?".into())
        }
        AnnounceX => {
            commit = Some("Set X");
            ("Cost", "Choose X".into())
        }
        CounterRemovalCost { counter, .. } => {
            commit = Some("Set amount");
            let label = match rules.map(|r| &r.reason) {
                Some(Reason::CounterRemovalCost { counter, .. }) => counter_name(counter),
                _ => counter.clone(),
            };
            ("Cost", format!("Remove {label} counters"))
        }
        ChosenObjectCost { action } => {
            verb = match action {
                CostChoiceAction::Tap => Some("Tap"),
                CostChoiceAction::Exile { .. } => Some("Exile"),
                _ => None,
            };
            let (prompt, action, none) = match rules.map(|r| &r.reason) {
                Some(Reason::ChosenObjectCost { action }) => chosen(txn, action, counter_name),
                _ => chosen(txn, action, |s| s.clone()),
            };
            commit = Some(action);
            empty = none;
            ("Cost", prompt)
        }
        ManaCostChoices => {
            commit = Some("Set cost");
            ("Cost", "Choose how to pay".into())
        }
        ManaAbility { .. } => {
            mana_abilities(txn, d, ctx);
            ("Mana", "Choose a mana ability".into())
        }
        ManaColor { .. } => match &d.shape {
            Shape::Distribute { total, .. } => {
                commit = Some("Add mana");
                ("Mana", format!("Split {total} mana"))
            }
            _ => {
                // CR 106.1b: several mana of the one colour chosen here.
                let several = match &d.reason {
                    ManaColor {
                        amount: Some(amount),
                        ..
                    } => amount.to_u32().filter(|&amount| amount > 1),
                    _ => None,
                }
                .filter(|_| (d.candidates.iter()).all(|c| matches!(c, Candidate::Color { .. })));
                let prompt = match several {
                    Some(amount) => {
                        // What it may pay for is in the instruction.
                        let line = ctx.instruction.as_ref().map(|i| i.text.clone());
                        ctx.detail = ctx.detail.take().or(line);
                        format!("Add {amount} mana of one colour")
                    }
                    None => "Choose mana to add".into(),
                };
                ("Mana", prompt)
            }
        },
        Mana { .. } => {
            if let Shape::Pay {
                step: PayStep::Produce { tap_payers, .. },
                ..
            } = &d.shape
                && !tap_payers.is_empty()
            {
                verb = Some(tap_payment(txn));
                if txn.quote_finish_spell_mana(viewer).unwrap_or(false) {
                    commit = verb;
                }
            } else if d.mana_hint == Some(ManaHint::Delve) {
                commit = Some("Delve");
            }
            let prompt = match frame {
                Frame::DeclarationPayment { payment } => {
                    // Only the committed pool and life count for Finish, never
                    // the client's staged activation (CR 508.1i–j, 509.1e–f).
                    ctx.production =
                        payment
                            .payable(txn)
                            .ok()
                            .map(|funded| DeclarationProduction {
                                activate: "Activate".into(),
                                finish: if funded { "Choose spend" } else { "Redeclare" }.into(),
                                exit: !funded,
                            });
                    if txn.state.rules.active == Some(viewer) {
                        "Pay the attack cost"
                    } else {
                        "Pay the block cost"
                    }
                }
                Frame::SpecialAction { .. } => "Fund this special action",
                Frame::ResolutionPayment { .. } => "Pay the resolution cost",
                Frame::Mana { cast } if cast.origin.is_spell() => "Produce mana for this spell",
                _ => "Fund this ability",
            };
            name = payment_title(txn, viewer, frame).or(name);
            ("Payment", prompt.into())
        }
        SpendMana { .. } => {
            commit = Some("Pay");
            name = payment_title(txn, viewer, frame).or(name);
            ("Payment", "Choose mana to spend".into())
        }
        _ => unreachable!("non-payment reason routed to payment::describe"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb,
        direction,
        place: None,
    }
}

/// CR 601.2g-h: how many of a mana ability's picks may be objects the outer
/// payment still needs, where that limits them.
pub(super) fn outer_payment_limit(txn: &RulesTxn, frame: &Frame, shape: &Shape) -> Option<String> {
    let Shape::Pick { rules, .. } = shape else {
        return None;
    };
    let (Frame::ManaAbility { .. }, [JointRule::WeightAtLeast { min, .. }]) =
        (frame, rules.as_slice())
    else {
        return None;
    };
    let mut most = Quantity::zero();
    most.subtract(min);
    let cast = txn.underlying_mana_frame(frame).ok()?.announcement()?;
    let outer = if cast.origin.is_spell() {
        "spell"
    } else {
        "ability"
    };
    let one = if most == 1.into() { "one" } else { "ones" };
    Some(format!(
        "At most {most} may be {one} the {outer} still needs"
    ))
}

fn tap_payment(txn: &RulesTxn) -> &'static str {
    let keywords = txn
        .top()
        .ok()
        .and_then(|e| payments::entry_tap_keywords(txn, e).ok())
        .unwrap_or_default();
    match (keywords.convoke, keywords.improvise, keywords.waterbend > 0) {
        (true, false, false) => "Convoke",
        (false, true, false) => "Improvise",
        (false, false, true) => "Waterbend",
        _ => "Tap",
    }
}

fn chosen<C: PartialEq>(
    txn: &RulesTxn,
    action: &CostChoiceAction<C>,
    format_counter: impl Fn(&C) -> String,
) -> (String, &'static str, Option<&'static str>) {
    use CostChoiceAction::*;
    use mtg_view::CostZone;
    let frame = &txn.state.rules.frame;
    let spending = matches!(frame, Frame::SpendMana { .. });
    let cost = match frame {
        Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. } => {
            (txn.asked_term().ok()).and_then(|term| term.chosen_object().cloned())
        }
        Frame::ManaAbility { activation } => activation.ability.costs.chosen().cloned(),
        Frame::Kernel { .. } => match pending_node(txn) {
            Some(Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. }) => {
                payment.chosen_object().cloned()
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(cost) = cost.filter(|c| CostChoiceAction::<C>::from(c.action) == *action) {
        if cost.minimum_power.is_some() {
            let program = txn.top().ok().and_then(|e| txn.entry_activated(e).ok());
            if program.is_some_and(|p| p.keyword == Some(KeywordAbility::Crew)) {
                return ("Tap creatures to crew".into(), "Crew", None);
            }
            return (object_cost_name(&cost), "Tap", None);
        }
        let count = match frame {
            Frame::ChosenObjectCost { .. } | Frame::ManaAbility { .. } => cost.fixed_count(),
            Frame::AdditionalCosts { .. } => None,
            _ => Some(1),
        };
        let (verb, _, _) = object_terms(&cost, count == Some(1));
        let mut prompt = object_cost_words(&cost, count);
        prompt.push_str(match action {
            ReturnToHand => " to hand",
            Exile {
                from: CostZone::Hand,
            } => " from hand",
            Exile {
                from: CostZone::Graveyard,
            } => " from graveyard",
            Exile {
                from: CostZone::BattlefieldOrGraveyard,
            } => " you control or from your graveyard",
            _ => "",
        });
        return (prompt, verb, None);
    }
    let (prompt, action) = match action {
        Tap => ("Tap a permanent", "Tap"),
        Discard => ("Discard a card", "Discard"),
        Exile { .. } if spending => ("Exile cards for delve", "Delve"),
        Exile {
            from: CostZone::Hand,
        } => ("Exile from hand", "Exile"),
        Exile {
            from: CostZone::Graveyard,
        } => ("Exile from graveyard", "Exile"),
        Exile {
            from: CostZone::Battlefield | CostZone::BattlefieldOrGraveyard,
        } => ("Exile a permanent", "Exile"),
        Reveal => ("Reveal a card", "Reveal"),
        ReturnToHand => ("Return a permanent to hand", "Return"),
        Sacrifice => ("Sacrifice a permanent", "Sacrifice"),
        PlaceCounters { counter, amount } => {
            // CR 701.68a: the asked term also says what may take them.
            let words = (txn.asked_term().ok())
                .filter(|term| matches!(term, CostTerm::PlaceCounters { .. }))
                .and_then(|term| cost_term_words(&term));
            return (
                words.unwrap_or_else(|| {
                    format!("Place {amount} {} counters", format_counter(counter))
                }),
                "Place counters",
                Some("Place none"),
            );
        }
        RemoveCounters { counter, amount } => {
            let kind = counter
                .as_ref()
                .map_or(String::new(), |c| format!("{} ", format_counter(c)));
            return (
                if *amount == Quantity::from(1) {
                    format!("Remove {} {kind}counter", article(&kind))
                } else {
                    format!("Remove {amount} {kind}counters")
                },
                "Remove counters",
                Some("Remove none"),
            );
        }
    };
    (prompt.into(), action, spending.then_some("Use mana"))
}

/// CR 601.2f: nonmana terms in payment text order, each usable as a separate label.
pub(super) fn term_words(terms: &[CostTerm]) -> Option<Vec<String>> {
    use mtg_contracts::ObjectCost;
    let mut words = Vec::new();
    for term in terms {
        words.push(match term {
            CostTerm::Mana { .. } => continue,
            CostTerm::PayLife { amount } => format!("Pay {amount} life"),
            CostTerm::PlaceCounters {
                counter: CounterKind::MinusOneMinusOne,
                amount,
                ..
            } => format!("Blight {amount}"),
            CostTerm::PlaceCounters {
                counter, amount, ..
            } => format!("Place {amount} {} counters", counter_name(counter)),
            CostTerm::Object {
                cost: ObjectCost::Chosen(chosen),
            } => object_cost_name(chosen),
            // Never show a partial cost for an unsupported activation term.
            _ => return None,
        });
    }
    Some(words)
}

/// CR 400.2, 601.2h: describe the actual payment subjects only as this seat sees them.
pub(in crate::engine::decision_context) fn payment_order(
    txn: &RulesTxn,
    viewer: PlayerId,
    order: &[u8],
) -> Option<String> {
    let terms = activation_payment::payment_terms(txn)?;
    let name = |id| {
        txn.handle_for(viewer, id)
            .map(|handle| object_candidate_text(txn, viewer, &handle, false))
            .unwrap_or_else(|_| "a card".into())
    };
    let counters = |amount: &Quantity, kind: &CounterKind| {
        let plural = if *amount == Quantity::from(1) {
            ""
        } else {
            "s"
        };
        format!("{amount} {} counter{plural}", counter_name(kind))
    };
    let mut labels = Vec::new();
    for &index in order {
        let bound = terms.get(usize::from(index))?;
        let source = || name(bound.source);
        // Equal names share a count, in first-seen order. Only a token's name
        // takes a plural.
        let chosen = || {
            let mut groups: Vec<(String, crate::engine::ObjectId, usize)> = vec![];
            for &id in &bound.selected {
                let name = name(id);
                match groups.iter_mut().find(|group| group.0 == name) {
                    Some(group) => group.2 += 1,
                    None => groups.push((name, id, 1)),
                }
            }
            let words = groups.into_iter().map(|(name, id, count)| {
                if count == 1 {
                    name
                } else if identified_candidate_object(txn, viewer, id).is_none() {
                    format!("{count} cards")
                } else if name.ends_with(" Token") {
                    format!("{count} {name}s")
                } else {
                    format!("{count} {name}")
                }
            });
            menu::and_list(&words.collect::<Vec<_>>())
        };
        let mut label = match &bound.term {
            CostTerm::Mana { .. } => return None,
            CostTerm::TapSource => format!("Tap {}", source()),
            CostTerm::Object { cost } => {
                let (action, objects) = match cost {
                    ObjectCost::Source { action } => (*action, source()),
                    ObjectCost::Chosen(cost) if cost.takes_all() => (cost.action, all_words(cost)),
                    ObjectCost::Chosen(cost) => (cost.action, chosen()),
                };
                format!("{} {objects}", object_action(action).0)
            }
            CostTerm::RemovePlayerCounters { amount, .. } => format!("Pay {amount} energy"),
            CostTerm::PayLife { amount } => format!("Pay {amount} life"),
            CostTerm::RemoveSourceCounters { cost } => format!(
                "Remove {} from {}",
                counters(cost.amount.fixed()?, &cost.kind),
                source()
            ),
            CostTerm::RemoveChosenCounters {
                counter, amount, ..
            } => format!(
                "Remove {} from {}",
                counters(amount, counter.as_ref().or(bound.counter.as_ref())?),
                chosen()
            ),
            CostTerm::PlaceCounters {
                subject,
                counter,
                amount,
            } => {
                let object = match subject {
                    CounterPlacementSubject::Source => source(),
                    CounterPlacementSubject::Chosen { .. } => chosen(),
                };
                format!("Put {} on {object}", counters(amount, counter))
            }
            CostTerm::Loyalty { change } => {
                format!(
                    "Change loyalty on {} by {}",
                    source(),
                    menu::loyalty(change)
                )
            }
        };
        if !labels.is_empty() {
            label.get_mut(..1)?.make_ascii_lowercase();
        }
        labels.push(label);
    }
    Some(labels.join(", then "))
}

/// CR 701.21a: "Sacrifice another permanent", "Sacrifice two other creatures".
/// "Another" is the caller's, or the filter's own exclusion of its source.
pub(super) fn sacrifice(n: u32, filter: Option<&Pred>, another: bool) -> String {
    format!(
        "Sacrifice {}",
        sacrificed(filter, n == 1).spelled(Some(n), another)
    )
}

fn sacrificed(filter: Option<&Pred>, single: bool) -> Noun {
    filter.map_or_else(
        || Noun::plain("permanent"),
        |p| {
            object_noun(p, "permanent")
                .unwrap_or_else(|| Noun::plain(&choices::noun(p, "permanent", single)))
        },
    )
}

pub(super) fn object_prompt(verb: &str, n: u32, item: &str, another: bool) -> String {
    if n == 1 {
        return format!("{verb} {}", Noun::plain(item).one(another));
    }
    let other = if another { "other " } else { "" };
    counted(verb, n, &format!("{other}{item}"))
}

/// CR 601.2h: a chosen cost's verb and objects with every condition
/// ("Exile a blue card"), or its plain noun when a condition has no words.
/// A count is `None` until X is announced (CR 107.3a).
fn object_cost_words(cost: &ChosenObjectCost, count: Option<u32>) -> String {
    let words = Detail::ALL.map(|detail| object_cost_detail(cost, count, detail));
    let fits = |words: &&String| words.chars().count() <= PROMPT_LIMIT;
    words.iter().find(fits).unwrap_or(&words[0]).clone()
}

/// How much a tap cost says of what may pay it, longest first; every other
/// cost says the same in each.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Detail {
    Controlled,
    Untapped,
    Bare,
}

impl Detail {
    const ALL: [Self; 3] = [Self::Controlled, Self::Untapped, Self::Bare];
}

/// CR 118.3: "your hand", "all creatures you control".
fn all_words(cost: &ChosenObjectCost) -> String {
    if cost.action == ChosenCostAction::Discard && cost.filter.is_empty() {
        return "your hand".into();
    }
    let (base, whose) = if cost.action.takes_permanents() {
        ("permanent", "you control")
    } else {
        ("card", "in your hand")
    };
    format!(
        "all {}",
        cost_noun(&cost.filter, base, base, whose).plural()
    )
}

pub(super) fn object_cost_detail(
    cost: &ChosenObjectCost,
    count: Option<u32>,
    detail: Detail,
) -> String {
    let (verb, _, item) = object_terms(cost, count == Some(1));
    if cost.takes_all() {
        return format!("{verb} {}", all_words(cost));
    }
    let base = if cost.action.takes_permanents() {
        "permanent"
    } else {
        "card"
    };
    let words = |filter: &Pred, item: &str, whose: &str| {
        let noun = cost_noun(filter, base, item, whose);
        let what = match count {
            None if cost.picked_count() => match cost.count {
                CostQuantity::UpTo(most) => noun.between(0, most),
                _ => {
                    let other = if cost.another { "other " } else { "" };
                    format!("any number of {other}{}", noun.plural())
                }
            },
            _ => noun.spelled(count, cost.another),
        };
        let at_random = if cost.random { " at random" } else { "" };
        format!("{verb} {what}{at_random}")
    };
    if cost.action != ChosenCostAction::Tap || detail == Detail::Bare {
        return words(&cost.filter, &item, "");
    }
    // CR 107.5, 701.26a: only an untapped permanent its payer controls.
    let mut filter = cost.filter.clone();
    filter.0.insert(0, mtg_contracts::kir::Atom::Untapped);
    let whose = match detail {
        Detail::Controlled => "you control",
        _ => "",
    };
    words(&filter, &format!("untapped {item}"), whose)
}

pub(super) fn object_cost_name(cost: &ChosenObjectCost) -> String {
    if let Some(power) = cost.minimum_power {
        let other = if cost.another { "other " } else { "" };
        return format!("Tap {other}creatures with total power {power} or greater");
    }
    object_cost_words(cost, cost.fixed_count())
}

pub(super) fn object_action(action: ChosenCostAction) -> (&'static str, &'static str) {
    match action {
        ChosenCostAction::Discard => ("Discard", "Skip discard"),
        ChosenCostAction::Sacrifice => ("Sacrifice", "Skip sacrifice"),
        ChosenCostAction::Exile { .. } => ("Exile", "Skip exile"),
        ChosenCostAction::Reveal => ("Reveal", "Keep private"),
        ChosenCostAction::ReturnToHand => ("Return", "Leave in play"),
        ChosenCostAction::Tap => ("Tap", "Skip tapping"),
    }
}

fn object_terms(cost: &ChosenObjectCost, single: bool) -> (&'static str, &'static str, String) {
    let (verb, skip) = object_action(cost.action);
    let item = choices::noun(
        &cost.filter,
        if cost.action.takes_permanents() {
            "permanent"
        } else {
            "card"
        },
        single,
    );
    (verb, skip, item)
}

/// The same ordered choices and output quotes as the mana window, including costs and steps.
fn mana_abilities(txn: &RulesTxn, d: &Decision<Viewer>, ctx: &mut DecisionContext) {
    let Frame::ManaSourceChoice { source, .. } = txn.state.rules.frame else {
        return;
    };
    let choices = txn.mana_options(d.player, source, None);
    if choices.len() != d.candidates.len() {
        return;
    }
    let identities = txn
        .mana_option_identities(d.player, source)
        .unwrap_or_default();
    for (((candidate, label), option), identity) in d
        .candidates
        .iter()
        .zip(&mut ctx.candidates)
        .zip(choices)
        .zip(
            identities
                .into_iter()
                .map(Some)
                .chain(std::iter::repeat(None)),
        )
    {
        let slot = match identity {
            Some(ManaAbilityIdentity::Printed { index }) => {
                Some(crate::engine::mana_permanents::ManaSlot::Printed(index))
            }
            Some(ManaAbilityIdentity::Granted { grant }) => {
                Some(crate::engine::mana_permanents::ManaSlot::Granted(grant))
            }
            Some(ManaAbilityIdentity::Intrinsic { .. }) | None => None,
        };
        let extras = slot
            .and_then(|slot| txn.mana_ability_at(source, slot).ok())
            .map(|ability| mana_ability_extras(&ability))
            .unwrap_or_default();
        let symbols = option
            .outputs
            .iter()
            .map(|colors| {
                colors
                    .iter()
                    .map(|c| format!("{{{c:?}}}"))
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        // CR 605.2: a quoted empty bundle produces nothing. No quote
        // at all can instead mean a choice still has to be made.
        let mut parts = vec![match symbols.as_slice() {
            [] => "Choose mana".into(),
            bundles if bundles.iter().all(String::is_empty) => "Adds no mana".into(),
            bundles => format!("Add {}", bundles.join(" or ")),
        }];
        if let Some(cost) = option.cost {
            label.mana = Some(cost);
            parts.push("Pay".into());
        }
        if !option.hybrid.is_empty() {
            parts.push(format!("Pay {}", hybrid_symbols(&option.hybrid)));
        }
        let mut extras = Some(extras);
        for effect in option.effects {
            if matches!(
                effect,
                ManaEffect::RemoveCounters
                    | ManaEffect::Energy { .. }
                    | ManaEffect::Exile { .. }
                    | ManaEffect::ReturnToHand { .. }
                    | ManaEffect::Discard
                    | ManaEffect::Other
            ) {
                // Every other cost, said once.
                parts.extend(extras.take().into_iter().flatten());
                continue;
            }
            parts.push(match effect {
                ManaEffect::Damage { amount: Some(n) } => format!("Take {n} damage"),
                ManaEffect::Damage { .. } => "Take damage".into(),
                ManaEffect::Life { amount: Some(n) } => format!("Lose {n} life"),
                ManaEffect::Life { .. } => "Lose life".into(),
                ManaEffect::Sacrifice { source: true } => "Sacrifice this".into(),
                ManaEffect::Sacrifice { .. } => "Sacrifice another".into(),
                ManaEffect::TapOther => "Tap another".into(),
                ManaEffect::Step { text } => text,
                ManaEffect::LastUse => "Can be used only once".into(),
                ManaEffect::RemoveCounters
                | ManaEffect::Energy { .. }
                | ManaEffect::Exile { .. }
                | ManaEffect::ReturnToHand { .. }
                | ManaEffect::Discard
                | ManaEffect::Other => unreachable!("said above"),
            });
        }
        if option.restricted {
            parts.push(option.rule)
        }
        if matches!(
            candidate,
            Candidate::ManaAbility {
                ability: ManaAbilityIdentity::Granted { .. }
            }
        ) {
            parts.push(label.text.clone())
        }
        label.text = parts.join(" · ");
    }
}

/// CR 107.4e: hybrid symbols as printed, "{W/B}".
pub(super) fn hybrid_symbols(symbols: &[mtg_contracts::ColorHybridSymbol]) -> String {
    use mtg_contracts::HybridPayment;
    symbols
        .iter()
        .map(|symbol| {
            let halves = symbol.colors.iter().map(|payment| match payment {
                HybridPayment::Mana(color) => format!("{color:?}"),
                HybridPayment::PayTwoGeneric => "2".into(),
                HybridPayment::PayTwoLife => "P".into(),
            });
            format!("{{{}}}", halves.collect::<Vec<_>>().join("/"))
        })
        .collect()
}

/// CR 602.1a: one cost term's words; `None` for mana and life, which each
/// caller says its own way.
pub(super) fn cost_term_words<A>(term: &CostTerm<mtg_contracts::ManaCost, A>) -> Option<String> {
    use mtg_contracts::{CounterCostAmount, kir::PlayerCounterKind};
    let counters = |amount: &Quantity, counter: Option<&CounterKind>| {
        let kind = counter.map_or(String::new(), |c| format!("{} ", counter_name(c)));
        if *amount == Quantity::from(1) {
            format!("{} {kind}counter", article(&kind))
        } else {
            format!("{amount} {kind}counters")
        }
    };
    let permanent = |filter| {
        object_noun(filter, "permanent")
            .unwrap_or_else(|| Noun::plain(&choices::noun(filter, "permanent", true)))
            .one(false)
    };
    Some(match term {
        CostTerm::Mana { .. } | CostTerm::PayLife { .. } => return None,
        CostTerm::TapSource => "{T}".into(),
        CostTerm::Object {
            cost: ObjectCost::Source { action },
        } => format!("{} this", object_action(*action).0),
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } => {
            let mut name = object_cost_name(cost);
            match cost.action {
                ChosenCostAction::EXILE_FROM_GRAVEYARD => name.push_str(" from your graveyard"),
                ChosenCostAction::EXILE_FROM_EITHER => {
                    name.push_str(" you control or from your graveyard");
                }
                ChosenCostAction::Exile {
                    from: CostCardZone::Hand,
                } => name.push_str(" from your hand"),
                _ => {}
            }
            name
        }
        CostTerm::RemovePlayerCounters { counter, amount } => match counter {
            PlayerCounterKind::Energy => format!("Pay {amount} energy"),
            _ => format!("Remove {amount} {}", counter.name()),
        },
        CostTerm::RemoveSourceCounters { cost } => match &cost.amount {
            CounterCostAmount::Fixed(n) => format!("Remove {}", counters(n, Some(&cost.kind))),
            CounterCostAmount::Chosen { minimum } => {
                let count = if *minimum == Quantity::zero() {
                    "any number of".into()
                } else if *minimum == Quantity::from(1) {
                    "one or more".into()
                } else {
                    format!("{minimum} or more")
                };
                format!("Remove {count} {} counters", counter_name(&cost.kind))
            }
        },
        CostTerm::RemoveChosenCounters {
            filter,
            counter,
            amount,
        } => format!(
            "Remove {} from {}",
            counters(amount, counter.as_ref()),
            permanent(filter)
        ),
        CostTerm::PlaceCounters {
            subject,
            counter,
            amount,
        } => {
            let on = match subject {
                CounterPlacementSubject::Source => "this".into(),
                CounterPlacementSubject::Chosen { filter } => permanent(filter),
            };
            format!("Put {} on {on}", counters(amount, Some(counter)))
        }
        CostTerm::Loyalty { change } => menu::loyalty(change),
    })
}

/// CR 605.3a: what a mana ability costs beyond its mana, hybrid
/// mana, life, tap, sacrifice and steps, which the menu says apart.
fn mana_ability_extras(ability: &mtg_contracts::ManaAbility) -> Vec<String> {
    let mut words = Vec::new();
    for term in &ability.costs.0 {
        match term {
            CostTerm::TapSource
            | CostTerm::Object {
                cost:
                    ObjectCost::Source {
                        action: ChosenCostAction::Sacrifice,
                    },
            } => {}
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } if matches!(
                cost.action,
                ChosenCostAction::Sacrifice | ChosenCostAction::Tap
            ) => {}
            term => words.extend(cost_term_words(term)),
        }
    }
    words
}
