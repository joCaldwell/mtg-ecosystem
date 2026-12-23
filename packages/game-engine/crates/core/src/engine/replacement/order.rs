//! Replacement-order suspension, decision building, answer parsing, replay, and departure revalidation.
use super::{
    DeferredOrderInput, OrderAnswer, OrderRequest, PendingOrder, QuantityOrder, ReplacementAnswer,
    ReplacementChoice, installed_replacements, movement, tokens,
};
use crate::engine::{
    AttachmentHost, Candidate, ChoiceAsk, Decision, EffectKey, EntrySelection, Flag, Frame,
    FrameLink, ObjectId, PendingInput, PlayerId, Reason, ReplacementKey, ReplacementOption,
    RuleError, Rules, RulesTxn, Shape, Slot, SlotRole, StaticEffect, TargetEntity, destruction,
    kir,
};
use mtg_contracts::kir::{EntryChoiceSpec, Scope};
use std::collections::BTreeSet;

/// The live effects the saved order `request` may offer.
pub(super) fn live_order_keys(
    txn: &RulesTxn,
    request: &OrderRequest,
) -> Result<Vec<ReplacementKey>, String> {
    let mut keys = tokens::live_token_keys(txn)?;
    keys.extend(txn.live_quantity_rules()?.iter().map(|rule| rule.key));
    keys.extend(live_giver_keys(txn, request)?);
    Ok(keys)
}
/// CR 614.1d, 614.12: the live givers an order of a permanent's counters may
/// offer: its controller's, of that counter. No other order offers one.
pub(super) fn live_giver_keys(
    txn: &RulesTxn,
    request: &OrderRequest,
) -> Result<Vec<ReplacementKey>, String> {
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

pub(super) fn replacement_answer(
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
pub(super) fn defer_replacement<T>(
    txn: &mut RulesTxn,
    result: Result<T, RuleError>,
) -> Result<T, String> {
    match result {
        Err(RuleError::ReplacementOrder(request)) => {
            txn.replacement_request = Some(request);
            Err("rule step awaits a replacement choice".into())
        }
        result => result.map_err(String::from),
    }
}
pub(super) fn entry_value(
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
pub(super) fn entry_copy(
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
pub(super) fn token_entry_answer(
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
pub(super) fn recorded_token_entry_answer(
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
pub(super) fn replacement_candidates(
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

pub(super) fn replacement_order_request(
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
pub(in crate::engine) fn commander_answers(order: &PendingOrder) -> Vec<(ObjectId, bool)> {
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
pub(super) fn arranges(cards: &[ObjectId], order: &[ObjectId]) -> bool {
    let set: BTreeSet<_> = order.iter().collect();
    order.len() == cards.len() && set == cards.iter().collect()
}

pub(super) fn order_answer(
    request: &OrderRequest,
    input: &PendingInput,
) -> Result<OrderAnswer, String> {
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
pub(super) fn replacement_resume(txn: &mut RulesTxn, link: FrameLink) -> Result<Frame, RuleError> {
    if link.0.checked_add(1) != Some(txn.state.rules.frames.len()) {
        return Err("replacement order resume is not the top frame".into());
    }
    txn.rules_mut()
        .frames
        .pop()
        .ok_or_else(|| "missing replacement order resume".into())
}
pub(super) fn replacement_order_step(
    txn: &mut RulesTxn,
    mut order: PendingOrder,
) -> Result<(), RuleError> {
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
pub(super) fn revalidate_replacement_departure(txn: &mut RulesTxn) -> Result<(), String> {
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
pub(super) fn suspend_for_replacement_order(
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
