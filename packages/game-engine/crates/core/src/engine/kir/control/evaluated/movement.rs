//! CR 400.3, 400.7, 608.2b-c, 608.2h, 903.9b: an evaluated zone change.
//! The members are read once as the step is performed; each goes to its
//! owner's zone, or enters under the mover's control (CR 110.2a). Entry
//! questions precede the move proposal. The batch settles the proposed
//! destinations together, including a commander's owner choice.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! - `library`: library ordering questions, placement proposals, and library-order validation.
//! - `origins`: move origin classification, presence checks, stack/linked/manifest sources, and surviving members.
//! - `validate`: entry-question sequencing, move performability, and suspended-move validation.

use std::collections::BTreeMap;

use mtg_contracts::kir::{
    self, AbsentReason, Destination, EntryFace, Past, Ref, Resolved, SetExpr, Verb, ZoneExpr,
};

use super::super::{Stage, Task};
use super::{StepProgress, StepResult, departed_facts};
use crate::engine::{
    ActualJournal, AttachmentHost, BatchCause, CommittedBatch, EventGroup, FaceDownExile,
    InstructionOutcome, ObjectId, PlayerId, ProposedEvent, Quantity, RulesTxn, TargetUse, Zone,
    face_down, kir::EntryTerms,
};

mod library;
pub(super) mod origins;
mod validate;

use library::{
    library_depth, library_orderer, library_placements, next_library_order, order_library_entrants,
};
use origins::{
    MoveOrigin, entry_terms, exiled_present, exiled_source_move, manifest_member,
    manifest_member_present, move_controller, owner_return, passed_over_only_gone, picked_in_order,
    reads_filter, stack_spell_target, surviving_move_members,
};
use validate::entry_question;

impl Task {
    /// CR 401.4: without an orderer or their cards no order is owed.
    /// A matching set stays frozen across departures (CR 608.2h).
    pub(in crate::engine::kir::control) fn library_order_ended(
        &self,
        txn: &RulesTxn,
    ) -> Result<bool, String> {
        Ok(
            matches!(txn.node_at(self)?.0.verb(), Some(Verb::Move { what, to })
            if to.orders() && !reads_filter(what))
                && txn.move_request(self)?.is_none(),
        )
    }
}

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
    if matches!(
        what,
        SetExpr::Past {
            of: Past::Step { .. },
            ..
        }
    ) {
        return txn.evaluated_objects(task, what);
    }
    // CR 607.2a: the linked cards, read by the source incarnation.
    if what.shown_cards().is_some() || what.reads_links() || what.event_cards() {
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
    if let SetExpr::One { object } = what
        && exiled_source_move(txn, task, what)?
    {
        return Ok(match txn.evaluated_object(task, object)? {
            Resolved::Present(id) if exiled_present(txn, id) => Resolved::Present(vec![id]),
            _ => Resolved::Absent(AbsentReason::NoEventMember),
        });
    }
    let origin = txn.move_origin(task, what)?;
    if let MoveOrigin::Spell(spell) = origin {
        return Ok(match spell {
            Some(id) => Resolved::Present(vec![id]),
            None => Resolved::Absent(AbsentReason::IllegalTarget),
        });
    }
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
        // CR 406.2, 800.4a: nothing is moved from the graveyard of a player
        // who has left.
        SetExpr::Matching {
            zone: ZoneExpr::Graveyard { of },
            ..
        } if let Resolved::Present(owner) = txn.measured_player(task, of)?
            && !txn.is_live(owner) =>
        {
            return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
        }
        SetExpr::Matching {
            zone:
                ZoneExpr::Battlefield
                | ZoneExpr::Hand { .. }
                | ZoneExpr::Library { .. }
                | ZoneExpr::Graveyards
                | ZoneExpr::Graveyard { .. },
            ..
        } => match txn.evaluated_set(task, what)? {
            Resolved::Present(ids) => ids,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        _ => return Err("move set has no audited evaluation".into()),
    };
    let live: Vec<_> = (objects.iter().copied())
        .filter(|id| {
            !(origin == MoveOrigin::Graveyard && txn.state.rules.tokens.contains_key(&id.card))
                && txn.move_member_present(*id, origin)
        })
        .collect();
    debug_assert!(passed_over_only_gone(txn, &objects, &live), "{what:?}");
    Ok(Resolved::Present(live))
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
        Resolved::Absent(_)
            if let Some(whose) = to.shuffles()
                && let Resolved::Present(_) = txn.evaluated_players(&task, whose)? =>
        {
            vec![]
        }
        Resolved::Absent(_) => {
            let outcome = match what {
                SetExpr::One {
                    object: Ref::Target { slot, member },
                } => match entry.targets.object(TargetUse::of(slot, member)) {
                    Some(target) => InstructionOutcome::IllegalTarget { target },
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
                &entry_terms(txn, &task, to, Some(player))?,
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
        let Some((owner, cards, _, orderer)) = next_library_order(txn, &task, &objects, &orders)?
        else {
            return txn.commit_moves(&task, &objects, &[], &[], &[], &orders, block);
        };
        let input = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing library order")?;
        let ordered = input.objects()?;
        if input.player != orderer || !RulesTxn::same_cards(&cards, &ordered) {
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
    // CR 110.2a, 608.2f: one event, each entrant under the named player or,
    // in an owner return, its owner.
    let player = if owners {
        None
    } else {
        let Some(Resolved::Present(player)) = move_controller(txn, task, to)? else {
            return Err("battlefield move lost its controller".into());
        };
        Some(player)
    };
    let Destination::Battlefield {
        tapped,
        attacking,
        changes,
        ..
    } = to
    else {
        return Err("entry outside the battlefield".into());
    };
    let counters = to
        .entry_counters()
        .iter()
        .map(|entry| match txn.number(task, &entry.amount)? {
            Resolved::Present(count) => Ok((entry.counter.clone(), count)),
            _ => Err("entry counter amount is unmeasured".to_string()),
        })
        .collect::<Result<Vec<_>, String>>()?;
    let terms = EntryTerms {
        tapped: *tapped,
        attacking: txn.evaluated_entry_attack(task, attacking.as_ref())?,
        counters: &counters,
        counted: to.counted_entrants(),
        changed: !changes.is_empty(),
        ..entry_terms(txn, task, to, player)?
    };
    let entering = txn.search_entrants(live, hosts, &terms)?;
    if entering.is_empty() {
        return Ok(None);
    }
    if terms.changed {
        // CR 611.2e: the effect it creates is read from this step.
        txn.install_kernel(task.clone());
    }
    txn.commit_entry_group(cause, player, &entering, &terms, paid, revealed, vec![])
        .map(Some)
}

#[allow(clippy::too_many_arguments)]
fn commit_zone_moves(
    txn: &mut RulesTxn,
    task: &Task,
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
            Some(_) => txn.moving_event(*object, to)?,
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
        _ if *to == Destination::bottom_at_random() => Some(EventGroup::Ordered {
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
    // CR 608.2h, 701.24c-d: the named players shuffle, even when an object
    // went elsewhere or had already left, or a zone held no card.
    if let Some(whose) = to.shuffles() {
        let mut children: Vec<_> = group.into_iter().collect();
        if let Resolved::Present(owners) = txn.evaluated_players(task, whose)? {
            children.extend(owners.into_iter().map(|player| EventGroup::Occurrence {
                proposed: ProposedEvent::ShuffleLibrary {
                    player,
                    except: vec![],
                },
            }));
        }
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
    linked_source: Option<(ObjectId, u32)>,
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
        if let Some((source, link)) = linked_source {
            for successor in movement.landed() {
                rules_txn.link_exile_return(
                    source,
                    link,
                    successor,
                    Some(actual.id.occurrence.clone()),
                    *to == Destination::ExileUntilSourceLeaves,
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

/// CR 401.4, 701.20e: who puts each card where it goes, where the instruction
/// proves it: the player it names to order them, or the only one to look.
fn movers(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
    objects: &[ObjectId],
) -> Result<Vec<(ObjectId, PlayerId)>, String> {
    let mut movers = vec![];
    for &object in objects {
        let owner = txn.state.rules.cards[&object.card].owner;
        let orderer = match to.orderer() {
            Some(_) => library_orderer(txn, task, to, owner)?,
            None => None,
        };
        movers.extend(
            (orderer.or_else(|| task.sole_looker(object, owner))).map(|seat| (object, seat)),
        );
    }
    Ok(movers)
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
    let link = rules_txn.instruction_link()?;
    let linked_source = if to == Destination::ExileUntilSourceLeaves
        || link.is_some() && matches!(to, Destination::Exile { .. })
    {
        let frame = rules_txn.kernel_root()?;
        let source = rules_txn.entry(frame.stack_id)?.source_id()?;
        // CR 610.3b: an already departed source cannot start this exile.
        if to == Destination::ExileUntilSourceLeaves && rules_txn.linked_permanent(source).is_none()
        {
            return rules_txn.complete_evaluated(
                task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        }
        Some((source, link.unwrap_or_default()))
    } else {
        None
    };
    let mut live = if to.shuffles().is_some() && matches!(what, SetExpr::Union { .. }) {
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
    let placements = library_placements(rules_txn, task, &to, &mut live, orders)?;
    let picked = picked_in_order(rules_txn, task, &what)?;
    if picked {
        // CR 401.4: the first card picked is the highest of them.
        if library_depth(&to).is_some() {
            live.reverse();
        }
    } else {
        order_library_entrants(rules_txn, task, &to, &mut live, orders)?;
    }
    // CR 401.4: each owner's cards go beneath their library in a random
    // order, drawn from that owner's seat-local stream.
    if to == Destination::bottom_at_random() {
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
        Destination::Exile {
            face_down: true, ..
        } => live
            .iter()
            .map(|object| {
                let owner = rules_txn.state.rules.cards[&object.card].owner;
                let seating = rules_txn.seating();
                (*object, task.inspection_lookers(seating, *object, owner))
            })
            .collect(),
        _ => BTreeMap::new(),
    };
    if rules_txn.table_events.is_some() {
        let movers = movers(rules_txn, task, &to, objects)?;
        if let Some(events) = &mut rules_txn.table_events {
            events.movers = movers;
        }
    }
    let (batch, journal) = rules_txn.with_actual_journal(|txn| {
        if matches!(to, Destination::Battlefield { .. }) {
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
                &to,
                cause,
                &live,
                &intended,
                &placements,
                &face_down,
            )
        }
    })?;
    if let Some(events) = &mut rules_txn.table_events {
        events.movers.clear();
    }
    // CR 401.4, 701.20e: the player who put them there knows where they are.
    // Their owner is told only that it happened.
    if to.orderer().is_some() {
        for card in objects.iter().map(|object| object.card) {
            let Some(object) = rules_txn.object_id(card) else {
                continue;
            };
            if let Some(Zone::Library { owner }) = rules_txn.zone(object)
                && let Some(orderer) = library_orderer(rules_txn, task, &to, owner)?
                && orderer != owner
            {
                rules_txn.remember_looked_library_cards(orderer, &[object]);
            }
        }
    }
    // CR 401.4, 614.6: only its owner knows the order of the cards that
    // actually reached the library.
    else if library_depth(&to) == Some(1) && (picked || !orders.is_empty()) {
        let mut tops: BTreeMap<PlayerId, Vec<ObjectId>> = BTreeMap::new();
        for movement in journal.actuals.iter().rev().filter_map(|a| a.zone_change()) {
            if let Zone::Library { owner } = movement.destination
                && live.contains(&movement.previous)
                && (picked || orders.iter().any(|(ordered, _)| *ordered == owner))
            {
                tops.entry(owner).or_default().push(movement.successor);
            }
        }
        for (owner, top) in tops {
            rules_txn.remember_library_order(owner, &top)?;
        }
    }
    // CR 701.23a, 701.24b: one found card put on top is known there to those
    // who were shown it.
    if library_depth(&to) == Some(1)
        && let [found] = objects
        && task.searches_for(*found)
        && let Some(now) = rules_txn.object_id(found.card)
        && let Some(Zone::Library { owner }) = rules_txn.zone(now)
    {
        if task.publicly_reveals(*found) {
            rules_txn.remember_revealed_library_top(now);
        } else if let Some(looker) = task.sole_looker(*found, owner) {
            rules_txn.remember_looked_library_cards(looker, &[now]);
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
