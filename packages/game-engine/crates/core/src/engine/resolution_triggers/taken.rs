//! CR 603.7c, 603.12: what a delayed or reflexive trigger takes from its
//! creator as it is created ([`kir::Take`]), and the restore proof that it
//! took exactly that.
use super::*;
use crate::engine::kir::{NamedStep, Taken};
use mtg_contracts::kir::{ChoiceDomain, Home, Next, Past, ZoneExpr};

/// What the creator's named step did, by what the checker lets a trigger
/// take of it (`Walk::provable`).
enum Producer {
    /// CR 111.1: the creation at this address. A loop's passes each made
    /// some tokens.
    Created(Vec<u32>),
    /// CR 400.7j: an exile of permanents. `asked`: later text says "if you
    /// do" of it, so with nothing exiled there is no trigger (CR 603.7a).
    Exiled { source_block: u32, asked: bool },
    /// CR 400.7: a move onto the battlefield.
    Entered,
    /// CR 608.2h: any other step, with everything its entry says. Only that
    /// entry, or replay once it is gone, tells what it was.
    Recorded(kir::EvaluatedVerb),
}

impl Producer {
    /// The step `id` of `program` that its instruction at `cursor` takes.
    fn find(program: &SpellProgram, cursor: u32, id: u32) -> Result<(u32, Self), String> {
        let step = NamedStep::find(program, cursor, id)
            .filter(|step| step.cursor < cursor)
            .ok_or("missing taken step")?;
        let producer = if let Some((path, _)) = step.node.controller_creation() {
            Self::Created([step.path.as_slice(), path].concat())
        } else {
            match step.supply(program).map(|supply| supply.home) {
                Some(Home::Reached(ZoneExpr::Battlefield)) => Self::Entered,
                Some(Home::Reached(ZoneExpr::Exile)) => Self::Exiled {
                    source_block: program.instructions[step.cursor as usize].source_block(),
                    asked: asks(step.node),
                },
                _ => {
                    let verb = kir::step_of(step.node).and_then(|step| step.verb.row().kind);
                    Self::Recorded(verb.ok_or("taken step without a record")?)
                }
            }
        };
        Ok((step.cursor, producer))
    }

    /// Whether a step that did nothing leaves nothing to wait about.
    fn needs_some(&self) -> bool {
        matches!(self, Self::Entered | Self::Exiled { asked: true, .. })
    }

    fn verb(&self) -> Option<kir::EvaluatedVerb> {
        match self {
            Self::Recorded(verb) => Some(*verb),
            _ => None,
        }
    }

    fn reached(&self) -> Option<Zone> {
        match self {
            Self::Created(..) | Self::Recorded(_) => None,
            Self::Exiled { .. } => Some(Zone::Exile),
            Self::Entered => Some(Zone::Battlefield),
        }
    }
}

/// Whether a later "if you do" can ask about `step`: an action that may be
/// declined or not start, or a pick that may take nothing.
fn asks(step: &Node) -> bool {
    match step.unnamed() {
        Node::Optional { .. } | Node::Attempt { .. } => true,
        Node::Choose {
            domain: ChoiceDomain::Objects { minimum, .. },
            ..
        } => minimum.as_fixed() == Some(&Quantity::zero()),
        Node::If {
            then,
            otherwise: None,
            ..
        } => asks(then),
        _ => false,
    }
}

/// The enclosing trigger's objects in `role`, with the controller they had
/// and what is last known of one that has already left (CR 608.2h).
fn event_entry(
    txn: &RulesTxn,
    id: u32,
    binding: &triggers::EventBinding,
    role: EventObjectRole,
) -> Option<Taken> {
    let controller = binding.controller_at_match(role)?;
    let objects = binding.captured_objects_at_match(role);
    let objects = objects.into_iter().map(|object| (object, controller));
    let taken = Taken::objects(id, objects).remember(|object| {
        let gone = txn.current(object).is_err();
        gone.then(|| binding.last_facts(role, object)).flatten()
    });
    Some(taken).filter(|taken| taken.members().next().is_some())
}

/// The legal target `at` this use: a permanent, or the controller of a spell or
/// ability (CR 608.2h).
fn target_entry(
    txn: &RulesTxn,
    frame: &Resolving,
    id: u32,
    at: TargetUse,
) -> Result<Option<Taken>, String> {
    if let Some(object) = frame.legal_object(txn.entry(frame.stack_id)?, at)
        && txn.is_battlefield_object(object)
    {
        let controller = txn.current(object)?.controller;
        return Ok(Some(Taken::objects(id, [(object, controller)])));
    }
    // Accepted gap: a spell whose control changes after registration keeps
    // the controller taken here.
    Ok(stack_target(frame, id, at))
}

fn stack_target(frame: &Resolving, id: u32, at: TargetUse) -> Option<Taken> {
    (frame.facts(at).filter(|_| frame.legal(at))).map(|facts| Taken::stacked(id, facts))
}

/// What the step `of` left for a trigger created now, `None` when there is
/// nothing the trigger could be about.
fn step_entry(
    txn: &RulesTxn,
    frame: &Resolving,
    id: u32,
    of: u32,
) -> Result<Option<Taken>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let (cursor, producer) = Producer::find(txn.program_for(entry)?, frame.cursor, of)?;
    let some = |taken: &Taken| taken.members().next().is_some();
    if matches!(&producer, Producer::Created(path) if !path.is_empty()) {
        // CR 111.1, 603.7c: every pass's creation, even tokens already gone.
        let outcome = (frame.outcomes.get(cursor as usize)).ok_or("missing taken outcome")?;
        let outcomes = match outcome {
            InstructionOutcome::Kernel { outcomes } => outcomes.as_slice(),
            _ => std::slice::from_ref(outcome),
        };
        let created = outcomes.iter().filter_map(|outcome| match outcome {
            InstructionOutcome::Effect { actual } => created_by(actual.as_ref()?),
            _ => None,
        });
        let created = created.flat_map(|creation| {
            let objects = creation.objects.iter();
            objects.map(|&object| (object, creation.controller))
        });
        return Ok(Some(Taken::objects(id, created)).filter(some));
    }
    let taken = Taken::step(id, of, producer.reached(), frame);
    Ok(taken.filter(|taken| !producer.needs_some() || some(taken)))
}

/// Everything a trigger created by `frame` now takes, and whether anything a
/// delayed one would be about exists (CR 603.7a).
pub(super) fn take_entries(
    txn: &RulesTxn,
    frame: &Resolving,
    take: &[Take],
    task: Option<&crate::engine::kir::Task>,
) -> Result<(Vec<Taken>, bool), String> {
    let mut entries = Vec::with_capacity(take.len());
    let mut found = take.is_empty();
    for Take { id, from, is } in take {
        let id = *id;
        let taken = match *from {
            Past::Target { slot, member } => {
                target_entry(txn, frame, id, TargetUse { slot, member })?
            }
            Past::Event { role } => {
                let binding = txn.entry(frame.stack_id)?.kind.event_binding()?;
                Some(event_entry(txn, id, binding, role).ok_or("missing taken event object")?)
            }
            Past::Step { id: of } => {
                let mut left = step_entry(txn, frame, id, of)?;
                if let Some(left) = left.as_mut().filter(|_| !is.is_empty()) {
                    let task = task.ok_or("a delayed trigger about some of a step")?;
                    left.keep_only(&txn.done_objects(task, of, is)?);
                }
                left
            }
            Past::Next { of: Next::Source } => {
                let entry = txn.entry(frame.stack_id)?;
                let owner = |id: ObjectId| txn.state.rules.cards[&id.card].owner;
                (txn.source_successor(entry)?).map(|card| Taken::objects(id, [(card, owner(card))]))
            }
            Past::Cost { term } => {
                let entry = txn.entry(frame.stack_id)?;
                let owner = |id: ObjectId| txn.state.rules.cards[&id.card].owner;
                let paid = txn.paid_cost_objects(entry, term)?;
                let cards = paid.filter_map(|paid| txn.became(paid.object));
                Some(Taken::objects(id, cards.map(|card| (card, owner(card)))))
                    .filter(|taken| taken.members().next().is_some())
            }
            _ => return Err("a trigger takes none of these".into()),
        };
        found |= taken.is_some();
        entries.push(taken.unwrap_or_else(|| Taken::objects(id, [])));
    }
    Ok((entries, found))
}

/// CR 603.12: everything the reflexive trigger that ends the instruction
/// `frame` performs takes; an entry with nothing to name stays empty.
pub(super) fn take_reflexive(
    txn: &RulesTxn,
    frame: &Resolving,
    task: &crate::engine::kir::Task,
) -> Result<Vec<Taken>, String> {
    let program = txn.program_for(txn.entry(frame.stack_id)?)?;
    let Instruction::Kernel { node, .. } = (program.instructions.get(frame.cursor as usize))
        .ok_or("invalid reflexive trigger creator cursor")?;
    let trigger = (node.resolution_followup()).ok_or("missing reflexive trigger")?;
    Ok(take_entries(txn, frame, trigger.takes(), Some(task))?.0)
}

/// Whether an entry of `row` may name nothing: a delayed trigger about one
/// thing alone was not created without it (CR 603.7a).
fn may_be_empty(row: &ResolutionTrigger, trigger: &Node) -> bool {
    row.taken.len() > 1 || matches!(trigger, Node::Reflexive { .. })
}

/// CR 603.12: the movement of the step `of`, when "When you do" is about it.
fn recorded_movement<'a>(
    row: &'a ResolutionTrigger,
    trigger: &Node,
    of: u32,
) -> Option<&'a MoveOutcome> {
    let Node::Reflexive {
        when: kir::ReflexiveWhen { of: performed, .. },
        ..
    } = trigger
    else {
        return None;
    };
    match &row.firing.as_ref()?.witness {
        TriggerEventWitness::ResolutionPerformed { movement, .. } => movement
            .as_ref()
            .filter(|_| performed.kept_id() == Some(of)),
        _ => None,
    }
}

/// CR 400.7j, 603.7c: authenticate membership by the producer's committed
/// departures, including an empty result, without depending on trace output.
fn recorded_exile(
    txn: &RulesTxn,
    creator: StackId,
    producer: u32,
    row: &ResolutionTrigger,
    block: u32,
) -> Result<Vec<ObjectId>, String> {
    let source = row.card_source()?;
    let mut found = Vec::new();
    for record in txn.state.rules.history.records.iter().rev() {
        if record.turn < row.turn {
            break;
        }
        let HistoryFact::Moved {
            exiling_instruction: Some(receipt),
            ..
        } = &record.fact
        else {
            continue;
        };
        if receipt.stack_id != creator || receipt.cursor != producer {
            continue;
        }
        if receipt.source != source
            || receipt.source_block != block
            || record.turn != row.turn
            || !matches!(&record.id, HistoryId::Actual(id) if id.occurrence.batch < row.first_batch)
        {
            return Err("invalid committed exile origin".into());
        }
        found.extend_from_slice(&receipt.successors);
    }
    Ok(found)
}

/// CR 400.7: the ledger holds the entry of every member onto the battlefield.
fn recorded_entries(txn: &RulesTxn, row: &ResolutionTrigger, taken: &Taken) -> bool {
    let records = &txn.state.rules.history.records;
    taken.members().all(|member| {
        records.iter().rev().any(|record| {
            record.turn == row.turn
                && matches!(&record.fact, HistoryFact::Moved { to: Some(Zone::Battlefield), appearance, .. }
                    if appearance.object == Some(member))
        })
    })
}

/// Whether `taken` is what the creator's step `of` did, as far as the ledger
/// and the tokens' identities still tell.
fn step_holds(
    txn: &RulesTxn,
    creator: StackId,
    row: &ResolutionTrigger,
    trigger: &Node,
    taken: &Taken,
    of: u32,
) -> Result<bool, String> {
    let program = creator_program(txn, row)?;
    let (cursor, producer) = Producer::find(program, row.cursor, of)?;
    let empty = taken.members().next().is_none();
    if empty && may_be_empty(row, trigger) {
        return Ok(true);
    }
    if taken.reached() != producer.reached() {
        return Ok(false);
    }
    if let Some(movement) = recorded_movement(row, trigger, of) {
        return Ok(taken.members().eq(movement.landed()));
    }
    if empty && producer.needs_some() {
        return Ok(false);
    }
    // A retired row can outlive the ledger's two turns; the accepted-input
    // replay still proves its original committed movement.
    let recorded = row.turn >= txn.state.rules.turn.number.saturating_sub(1);
    Ok(match producer {
        Producer::Created(path) => {
            let created: Vec<_> = taken.members().collect();
            // CR 603.7e: tokens carry the key of their creator's source.
            let origin = TokenOrigin {
                stack_id: creator,
                key: crate::engine::emblems::ProgramKey::Face(row.source_key()?),
                instruction: cursor,
                path,
            };
            created_members_match(txn, &origin, &created)
        }
        Producer::Exiled { source_block, .. } => {
            // The ledger tells of the permanents; replay proves the cards that
            // came from a hand, a library or a graveyard.
            let exiled: Vec<_> = taken.members().collect();
            !recorded
                || (recorded_exile(txn, creator, cursor, row, source_block)?.iter())
                    .all(|permanent| exiled.contains(permanent))
        }
        Producer::Entered => !recorded || recorded_entries(txn, row, taken),
        Producer::Recorded(_) => true,
    })
}

/// CR 603.7c: a row holds exactly the entries its trigger takes, each still
/// what its creator left.
pub(super) fn validate_taken(
    txn: &RulesTxn,
    creator: StackId,
    row: &ResolutionTrigger,
    trigger: &Node,
) -> Result<(), String> {
    let take = trigger.takes();
    if !(row.taken.iter().map(Taken::id)).eq(take.iter().map(|take| take.id)) {
        return Err("created trigger took other entries".into());
    }
    let entry = txn.entry(creator).ok();
    for (taken, take) in row.taken.iter().zip(take) {
        let verb = match take.from {
            Past::Step { id: of } => Producer::find(creator_program(txn, row)?, row.cursor, of)?
                .1
                .verb(),
            _ => None,
        };
        // CR 603.12: a reflexive trigger's event may come before other steps
        // it reads.
        let before = match trigger {
            Node::Reflexive { .. } => txn.state.rules.next_batch_id,
            _ => row.first_batch,
        };
        taken.validate(txn, before, verb)?;
        let holds = match take.from {
            // CR 400.7a, 702.88a: the resolved spell's next object.
            Past::Next {
                of: Next::Resolving,
            } => {
                let reached = match row.creator_program {
                    CreatorProgram::SpellStatic => Zone::Exile,
                    CreatorProgram::PermanentCompletion => Zone::Battlefield,
                    _ => return Err("a spell's object outside its departure".into()),
                };
                let source = row.card_source()?;
                let mut members = taken.members();
                taken.reached() == Some(reached)
                    && members.next().is_some_and(|next| {
                        next.card == source.card
                            && source.incarnation.checked_add(1) == Some(next.incarnation)
                            // CR 712.6a: only a permanent shows its back.
                            && (next.face.is_front() || reached == Zone::Battlefield)
                    })
                    && members.next().is_none()
            }
            // CR 400.7f: the Aura's next object, while it was still there.
            Past::Next { of: Next::Source } => {
                let source = row.card_source()?;
                taken.reached().is_none()
                    && (taken.members().next().is_some() || may_be_empty(row, trigger))
                    && taken.members().all(|next| {
                        next.card == source.card
                            && source.incarnation.checked_add(1) == Some(next.incarnation)
                    })
            }
            // CR 603.7c: the bound target while the creator is on the stack.
            Past::Target { slot, member } => {
                let mut members = taken.members();
                let object = members.next();
                taken.reached().is_none()
                    && members.next().is_none()
                    && (taken.players().len() == usize::from(object.is_none())
                        || object.is_none() && may_be_empty(row, trigger))
                    && object.is_none_or(|object| {
                        entry.is_none_or(|entry| {
                            entry.targets.object(TargetUse { slot, member }) == Some(object)
                        })
                    })
            }
            // The creator's binding is available on the stack or while
            // detached. After its release, accepted-input replay proves the
            // registration.
            Past::Event { role } => {
                let emblem = match &row.origin {
                    Origin::Emblem(invocation) => Some(&**invocation),
                    Origin::Card(_) => None,
                };
                let invocations = (entry.map(|entry| &entry.kind).into_iter()).chain(emblem);
                let mut held = taken.reached().is_none() && taken.members().next().is_some();
                for invocation in invocations {
                    let source = event_entry(txn, take.id, invocation.event_binding()?, role);
                    held &= source.is_some_and(|source| taken.was(source));
                }
                held
            }
            Past::Step { id: of } => step_holds(txn, creator, row, trigger, taken, of)?,
            Past::Cost { term } => {
                let paid = |next: ObjectId| match entry {
                    None => Ok(true),
                    Some(entry) => txn.paid_cost_objects(entry, term).map(|mut paid| {
                        paid.any(|paid| {
                            paid.object.card == next.card
                                && paid.object.incarnation.checked_add(1) == Some(next.incarnation)
                        })
                    }),
                };
                let some = taken.members().next().is_some() || may_be_empty(row, trigger);
                let mut paid = taken.members().map(paid);
                taken.reached().is_none()
                    && some
                    && paid.try_fold(true, |all, paid| paid.map(|paid| all && paid))?
            }
            Past::Shown { .. } | Past::Linked { .. } => false,
        };
        if !holds {
            return Err("delayed trigger taken entry invariant".into());
        }
    }
    Ok(())
}

impl RulesTxn {
    /// CR 603.7c, 608.2h: what the triggers `frame`'s resolution created took
    /// equals what the frame still holds.
    #[inline]
    pub(in crate::engine) fn validate_taken_from(&self, frame: &Resolving) -> Result<(), String> {
        validate_taken_from(self, frame)
    }
}

fn validate_taken_from(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let Some(rows) = txn.state.rules.resolution_triggers.get(&frame.stack_id) else {
        return Ok(());
    };
    for row in rows {
        let trigger = txn.resolution_trigger_node(row)?;
        for (taken, take) in row.taken.iter().zip(trigger.takes()) {
            let holds = match take.from {
                Past::Target { slot, member } if !taken.players().is_empty() => {
                    stack_target(frame, take.id, TargetUse { slot, member }).as_ref() == Some(taken)
                }
                Past::Step { id: of } => {
                    let program = creator_program(txn, row)?;
                    match Producer::find(program, row.cursor, of)?.1 {
                        Producer::Created(path) if !path.is_empty() => true,
                        _ if taken.members().next().is_none() && may_be_empty(row, trigger) => true,
                        producer => {
                            let left = Taken::step(take.id, of, producer.reached(), frame);
                            match take.is.is_empty() {
                                true => left.as_ref() == Some(taken),
                                false => left.is_some_and(|left| taken.some_of(&left)),
                            }
                        }
                    }
                }
                _ => true,
            };
            if !holds {
                return Err("delayed trigger took another entry".into());
            }
        }
    }
    Ok(())
}

/// CR 603.7c: the verb of the creator's step that the entry `id` of the
/// created trigger `key` is of.
pub(super) fn taken_verb(
    txn: &RulesTxn,
    key: ResolutionTriggerKey,
    id: u32,
) -> Result<Option<&kir::Verb>, String> {
    let row = (txn.resolution_trigger_row(key)).ok_or("missing resolution trigger")?;
    let trigger = txn.resolution_trigger_node(row)?;
    let of = (trigger.takes().iter())
        .find(|take| take.id == id)
        .and_then(|take| take.from.kept_id());
    let Some(of) = of else {
        return Ok(None);
    };
    let step = NamedStep::find(creator_program(txn, row)?, row.cursor, of);
    Ok((step.ok_or("missing taken step")?.producer()).map(|(verb, _)| verb))
}
