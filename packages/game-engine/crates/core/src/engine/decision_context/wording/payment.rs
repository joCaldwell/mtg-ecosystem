//! Payment, mana, chosen-object cost, sacrifice, and mana-ability decision wording.

use super::nouns::{Noun, article, cost_noun, object_noun};
use super::{
    PROMPT_LIMIT, Prompt, casting, choices, counted, counter_name, menu, replacement, source_name,
};
use crate::engine::decision_context::{
    identified_candidate_object, mana_symbols, object_candidate_text, sources,
};
use crate::engine::{
    Act, Action, Candidate, CostChoiceAction, CostN, Decision, DecisionContext,
    DeclarationProduction, Frame, JointRule, KeywordAbility, ManaAbilityIdentity, ManaEffect,
    OrderDirection, PayStep, PlayerId, Quantity, Reason, Rules, RulesTxn, Shape, Things, Viewer,
    battlefield_entry, chosen_cost, face_down, payment, payments,
};
use mtg_contracts::kir::Stat;
use mtg_contracts::{Compared, CostTerm, On, Together};
use mtg_contracts::{
    CostCardZone, LockedTerm,
    kir::{CounterKind, Node, Pred, SetExpr, StaticEffect, Verb},
};
use std::borrow::Cow;

/// What a payment pays for, in the words its action was offered with. A mana
/// ability used inside a payment keeps the outer action's title; the other
/// payments (an attack, a block, a resolution) have none.
fn payment_title(txn: &RulesTxn, viewer: PlayerId, frame: &Frame) -> Option<String> {
    let root = txn.underlying_mana_frame(frame).ok()?;
    let action = if let Frame::Paying { payment } = root {
        use face_down::SpecialActionKind;
        let action = payment.action()?;
        let object = txn.handle_for(viewer, action.object).ok()?;
        match action.kind {
            SpecialActionKind::TurnFaceUp { route } => Action::TurnFaceUp { object, route },
            SpecialActionKind::ExileFromHand => Action::ExileFromHand { card: object },
            SpecialActionKind::Unlock { half } => Action::UnlockDoor {
                permanent: object,
                half,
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
            Action::CastFaceDown { card, under: None }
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
            asked.as_ref().and_then(CostTerm::things)
        }
        (Frame::ManaAbility { activation }, _) => activation.ability.cost().terms.things(),
        (Frame::ReplacementOrder { .. }, _) => replacement::entry_gift(frame),
        (Frame::Paying { payment }, _) => payment.asked(),
        _ => None,
    };
    // CR 107.1c: any number, or at most `n`.
    let mut picked = None;
    let (filter, another) = if let Some(cost) = cost {
        (cost.filter(), cost.excludes_source())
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

/// The counters whose number is all that the X being announced counts.
fn removes_x(txn: &RulesTxn, frame: &Frame) -> Option<CounterKind> {
    let Frame::AnnounceX { cast } = frame else {
        return None;
    };
    let entry = txn.entry(cast.stack_id).ok()?;
    entry.kind.activated()?;
    let cost = txn.entry_activated(entry).ok()?.cost();
    let (kind, n) = cost.terms.removed_counters()?;
    (cost.xs() == 0 && *n == CostN::X).then(|| kind.clone())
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
        // Nor does "may pay {G} up to three times". 0 is not to pay.
        AnnounceX
            if let Some(Node::Pay(pay)) = node
                && pay.asks_amount() =>
        {
            commit = Some("Set amount");
            let asked = match pay.price.sole_term() {
                _ if pay.times.is_some() => "How many times to pay?",
                Some(CostTerm::Life(_)) => "How much life to pay? 0 pays nothing",
                Some(_) => "How much energy to pay? 0 pays nothing",
                None => "How much mana to pay? 0 pays nothing",
            };
            ("Cost", asked.into())
        }
        // CR 107.3a: an X that only counts the counters its cost removes.
        AnnounceX if let Some(kind) = removes_x(txn, frame) => {
            commit = Some("Set amount");
            ("Cost", format!("Remove {} counters", counter_name(&kind)))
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
            }
            let prompt = match frame {
                Frame::Paying { payment } if payment.declaration().is_some() => {
                    // Only the committed pool and life count for Finish, never
                    // the client's staged activation (CR 508.1i–j, 509.1e–f).
                    ctx.production = payment
                        .funded(txn)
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
                Frame::Paying { payment } if payment.action().is_some() => {
                    "Fund this special action"
                }
                Frame::Paying { .. } => "Pay the resolution cost",
                Frame::Mana { cast } if cast.origin.is_spell() => "Produce mana for this spell",
                _ => "Fund this ability",
            };
            name = payment_title(txn, viewer, frame).or(name);
            ctx.then = still_to_pay(txn, frame);
            ("Payment", prompt.into())
        }
        SpendMana { .. } => {
            commit = Some("Pay");
            name = payment_title(txn, viewer, frame).or(name);
            ctx.then = still_to_pay(txn, frame);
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
    let ways = [
        (keywords.convoke, "Convoke"),
        (keywords.improvise, "Improvise"),
        (keywords.delve, "Delve"),
        (keywords.waterbend > 0, "Waterbend"),
    ];
    let mut ways = ways.iter().filter(|(has, _)| *has).map(|(_, name)| *name);
    match (ways.next(), ways.next()) {
        (Some(name), None) => name,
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
    let cost = match frame {
        Frame::ChosenObjectCost { .. } | Frame::AdditionalCosts { .. } => {
            (txn.asked_term().ok()).and_then(|term| term.things().cloned())
        }
        Frame::ManaAbility { activation } => activation.ability.cost().terms.things().cloned(),
        Frame::Paying { payment } => payment.asked().cloned(),
        _ => None,
    };
    if let Some(cost) = cost.filter(|c| CostChoiceAction::<C>::from(c) == *action) {
        if cost.total().is_some() {
            let program = txn.top().ok().and_then(|e| txn.entry_activated(e).ok());
            match program.and_then(|p| p.keyword) {
                Some(KeywordAbility::Crew) => {
                    return ("Tap creatures to crew".into(), "Crew", None);
                }
                Some(KeywordAbility::Saddle) => {
                    return ("Tap creatures to saddle".into(), "Saddle", None);
                }
                _ => {}
            }
            return (object_cost_name(&cost), "Tap", None);
        }
        let count = match frame {
            Frame::ChosenObjectCost { .. } | Frame::ManaAbility { .. } | Frame::Paying { .. } => {
                cost.count()
            }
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
        Untap => ("Untap a permanent", "Untap"),
        Unattach => ("Unattach a permanent", "Unattach"),
        Exert => ("Exert a permanent", "Exert"),
        Behold => ("Behold", "Behold"),
        PlaceCounters { counter, amount } => {
            // CR 701.68a: the asked term also says what may take them.
            let words = (txn.asked_term().ok())
                .filter(|term| matches!(term, CostTerm::Counters { put: true, .. }))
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
            // CR 118.3: the asked term also says off which permanents.
            let among = (txn.asked_term().ok())
                .filter(|term| {
                    matches!(
                        term,
                        CostTerm::Counters {
                            on: On::Among(_),
                            ..
                        }
                    )
                })
                .and_then(|term| cost_term_words(&term));
            if let Some(words) = among {
                return (words, "Remove counters", Some("Remove none"));
            }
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
    (prompt.into(), action, None)
}

/// CR 601.2f: nonmana terms in payment text order, each usable as a separate label.
pub(super) fn term_words(terms: &[LockedTerm]) -> Option<Vec<String>> {
    let mut words = Vec::new();
    for term in terms {
        words.push(match term {
            CostTerm::Life(n) => format!("Pay {n} life"),
            CostTerm::Counters {
                put: true,
                kind: mtg_contracts::kir::CounterPick::Named(CounterKind::MinusOneMinusOne),
                n,
                ..
            } => format!("Blight {n}"),
            CostTerm::Counters {
                put: true,
                kind: mtg_contracts::kir::CounterPick::Named(kind),
                n,
                ..
            } => format!("Place {n} {} counters", counter_name(kind)),
            CostTerm::Things(chosen) => object_cost_name(chosen),
            CostTerm::Top { exile, n } => top_words(*exile, n),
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
    let terms = payment::payment_terms(txn)?;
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
        let source = || bound.source.map_or_else(|| "a card".into(), name);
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
            CostTerm::Tap => format!("Tap {}", source()),
            CostTerm::RevealChoice { .. } => "Reveal your choice".into(),
            CostTerm::The { act, .. } => format!("{} {}", object_action(*act).0, source()),
            CostTerm::Things(cost) => {
                let objects = match cost.takes_all() {
                    true => all_words(cost),
                    false => chosen(),
                };
                format!("{} {objects}", object_action(cost.act).0)
            }
            CostTerm::Player { n, .. } => format!("Pay {n} energy"),
            CostTerm::Life(n) => format!("Pay {n} life"),
            CostTerm::Top { exile, n } => top_words(*exile, n),
            term if term.takes_counters() => {
                let off = bound.taken.iter().map(|row| {
                    let counters = counters(&row.count, row.kind.as_ref()?);
                    Some(format!("{counters} from {}", name(row.object)))
                });
                format!(
                    "Remove {}",
                    menu::and_list(&off.collect::<Option<Vec<_>>>()?)
                )
            }
            CostTerm::Counters { put, on, kind, n } => {
                let object = match on {
                    On::The(_) => source(),
                    On::One(_) | On::Among(_) => chosen(),
                };
                let counters = counters(n.fixed()?, kind.named()?);
                match put {
                    true => format!("Put {counters} on {object}"),
                    false => format!("Remove {counters} from {object}"),
                }
            }
            CostTerm::Loyalty { .. } => format!(
                "Change loyalty on {} by {}",
                source(),
                menu::loyalty(&bound.term.loyalty()?)
            ),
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
fn object_cost_words(cost: &Things, count: Option<u32>) -> String {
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
fn all_words(cost: &Things) -> String {
    if cost.act == Act::Discard && cost.any_kind() {
        return "your hand".into();
    }
    let filter = cost.filter().unwrap_or(const { &Pred(vec![]) });
    let (base, whose) = if cost.takes_permanents() {
        ("permanent", "you control")
    } else {
        ("card", "in your hand")
    };
    format!("all {}", cost_noun(filter, base, base, whose).plural())
}

/// " that share a color": what the members of a group have in common.
fn tie_words(together: &Together) -> String {
    let (by, same) = match together {
        Together::Same { by, .. } => (by, true),
        Together::Different { by } => (by, false),
        _ => return String::new(),
    };
    let name = match by {
        Compared::Owner => return " from a single graveyard".into(),
        Compared::Controller => return " with one controller".into(),
        Compared::Name => "name",
        Compared::Power => "power",
        Compared::ManaValue => "mana value",
        Compared::CardType => "card type",
        Compared::PermanentType => "permanent type",
        Compared::CreatureType => "creature type",
        Compared::LandType => "land type",
        Compared::Color => "color",
    };
    match (by, same) {
        (Compared::Name | Compared::Power | Compared::ManaValue, true) => {
            format!(" with the same {name}")
        }
        (Compared::Name | Compared::Power | Compared::ManaValue, false) => {
            format!(" with different {name}s")
        }
        (_, true) => format!(" that share a {name}"),
        (_, false) => format!(" that share no {name}"),
    }
}

pub(super) fn object_cost_detail(cost: &Things, count: Option<u32>, detail: Detail) -> String {
    let (verb, _, item) = object_terms(cost, count == Some(1));
    let printed = cost.filter().unwrap_or(const { &Pred(vec![]) });
    if cost.takes_all() {
        return format!("{verb} {}", all_words(cost));
    }
    if cost.names_one() {
        return format!("{verb} the enchanted or equipped permanent");
    }
    let base = if cost.takes_permanents() {
        "permanent"
    } else {
        "card"
    };
    let words = |filter: &Pred, item: &str, whose: &str| {
        let noun = cost_noun(filter, base, item, whose);
        let what = match count {
            None if cost.picked_count() => match cost.n {
                CostN::UpTo(most) => noun.between(0, most),
                _ => {
                    let other = if cost.excludes_source() { "other " } else { "" };
                    format!("any number of {other}{}", noun.plural())
                }
            },
            _ => noun.spelled(count, cost.excludes_source()),
        };
        let at_random = if cost.random { " at random" } else { "" };
        let tie = cost.compared().map(tie_words).unwrap_or_default();
        format!("{verb} {what}{at_random}{tie}")
    };
    if cost.act != Act::Tap || detail == Detail::Bare {
        return words(printed, &item, "");
    }
    // CR 107.5, 701.26a: only an untapped permanent its payer controls.
    let mut filter = printed.clone();
    filter.0.insert(0, mtg_contracts::kir::Atom::Untapped);
    let whose = match detail {
        Detail::Controlled => "you control",
        _ => "",
    };
    words(&filter, &format!("untapped {item}"), whose)
}

/// "Sacrifice a creature and discard a card": what the spell or ability whose
/// mana is being paid still asks for (CR 601.2h).
fn still_to_pay(txn: &RulesTxn, frame: &Frame) -> Option<String> {
    let (Frame::Mana { .. } | Frame::SpendMana { .. }) = frame else {
        return None;
    };
    let terms = chosen_cost::terms_to_come(txn, txn.top().ok()?).ok()?;
    let words: Option<Vec<_>> = terms.iter().map(cost_term_words).collect();
    words.filter(|words| !words.is_empty()).map(joined_words)
}

/// "Pay {1} and 2 life", "Sacrifice a creature and discard a card".
fn joined_words(parts: impl IntoIterator<Item = String>) -> String {
    let mut words = String::new();
    for part in parts {
        if words.is_empty() {
            words = part;
            continue;
        }
        let part = part
            .strip_prefix("Pay ")
            .map_or_else(|| part[..1].to_lowercase() + &part[1..], str::to_owned);
        words += " and ";
        words += &part;
    }
    words
}

/// "Pay {1} and sacrifice an artifact": a whole cost paid while something
/// resolves.
pub(in crate::engine) fn cost_words(cost: &mtg_contracts::kir::LockedCost) -> String {
    let mana = (cost.mana.as_ref()).map(|mana| format!("Pay {}", mana_symbols(mana)));
    let terms = cost.terms.iter().map(|term| match term {
        CostTerm::Player { kind, n } => {
            format!("Pay {n} {}", format!("{kind:?}").to_lowercase())
        }
        CostTerm::Things(cost) => object_cost_name(cost),
        CostTerm::The { act, .. } => format!("{} it", object_action(*act).0),
        CostTerm::Life(n) => format!("Pay {n} life"),
        term => cost_term_words(term).unwrap_or_default(),
    });
    joined_words(mana.into_iter().chain(terms))
}

/// CR 701.17a: "Mill a card", "Mill four cards".
fn top_words<A: mtg_contracts::kir::CostNumber>(exile: bool, n: &CostN<A>) -> String {
    match (exile, n.fixed()) {
        (false, Some(n)) if *n != Quantity::from(1) => format!("Mill {n} cards"),
        (false, _) => "Mill a card".into(),
        (true, Some(n)) if *n != Quantity::from(1) => {
            format!("Exile the top {n} cards of your library")
        }
        (true, _) => "Exile the top card of your library".into(),
    }
}

pub(super) fn object_cost_name(cost: &Things) -> String {
    match cost.total() {
        Some((Stat::Power, power)) => {
            let other = if cost.excludes_source() { "other " } else { "" };
            return format!("Tap {other}creatures with total power {power} or greater");
        }
        Some((_, n)) => return format!("Collect evidence {n}"),
        None => {}
    }
    object_cost_words(cost, cost.count())
}

pub(super) fn object_action(action: Act) -> (&'static str, &'static str) {
    match action {
        Act::Discard => ("Discard", "Skip discard"),
        Act::Sacrifice => ("Sacrifice", "Skip sacrifice"),
        Act::Exile => ("Exile", "Skip exile"),
        Act::Reveal => ("Reveal", "Keep private"),
        Act::Return => ("Return", "Leave in play"),
        Act::Tap => ("Tap", "Skip tapping"),
        Act::Untap => ("Untap", "Skip untapping"),
        Act::Unattach => ("Unattach", "Leave attached"),
        Act::Exert => ("Exert", "Skip exerting"),
        Act::Behold => ("Behold", "Skip"),
    }
}

fn object_terms(cost: &Things, single: bool) -> (&'static str, &'static str, String) {
    let (verb, skip) = object_action(cost.act);
    // CR 701.4a: "a Dragon" is one word for the permanent and for the card.
    let kinds = match cost.act {
        Act::Behold => &cost.any_of[..1],
        _ => &cost.any_of[..],
    };
    let plain = if cost.takes_permanents() {
        "permanent"
    } else {
        "card"
    };
    let items = (kinds.iter()).map(|part| choices::noun(&part.filter, plain, single));
    (verb, skip, items.collect::<Vec<_>>().join(" or "))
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
pub(super) fn cost_term_words<A: mtg_contracts::kir::CostNumber>(
    term: &CostTerm<A>,
) -> Option<String> {
    use mtg_contracts::kir::PlayerCounterKind;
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
        CostTerm::Life(_) => return None,
        CostTerm::Tap => "{T}".into(),
        CostTerm::The {
            act: Act::Untap, ..
        } => "{Q}".into(),
        CostTerm::Top { exile, n } => top_words(*exile, n),
        // CR 201.5a: what granted this ability; only an Equipment unattaches.
        CostTerm::The {
            act,
            what: mtg_contracts::kir::Ref::Grantor,
        } => {
            let what = match act {
                Act::Unattach => "the Equipment",
                _ => "what grants this",
            };
            format!("{} {what}", object_action(*act).0)
        }
        CostTerm::The { act, .. } => format!("{} this", object_action(*act).0),
        CostTerm::Things(cost) => {
            let mut name = object_cost_name(cost);
            name.push_str(match cost.any_of.first().map(|part| part.zone) {
                _ if cost.act != Act::Exile || cost.together.is_some() => "",
                Some(CostCardZone::Graveyard) => " from your graveyard",
                Some(CostCardZone::AnyGraveyard) => " from a graveyard",
                Some(CostCardZone::BattlefieldOrGraveyard) => " you control or from your graveyard",
                Some(CostCardZone::Hand) => " from your hand",
                Some(CostCardZone::Battlefield) => " you control",
                None => "",
            });
            name
        }
        CostTerm::Player { kind, n } => match kind {
            PlayerCounterKind::Energy => format!("Pay {n} energy"),
            _ => format!("Remove {n} {}", kind.name()),
        },
        CostTerm::Counters { put, on, kind, n } => {
            let counters = match (n.fixed(), kind.named()) {
                (Some(n), kind) => counters(n, kind),
                (None, Some(kind)) => {
                    let count = match n {
                        CostN::Any => "one or more",
                        CostN::All => "all",
                        _ => "any number of",
                    };
                    format!("{count} {} counters", counter_name(kind))
                }
                (None, None) => return None,
            };
            match (put, on) {
                (true, On::The(_)) => format!("Put {counters} on this"),
                (true, On::One(filter) | On::Among(filter)) => {
                    format!("Put {counters} on {}", permanent(filter))
                }
                (false, On::The(_)) => format!("Remove {counters}"),
                (false, On::One(filter)) => format!("Remove {counters} from {}", permanent(filter)),
                (false, On::Among(filter)) => {
                    let holders = object_noun(filter, "permanent")?.plural();
                    format!("Remove {counters} from among {holders} you control")
                }
            }
        }
        CostTerm::Loyalty { n: CostN::X, .. } => "-X".into(),
        CostTerm::Loyalty { .. } => menu::loyalty(&term.loyalty()?),
        CostTerm::RevealChoice { .. } => "Reveal your choice".into(),
    })
}

/// CR 605.3a: what a mana ability costs beyond its mana, hybrid
/// mana, life, tap, sacrifice and steps, which the menu says apart.
fn mana_ability_extras(ability: &mtg_contracts::ManaAbility) -> Vec<String> {
    let mut words = Vec::new();
    for term in &ability.cost().terms {
        match term {
            CostTerm::Tap
            | CostTerm::The {
                act: Act::Sacrifice,
                ..
            } => {}
            CostTerm::Things(cost) if matches!(cost.act, Act::Sacrifice | Act::Tap) => {}
            term => words.extend(cost_term_words(term)),
        }
    }
    words
}
