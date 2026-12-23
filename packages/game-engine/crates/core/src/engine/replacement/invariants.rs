//! Restore and structural invariants for suspended replacement-order frames.
use super::order::{arranges, live_giver_keys, live_order_keys};
use super::{OrderAnswer, OrderRequest, QuantityOrder, ReplacementAnswer, ReplacementChoice};
use crate::engine::{
    DamageRecipient, EntrySelection, Frame, Quantity, RulesTxn, TargetEntity, destruction,
};
use mtg_contracts::kir::{CounterKind, EntryChoiceSpec};
use std::collections::BTreeSet;

pub(super) fn validate_replacement_order(txn: &RulesTxn) -> Result<(), String> {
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
        if !valid_order_request(txn, request)? || requests.contains(&request) {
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
        if !valid_order_answer(txn, answer) {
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

fn valid_order_request(txn: &RulesTxn, request: &OrderRequest) -> Result<bool, String> {
    Ok(match &request.choice {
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
    })
}

fn valid_order_answer(txn: &RulesTxn, answer: &OrderAnswer) -> bool {
    match (&answer.request.choice, &answer.chosen) {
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
    }
}
