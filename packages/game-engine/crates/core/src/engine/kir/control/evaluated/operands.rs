//! Evaluated operand resolution for objects, sets, and step results.
//! - `amounts`: evaluated amounts, object stats, and past-step quantity reads.
//! - `continuous`: nested continuous effects, play permissions, and nested resolution effects.
//! - `players`: denoted, live, and measured players, plus entry-attack player reads.
//! - `step`: evaluated step performability, dispatch, life changes, and tapping.

use super::*;

mod amounts;
mod continuous;
mod players;
mod step;

pub(in crate::engine::kir) use players::denoted_players_in_frame;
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
    ) -> Result<(), String> {
        collect_reflexive_step(self, task, step)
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
    pub(in crate::engine::kir::control) fn evaluated_object(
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

    /// CR 608.2h: a comparison bound that names a number ("less than this
    /// spell's mana value") is read once, as the step is performed.
    #[inline]
    pub(in crate::engine) fn measured_filter(
        &self,
        task: &Task,
        filter: &Pred,
    ) -> Result<Resolved<Pred>, String> {
        measured_filter(self, task, filter)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_set(
        &self,
        task: &Task,
        zone: &ZoneExpr,
        filter: &Pred,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        evaluated_set(self, task, zone, filter)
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
/// on (`kir::performed_producer`). A declined
/// "may" leaves no result. One instruction is one occurrence, so the trigger
/// fires once, on the result's first event.
fn collect_reflexive_step(txn: &mut RulesTxn, task: &Task, id: u32) -> Result<(), String> {
    let Some(result) = txn.kept_result(task, id)? else {
        return Ok(());
    };
    if (result.amount.as_ref()).is_none_or(|amount| *amount <= Quantity::zero()) {
        return Ok(());
    }
    // CR 614.6: a keyword action is performed wherever a replacement sent
    // what it moved, so only a move to a zone where the trigger finds its
    // object reads its one movement.
    let Some(to) = txn.kept_verb(task, id)?.and_then(kir::performed_movement) else {
        let event = (result.events.first().cloned()).ok_or("performed step without an event")?;
        return txn.collect_reflexive_performed(event, None);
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
    txn.collect_reflexive_performed(event, Some(actual))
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

/// CR 400.7: whether an object may be found where the step put it. With no
/// zone named (a mill, CR 701.17c), it is found only in a public one, its
/// owner's graveyard or exile under a replacement (CR 614.1a), never face
/// down.
fn in_result_zone(reached: Option<&ZoneExpr>, object: &Object) -> bool {
    match reached {
        None => {
            matches!(object.zone, Zone::Graveyard { .. })
                || (object.zone == Zone::Exile && object.exiled_face_down.is_none())
        }
        Some(fixed) => result_zone(fixed).is_ok_and(|expected| object.zone == expected),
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

pub(super) fn measured_object(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    object: &Ref,
) -> Result<Option<ObjectBefore>, String> {
    let entry = txn.entry(frame.stack_id)?;
    match object {
        Ref::Source => txn.source_facts(entry).map(Some),
        Ref::AttachedTo => txn
            .source_host(entry)?
            .map(|host| txn.object_before(host))
            .transpose(),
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
            of: Past::Cost,
            role: StepRole::Objects,
            ..
        } => txn
            .paid_cost_object(entry)
            .cloned()
            .map(Some)
            .ok_or_else(|| "missing paid cost result".into()),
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
            of: Past::Kept { id },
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
            let Some(Binding::Objects(ids)) = task.and_then(|task| task.bindings.get(id)) else {
                return Err("missing measured binding".into());
            };
            let [id] = ids.as_slice() else {
                return Err("expected one measured object".into());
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
        Ref::EventObject { role } => {
            (entry.kind.event_binding()?).captured_object_at_match(*role)?
        }
        Ref::Target { slot } => (frame.legal_targets.get(*slot as usize) == Some(&true))
            .then(|| txn.bound_object_target(entry, *slot as usize).copied())
            .flatten(),
        Ref::Past {
            role: StepRole::Objects,
            ..
        } => measured_object(txn, frame, task, of)?.map(|facts| facts.object),
        Ref::BoundVar { id } => match task.and_then(|task| task.bindings.get(id)) {
            Some(Binding::Objects(ids)) if ids.len() <= 1 => ids.first().copied(),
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
        Ref::SourceSuccessor => match txn.source_successor(entry)? {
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
            of: Past::Cost,
            role: StepRole::Objects,
            ..
        } => {
            txn.paid_cost_object(entry)
                .ok_or("missing paid cost result")?
                .object
        }
        Ref::Target { slot } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            match txn.bound_object_target(entry, *slot as usize) {
                Some(id) => *id,
                None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
            }
        }
        Ref::EventObject { role } => match entry.kind.event_binding()?.live_object(txn, *role)? {
            Some(object) => object,
            None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
        },
        Ref::BoundVar { id } => match task.bindings.get(id) {
            Some(Binding::Objects(ids)) if ids.len() == 1 => ids[0],
            // CR 608.2d: a choice from an empty domain named nothing.
            Some(Binding::Objects(ids)) if ids.is_empty() => {
                return Ok(Resolved::Absent(AbsentReason::NotChosen));
            }
            _ => return Err("expected one bound object".into()),
        },
        // CR 400.7j, 608.2c: the one object an earlier step acted on, where
        // that step put it.
        Ref::Past {
            of: Past::Kept { id },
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
        SetExpr::Matching { zone, filter } => return txn.evaluated_set(task, zone, filter),
        SetExpr::DamageSources { .. } => txn.control_objects(task, set)?,
        SetExpr::Pool { .. } => txn.control_objects(task, set)?,
        // CR 607.2a, 113.7a: the invocation's source, even one gone since
        // it was activated, names the incarnation whose cards it reads.
        SetExpr::LinkedExile { filter } => super::movement::linked_matching(txn, task, filter)?,
        // CR 608.2b: an unchosen or illegal member is simply not acted on.
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(txn.kernel_root()?, slots)?,
        SetExpr::EventMembers { role } => {
            let entry = txn.entry(txn.kernel_root()?.stack_id)?;
            let StackKind::Triggered { witness, .. } = &entry.kind else {
                return Err("event members outside a triggered ability".into());
            };
            witness.live_event_members(txn, *role)?
        }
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
            of: Past::Kept { id },
            reached,
            filter,
        } => return txn.live_result(task, *id, reached.as_ref(), filter),
        SetExpr::Past { of: Past::Cost, .. } => {
            return Err("the paid objects have no evaluated set".into());
        }
        SetExpr::Revealed {
            var,
            filter,
            except,
        } => txn.revealed_objects(task, *var, filter, *except)?,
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
    let Resolved::Present(filter) = txn.measured_filter(task, filter)? else {
        return Ok(Resolved::Present(vec![]));
    };
    let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    let matches = |object: &Object| {
        filter.is_empty()
            || crate::query::matches_pred(&txn.object_facts(object), you, &filter).is_yes()
    };
    // CR 603.7c: a trigger finds what it took only where it was put, in any
    // zone.
    if let Some(taken) = txn.taken_entry(txn.kernel_root()?, id)? {
        let mut live: Vec<_> = taken.live(txn).collect();
        live.retain(|id| {
            txn.current(*id).is_ok_and(|object| {
                reached.is_none_or(|zone| in_result_zone(Some(zone), object)) && matches(object)
            })
        });
        return Ok(Resolved::Present(live));
    }
    Ok(Resolved::Present(
        result
            .objects
            .iter()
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
                                    || in_result_zone(None, object)
                                    || object.present_on_battlefield()
                            }
                            Some(ZoneExpr::Battlefield) => object.present_on_battlefield(),
                            reached => in_result_zone(reached, object),
                        }
                        // CR 111.7: a token that left ceases to exist.
                        && (moved.is_none()
                            || matches!(object.zone, Zone::Battlefield | Zone::Stack)
                            || !txn.state.rules.tokens.contains_key(&id.card))
                        && matches(object)
                })
            })
            .map(|(id, _)| id)
            .collect(),
    ))
}

fn counted_objects(
    txn: &RulesTxn,
    task: &Task,
    set: &SetExpr,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    Ok(Resolved::Present(match set {
        SetExpr::Past {
            of: Past::Kept { id },
            reached,
            filter,
        } => return txn.result_cards(task, *id, filter, reached.as_ref()),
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

/// CR 608.2h: the filter with each computed comparison read now: X, or
/// an object's current value in its expected public zone, else as it last
/// existed there. An illegal target supplies nothing (CR 608.2b). CR 107.1b:
/// "If a calculation or comparison needs to use a negative value, it does
/// so", so the read stays signed.
fn measured_filter(txn: &RulesTxn, task: &Task, filter: &Pred) -> Result<Resolved<Pred>, String> {
    filter.measured(&mut |value| txn.evaluated_amount(task, value).map(Some))
}

fn evaluated_set(
    txn: &RulesTxn,
    task: &Task,
    zone: &ZoneExpr,
    filter: &Pred,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    let mut hosts = Vec::new();
    let mut rest = Vec::new();
    let mut filter = match txn.measured_filter(task, &super::bound_values(task, filter)?)? {
        Resolved::Present(filter) => filter,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    let excluded = super::pool_exclusions(txn, task, &mut filter)?;
    for atom in &filter.0 {
        match atom {
            // CR 301.5, 303.4, 608.2c: "attached to it" reads the one
            // object the pronoun names; a missing host names nothing.
            Atom::AttachedTo { host } if *zone == ZoneExpr::Battlefield => {
                match txn.evaluated_object(task, host)? {
                    Resolved::Present(id) => hosts.push(id),
                    Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                }
            }
            atom => rest.push(atom.clone()),
        }
    }
    // CR 400.3, 404.2, 408.3: the cards in each denoted player's hand,
    // graveyard or part of the command zone, read in object order with the filter's characteristics.
    if let ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of } | ZoneExpr::Command { of } = zone {
        if rest
            .iter()
            .any(|atom| crate::engine::kir::named_controller(atom).is_some())
        {
            return Err("an owned-zone set has no controller filter".into());
        }
        let owners = if of.is_group() {
            txn.evaluated_players(task, of)?
        } else {
            match txn.measured_player(task, of)? {
                Resolved::Present(owner) => Resolved::Present(vec![owner]),
                Resolved::Absent(reason) => Resolved::Absent(reason),
            }
        };
        let owners = match owners {
            Resolved::Present(owners) => owners,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        };
        let within = |at: Zone| match (zone, at) {
            (ZoneExpr::Hand { .. }, Zone::Hand { owner })
            | (ZoneExpr::Graveyard { .. }, Zone::Graveyard { owner })
            | (ZoneExpr::Command { .. }, Zone::Command { owner }) => owners.contains(&owner),
            _ => false,
        };
        let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
        let rest = Pred(rest);
        return Ok(Resolved::Present(
            txn.state
                .rules
                .objects
                .values()
                .filter(|object| {
                    within(object.zone)
                        && !excluded.contains(&object.id)
                        && crate::query::matches_pred(&txn.object_facts(object), you, &rest)
                            .is_yes()
                })
                .map(|object| object.id)
                .collect(),
        ));
    }
    let mut objects = match crate::engine::kir::resolved_kernel_set(
        txn,
        txn.kernel_root()?,
        Some(task),
        zone,
        &Pred(rest),
    )? {
        Resolved::Present(objects) => objects,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    objects.retain(|id| {
        !excluded.contains(id)
            && hosts.iter().all(|host| {
                txn.current(*id)
                    .is_ok_and(|object| object.is_attached_to(*host))
            })
    });
    Ok(Resolved::Present(objects))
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
