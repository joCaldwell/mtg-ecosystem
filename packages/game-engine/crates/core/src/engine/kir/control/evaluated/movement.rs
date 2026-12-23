//! CR 400.3, 400.7, 608.2b-c, 608.2h, 903.9b: an evaluated zone change.
//! The members are read once as the step is performed; each goes to its
//! owner's zone, or enters under the mover's control (CR 110.2a). Entry
//! questions precede the move proposal. The batch settles the proposed
//! destinations together, including a commander's owner choice.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! - `library`: library ordering questions, placement proposals, and library-order validation.
//! - `origins`: move origin classification, presence checks, stack/linked/manifest sources, and surviving members.
//! - `validate`: entry-question sequencing, move performability, and suspended-move validation.

use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::kir::{
    self, AbsentReason, Destination, EntryFace, PlayerExpr, Ref, Resolved, SetExpr, Verb, ZoneExpr,
};

use super::super::{Stage, Task, bound_values};
use super::{StepProgress, StepResult, departed_facts};
use crate::engine::{
    ActualJournal, AttachmentHost, BatchCause, CommittedBatch, EventGroup, FaceDownExile,
    InstructionOutcome, ObjectId, PlayerId, ProposedEvent, Quantity, RulesTxn, Zone, face_down,
};

mod library;
mod origins;
mod validate;

pub(super) use origins::linked_matching;

use library::{library_depth, library_placements, next_library_order, order_library_entrants};
use origins::{
    MoveOrigin, entering_face, exiled_present, exiled_source_move, manifest_member,
    manifest_member_present, move_controller, owner_return, picked_in_order, reads_filter,
    stack_spell_target, surviving_move_members,
};
use validate::entry_question;

impl RulesTxn {
    /// CR 400.7, 608.2b-c, 608.2h: the live incarnations `what` names as
    /// the step is performed, in object order. An illegal or unchosen
    /// target names nothing; a graveyard set never includes a token
    /// (CR 111.7).
    #[inline]
    pub(in crate::engine::kir::control) fn move_members(
        &self,
        task: &Task,
        what: &SetExpr,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        move_members(self, task, what)
    }

    #[inline]
    pub(super) fn begin_move(
        &mut self,
        task: Task,
        what: &SetExpr,
        to: &Destination,
        block: u32,
    ) -> Result<(), String> {
        begin_move(self, task, what, to, block)
    }

    /// Accept the answer to the open question, then ask the next one or
    /// perform the move.
    #[inline]
    pub(in crate::engine::kir::control) fn step_moves(&mut self, task: Task) -> Result<(), String> {
        step_moves(self, task)
    }

    /// CR 101.4, 400.3, 608.2c: the members still present move together
    /// to their destinations, as chosen, in one event.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn commit_moves(
        &mut self,
        task: &Task,
        objects: &[ObjectId],
        hosts: &[(ObjectId, AttachmentHost)],
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        orders: &[(PlayerId, Vec<ObjectId>)],
        block: u32,
    ) -> Result<(), String> {
        commit_moves(self, task, objects, hosts, paid, revealed, orders, block)
    }
}

fn move_members(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    // CR 608.2b-c, 700.1: each part as a move reads it alone,
    // an object two parts name moved once.
    if let SetExpr::Union { parts } = what {
        let mut members = vec![];
        for part in parts {
            if let Resolved::Present(objects) = txn.move_members(task, part)? {
                for object in objects {
                    if !members.contains(&object) {
                        members.push(object);
                    }
                }
            }
        }
        return Ok(Resolved::Present(members));
    }
    if matches!(what, SetExpr::Past { .. }) {
        return txn.evaluated_objects(task, what);
    }
    // CR 607.2a: the linked cards, read by the source incarnation.
    if matches!(what, SetExpr::Revealed { .. } | SetExpr::LinkedExile { .. }) {
        return txn.evaluated_objects(task, what);
    }
    if let Some(member) = manifest_member(txn, task, what)? {
        return Ok(if manifest_member_present(txn, member) {
            Resolved::Present(vec![member])
        } else {
            Resolved::Absent(AbsentReason::NoEventMember)
        });
    }
    // CR 400.7, 603.7c: the checked singleton move reads the member of
    // the delayed capture, in its expected zone, rather than a permanent.
    if let SetExpr::One {
        object: object @ Ref::BoundVar { .. },
    } = what
    {
        return Ok(match txn.evaluated_object(task, object)? {
            Resolved::Present(id) if txn.taken_members()?.contains(&id) => {
                Resolved::Present(vec![id])
            }
            _ => Resolved::Absent(AbsentReason::NoEventMember),
        });
    }
    if let SetExpr::One {
        object:
            Ref::EventObject {
                role: role @ kir::EventObjectRole::ZoneChangeSuccessor,
            },
    } = what
    {
        // CR 731.3c: a merged permanent's cards all move.
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        let mut found = entry.kind.event_binding()?.live_objects(txn, *role);
        found.retain(|id| txn.move_event_successor_present(*id));
        return Ok(if found.is_empty() {
            Resolved::Absent(AbsentReason::NoEventMember)
        } else {
            Resolved::Present(found)
        });
    }
    if exiled_source_move(txn, task, what)? {
        return Ok(match txn.evaluated_object(task, &Ref::Source)? {
            Resolved::Present(id) if exiled_present(txn, id) => Resolved::Present(vec![id]),
            _ => Resolved::Absent(AbsentReason::NoEventMember),
        });
    }
    if let Some(spell) = stack_spell_target(txn, txn.kernel_root()?, what)? {
        return Ok(Resolved::Present(vec![spell.source_id()?]));
    }
    let origin = txn.move_origin(task, what)?;
    let frame = txn.kernel_root()?;
    let objects = match what {
        // CR 608.2c-d: the objects an enclosing choice named; one that
        // changed zones since is a new object and is not moved (CR 400.7).
        SetExpr::Targets { .. }
        | SetExpr::Pool {
            pool: Ref::BoundVar { .. },
        } => match txn.evaluated_objects(task, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        SetExpr::One { object } => match txn.evaluated_object(task, object)? {
            Resolved::Present(id) => vec![id],
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        SetExpr::Matching {
            zone: zone @ (ZoneExpr::Battlefield | ZoneExpr::Hand { .. }),
            filter,
        } => match txn.evaluated_set(task, zone, filter)? {
            Resolved::Present(ids) => ids,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        SetExpr::Matching {
            zone: zone @ ZoneExpr::Graveyards,
            filter,
        } => txn.kernel_set(frame, zone, &bound_values(task, filter)?)?.0,
        // CR 406.2, 608.2h: one named player's graveyard, read as the
        // step does (a target's owner or controller from its facts).
        SetExpr::Matching {
            zone: ZoneExpr::Graveyard { of: player },
            filter,
        } => {
            let owner = match txn.measured_player(task, player)? {
                Resolved::Present(player) => player,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            if !txn.is_live(owner) {
                return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
            }
            txn.kernel_set(frame, &ZoneExpr::Graveyards, &bound_values(task, filter)?)?
                .0
                .into_iter()
                .filter(|id| {
                    txn.current(*id)
                        .is_ok_and(|o| o.zone == Zone::Graveyard { owner })
                })
                .collect()
        }
        _ => return Err("move set has no audited evaluation".into()),
    };
    Ok(Resolved::Present(
        objects
            .into_iter()
            .filter(|id| {
                !(matches!(origin, MoveOrigin::Graveyard | MoveOrigin::Milled)
                    && txn.state.rules.tokens.contains_key(&id.card))
                    && txn.move_member_present(*id, origin)
            })
            .collect(),
    ))
}

fn begin_move(
    txn: &mut RulesTxn,
    mut task: Task,
    what: &SetExpr,
    to: &Destination,
    block: u32,
) -> Result<(), String> {
    let owners = owner_return(txn, &task, what)?;
    let what = owners.as_ref().unwrap_or(what);
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    let objects = match txn.move_members(&task, what)? {
        Resolved::Present(objects) => objects,
        // CR 701.24c: the successor left, but the instruction still shuffles.
        Resolved::Absent(AbsentReason::NoEventMember)
            if *to == Destination::OwnerLibraryShuffled =>
        {
            vec![]
        }
        Resolved::Absent(_) => {
            let outcome = match what {
                SetExpr::One {
                    object: Ref::Target { slot },
                } => match txn.bound_object_target(entry, *slot as usize) {
                    Some(target) => InstructionOutcome::IllegalTarget { target: *target },
                    None => InstructionOutcome::Effect { actual: None },
                },
                _ => InstructionOutcome::Effect { actual: None },
            };
            return txn.complete_evaluated(&task, None, [outcome]);
        }
    };
    let controller = if owners.is_some() {
        // CR 110.2a, 608.2f: each owner answers for their own entrants.
        let Some((owner, _)) = entry_question(txn, &task, PlayerId(0), &objects, &[], &[], &[])?
        else {
            return txn.commit_moves(&task, &objects, &[], &[], &[], &[], block);
        };
        Some(owner)
    } else if let Some(controller) = move_controller(txn, &task, to)? {
        // CR 110.2a, 800.4a: the mover is the invocation's controller;
        // printed text can designate another player (CR 110.2).
        let Resolved::Present(player) = controller else {
            return txn.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        };
        if !txn.is_live(player) {
            return txn.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::PlayerActionSkipped { player }],
            );
        }
        let entrants = txn.present_entrants(&objects);
        // CR 701.40a, 708.3: a face-down card enters
        // with none of its own entry choices.
        if matches!(
            to,
            Destination::Battlefield {
                face: EntryFace::FaceDown(_),
                ..
            }
        ) || txn
            .next_entry_question(
                player,
                &entrants,
                &[],
                &[],
                &[],
                Some(player),
                entering_face(to),
            )?
            .is_none()
        {
            return txn.commit_moves(&task, &objects, &[], &[], &[], &[], block);
        }
        Some(player)
    } else if (reads_filter(what) && !objects.is_empty())
        || next_library_order(txn, &task, &objects, &[])?.is_some()
    {
        // CR 608.2c, 800.4a: a concession during replacement choice
        // can change the predicate's current matches. Resume the same set.
        // CR 401.4: each owner orders their cards before the move.
        None
    } else {
        return txn.commit_moves(&task, &objects, &[], &[], &[], &[], block);
    };
    task.stage = Stage::Step(StepProgress::Moves {
        objects,
        controller,
        hosts: vec![],
        paid: vec![],
        revealed: vec![],
        orders: vec![],
    });
    txn.install_kernel(task);
    Ok(())
}

fn step_moves(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let (_, block) = txn.node_at(&task)?;
    let Stage::Step(StepProgress::Moves {
        objects,
        controller,
        mut hosts,
        mut paid,
        mut revealed,
        mut orders,
    }) = task.stage.clone()
    else {
        return Err("missing move progress".into());
    };
    let Some(controller) = controller else {
        let Some((owner, cards, _)) = next_library_order(txn, &task, &objects, &orders)? else {
            return txn.commit_moves(&task, &objects, &[], &[], &[], &orders, block);
        };
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing library order")?;
        let ordered = input.objects()?;
        if input.player != owner || !RulesTxn::same_cards(&cards, &ordered) {
            return Err("invalid library order".into());
        }
        orders.push((owner, ordered));
        task.stage = Stage::Step(StepProgress::Moves {
            objects,
            controller: None,
            hosts,
            paid,
            revealed,
            orders,
        });
        // CR 401.4: every order is stored before the batch, so a
        // replacement choice replays this step without asking again.
        txn.install_kernel(task);
        return Ok(());
    };
    let input = txn.rules_mut().pending.take();
    if let Some((player, question)) =
        entry_question(txn, &task, controller, &objects, &hosts, &paid, &revealed)?
    {
        // CR 101.4, 800.4a: a departure can end the question asked, by taking
        // the owner asked or the last host. The next owner is asked then.
        if let Some(input) = input {
            if input.player != player {
                return Err("entry answer actor invariant".into());
            }
            RulesTxn::answer_entry_question(
                question,
                &input,
                &mut hosts,
                &mut paid,
                &mut revealed,
            )?;
        } else if player == controller {
            return Err("missing entry answer".into());
        }
    }
    // CR 101.4: an owner return asks the next owner next.
    let next = entry_question(txn, &task, controller, &objects, &hosts, &paid, &revealed)?;
    task.stage = Stage::Step(StepProgress::Moves {
        objects: objects.clone(),
        controller: Some(next.map_or(controller, |(player, _)| player)),
        hosts: hosts.clone(),
        paid: paid.clone(),
        revealed: revealed.clone(),
        orders: vec![],
    });
    if txn.move_request(&task)?.is_some() {
        txn.install_kernel(task);
        return Ok(());
    }
    txn.commit_moves(&task, &objects, &hosts, &paid, &revealed, &[], block)
}

#[allow(clippy::too_many_arguments)]
fn commit_battlefield_moves(
    txn: &mut RulesTxn,
    task: &Task,
    to: &Destination,
    owners: bool,
    cause: BatchCause,
    live: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
) -> Result<Option<CommittedBatch>, String> {
    if let Destination::Battlefield {
        controller,
        face: EntryFace::FaceDown(entry),
        ..
    } = to
    {
        let Resolved::Present(player) = txn.measured_player(task, controller)? else {
            return Err("battlefield move lost its controller".into());
        };
        if live.is_empty() {
            return Ok(None);
        }
        return face_down::commit_entry(txn, cause, player, entry, live).map(Some);
    }
    if owners {
        // CR 110.2a, 608.2f: one event; each entrant under its owner.
        let Destination::Battlefield {
            tapped, attacking, ..
        } = to
        else {
            return Err("owner return outside the battlefield".into());
        };
        let attacking = txn.evaluated_entry_attack(task, attacking.as_ref())?;
        let entering = txn.search_entrants(live, hosts, None, entering_face(to))?;
        return if entering.is_empty() {
            Ok(None)
        } else {
            txn.commit_entry_group(
                cause,
                None,
                &entering,
                (*tapped, attacking, entering_face(to)),
                &[],
                None,
                paid,
                revealed,
                vec![],
            )
            .map(Some)
        };
    }
    let Some(controller) = move_controller(txn, task, to)? else {
        return Err("battlefield move lost its controller".into());
    };
    let (tapped, attacking) = match to {
        Destination::Battlefield {
            tapped, attacking, ..
        } => (*tapped, attacking.as_ref()),
        _ => (false, None),
    };
    let attacking = txn.evaluated_entry_attack(task, attacking)?;
    let Resolved::Present(player) = controller else {
        return Err("battlefield move lost its controller".into());
    };
    let counters = to.entry_counters();
    let counters = counters
        .iter()
        .map(|entry| match txn.evaluated_amount(task, &entry.amount)? {
            Resolved::Present(count) => Ok((entry.counter.clone(), count)),
            _ => Err("entry counter amount is unmeasured".to_string()),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let entering = txn.search_entrants(live, hosts, Some(player), entering_face(to))?;
    if entering.is_empty() {
        Ok(None)
    } else {
        txn.commit_entry_group(
            cause,
            Some(player),
            &entering,
            (tapped, attacking, entering_face(to)),
            &counters,
            Some(player),
            paid,
            revealed,
            vec![],
        )
        .map(Some)
    }
}

#[allow(clippy::too_many_arguments)]
fn commit_zone_moves(
    txn: &mut RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &Destination,
    cause: BatchCause,
    live: &[ObjectId],
    intended: &BTreeMap<ObjectId, Zone>,
    placements: &[ProposedEvent],
    face_down: &BTreeMap<ObjectId, FaceDownExile>,
) -> Result<Option<CommittedBatch>, String> {
    let mut occurrences = Vec::with_capacity(live.len());
    for object in live {
        occurrences.push(match library_depth(to) {
            Some(depth) => ProposedEvent::PutInOwnerLibrary {
                object: *object,
                depth,
            },
            None => ProposedEvent::Move {
                object: *object,
                destination: intended[object],
            },
        });
    }
    let mut group = match occurrences.len() {
        0 => None,
        1 => Some(EventGroup::Occurrence {
            proposed: occurrences.remove(0),
        }),
        // CR 401.4: the randomized order is the order the
        // cards are placed beneath the library, one batch.
        _ if *to == Destination::OwnerLibraryBottomRandom => Some(EventGroup::Ordered {
            children: occurrences
                .into_iter()
                .map(|proposed| EventGroup::Occurrence { proposed })
                .collect(),
        }),
        _ => Some(EventGroup::Simultaneous { occurrences }),
    };
    // CR 400.7, 401.4: cards already in their owner's library change
    // position without changing zones, one placement per owner in
    // APNAP order.
    if !placements.is_empty() {
        let mut children: Vec<_> = group.into_iter().collect();
        children.extend(
            placements
                .iter()
                .cloned()
                .map(|proposed| EventGroup::Occurrence { proposed }),
        );
        group = match children.len() {
            1 => children.pop(),
            _ => Some(EventGroup::Ordered { children }),
        };
    }
    // CR 701.24c: the object's owner shuffles even when the object
    // went elsewhere or had already left that zone.
    if *to == Destination::OwnerLibraryShuffled {
        let mut children: Vec<_> = group.into_iter().collect();
        let owners = shuffle_owners(txn, task, what)?;
        children.extend(
            owners
                .into_iter()
                .filter(|p| txn.is_live(*p))
                .map(|player| EventGroup::Occurrence {
                    proposed: ProposedEvent::ShuffleLibrary { player },
                }),
        );
        group = match children.len() {
            0 => None,
            1 => children.pop(),
            _ => Some(EventGroup::Ordered { children }),
        };
    }
    group
        .map(|group| match to {
            Destination::Exile { counters, .. } => {
                crate::engine::kir::commit_exile_moves(txn, cause, group, live, counters, face_down)
            }
            Destination::ExileLinkedToSource { face_down: true } => {
                crate::engine::kir::commit_exile_moves(txn, cause, group, live, &[], face_down)
            }
            _ => txn.commit_batch(cause, group),
        })
        .transpose()
}

#[allow(clippy::too_many_arguments)]
fn record_move_outcomes(
    rules_txn: &mut RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &Destination,
    linked_source: Option<ObjectId>,
    intended: &BTreeMap<ObjectId, Zone>,
    controllers: &BTreeMap<ObjectId, PlayerId>,
    placements: &[ProposedEvent],
    batch: Option<CommittedBatch>,
    journal: ActualJournal,
) -> Result<(), String> {
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let mut movements = Vec::new();
    for actual in journal.actuals {
        let Some(movement) = actual.zone_change() else {
            continue;
        };
        if !intended.contains_key(&movement.previous) {
            continue;
        }
        movements.push(movement.clone());
        // CR 701.20a: a card every player is shown as it moves into a
        // hand stays known there by identity. A card only one player
        // looked at (CR 701.20e) leaves no public knowledge. The journal
        // holds the settled actual (`apply_move` through `settle_move`):
        // a card a replacement sends elsewhere (CR 614.6, 903.9b) is not
        // remembered, and the successor is the one that reached the hand.
        // A replacement choice replays this step with its answers, so the
        // rule reads only the final settlement.
        if task.publicly_reveals(movement.previous) {
            for part in movement.arrivals() {
                if let Zone::Hand { owner } = part.destination {
                    rules_txn.remember_revealed_hand(owner, &[part.successor])?;
                }
            }
        }
        // CR 608.2c: the actual result after replacement: an object
        // that went elsewhere was not moved "this way".
        if intended[&movement.previous] != movement.destination {
            continue;
        }
        if let Some(source) = linked_source {
            for successor in movement.landed() {
                rules_txn.link_exile_return(
                    source,
                    successor,
                    Some(actual.id.occurrence.clone()),
                    matches!(to, Destination::ExileLinkedToSource { .. }),
                );
            }
        }
        if !result.events.contains(&actual.id.occurrence) {
            result.events.push(actual.id.occurrence.clone());
        }
        let controller = *controllers
            .get(&movement.previous)
            .ok_or("moved object outside its step")?;
        let facts = rules_txn.public_move_characteristics(movement, batch.as_ref())?;
        result.record_move(
            controller,
            movement,
            facts,
            departed_facts(movement, batch.as_ref()),
        );
    }
    let outcome = match (what, movements.as_slice()) {
        (SetExpr::One { .. }, [movement]) => InstructionOutcome::Moved {
            movement: movement.clone(),
        },
        // CR 400.7: a card placed within its library did not change zones.
        (SetExpr::One { .. }, []) if !placements.is_empty() => {
            InstructionOutcome::Effect { actual: None }
        }
        (SetExpr::One { object }, []) => match rules_txn.evaluated_object(task, object)? {
            Resolved::Present(target) => InstructionOutcome::ObjectNoLongerPresent { target },
            Resolved::Absent(_) => InstructionOutcome::Effect { actual: None },
        },
        _ => InstructionOutcome::SetMoved { movements },
    };
    rules_txn.complete_evaluated(task, Some(result), [outcome])
}

#[allow(clippy::too_many_arguments)]
fn commit_moves(
    rules_txn: &mut RulesTxn,
    task: &Task,
    objects: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
    orders: &[(PlayerId, Vec<ObjectId>)],
    block: u32,
) -> Result<(), String> {
    let (node, _) = rules_txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb().cloned() else {
        return Err("missing admitted move".into());
    };
    let owners = owner_return(rules_txn, task, &what)?;
    let what = owners.clone().unwrap_or(what);
    let linked_source = if matches!(
        to,
        Destination::ExileUntilSourceLeaves | Destination::ExileLinkedToSource { .. }
    ) {
        let frame = rules_txn.kernel_root()?;
        let source = rules_txn.entry(frame.stack_id)?.source_id()?;
        // CR 610.3b: an already departed source cannot start this exile.
        if to == Destination::ExileUntilSourceLeaves
            && !rules_txn.link_source_on_battlefield(source)
        {
            return rules_txn.complete_evaluated(
                task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        }
        Some(source)
    } else {
        None
    };
    let mut live =
        if to == Destination::OwnerLibraryShuffled && matches!(what, SetExpr::Union { .. }) {
            // CR 400.7, 800.4a: recheck each frozen incarnation in the
            // origin of its own part, including a graveyard beside a source.
            let Resolved::Present(current) = rules_txn.move_members(task, &what)? else {
                return Err("missing shuffle union".into());
            };
            objects
                .iter()
                .copied()
                .filter(|id| {
                    current.contains(id)
                        && rules_txn.is_live(rules_txn.state.rules.cards[&id.card].owner)
                })
                .collect()
        } else {
            surviving_move_members(rules_txn, task, &what, objects)?
        };
    let stack_move = stack_spell_target(rules_txn, rules_txn.kernel_root()?, &what)?
        .filter(|spell| spell.source.is_some_and(|source| live.contains(&source)))
        .map(|spell| spell.id);
    let placements = library_placements(rules_txn, &to, &mut live, orders)?;
    let picked = picked_in_order(rules_txn, task, &what)?;
    if picked {
        live.reverse();
    } else {
        order_library_entrants(rules_txn, &to, &mut live, orders)?;
    }
    // CR 401.4: each owner's cards go beneath their library in a random
    // order, drawn from that owner's seat-local stream.
    if to == Destination::OwnerLibraryBottomRandom {
        let mut ordered = Vec::with_capacity(live.len());
        for owner in rules_txn.apnap_seats().collect::<Vec<_>>() {
            let mut cards: Vec<_> = live
                .iter()
                .copied()
                .filter(|o| rules_txn.state.rules.cards[&o.card].owner == owner)
                .collect();
            if cards.len() > 1 {
                rules_txn.randomize_library_remainder(owner, &mut cards)?;
            }
            ordered.extend(cards);
        }
        live = ordered;
    }
    let cause = rules_txn.instruction_cause(rules_txn.kernel_root()?, block)?;
    let mut controllers = BTreeMap::new();
    for object in &live {
        controllers.insert(*object, rules_txn.current(*object)?.controller);
    }
    let intended: BTreeMap<ObjectId, Zone> = live
        .iter()
        .map(|o| Ok((*o, rules_txn.move_zone(*o, &to)?)))
        .collect::<Result<_, String>>()?;
    // CR 406.3: a card exiled face down may be looked at only by the players
    // an enclosing inspection showed it to; a linked look grant adds its
    // source's controller once it is linked (`grant_linked_looks`).
    let face_down: BTreeMap<ObjectId, FaceDownExile> = match to {
        Destination::ExileLinkedToSource { face_down: true }
        | Destination::Exile {
            face_down: true, ..
        } => live
            .iter()
            .map(|object| (*object, task.inspection_lookers(*object)))
            .collect(),
        _ => BTreeMap::new(),
    };
    let (batch, journal) = rules_txn.with_actual_journal(|txn| {
        if matches!(
            to,
            Destination::Battlefield { .. } | Destination::BattlefieldWithEffects { .. }
        ) || owners.is_some()
        {
            commit_battlefield_moves(
                txn,
                task,
                &to,
                owners.is_some(),
                cause,
                &live,
                hosts,
                paid,
                revealed,
            )
        } else {
            commit_zone_moves(
                txn,
                task,
                &what,
                &to,
                cause,
                &live,
                &intended,
                &placements,
                &face_down,
            )
        }
    })?;
    // CR 401.4, 614.6: only its owner knows the order of the cards that
    // actually reached the library.
    if picked {
        let mut tops: BTreeMap<PlayerId, Vec<ObjectId>> = BTreeMap::new();
        for movement in journal.actuals.iter().rev().filter_map(|a| a.zone_change()) {
            if let Zone::Library { owner } = movement.destination
                && live.contains(&movement.previous)
            {
                tops.entry(owner).or_default().push(movement.successor);
            }
        }
        for (owner, top) in tops {
            rules_txn.remember_library_order(owner, &top)?;
        }
    }
    // CR 400.7, 405.1: retire the exact spell once its movement has
    // settled. During a replacement question it still belongs on the stack.
    if let Some(stack) = stack_move {
        let position = rules_txn
            .state
            .rules
            .stack
            .iter()
            .position(|entry| entry.id == stack)
            .ok_or("settled spell missing from stack")?;
        rules_txn.unstack(position)?;
    }
    record_move_outcomes(
        rules_txn,
        task,
        &what,
        &to,
        linked_source,
        &intended,
        &controllers,
        &placements,
        batch,
        journal,
    )
}

/// CR 608.2h, 701.24c–d: the operands name the libraries, even for
/// empty sets, objects that left their zone and replaced moves. OwnerOf
/// reads last known information for a departed source or death successor.
fn shuffle_owners(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<BTreeSet<PlayerId>, String> {
    let mut owners = BTreeSet::new();
    for part in what.parts() {
        let player = match part {
            SetExpr::One { object } => {
                txn.measured_player(task, &PlayerExpr::OwnerOf { object: *object })?
            }
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of } | ZoneExpr::Hand { of },
                ..
            } => txn.measured_player(task, of)?,
            // CR 701.24d: each player shuffles, whoever has no graveyard too.
            SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                ..
            } => {
                owners.extend(txn.apnap_players());
                continue;
            }
            // The audit proves these slots all read your graveyard.
            SetExpr::Targets { .. } => {
                Resolved::Present(txn.entry(txn.kernel_root()?.stack_id)?.controller)
            }
            _ => return Err("missing shuffle library".into()),
        };
        if let Resolved::Present(owner) = player {
            owners.insert(owner);
        }
    }
    Ok(owners)
}
