//! Evaluated operand resolution for objects, sets, and step results.
//! - `amounts`: evaluated amounts, object stats, and past-step quantity reads.
//! - `continuous`: nested continuous effects, play permissions, and nested resolution effects.
//! - `players`: denoted, live, and measured players, plus entry-attack player reads.
//! - `step`: evaluated step performability, dispatch, life changes, and tapping.

use super::*;
use mtg_contracts::kir::Next;

mod amounts;
mod continuous;
pub(super) use continuous::added_subtypes;
mod players;
mod step;

pub(in crate::engine) use amounts::kept_members;
pub(in crate::engine) use players::denoted_players_in_frame;
pub(super) use step::member_draw_count;

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn step_instance(
        &self,
        task: &Task,
    ) -> Result<StepInstance, String> {
        step_instance(self, task)
    }

    #[inline]
    pub(super) fn complete_evaluated(
        &mut self,
        task: &Task,
        result: Option<StepResult>,
        outcomes: impl IntoIterator<Item = InstructionOutcome>,
    ) -> Result<(), String> {
        complete_evaluated(self, task, result, outcomes)
    }

    /// CR 603.12, 608.2c: the result of the earlier action supplies the event.
    #[inline]
    pub(in crate::engine::kir::control) fn collect_reflexive_step(
        &mut self,
        task: &Task,
        step: u32,
        filter: &Pred,
    ) -> Result<(), String> {
        collect_reflexive_step(self, task, step, filter)
    }

    #[inline]
    pub(super) fn present_operand<T>(
        slot: &OperandSlot,
        value: Resolved<T>,
    ) -> Result<Option<T>, String> {
        present_operand(slot, value)
    }

    /// CR 707.2, 608.2h: the object a copy made by the resolving `frame` reads
    /// for the original `of`, if any: the one the words name while it is there,
    /// or as it last was on the battlefield. A card has the same copiable values
    /// wherever an effect put it. An illegal or unchosen target is not copied
    /// (CR 608.2b).
    #[inline]
    pub(in crate::engine) fn copied_original(
        &self,
        frame: &Resolving,
        task: Option<&Task>,
        of: &Ref,
    ) -> Result<Option<ObjectId>, String> {
        copied_original(self, frame, task, of)
    }

    /// The object a reference names: the exact incarnation, never a new one
    /// (CR 400.7). An illegal or unchosen target names nothing (CR 608.2b).
    #[inline]
    pub(in crate::engine) fn evaluated_object(
        &self,
        task: &Task,
        object: &Ref,
    ) -> Result<Resolved<ObjectId>, String> {
        evaluated_object(self, task, object)
    }

    /// CR 608.2h, 109.5: the members of a set as the step is performed. A
    /// controller term may name any one player the step denotes.
    #[inline]
    pub(in crate::engine::kir) fn evaluated_objects(
        &self,
        task: &Task,
        set: &SetExpr,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        evaluated_objects(self, task, set)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn live_result(
        &self,
        task: &Task,
        id: u32,
        reached: Option<&ZoneExpr>,
        filter: &Pred,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        live_result(self, task, id, reached, filter)
    }

    /// CR 608.2h: the objects a count or an existence test counts: what an
    /// earlier step did, each member as it did it, and else the set as it is
    /// now.
    #[inline]
    pub(in crate::engine) fn counted_objects(
        &self,
        task: &Task,
        set: &SetExpr,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        counted_objects(self, task, set)
    }
}

fn step_instance(txn: &RulesTxn, task: &Task) -> Result<StepInstance, String> {
    let root = txn.kernel_root()?;
    Ok(StepInstance {
        stack: root.stack_id,
        instruction: root.cursor,
        path: task.path.clone(),
        iterations: task.iterations.clone(),
    })
}

fn complete_evaluated(
    txn: &mut RulesTxn,
    task: &Task,
    result: Option<StepResult>,
    outcomes: impl IntoIterator<Item = InstructionOutcome>,
) -> Result<(), String> {
    if let Some(result) = result {
        txn.record_result(task, result)?;
    }
    txn.kernel_results()?.extend(outcomes);
    txn.return_kernel(task.resume)
}

/// CR 603.12, 603.12a: the action of the named step `id`, just before the
/// trigger, was performed when its result amount is positive: tokens created
/// (CR 111.1), cards milled (CR 701.17b), counters put, objects moved, and so
/// on (`kir::you_did`). A declined
/// "may" leaves no result. One instruction is one occurrence, so the trigger
/// fires once, on the result's first event.
fn collect_reflexive_step(
    txn: &mut RulesTxn,
    task: &Task,
    id: u32,
    filter: &Pred,
) -> Result<(), String> {
    let Some(result) = txn.kept_result(task, id)? else {
        return Ok(());
    };
    // CR 603.12a, 118.12: the payment is the event, whatever replacement
    // changed what it did, and it triggers once.
    if txn.kept_decision(task, id)? == Some(StepDecision::Accepted)
        && txn.kept_verb(task, id)?.is_none()
    {
        let event = (result.events.first().cloned()).ok_or("a payment without its event")?;
        let gone = (result.objects.first()).and_then(|object| object.last_known.clone());
        let x = result.amount.clone();
        return txn.collect_reflexive_paid(task, event, gone, x);
    }
    if (result.amount.as_ref()).is_none_or(|amount| *amount <= Quantity::zero()) {
        return Ok(());
    }
    // CR 603.12, 701.9c: the card that was discarded, if it was seen.
    if !filter.is_empty()
        && !matches!(txn.result_cards(task, id, filter, None)?, Resolved::Present(found) if !found.is_empty())
    {
        return Ok(());
    }
    // CR 614.6: a keyword action is performed wherever a replacement sent
    // what it moved, so only a move to a zone where the trigger finds its
    // object reads its one movement.
    let Some(to) = txn
        .kept_verb(task, id)?
        .and_then(|verb| verb.row().arrival().cloned())
    else {
        let event = (result.events.first().cloned()).ok_or("performed step without an event")?;
        return txn.collect_reflexive_performed(task, event, None);
    };
    let to = result_zone(&to)?;
    let ([event], [member]) = (result.events.as_slice(), result.objects.as_slice()) else {
        return Err("reflexive move requires one moved object".into());
    };
    let (event, member) = (event.clone(), member.clone());
    // The step is part of this instruction or of an earlier one.
    let earlier = txn.kernel_root()?.outcomes.clone();
    let actual = (txn.kernel_results()?.iter().chain(&earlier))
        .flat_map(InstructionOutcome::moves)
        .find(|movement| {
            movement.previous == member.prior
                && Some(movement.successor) == member.successor
                && Some(movement.destination) == member.destination
                && movement.destination == to
        })
        .cloned()
        .ok_or("missing actual for reflexive move")?;
    txn.collect_reflexive_performed(task, event, Some(actual))
}

/// The one zone a step's objects reach, where it is fixed.
pub(in crate::engine) fn result_zone(zone: &ZoneExpr) -> Result<Zone, String> {
    match zone {
        ZoneExpr::Battlefield => Ok(Zone::Battlefield),
        ZoneExpr::Exile => Ok(Zone::Exile),
        ZoneExpr::Stack => Ok(Zone::Stack),
        _ => Err("a step's objects reach no such single zone".into()),
    }
}

/// CR 400.7: whether an object may be found where a step that names no zone
/// put it (a mill, CR 701.17c): its owner's graveyard, or exile under a
/// replacement (CR 614.1a), never face down.
fn in_public_zone(object: &Object) -> bool {
    matches!(object.zone, Zone::Graveyard { .. })
        || (object.zone == Zone::Exile && object.exiled_face_down.is_none())
}

/// CR 614.6: where a member must have been put to be one of a step's objects
/// "put into [zone] this way".
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultPlace {
    Graveyards,
    One(Zone),
}

impl ResultPlace {
    pub(super) fn is(self, zone: Zone) -> bool {
        match self {
            Self::Graveyards => matches!(zone, Zone::Graveyard { .. }),
            Self::One(place) => zone == place,
        }
    }
}

/// The place `reached` names now, its player read as the step reads it.
pub(super) fn result_place(
    txn: &RulesTxn,
    task: &Task,
    reached: &ZoneExpr,
) -> Result<Resolved<ResultPlace>, String> {
    let owned = |of, zone: fn(PlayerId) -> Zone| {
        Ok(match txn.measured_player(task, of)? {
            Resolved::Present(owner) => Resolved::Present(ResultPlace::One(zone(owner))),
            Resolved::Absent(reason) => Resolved::Absent(reason),
        })
    };
    match reached {
        ZoneExpr::Graveyards => Ok(Resolved::Present(ResultPlace::Graveyards)),
        ZoneExpr::Graveyard { of } => owned(of, |owner| Zone::Graveyard { owner }),
        ZoneExpr::Hand { of } => owned(of, |owner| Zone::Hand { owner }),
        fixed => Ok(Resolved::Present(ResultPlace::One(result_zone(fixed)?))),
    }
}

fn present_operand<T>(slot: &OperandSlot, value: Resolved<T>) -> Result<Option<T>, String> {
    match value {
        Resolved::Present(value) => Ok(Some(value)),
        Resolved::Absent(reason) if slot.absent == Absent::Reject => {
            Err(format!("missing {} operand: {reason:?}", slot.field))
        }
        Resolved::Absent(_) => Ok(None),
    }
}

pub(in crate::engine) fn measured_object(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    object: &Ref,
) -> Result<Option<ObjectBefore>, String> {
    let entry = txn.entry(frame.stack_id)?;
    match object {
        Ref::Source => txn.source_facts(entry).map(Some),
        Ref::AttachedTo => txn.host_facts(entry),
        // CR 113.7a, 608.2h: the grantor as it is now, or as last known.
        Ref::Grantor => {
            let record = entry
                .kind
                .grantor()
                .ok_or("grantor outside a granted ability")?;
            Ok(Some(
                txn.current_source_facts(record.facts.object)
                    .unwrap_or_else(|_| record.facts.clone()),
            ))
        }
        Ref::Past {
            of: Past::Cost { term },
            role: StepRole::Objects,
            ..
        } => txn.measured_payment(entry, *term).map(Some),
        Ref::EventObject { role } => entry.kind.event_binding()?.measured_object(txn, *role),
        // CR 608.2h: "If the effect requires information from a specific
        // object, including the source of the ability itself, the effect
        // uses the current information of that object if it's in the
        // public zone it was expected to be in; if it's no longer in that
        // zone, or if the effect has moved it from a public zone to a
        // hidden zone, the effect uses the object's last known
        // information." CR 400.7j: the effect finds the one object an
        // earlier step of it left in a public zone. A permanent the step
        // put onto the battlefield is read as it is there now; the
        // compiler admits no step between that could move it. Any other
        // object is read as it is now while that incarnation exists (a
        // created token); once the step moved it, from its facts just
        // before the move, or for a card that left a hidden zone, as it
        // was revealed in its destination.
        Ref::Past {
            of: Past::Step { id },
            role: StepRole::Objects,
            side,
        } => {
            let task = task.ok_or("object step result requires a resolving task")?;
            let Some(result) = txn.kept_result(task, *id)? else {
                return Ok(None);
            };
            match result.objects.as_slice() {
                [] => Ok(None),
                [member] => measured_member(txn, member, *side),
                _ => Err("expected one measured step object".into()),
            }
        }
        Ref::BoundVar { id } => {
            let ids = task
                .and_then(|task| task.objects(*id))
                .ok_or("missing measured binding")?;
            let id = match &ids[..] {
                [] => return Ok(None),
                [id] => id,
                _ => return Err("expected one measured object".into()),
            };
            txn.current(*id)
                .ok()
                .map(|_| txn.object_before(*id))
                .transpose()
        }
        _ => Err("unsupported measured object".into()),
    }
}

/// CR 608.2h: the facts of a step's one object. `Was` is the object the step
/// acted on, as it is now while it is still that object, else as it last
/// was; `Became` is what the step made of it. An unmarked read takes the
/// permanent of an arrival and otherwise the object before the step.
fn measured_member(
    txn: &RulesTxn,
    member: &ResultObject,
    side: Option<Side>,
) -> Result<Option<ObjectBefore>, String> {
    let arrival = member.destination == Some(Zone::Battlefield);
    let became = side.map_or(arrival, |side| side == Side::Became);
    if became && let Some(successor) = member.successor {
        if txn.current(successor).is_ok() {
            return txn.object_before(successor).map(Some);
        }
        if let Some(known) = crate::engine::last_known::departed(txn, successor) {
            return Ok(Some(known.clone()));
        }
        if arrival {
            return Err("missing last-known arrived permanent".into());
        }
        return Ok(member.public_card.as_deref().cloned());
    }
    if txn.current(member.prior).is_ok() {
        return txn.object_before(member.prior).map(Some);
    }
    // CR 608.2h: a later step or a cost moved what this step left in place.
    if member.destination.is_none()
        && let Some(known) = crate::engine::last_known::departed(txn, member.prior)
    {
        return Ok(Some(known.clone()));
    }
    // CR 608.2h: an object moved from a public zone to a hidden
    // one is read from its last-known information. Only a card
    // hidden in its origin and destination and never revealed has
    // no public information, so nothing is read (cf. CR 701.9c).
    // A public-origin member without it stays an error.
    let known = member
        .last_known
        .as_deref()
        .or(member.public_card.as_deref());
    match known {
        Some(known) => Ok(Some(known.clone())),
        None if member.destination.is_some_and(hidden_zone) => Ok(None),
        None => Err("missing last-known step object".into()),
    }
}

fn copied_original(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    of: &Ref,
) -> Result<Option<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let object = match of {
        // CR 113.7a, 608.2h: an activation that exiled its source still
        // copies the card as it last existed in its graveyard.
        Ref::Source => return Ok(Some(txn.source_facts(entry)?.object)),
        Ref::AttachedTo => txn.source_host(entry)?,
        // CR 400.7e, 608.2h: the card the event left in the graveyard, as it
        // last was there; a later object of the same card is another one.
        Ref::EventObject {
            role: role @ mtg_contracts::kir::EventObjectRole::ZoneChangeSuccessor,
        } => return (entry.kind.event_binding()?).captured_object_at_match(*role),
        Ref::EventObject { role } => {
            (entry.kind.event_binding()?).captured_object_at_match(*role)?
        }
        Ref::Target { slot, member } => frame.legal_object(entry, TargetUse::of(slot, member)),
        Ref::Past {
            role: StepRole::Objects,
            ..
        } => measured_object(txn, frame, task, of)?.map(|facts| facts.object),
        Ref::BoundVar { id } => match task.and_then(|task| task.objects(*id)) {
            Some(ids) if ids.len() <= 1 => ids.first().copied(),
            _ => return Err("expected one bound original".into()),
        },
        _ => return Err("unaudited copy original".into()),
    };
    Ok(object.and_then(|object| {
        let rules = &txn.state.rules;
        if txn.current(object).is_ok() || rules.history.departed_object(object).is_some() {
            return Some(object);
        }
        (rules.objects.get(&object.card))
            .filter(|card| card.zone != Zone::Stack)
            .map(|card| card.id)
    }))
}

fn evaluated_object(
    txn: &RulesTxn,
    task: &Task,
    object: &Ref,
) -> Result<Resolved<ObjectId>, String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    Ok(Resolved::Present(match object {
        Ref::Source => entry.source_id()?,
        // CR 113.7a: the incarnation that granted the ability.
        Ref::Grantor => {
            entry
                .kind
                .grantor()
                .ok_or("grantor outside a granted ability")?
                .facts
                .object
        }
        Ref::AttachedTo => match txn.source_host(entry)? {
            Some(host) => host,
            None => return Ok(Resolved::Absent(AbsentReason::Unattached)),
        },
        // CR 400.7f, 603.6e: the card the Aura became; a return onto the
        // battlefield reads only its controller's own graveyard, as
        // "from your graveyard" says.
        Ref::Past {
            of: Past::Next { of: Next::Source },
            ..
        } => match txn.source_successor(entry)? {
            Some(card)
                if entry.kind.activated().is_some()
                    || !onto_battlefield(txn, task)?
                    || txn.state.rules.cards[&card.card].owner == entry.controller =>
            {
                card
            }
            _ => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
        },
        Ref::Past {
            of: Past::Cost { term },
            role: StepRole::Objects,
            ..
        } => {
            txn.paid_cost_object(entry, *term)
                .ok_or("missing paid cost result")?
                .object
        }
        Ref::Target { slot, member } => {
            if !frame.legal(TargetUse::of(slot, member)) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            match entry.targets.object(TargetUse::of(slot, member)) {
                Some(id) => id,
                None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
            }
        }
        Ref::EventObject { role } => match entry.kind.event_binding()?.live_object(txn, *role)? {
            Some(object) => object,
            None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
        },
        Ref::BoundVar { id } => match task.objects(*id).as_deref() {
            Some(&[id]) => id,
            // CR 608.2d: a choice from an empty domain named nothing.
            Some([]) => {
                return Ok(Resolved::Absent(AbsentReason::NotChosen));
            }
            _ => return Err("expected one bound object".into()),
        },
        // CR 400.7j, 608.2c: the one object an earlier step acted on, where
        // that step put it.
        Ref::Past {
            of: Past::Step { id },
            role: StepRole::Objects,
            ..
        } => match txn.live_result(task, *id, None, &Pred::default())? {
            Resolved::Present(objects) => match objects[..] {
                [object] => object,
                [] => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
                _ => return Err("expected one step object".into()),
            },
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        _ => return Err("unsupported evaluated object".into()),
    }))
}

/// The task's node moves its object onto the battlefield.
fn onto_battlefield(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    Ok(matches!(
        txn.node_at(task)?.0.verb(),
        Some(Verb::Move {
            to: Destination::Battlefield { .. },
            ..
        })
    ))
}

fn evaluated_objects(
    txn: &RulesTxn,
    task: &Task,
    set: &SetExpr,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    Ok(Resolved::Present(match set {
        SetExpr::One { object } => match txn.evaluated_object(task, object)? {
            Resolved::Present(id) => vec![id],
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        SetExpr::Matching { .. }
        | SetExpr::Past {
            of: Past::Linked { .. },
            ..
        } => {
            return txn.evaluated_set(task, set);
        }
        SetExpr::DamageSources { .. } => txn.control_objects(task, set)?,
        SetExpr::Pool { .. }
        | SetExpr::Past {
            of: Past::Event { .. },
            ..
        } => txn.control_objects(task, set)?,
        // CR 608.2b: an unchosen or illegal member is simply not acted on.
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(txn.kernel_root()?, slots)?,
        // CR 400.7, 702.26b: those still on the battlefield, and creatures.
        SetExpr::TappedFor { .. } => {
            let mut members = txn.tapped_for()?;
            members.retain(|&id| txn.current(id).is_ok_and(Object::present_on_battlefield));
            let mut kinds = members
                .iter()
                .map(|&id| Ok(txn.characteristics(id)?.has_type(CardKind::Creature)))
                .collect::<Result<Vec<_>, String>>()?
                .into_iter();
            members.retain(|_| kinds.next() == Some(true));
            members
        }
        SetExpr::Past {
            of: Past::Step { id },
            reached,
            filter,
        } => return txn.live_result(task, *id, reached.as_ref(), filter),
        set if let Some(shown) = set.shown_cards() => txn.revealed_objects(task, shown)?,
        SetExpr::Past { .. } => return Err("a past no set reads".into()),
        SetExpr::Without { from, less } => {
            let mut rest = match txn.evaluated_objects(task, from)? {
                Resolved::Present(objects) => objects,
                absent => return Ok(absent),
            };
            for set in less {
                if let Resolved::Present(taken) = txn.evaluated_objects(task, set)? {
                    rest.retain(|object| !taken.contains(object));
                }
            }
            rest
        }
        // CR 608.2b-c, 700.1: each part read as the verb reads it alone; a
        // part with no member adds none. An object two parts name is acted
        // on once.
        SetExpr::Union { parts } => {
            let mut members = vec![];
            for part in parts {
                if let Resolved::Present(objects) = txn.evaluated_objects(task, part)? {
                    for object in objects {
                        if !members.contains(&object) {
                            members.push(object);
                        }
                    }
                }
            }
            members
        }
    }))
}

fn live_result(
    txn: &RulesTxn,
    task: &Task,
    id: u32,
    reached: Option<&ZoneExpr>,
    filter: &Pred,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    let Some(result) = txn.kept_result(task, id)? else {
        return Ok(Resolved::Absent(AbsentReason::NotPerformed));
    };
    let binder = Binder::resolving(txn, txn.kernel_root()?, Some(task))?;
    let Resolved::Present(is) = binder.bind(txn, filter)? else {
        return Ok(Resolved::Present(vec![]));
    };
    let reached = match reached
        .map(|zone| result_place(txn, task, zone))
        .transpose()?
    {
        None => None,
        Some(Resolved::Present(place)) => Some(place),
        Some(Resolved::Absent(reason)) => return Ok(Resolved::Absent(reason)),
    };
    // CR 603.7c: a trigger finds what it took only where it was put, in any
    // zone.
    if let Some(taken) = txn.taken_entry(txn.kernel_root()?, id)? {
        let mut live: Vec<_> = taken.live(txn).collect();
        live.retain(|id| {
            txn.current(*id)
                .is_ok_and(|object| reached.is_none_or(|place| place.is(object.zone)))
        });
        return is.among(txn, live).map(Resolved::Present);
    }
    let live = (result.objects.iter())
        // CR 111.1, 400.7: a step that moved nothing (a token's
        // creation) names the objects it acted on, live while each is
        // still that same object; a moved member is its successor in
        // the expected zone, a milled card in the zone its own move
        // reached (CR 701.17c).
        .flat_map(|member| {
            let still = member.destination.is_none();
            let moved = member
                .arrivals()
                .map(|part| (part.successor, Some(part.destination)));
            still
                .then_some((member.prior, None))
                .into_iter()
                .chain(moved)
        })
        .filter(|(id, moved)| {
            txn.current(*id).is_ok_and(|object| {
                moved.is_none_or(|at| object.zone == at)
                        && match reached {
                            None => {
                                moved.is_none()
                                    || in_public_zone(object)
                                    || object.present_on_battlefield()
                            }
                            Some(ResultPlace::One(Zone::Battlefield)) => {
                                object.present_on_battlefield()
                            }
                            Some(place) => place.is(object.zone),
                        }
                        // CR 111.7: a token that left ceases to exist.
                        && (moved.is_none()
                            || matches!(object.zone, Zone::Battlefield | Zone::Stack)
                            || !txn.state.rules.tokens.contains_key(&id.card))
            })
        })
        .map(|(id, _)| id);
    is.among(txn, live).map(Resolved::Present)
}

fn counted_objects(
    txn: &RulesTxn,
    task: &Task,
    set: &SetExpr,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    Ok(Resolved::Present(match set {
        SetExpr::Past {
            of: Past::Step { id },
            reached,
            filter,
        } => return txn.result_cards(task, *id, filter, reached.as_ref()),
        // CR 608.2h: how many were shown, not how many are still there.
        set if let Some(shown) = set.shown_cards() => {
            let shown = txn.shown_before(task, shown)?.into_iter();
            shown.map(|(id, _)| id).collect()
        }
        SetExpr::Union { parts } => {
            let mut objects = vec![];
            for part in parts {
                if let Resolved::Present(part) = counted_objects(txn, task, part)? {
                    objects.extend(part);
                }
            }
            objects
        }
        set => txn.control_objects(task, set)?,
    }))
}

/// CR 608.2h: retain the exact battlefield incarnations and their settled count.
pub(super) fn battlefield_result(
    txn: &RulesTxn,
    targets: &[ObjectId],
) -> Result<StepResult, String> {
    let objects = (targets.iter())
        .map(|&object| Ok((object, txn.current(object)?.controller)))
        .collect::<Result<Vec<_>, String>>()?;
    Ok(StepResult::acted_on(objects))
}

impl StepResult {
    /// A step that moved nothing: each object, with its controller then.
    pub(super) fn acted_on(objects: impl IntoIterator<Item = (ObjectId, PlayerId)>) -> Self {
        let objects: Vec<_> = (objects.into_iter())
            .map(|(prior, controller_before)| ResultObject {
                components: Vec::new(),
                prior,
                successor: None,
                controller_before,
                destination: None,
                public_card: None,
                last_known: None,
            })
            .collect();
        Self {
            amount: Some(Quantity::from(objects.len() as i64)),
            objects,
            ..Self::default()
        }
    }
}
