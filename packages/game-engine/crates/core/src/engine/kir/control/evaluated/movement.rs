//! CR 400.3, 400.7, 608.2b-c, 608.2h, 903.9b: an evaluated zone change.
//! The members are read once as the step is performed; each goes to its
//! owner's zone, or enters under the mover's control (CR 110.2a). A
//! commander bound for a hand or library waits for its owner's choice, and
//! a card entering the battlefield for its entry questions, before the
//! members move in one event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::Destination;

impl RulesTxn {
    /// The destination zone of `object` for this step (CR 400.3).
    #[inline]
    fn move_zone(&self, object: ObjectId, to: &Destination) -> Result<Zone, String> {
        move_zone(self, object, to)
    }

    /// The incarnation `object` still is, in the zone it was read from: a
    /// phased-out permanent is treated as though it does not exist (CR
    /// 702.26b) and an object that changed zones is a new one (CR 400.7).
    #[inline]
    fn move_member_present(&self, object: ObjectId, graveyard: bool) -> bool {
        move_member_present(self, object, graveyard)
    }

    #[inline]
    fn move_event_successor_present(&self, id: ObjectId) -> bool {
        move_event_successor_present(self, id)
    }

    /// Whether the step's members are graveyard cards rather than
    /// permanents, by the audited `what`.
    #[inline]
    fn moves_graveyard_cards(&self, what: &SetExpr) -> Result<bool, String> {
        moves_graveyard_cards(self, what)
    }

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

    /// The commanders among `objects` bound for a hand or library, by owner
    /// in APNAP order, each owner's in object order (CR 101.4, 903.9b).
    #[inline]
    fn commander_moves(&self, objects: &[ObjectId], to: &Destination) -> Vec<(PlayerId, ObjectId)> {
        commander_moves(self, objects, to)
    }

    /// CR 400.7, 800.4a, 903.9b: a commander's owner is asked only while
    /// that owner remains in the game and the incarnation the move read is
    /// still current.
    #[inline]
    fn commander_present(&self, owner: PlayerId, object: ObjectId) -> bool {
        commander_present(self, owner, object)
    }

    /// CR 110.2a, 614.12: the incoming controller answers entry questions.
    #[inline]
    fn present_entrants(&self, objects: &[ObjectId]) -> Vec<ObjectId> {
        present_entrants(self, objects)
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

    /// The question a suspended move asks next: a commander owner's choice
    /// (CR 903.9b) or one entry question (CR 303.4f, 614.12).
    #[inline]
    pub(in crate::engine::kir::control) fn move_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        move_request(self, task)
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
        choices: &[(ObjectId, bool)],
        hosts: &[(ObjectId, AttachmentHost)],
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        block: u32,
    ) -> Result<(), String> {
        commit_moves(self, task, objects, choices, hosts, paid, revealed, block)
    }

    /// Whether performing the move could change a zone now (CR 608.2d).
    #[inline]
    pub(in crate::engine::kir::control) fn move_performable(
        &self,
        task: &Task,
        what: &SetExpr,
        to: &Destination,
    ) -> Result<bool, String> {
        move_performable(self, task, what, to)
    }

    /// A suspended move holds the members it read and the answers given so
    /// far, in the order the rules ask them.
    #[inline]
    pub(in crate::engine::kir::control) fn validate_moves(
        &self,
        task: &Task,
        progress: &StepProgress,
    ) -> Result<(), String> {
        validate_moves(self, task, progress)
    }
}

fn move_zone(txn: &RulesTxn, object: ObjectId, to: &Destination) -> Result<Zone, String> {
    let owner = txn.state.rules.cards[&object.card].owner;
    Ok(match to {
        Destination::Exile
        | Destination::ExileUntilSourceLeaves
        | Destination::ExileLinkedToSource => Zone::Exile,
        Destination::OwnerHand => Zone::Hand { owner },
        Destination::OwnerLibraryTop
        | Destination::OwnerLibraryBottom
        | Destination::OwnerLibraryBottomRandom
        | Destination::OwnerLibraryShuffled => Zone::Library { owner },
        Destination::OwnerGraveyard => Zone::Graveyard { owner },
        Destination::Battlefield { .. } => Zone::Battlefield,
        Destination::BattlefieldWithEffects { .. } => {
            return Err("entry effects require a direct instruction".into());
        }
        Destination::OneTappedRestOwnerHand => {
            return Err("search destination outside a search".into());
        }
    })
}
fn move_member_present(txn: &RulesTxn, object: ObjectId, graveyard: bool) -> bool {
    txn.current(object).is_ok_and(|o| {
        o.id == object
            && if graveyard {
                matches!(o.zone, Zone::Graveyard { .. })
            } else {
                o.present_on_battlefield()
            }
    })
}
fn move_event_successor_present(txn: &RulesTxn, id: ObjectId) -> bool {
    txn.current(id).is_ok_and(|row| {
        row.present_on_battlefield()
            || (matches!(row.zone, Zone::Graveyard { .. })
                && !txn.state.rules.tokens.contains_key(&id.card))
    })
}
fn moves_graveyard_cards(txn: &RulesTxn, what: &SetExpr) -> Result<bool, String> {
    let graveyard_target = |slot: usize| -> Result<bool, String> {
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        let target = txn
            .program_for(entry)?
            .targets
            .get(slot)
            .ok_or("missing move target")?;
        Ok(matches!(
            target.domain,
            TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
                | TargetDomain::GraveyardCard { .. }
        ))
    };
    Ok(match what {
        SetExpr::One {
            object: Ref::Target { slot },
        } => return graveyard_target(*slot as usize),
        SetExpr::Targets { slots } => {
            let Some(slot) = slots.first() else {
                return Ok(false);
            };
            return graveyard_target(*slot as usize);
        }
        SetExpr::Matching { zone, .. } => {
            matches!(zone, ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. })
        }
        _ => false,
    })
}
fn move_members(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    if let SetExpr::LiveResult { step, zone, filter } = what {
        return txn.live_result(task, *step, *zone, filter);
    }
    if matches!(what, SetExpr::Revealed { .. }) {
        return txn.evaluated_objects(task, what);
    }
    // CR 400.7, 603.7c: the checked singleton move reads the member of
    // the delayed capture, in its expected zone, rather than a permanent.
    if let SetExpr::One {
        object: object @ Ref::BoundVar { .. },
    } = what
    {
        return Ok(match txn.evaluated_object(task, object)? {
            Resolved::Present(id)
                if txn
                    .resolution_capture_members(txn.kernel_root()?)?
                    .contains(&id) =>
            {
                Resolved::Present(vec![id])
            }
            _ => Resolved::Absent(AbsentReason::NoEventMember),
        });
    }
    if let SetExpr::One {
        object:
            object @ Ref::EventObject {
                role: mtg_contracts::kir::EventObjectRole::ZoneChangeSuccessor,
            },
    } = what
    {
        return Ok(match txn.evaluated_object(task, object)? {
            Resolved::Present(id) if txn.move_event_successor_present(id) => {
                Resolved::Present(vec![id])
            }
            _ => Resolved::Absent(AbsentReason::NoEventMember),
        });
    }
    let graveyard = txn.moves_graveyard_cards(what)?;
    let frame = txn.kernel_root()?;
    let objects = match what {
        // CR 608.2c-d: the objects an enclosing choice named; one that
        // changed zones since is a new object and is not moved (CR 400.7).
        SetExpr::Targets { .. }
        | SetExpr::Captured {}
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
            zone: zone @ ZoneExpr::Battlefield,
            filter,
        } => match txn.evaluated_set(task, zone, filter)? {
            Resolved::Present(ids) => ids,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        SetExpr::Matching {
            zone: zone @ ZoneExpr::Graveyards,
            filter,
        } => {
            txn.kernel_set(frame, zone, &super::super::bound_values(task, filter)?)?
                .0
        }
        SetExpr::Matching {
            zone:
                ZoneExpr::Graveyard {
                    of: player @ PlayerExpr::Is { .. },
                },
            filter,
        } => {
            let owner = match txn.measured_player(task, player)? {
                Resolved::Present(player) => player,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            if !txn.is_live(owner) {
                return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
            }
            txn.kernel_set(
                frame,
                &ZoneExpr::Graveyards,
                &super::super::bound_values(task, filter)?,
            )?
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
                !(graveyard && txn.state.rules.tokens.contains_key(&id.card))
                    && txn.move_member_present(*id, graveyard)
            })
            .collect(),
    ))
}
fn commander_moves(
    txn: &RulesTxn,
    objects: &[ObjectId],
    to: &Destination,
) -> Vec<(PlayerId, ObjectId)> {
    if !matches!(
        to,
        Destination::OwnerHand
            | Destination::OwnerLibraryTop
            | Destination::OwnerLibraryBottom
            | Destination::OwnerLibraryBottomRandom
            | Destination::OwnerLibraryShuffled
    ) {
        return vec![];
    }
    txn.apnap_seats()
        .flat_map(|owner| {
            objects
                .iter()
                .filter(move |o| {
                    txn.state.rules.cards[&o.card].owner == owner
                        && txn.state.rules.commanders.history(o.card).is_some()
                })
                .map(move |o| (owner, *o))
        })
        .filter(|(owner, object)| txn.commander_present(*owner, *object))
        .collect()
}
fn commander_present(txn: &RulesTxn, owner: PlayerId, object: ObjectId) -> bool {
    txn.is_live(owner) && txn.current(object).is_ok_and(|o| o.id == object)
}
fn present_entrants(txn: &RulesTxn, objects: &[ObjectId]) -> Vec<ObjectId> {
    objects
        .iter()
        .copied()
        .filter(|o| txn.current(*o).is_ok() && txn.is_live(txn.state.rules.cards[&o.card].owner))
        .collect()
}
fn begin_move(
    txn: &mut RulesTxn,
    mut task: Task,
    what: &SetExpr,
    to: &Destination,
    block: u32,
) -> Result<(), String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    let objects = match txn.move_members(&task, what)? {
        Resolved::Present(objects) => objects,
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
    if let Destination::Battlefield { controller, .. } = to {
        // CR 110.2a, 800.4a: the mover is the invocation's controller;
        // printed text can designate another player (CR 110.2).
        let Resolved::Present(player) = txn.measured_player(&task, controller)? else {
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
        if txn
            .next_entry_question(player, &entrants, &[], &[], &[], Some(player))?
            .is_none()
        {
            return txn.commit_moves(&task, &objects, &[], &[], &[], &[], block);
        }
        task.stage = Stage::Step(StepProgress::Moves {
            objects,
            remaining: vec![],
            choices: vec![],
            controller: Some(player),
            hosts: vec![],
            paid: vec![],
            revealed: vec![],
        });
        txn.install_kernel(task);
        return Ok(());
    }
    let remaining = txn.commander_moves(&objects, to);
    if remaining.is_empty() {
        return txn.commit_moves(&task, &objects, &[], &[], &[], &[], block);
    }
    task.stage = Stage::Step(StepProgress::Moves {
        objects,
        remaining,
        choices: vec![],
        controller: None,
        hosts: vec![],
        paid: vec![],
        revealed: vec![],
    });
    txn.install_kernel(task);
    Ok(())
}
fn move_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Moves {
        objects,
        remaining,
        choices,
        controller,
        hosts,
        paid,
        revealed,
    }) = &task.stage
    else {
        return Ok(None);
    };
    if let Some(&(owner, object)) = remaining.first() {
        let Some(Verb::Move { to, .. }) = txn.node_at(task)?.0.verb() else {
            return Err("missing admitted move".into());
        };
        if !txn.commander_present(owner, object) {
            return Ok(None);
        }
        let destination = txn.move_zone(object, to)?;
        return Ok(Some(txn.commander_decision(
            object,
            destination,
            choices.clone(),
        )));
    }
    let Some(player) = controller.filter(|p| txn.is_live(*p)) else {
        return Ok(None);
    };
    let entrants = txn.present_entrants(objects);
    Ok(txn
        .next_entry_question(player, &entrants, hosts, paid, revealed, Some(player))?
        .map(|question| txn.entry_question_decision(player, question)))
}
fn step_moves(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let (_, block) = txn.node_at(&task)?;
    let Stage::Step(StepProgress::Moves {
        objects,
        mut remaining,
        mut choices,
        controller,
        mut hosts,
        mut paid,
        mut revealed,
    }) = task.stage.clone()
    else {
        return Err("missing move progress".into());
    };
    let asked = txn.move_request(&task)?.is_some();
    let input = txn.rules_mut().pending.take();
    if let Some(&(owner, object)) = remaining.first() {
        // CR 903.9b: a departed owner or commander is not asked.
        if asked {
            let input = input.ok_or("missing commander return choice")?;
            if input.player != owner {
                return Err("commander return owner invariant".into());
            }
            choices.push((object, input.flag(Flag::CommandZone)?));
        }
        remaining.remove(0);
        // CR 800.4a: a departed owner's cards have left the game.
        while let Some(&(owner, object)) = remaining.first() {
            if txn.commander_present(owner, object) {
                break;
            }
            remaining.remove(0);
        }
    } else if let Some(player) = controller {
        let entrants = txn.present_entrants(&objects);
        if asked
            && let Some(question) =
                txn.next_entry_question(player, &entrants, &hosts, &paid, &revealed, Some(player))?
        {
            let input = input.ok_or("missing entry answer")?;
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
        }
    } else {
        return Err("move progress has nothing to ask".into());
    }
    task.stage = Stage::Step(StepProgress::Moves {
        objects: objects.clone(),
        remaining: remaining.clone(),
        choices: choices.clone(),
        controller,
        hosts: hosts.clone(),
        paid: paid.clone(),
        revealed: revealed.clone(),
    });
    if txn.move_request(&task)?.is_some() {
        txn.install_kernel(task);
        return Ok(());
    }
    txn.commit_moves(&task, &objects, &choices, &hosts, &paid, &revealed, block)
}
#[allow(clippy::too_many_arguments)]
fn commit_moves(
    rules_txn: &mut RulesTxn,
    task: &Task,
    objects: &[ObjectId],
    choices: &[(ObjectId, bool)],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
    block: u32,
) -> Result<(), String> {
    let (node, _) = rules_txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb().cloned() else {
        return Err("missing admitted move".into());
    };
    let linked_source = if matches!(
        to,
        Destination::ExileUntilSourceLeaves | Destination::ExileLinkedToSource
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
    let graveyard = rules_txn.moves_graveyard_cards(&what)?;
    let captured = if matches!(
        what,
        SetExpr::One {
            object: Ref::BoundVar { .. }
        }
    ) {
        rules_txn.resolution_capture_members(rules_txn.kernel_root()?)?
    } else {
        vec![]
    };
    let mut live: Vec<ObjectId> = objects
        .iter()
        .copied()
        .filter(|o| {
            (match &what {
                SetExpr::LiveResult {
                    zone: ResultZone::Exile,
                    ..
                } => rules_txn
                    .current(*o)
                    .is_ok_and(|object| object.zone == Zone::Exile),
                SetExpr::Revealed { .. } => rules_txn
                    .current(*o)
                    .is_ok_and(|object| matches!(object.zone, Zone::Library { .. })),
                SetExpr::One {
                    object: Ref::BoundVar { .. },
                } => captured.contains(o),
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: kir::EventObjectRole::ZoneChangeSuccessor,
                        },
                } => rules_txn.move_event_successor_present(*o),
                _ => rules_txn.move_member_present(*o, graveyard),
            }) && rules_txn.is_live(rules_txn.state.rules.cards[&o.card].owner)
        })
        .collect();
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
    let (batch, journal) = rules_txn.with_actual_journal(|txn| {
        if let Destination::Battlefield { tapped, controller } = &to {
            let Resolved::Present(player) = txn.measured_player(task, controller)? else {
                return Err("battlefield move lost its controller".into());
            };
            let entering = txn.search_entrants(&live, hosts, Some(player))?;
            if entering.is_empty() {
                Ok(None)
            } else {
                txn.commit_entry_group(
                    cause,
                    Some(player),
                    &entering,
                    *tapped,
                    Some(player),
                    paid,
                    revealed,
                    vec![],
                )
                .map(Some)
            }
        } else {
            let mut occurrences = Vec::with_capacity(live.len());
            for object in &live {
                let owner = txn.state.rules.cards[&object.card].owner;
                occurrences.push(if choices.contains(&(*object, true)) {
                    ProposedEvent::Move {
                        object: *object,
                        destination: Zone::Command { owner },
                    }
                } else if to == Destination::OwnerLibraryTop {
                    ProposedEvent::PutOnTopOwnerLibrary { object: *object }
                } else {
                    ProposedEvent::Move {
                        object: *object,
                        destination: intended[object],
                    }
                });
            }
            let mut group = match occurrences.len() {
                0 => None,
                1 => Some(EventGroup::Occurrence {
                    proposed: occurrences.remove(0),
                }),
                // CR 401.4: the randomized order is the order the
                // cards are placed beneath the library, one batch.
                _ if to == Destination::OwnerLibraryBottomRandom => Some(EventGroup::Ordered {
                    children: occurrences
                        .into_iter()
                        .map(|proposed| EventGroup::Occurrence { proposed })
                        .collect(),
                }),
                _ => Some(EventGroup::Simultaneous { occurrences }),
            };
            // CR 701.24c: the object's owner shuffles even when the object
            // went elsewhere or had already left that zone.
            if to == Destination::OwnerLibraryShuffled {
                let mut children: Vec<_> = group.into_iter().collect();
                let mut owners = BTreeSet::new();
                for object in objects {
                    owners.insert(txn.state.rules.cards[&object.card].owner);
                }
                if let SetExpr::One {
                    object: Ref::Target { slot },
                } = &what
                    && objects.is_empty()
                    && txn.kernel_root()?.legal_targets.get(*slot as usize) == Some(&true)
                {
                    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
                    let target = *txn
                        .bound_object_target(entry, *slot as usize)
                        .ok_or("missing move target")?;
                    owners.insert(txn.state.rules.cards[&target.card].owner);
                }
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
                .map(|group| txn.commit_batch(cause, group))
                .transpose()
        }
    })?;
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
        // looked at (CR 701.20e) leaves no public knowledge.
        if task.publicly_reveals(movement.previous)
            && let Zone::Hand { owner } = movement.destination
        {
            rules_txn.remember_revealed_hand(owner, &[movement.successor])?;
        }
        // CR 608.2c: the actual result after replacement: an object
        // that went elsewhere was not moved "this way".
        if intended[&movement.previous] != movement.destination {
            continue;
        }
        if let Some(source) = linked_source {
            rules_txn.link_exile_return(
                source,
                movement.successor,
                actual.id.occurrence.clone(),
                to == Destination::ExileLinkedToSource,
            );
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
    let outcome = match (&what, movements.as_slice()) {
        (SetExpr::One { .. }, [movement]) => InstructionOutcome::Moved {
            movement: movement.clone(),
        },
        (SetExpr::One { object }, []) => match rules_txn.evaluated_object(task, object)? {
            Resolved::Present(target) => InstructionOutcome::ObjectNoLongerPresent { target },
            Resolved::Absent(_) => InstructionOutcome::Effect { actual: None },
        },
        _ => InstructionOutcome::SetMoved { movements },
    };
    rules_txn.complete_evaluated(task, Some(result), [outcome])
}
fn move_performable(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &Destination,
) -> Result<bool, String> {
    let Resolved::Present(objects) = txn.move_members(task, what)? else {
        return Ok(false);
    };
    let Destination::Battlefield { controller, .. } = to else {
        return Ok(!objects.is_empty());
    };
    let Resolved::Present(player) = txn.measured_player(task, controller)? else {
        return Ok(false);
    };
    if !txn.is_live(player) {
        return Ok(false);
    }
    for object in objects {
        if txn.may_enter_battlefield(object.card)?
            && txn
                .entry_hosts(object, Some(player))?
                .is_none_or(|hosts| !hosts.is_empty())
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn validate_moves(txn: &RulesTxn, task: &Task, progress: &StepProgress) -> Result<(), String> {
    let StepProgress::Moves {
        objects,
        remaining,
        choices,
        controller,
        hosts,
        paid,
        revealed,
    } = progress
    else {
        return Err("missing move progress".into());
    };
    let (node, _) = txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb() else {
        return Err("move progress outside a move".into());
    };
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let order: Vec<_> = txn.apnap_seats().collect();
    let position = |p: &PlayerId| order.iter().position(|q| q == p);
    let result = if let SetExpr::LiveResult { step, .. } = what {
        txn.read_step_result(task, *step)?
    } else {
        None
    };
    let captured = if matches!(what, SetExpr::Captured {}) {
        txn.resolution_capture(txn.kernel_root()?)?
    } else {
        &[]
    };
    let named = |object: &ObjectId| match what {
        SetExpr::Captured {} => captured
            .iter()
            .any(|member| member.card == object.card && member.incarnation == object.incarnation),
        SetExpr::One {
            object: Ref::Source,
        } => Some(*object) == entry.source,
        SetExpr::One {
            object: Ref::Target { slot },
        } => {
            txn.kernel_root()
                .is_ok_and(|f| f.legal_targets.get(*slot as usize) == Some(&true))
                && txn.bound_object_target(entry, *slot as usize) == Some(object)
        }
        SetExpr::One {
            object: Ref::BoundVar { id },
        } => {
            matches!(task.bindings.get(id), Some(Binding::Objects(members)) if members.as_slice() == [*object])
        }
        SetExpr::LiveResult { .. } => result.is_some_and(|result| {
            result
                .objects
                .iter()
                .any(|member| member.successor == Some(*object))
        }),
        SetExpr::Revealed { var, .. } => matches!(task.bindings.get(var),
                Some(Binding::Inspected { cards, .. }) if cards.contains(object)),
        _ => true,
    };
    let expected_controller = match to {
        Destination::Battlefield { controller, .. } => {
            match txn.measured_player(task, controller)? {
                Resolved::Present(player) => Some(player),
                Resolved::Absent(_) => return Err("move progress lost its controller".into()),
            }
        }
        _ => None,
    };
    let battlefield = expected_controller.is_some();
    if objects.is_empty()
        || objects.len() > txn.event_group_limit()
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || objects
            .iter()
            .any(|o| !txn.state.rules.cards.contains_key(&o.card) || !named(o))
        || remaining.iter().any(|(owner, object)| {
            !objects.contains(object)
                || txn.state.rules.cards[&object.card].owner != *owner
                || txn.state.rules.commanders.history(object.card).is_none()
                || choices.iter().any(|(chosen, _)| chosen == object)
        })
        || remaining
            .windows(2)
            .any(|w| position(&w[0].0) > position(&w[1].0))
        || choices.iter().any(|(object, _)| {
            !objects.contains(object) || txn.state.rules.commanders.history(object.card).is_none()
        })
        || choices
            .iter()
            .map(|(o, _)| o)
            .collect::<BTreeSet<_>>()
            .len()
            != choices.len()
        || *controller != expected_controller
        || (battlefield && !(remaining.is_empty() && choices.is_empty()))
        || (!battlefield
            && (remaining.is_empty()
                || !hosts.is_empty()
                || !paid.is_empty()
                || !revealed.is_empty()))
    {
        return Err("invalid move progress".into());
    }
    // CR 608.2c, 903.9b: the members were fixed as the step began and
    // are not read again; a departure (CR 800.4a) can end effects that
    // excluded a permanent, so the set's current matches may differ.
    // Each commander still present among them bound for a hand or
    // library is pending or already answered.
    if txn.commander_moves(objects, to).iter().any(|(_, object)| {
        !remaining.iter().any(|(_, pending)| pending == object)
            && !choices.iter().any(|(answered, _)| answered == object)
    }) {
        return Err("move progress omits a commander choice".into());
    }
    if let Some(player) = controller
        && txn.is_live(*player)
    {
        let entrants = txn.present_entrants(objects);
        txn.next_entry_question(*player, &entrants, hosts, paid, revealed, Some(*player))?;
    }
    Ok(())
}
