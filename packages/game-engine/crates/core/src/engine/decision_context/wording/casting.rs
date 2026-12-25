//! Casting offers, declared options, modal choices, play offers, and activated-ability labels.

use super::{Prompt, counted, menu, offers, payment};
use crate::engine::decision_context::{
    identified_candidate_object, keyword_text, mana_symbols, object_candidate_text, same_mana,
};
use crate::engine::{
    Act, Action, Candidate, CandidateLabel, CardFace, Decision, DecisionContext, DecisionSource,
    DecisionSourceKind, DeclaredOption, Frame, Instruction, ManaCost, ObjectHandle, ObjectId,
    PlayerId, Quantity, Reason, RulesTxn, Slot, SpellProgram, StackDeparture, StackInstance,
    Viewer, Zone,
    cast::{ChosenOption, OptionRef},
    casting as engine_casting,
    costs::OpenCut,
    kir, optional_costs, proposals, zero_mana_cost,
};
use mtg_contracts::{
    CastDeparture, CastKeyword, CastOption, PaidOptions,
    kir::{Amount, EventPattern, HistoryQuery, Node, PlayAction, PlayerExpr, Ref, SetExpr, Verb},
};
use mtg_contracts::{CostN, CostTerm};
use std::borrow::Cow;

pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    slots: &[Slot],
    one: Option<&Slot>,
    (min, n): (u32, u32),
    name: Option<String>,
) -> Prompt {
    use Reason::*;
    let commit;
    let empty;
    let (heading, prompt) = match &d.reason {
        AdditionalCosts => {
            let alternate = txn
                .top()
                .ok()
                .is_some_and(|entry| txn.offers_alternative(entry) == Ok(true));
            commit = Some("Set costs");
            empty = Some(if alternate {
                "Cast normally"
            } else {
                "No extras"
            });
            (
                "Costs",
                if alternate {
                    "How will you cast it?"
                } else {
                    "Choose additional costs"
                }
                .into(),
            )
        }
        // CR 700.2e: an opponent chooses the modes.
        ChooseModes if matches!(d.candidates[..], [Candidate::Player { .. }, ..]) => {
            commit = None;
            empty = None;
            let modal = (txn.top().ok()).and_then(|entry| txn.modal_declaration(entry).ok()?);
            ctx.detail = modal.map(|modal| {
                let modes = modal.labels.iter().map(|line| line.trim_end_matches('.'));
                modes.collect::<Vec<_>>().join(" · ")
            });
            ("Modes", "Choose an opponent, who chooses one".into())
        }
        ChooseModes => {
            commit = Some("Choose modes");
            empty = Some("No modes");
            // An ability has no escalate cost.
            ctx.detail = escalate(txn).or_else(|| crate::engine::modal::used_words(txn));
            let entwine = slots.len() == 2;
            let min = if entwine { 1 } else { min };
            // A fallback slot counts complete combinations, not modes.
            let combinations = !entwine
                && d.candidates.iter().any(|row| {
                    matches!(row, Candidate::Modes { chosen_modes } if !matches!(chosen_modes.as_slice(), [_]))
                });
            let mut prompt = if combinations {
                "Choose modes".into()
            } else if min == n {
                counted("Choose", n, "mode")
            } else {
                format!("Choose {min}–{n} modes")
            };
            if entwine {
                prompt.push_str(" or entwine");
            } else if one.is_some_and(|s| s.repeat) {
                prompt.push_str(" (repeats allowed)");
            }
            ("Modes", prompt)
        }
        _ => unreachable!("non-casting reason routed to casting::describe"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb: None,
        direction: None,
        place: None,
    }
}

/// CR 118.9a, 601.2f: all the mana the spell being cast costs now with this
/// alternative cost alone; none for another option, whose own mana no tax
/// changes, for no mana at all, and while a choice may still change it.
pub(in crate::engine::decision_context) fn alternative_total(
    txn: &RulesTxn,
    option: u32,
) -> Option<ManaCost> {
    let Frame::AdditionalCosts { .. } = txn.state.rules.frame else {
        return None;
    };
    let entry = txn.top().ok()?;
    let mut offered = txn.optional_cost_declarations(entry).ok()?;
    let (key, cost) = offered.drain(..).nth(option as usize)?;
    if !cost.alternative()
        || cost.cost().announces_mana()
        || cost.less.is_some()
        || txn
            .stack_definition(entry)
            .ok()?
            .required_costs_announce_x()
    {
        return None;
    }
    let (total, open) = txn
        .quote_declared(entry, |declared| {
            declared.options = Some(vec![ChosenOption::once(key)]);
        })
        .ok()?;
    let shown = cost.cost().mana.is_some() || total != zero_mana_cost();
    (shown && open == OpenCut::None).then_some(total)
}

/// The permanent and the line that give a spell being cast one of its options.
pub(in crate::engine::decision_context) fn given_option_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    option: u32,
) -> Option<DecisionSource> {
    if let Frame::Paying { .. } = txn.state.rules.frame {
        return None;
    }
    let offered = txn.optional_cost_declarations(txn.top().ok()?).ok()?;
    let given = offered.get(option as usize)?.0.given()?;
    let object = given.source()?;
    Some(DecisionSource {
        kind: DecisionSourceKind::Effect,
        oracle_id: txn.visible_ability_oracle_id(object).ok()?.into(),
        object: txn.handle_for(viewer, object).ok(),
        ability: None,
        text: txn.granted_line(given.grant, Some(given.key), false)?,
    })
}

/// CR 601.2b, 707.10: what the spell announced, in order, on a copy too.
pub(in crate::engine) fn declared_options(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Vec<DeclaredOption>>, String> {
    let Some(selected) = &entry.declaration.options else {
        return Ok(None);
    };
    if txn.is_face_down(entry.source_id()?) {
        return Ok(None);
    }
    let definition = txn.stack_definition(entry)?;
    selected
        .iter()
        .map(|row| {
            let option = row.option.priced(definition);
            let option = &*option.ok_or("missing announced option")?;
            Ok(DeclaredOption {
                label: cost_name(option).ok_or("missing announced option label")?,
                times: row.times,
                mana: plain_mana(option),
                instead: option.alternative(),
                becomes: option.program().is_some(),
                player: row.option.opponent(),
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

/// CR 601.2b, f: label a visible priority cast by the route it will take.
/// None is known while a change waits on its targets. A cast
/// from hand or the command zone has only a cost that is not the printed one.
pub(in crate::engine::decision_context) struct ZoneCastOffer {
    pub(in crate::engine::decision_context) keyword: Option<String>,
    pub(in crate::engine::decision_context) price: Option<proposals::OpenPrice>,
    /// The cost isn't the printed one, or has none, and isn't known yet.
    pub(in crate::engine::decision_context) price_open: bool,
    pub(in crate::engine::decision_context) terms: Vec<String>,
    pub(in crate::engine::decision_context) permission_oracle_id: Option<String>,
}

pub(in crate::engine::decision_context) fn zone_cast_offer(
    txn: &RulesTxn,
    viewer: PlayerId,
    action: &Action<Viewer>,
) -> Option<ZoneCastOffer> {
    let action = proposals::CastAction::of(action, |handle| txn.resolve_handle(viewer, handle));
    let action = action.ok()??;
    let (cast, prices) = proposals::propose(txn, viewer, action, proposals::Prices::First).ok()?;
    let (id, face) = (cast.original_object, cast.face);
    let object = identified_candidate_object(txn, viewer, id)?;
    let card = &txn.handle_for(viewer, id).ok()?;
    let printed_route = matches!(object.zone, Zone::Hand { .. } | Zone::Command { .. });
    let offer = engine_casting::cast_offer_route(txn, &cast).ok()?;
    let quote = || {
        // An alternative that alone has targets shows its price in its own
        // question.
        (prices.first() == Some(&None)).then_some(())?;
        let way = proposals::ways_of(txn, (cast.clone(), vec![None]));
        proposals::open_price(txn, way.ok()?.first()?).ok()?
    };
    let waits = txn.open_target_cut(cast.source(), viewer, cast.cast_from) != Ok(OpenCut::None);
    let quoted = quote();
    let price_open = prices.first() == Some(&None)
        && (waits
            || quoted.is_none()
                && (!printed_route
                    || cast.face_down
                    || proposals::price_changes(txn, &cast).unwrap_or_default()));
    let price = quoted.filter(|price| {
        // CR 702.37c, 708.4: no printed cost says what a face-down cast takes.
        let shown = if cast.face_down {
            true
        } else if printed_route {
            txn.proposal_definition(ObjectId { face, ..id }, false)
                .is_ok_and(|d| {
                    let printed = &d.characteristics;
                    price.less.is_some()
                        || price.x != printed.mana_cost_x
                        || !same_mana(&price.mana, &printed.mana_cost)
                })
        } else {
            // A cast that also takes what has no words is not free.
            price.x > 0
                || price.mana != zero_mana_cost()
                || payment::term_words(&offer.terms).is_some()
        };
        shown && !waits
    });
    if printed_route || cast.face_down {
        return (price.is_some() || price_open).then_some(ZoneCastOffer {
            keyword: None,
            price,
            price_open,
            terms: vec![],
            permission_oracle_id: None,
        });
    }
    Some(ZoneCastOffer {
        keyword: cast_route(&offer)
            .map(|word| keyword_text(txn, viewer, word, card, face == CardFace::Back)),
        price,
        price_open,
        terms: offered_terms(&offer),
        permission_oracle_id: engine_casting::permission_oracle_id(
            txn,
            cast.play_permission.as_ref(),
            None,
        ),
    })
}

/// CR 305.1: the card whose permission this land play is made under.
pub(in crate::engine::decision_context) fn land_permission_oracle_id(
    txn: &RulesTxn,
    viewer: PlayerId,
    action: &Action<Viewer>,
) -> Option<String> {
    let (object, face, under) = match action {
        Action::PlayLand { object, under } => (object, CardFace::Front, under),
        Action::PlayLandBackFace { object, under } => (object, CardFace::Back, under),
        _ => return None,
    };
    let resolve = |handle: &ObjectHandle| txn.resolve_handle(viewer, handle);
    let under = under.as_ref().map(|under| under.try_map(resolve));
    let under = under.transpose().ok()?;
    let object = txn.current(txn.resolve_handle(viewer, object).ok()?).ok()?;
    engine_casting::land_permission_source(txn, viewer, object, face, under).ok()?
}

/// CR 108.3, 608.2g: name another player's card only for a chooser
/// who can identify it during resolution. Priority labels use the zone,
/// and a spell on the stack is its caster's.
pub(in crate::engine::decision_context) fn offered_owner(
    txn: &RulesTxn,
    viewer: PlayerId,
    handle: &ObjectHandle,
) -> Option<PlayerId> {
    if matches!(txn.state.rules.frame, Frame::Priority) {
        return None;
    }
    let id = txn.resolve_handle(viewer, handle).ok()?;
    identified_candidate_object(txn, viewer, id).filter(|object| object.zone != Zone::Stack)?;
    let owner = txn.card_owner(id.card)?;
    (owner != viewer).then_some(owner)
}

/// CR 601.2f: what picking this object now takes off the spell's price, when
/// that differs from one object to another.
pub(in crate::engine::decision_context) fn picked_less(
    txn: &RulesTxn,
    viewer: PlayerId,
    candidate: &Candidate<Viewer>,
) -> Option<Quantity> {
    use mtg_contracts::PaidReduction::{ManaValue, Power};
    let (Frame::AdditionalCosts { .. }, Candidate::Object { object }) =
        (&txn.state.rules.frame, candidate)
    else {
        return None;
    };
    let slot = optional_costs::open_pick(txn, txn.top().ok()?).ok()??;
    let object = txn.resolve_handle(viewer, object).ok()?;
    matches!(slot.option.less?, ManaValue | Power)
        .then(|| optional_costs::object_reduction(txn, slot.option, object).ok())?
}

/// The printed keyword that opens the zone of a cast offer.
fn cast_route(offer: &engine_casting::CastOfferRoute<'_>) -> Option<&'static str> {
    if offer.aftermath {
        return Some("Aftermath");
    }
    // CR 702.143a: foretelling is the hand action; the later cast is an
    // ordinary cast for the foretell cost.
    (offer.keyword)
        .filter(|keyword| *keyword != CastKeyword::Foretell)
        .map(|keyword| keyword.label(false))
}

/// What a cast offer says it takes beside mana. Retrace and escape name it by
/// their own word.
fn offered_terms(offer: &engine_casting::CastOfferRoute<'_>) -> Vec<String> {
    use CastKeyword::{Escape, Retrace};
    if matches!(offer.keyword, Some(Retrace | Escape)) {
        return vec![];
    }
    payment::term_words(&offer.terms).unwrap_or_default()
}

/// CR 601.2b: the mana shows beside the label, so name what else it takes.
fn cost_name(option: &CastOption) -> Option<String> {
    let mut words = payment::term_words(&option.fixed_terms())?;
    let symbols = announced_symbols(option).map_or_else(String::new, |mana| format!(" {mana}"));
    if !option.label.is_empty() {
        return Some(if words.is_empty() {
            format!("{}{symbols}", option.label)
        } else {
            format!("{}{symbols} — {}", option.label, words.join(", "))
        });
    }
    if words.is_empty() && option.cost().mana_only().is_some() {
        return Some(format!("Pay{symbols}"));
    }
    if !symbols.is_empty() {
        words.insert(0, format!("Pay{symbols}"));
    }
    let (_, rest) = words.split_first_mut()?;
    for word in rest {
        word.get_mut(..1)?.make_ascii_lowercase();
    }
    Some(words.join(", "))
}

/// The whole mana of an option with an X or a hybrid symbol, as printed. Any
/// other shows its [`plain_mana`] beside its name.
fn announced_symbols(option: &CastOption) -> Option<String> {
    let mana = option
        .cost()
        .base()
        .filter(|_| option.cost().announces_mana())?;
    let generic = ManaCost {
        colored: vec![],
        ..mana.clone()
    };
    let colored = ManaCost::new(Quantity::zero(), mana.colored.clone());
    let x = "{X}".repeat(usize::from(option.cost().xs()));
    let hybrid = payment::hybrid_symbols(option.cost().hybrid());
    Some(x + &mana_symbols(&generic) + &hybrid + &mana_symbols(&colored))
}

/// The mana of an option that says all of it.
pub(in crate::engine) fn plain_mana(option: &CastOption) -> Option<ManaCost> {
    (option.cost().base().cloned()).filter(|_| !option.cost().announces_mana())
}

/// CR 601.2b, 601.2f: `cost_name`, with what the option takes off the price
/// and what else paying it does.
pub(in crate::engine) fn option_offer(
    txn: &RulesTxn,
    entry: &StackInstance,
    key: &OptionRef,
    option: &CastOption,
) -> Option<String> {
    let name = cost_name(option)?;
    let gains: Vec<_> = (option.less.map(less_words).into_iter())
        .chain(option_gain(txn, entry, key, option))
        .collect();
    Some(if gains.is_empty() {
        name
    } else {
        format!("{name} ({})", gains.join(", "))
    })
}

/// CR 702.27a, 702.74a, 702.153a: where paying this option sends the spell, or
/// what the trigger that asks only for it does with the spell or permanent.
fn option_gain(
    txn: &RulesTxn,
    entry: &StackInstance,
    key: &OptionRef,
    option: &CastOption,
) -> Option<String> {
    if option.then == Some(CastDeparture::OwnerHand) {
        // CR 702.34a: exiled whenever it would leave the stack, it never returns.
        if entry.departure == StackDeparture::ExileOnLeaveStack {
            return None;
        }
        let own = txn.card_owner(entry.source_id().ok()?.card)? == entry.controller;
        let whose = if own { "your" } else { "its owner's" };
        return Some(format!("return it to {whose} hand"));
    }
    let trigger = match key.given() {
        Some(given) => given.trigger(txn)?,
        None => {
            let key = key.key()?;
            let definition = txn.stack_definition(entry).ok()?;
            definition.triggered.iter().find(|trigger| {
                let asked = (trigger.condition.intervening_if())
                    .and_then(HistoryQuery::compared)
                    .and_then(|(query, ..)| query.paid_options());
                matches!(asked, Some(PaidOptions::Own(keys)) if keys[..] == [key])
            })?
        }
    };
    let [Instruction::Kernel { node, .. }] = &trigger.program.instructions[..] else {
        return None;
    };
    match node.unnamed() {
        Node::Do(Verb::CopyStackObject {
            what: Ref::EventStackObject,
            ..
        }) => {
            let each = if option.repeats() { " for each" } else { "" };
            Some(format!("copy this spell{each}"))
        }
        Node::Do(Verb::Sacrifice { what, .. })
            if *what == SetExpr::source()
                && trigger.condition.event() == Some(&EventPattern::self_enters()) =>
        {
            Some("sacrificed when it enters".into())
        }
        _ => None,
    }
}

/// `prompt`, with what the objects it asks for take off the price.
pub(super) fn with_less(txn: &RulesTxn, prompt: String) -> String {
    let less = || {
        let slot = optional_costs::open_pick(txn, txn.top().ok()?).ok()??;
        slot.option.less.map(less_words)
    };
    match less() {
        Some(less) => format!("{prompt} ({less})"),
        None => prompt,
    }
}

fn less_words(less: mtg_contracts::PaidReduction) -> String {
    use mtg_contracts::PaidReduction;
    match less {
        PaidReduction::Each(amount) => format!("{{{amount}}} less for each"),
        PaidReduction::Once(amount) => format!("{{{amount}}} less"),
        PaidReduction::ManaValue => "less its mana value".into(),
        PaidReduction::Power => "less its power".into(),
    }
}

pub(in crate::engine::decision_context) fn mode(txn: &RulesTxn, indices: &[u8]) -> CandidateLabel {
    let label = |text| CandidateLabel {
        text,
        ..Default::default()
    };
    let Ok(entry) = txn.top() else {
        return label("Mode".into());
    };
    let Ok(Some(declaration)) = txn.modal_declaration(entry) else {
        return label("Mode".into());
    };
    if indices.is_empty() {
        return label("No modes".into());
    }
    if indices.len() == declaration.labels.len()
        && let Some(mtg_contracts::ModeCost::All { cost }) = &declaration.mode_cost
    {
        let mut row = label("Entwine".into());
        match (cost.base(), cost.terms.as_slice()) {
            (Some(mana), []) => row.mana = Some(mana.clone()),
            (None, [CostTerm::Things(cost)]) => {
                row.text = format!("Entwine — {}", payment::object_cost_name(cost));
            }
            _ => {}
        }
        return row;
    }
    label(
        indices
            .iter()
            .map(|&i| declaration.labels[i as usize].as_str())
            .collect::<Vec<_>>()
            .join(" + "),
    )
}

fn escalate(txn: &RulesTxn) -> Option<String> {
    let modal = txn.modal_declaration(txn.top().ok()?).ok()??;
    let mtg_contracts::ModeCost::EachBeyondFirst { cost } = modal.mode_cost.as_ref()? else {
        return None;
    };
    let fee = match (cost.base(), cost.terms.as_slice()) {
        (Some(mana), []) => {
            let symbols = if mana.is_zero() {
                "{0}".into()
            } else {
                mana_symbols(mana)
            };
            format!("Pay {symbols}")
        }
        (None, [term]) => payment::object_cost_name(term.things()?),
        _ => return None,
    };
    Some(format!("Escalate — {fee} for each mode beyond the first."))
}

pub(super) fn play_offer(
    txn: &RulesTxn,
    task: &kir::Task,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    action: PlayAction,
    any_number: bool,
) -> offers::Offer {
    // CR 305.1: a mixed offer is a choice of plays, and an offer of spells
    // alone a choice of casts. With nothing to offer, the step names it.
    let actions: Vec<_> = d
        .candidates
        .iter()
        .zip(&ctx.candidates)
        .filter_map(|(row, label)| {
            let Candidate::Action { action } = row else {
                return None;
            };
            Some((action, &label.text))
        })
        .collect();
    let cast = if actions.is_empty() {
        action == PlayAction::Cast
    } else {
        actions.iter().all(|(action, _)| {
            matches!(
                action,
                Action::Cast { .. } | Action::CastBackFace { .. } | Action::CastFused { .. }
            )
        })
    };
    let (verb, decline) = match (cast, any_number) {
        (false, true) => ("Play", "Stop playing"),
        (false, false) => ("Play", "Don't play"),
        (true, true) => ("Cast", "Stop casting"),
        (true, false) => ("Cast", "Don't cast"),
    };
    let prompt = match actions.as_slice() {
        [(_, text)] => format!("{text}?"),
        [] if let Some(handle) = task
            .sole_play_card()
            // With nothing to offer, only a face-down card is worth naming.
            .filter(|id| txn.current(*id).is_ok_and(|o| o.exiled_face_down.is_some()))
            .and_then(|id| txn.handle_for(d.player, id).ok()) =>
        {
            format!(
                "{verb} {}?",
                object_candidate_text(txn, d.player, &handle, false)
            )
        }
        _ => format!("{verb} a card?"),
    };
    if prompt.chars().count() > 36 {
        // Keep the named question in preference to the printed instruction.
        ctx.detail = Some(prompt);
        let short = match actions.as_slice() {
            [
                (
                    Action::Cast { card }
                    | Action::CastBackFace { card }
                    | Action::CastFused { card }
                    | Action::PlayLand { object: card, .. }
                    | Action::PlayLandBackFace { object: card, .. },
                    text,
                ),
            ] if offered_owner(txn, d.player, card).is_some() => {
                // The verb and possessive (Seat N, a u8) fit whole in the
                // first 34 characters. Only the card name loses its tail.
                format!("{text:.34}…?")
            }
            _ => format!("{verb} this card?"),
        };
        return offers::offer(&short, verb, decline);
    }
    offers::offer(&prompt, verb, decline)
}

/// CR 602.1a: the full printed cost, before choices, modifiers or payment subjects.
fn activation_cost(ability: &mtg_contracts::ActivatedAbility, tap: payment::Detail) -> String {
    let mut mana = "{X}".repeat(usize::from(ability.cost().xs()));
    if let Some(cost) = ability.cost().base() {
        mana.push_str(&mana_symbols(cost));
        if mana.is_empty() && ability.cost().hybrid().is_empty() {
            mana.push_str("{0}");
        }
    }
    let mut words = Vec::new();
    for term in &ability.cost().terms {
        match term {
            CostTerm::Life(CostN::Is(amount)) => words.push(match amount {
                Amount::Fixed { value } => format!("Pay {value} life"),
                Amount::Fraction { round_up, .. } => format!(
                    "Pay half your life, rounded {}",
                    if *round_up { "up" } else { "down" }
                ),
                Amount::CommanderIdentityColors { .. } => {
                    "Pay life equal to the number of colors in your commanders' color identity"
                        .into()
                }
                // Not an admitted activation life cost.
                _ => "Pay life".into(),
            }),
            CostTerm::Things(cost) if cost.act == Act::Tap && cost.together.is_none() => {
                words.push(payment::object_cost_detail(cost, cost.count(), tap));
            }
            term => words.extend(payment::cost_term_words(term)),
        }
    }
    mana.push_str(&payment::hybrid_symbols(ability.cost().hybrid()));
    if ability.cost().by_tapping() {
        mana.insert_str(0, "Waterbend ");
    }
    if !mana.is_empty() {
        words.insert(0, mana);
    }
    for word in words.iter_mut().skip(1) {
        if let Some(initial) = word.get_mut(..1) {
            initial.make_ascii_lowercase();
        }
    }
    words.join(", ")
}

/// A named ability reads as its `holder`'s. Keep other short printed
/// activations intact. For longer lines shorten only the effect.
pub(in crate::engine::decision_context) fn activation(
    ability: &mtg_contracts::ActivatedAbility,
    holder: impl FnOnce() -> Option<String>,
    source: Option<&DecisionSource>,
) -> String {
    const PRINTED_LINE_LIMIT: usize = 56;
    const ACTIVATION_LABEL_LIMIT: usize = 64;

    if let Some(name) = &ability.name {
        return holder().map_or_else(|| name.clone(), |holder| format!("{holder}: {name}"));
    }
    if let Some(text) = source.map(|s| s.text.trim_end_matches('.'))
        && !text.is_empty()
        && text.chars().count() <= PRINTED_LINE_LIMIT
    {
        return text.into();
    }
    // The cost never takes the room for what the ability does.
    let [bare, longer @ ..] = [
        payment::Detail::Bare,
        payment::Detail::Controlled,
        payment::Detail::Untapped,
    ]
    .map(|tap| {
        activation_words(
            ability,
            activation_cost(ability, tap),
            ACTIVATION_LABEL_LIMIT,
        )
    });
    let (cost, effect) = longer
        .into_iter()
        .find(|(cost, effect)| {
            *effect == bare.1
                && cost.chars().count() + effect.chars().count() + 2 <= ACTIVATION_LABEL_LIMIT
        })
        .unwrap_or(bare);
    if cost.is_empty() {
        effect
    } else {
        format!("{cost}: {effect}")
    }
}

/// An activation's cost, and its effect in the words the cost leaves room for.
fn activation_words(
    ability: &mtg_contracts::ActivatedAbility,
    cost: String,
    most: usize,
) -> (String, String) {
    let limit = if cost.is_empty() {
        most
    } else {
        most.saturating_sub(cost.chars().count() + 2)
    };
    let effect = if ability.modal.is_some() {
        "Choose modes".into()
    } else {
        effect_words(&ability.program, limit)
    };
    (cost, effect)
}

/// CR 608.2c: both steps of an effect that has two, when both have words and
/// fit within `limit`; otherwise the first step alone.
fn effect_words(program: &SpellProgram, limit: usize) -> String {
    let words = |step: &Node, limit| {
        menu::action_words(step, &program.targets, limit).or_else(|| match step.verb() {
            Some(_) => None,
            None => offers::action_words(step).map(|words| words.1.into()),
        })
    };
    let nodes = || (program.instructions.iter()).map(|Instruction::Kernel { node, .. }| node);
    let mut own = nodes().flat_map(|node| match node {
        Node::Seq(steps) => steps.iter().collect(),
        node => vec![node],
    });
    if let (Some(first), Some(next)) = (own.next(), own.next())
        && let Some(says) = menu::unless_words(first, next, &program.targets, limit)
    {
        return says;
    }
    let steps = offers::printed_steps(nodes().flat_map(offers::steps));
    let Some(first) = steps.first() else {
        return "Activate ability".into();
    };
    let Some(says) = words(first, limit) else {
        return menu::compound_words(first, &program.targets, limit)
            .unwrap_or_else(|| "Use effect".into());
    };
    // A combat rule's words leave out whom it binds, so nothing follows them.
    let bare = |step: &Node| matches!(step.verb(), Some(Verb::SetCombatRules { .. }));
    let [_, then] = steps[..] else {
        return says;
    };
    if bare(first) || bare(then) {
        return says;
    }
    let you = PlayerExpr::Is {
        who: Ref::Controller {
            role: mtg_contracts::kir::ControllerRole::AbilityController,
        },
    };
    // CR 109.5: after another subject, "you" says who does the second step.
    let other = !offers::performed_by(&you, first) || says.contains(" becomes ");
    let link = if other && offers::performed_by(&you, then) {
        " and you "
    } else {
        " and "
    };
    let room = limit.saturating_sub(says.chars().count() + link.len());
    words(then, room)
        .filter(|then| *then != says)
        .map(|then| format!("{says}{link}{}", offers::uncapitalized(&then)))
        .filter(|both| both.chars().count() <= limit)
        .unwrap_or(says)
}
