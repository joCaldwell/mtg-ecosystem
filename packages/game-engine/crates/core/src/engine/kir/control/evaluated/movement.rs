//! CR 400.3, 400.7, 608.2b-c, 608.2h, 903.9b: an evaluated zone change.
//! The members are read once as the step is performed; each goes to its
//! owner's zone, or enters under the mover's control (CR 110.2a). Entry
//! questions precede the move proposal. The batch settles the proposed
//! destinations together, including a commander's owner choice.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::faces::EnteringFace;
use mtg_contracts::kir::{Destination, EntryFace};

impl RulesTxn {
    /// CR 400.7, 608.2b: the live spell an announced stack slot names.
    #[inline]
    pub(in crate::engine) fn stack_spell_target(
        &self,
        frame: &Resolving,
        what: &SetExpr,
    ) -> Result<Option<&StackInstance>, String> {
        stack_spell_target(self, frame, what)
    }

    /// The destination zone of `object` for this step (CR 400.3).
    #[inline]
    pub(super) fn move_zone(&self, object: ObjectId, to: &Destination) -> Result<Zone, String> {
        move_zone(self, object, to)
    }

    /// The incarnation `object` still is, in the zone it was read from: a
    /// phased-out permanent is treated as though it does not exist (CR
    /// 702.26b) and an object that changed zones is a new one (CR 400.7).
    #[inline]
    fn move_member_present(&self, object: ObjectId, origin: MoveOrigin) -> bool {
        move_member_present(self, object, origin)
    }

    #[inline]
    fn move_event_successor_present(&self, id: ObjectId) -> bool {
        move_event_successor_present(self, id)
    }

    /// Whether the step's members are permanents, graveyard cards or its
    /// hand source card, by the audited `what`.
    #[inline]
    fn move_origin(&self, task: &Task, what: &SetExpr) -> Result<MoveOrigin, String> {
        move_origin(self, task, what)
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

    /// The next entry question for a suspended move (CR 303.4f, 614.12).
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
        hosts: &[(ObjectId, AttachmentHost)],
        paid: &[(ObjectId, bool)],
        revealed: &[(ObjectId, Option<ObjectId>)],
        orders: &[(PlayerId, Vec<ObjectId>)],
        block: u32,
    ) -> Result<(), String> {
        commit_moves(self, task, objects, hosts, paid, revealed, orders, block)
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

/// A set whose members a predicate names as the move is performed,
/// alone or as a union part (CR 608.2h).
fn reads_filter(what: &SetExpr) -> bool {
    what.parts()
        .iter()
        .any(|part| matches!(part, SetExpr::Matching { .. }))
}

fn move_zone(txn: &RulesTxn, object: ObjectId, to: &Destination) -> Result<Zone, String> {
    let owner = txn.state.rules.cards[&object.card].owner;
    Ok(match to {
        Destination::Exile { .. }
        | Destination::ExileUntilSourceLeaves
        | Destination::ExileLinkedToSource { .. } => Zone::Exile,
        Destination::OwnerHand => Zone::Hand { owner },
        Destination::OwnerLibraryTop
        | Destination::OwnerLibraryBottom
        | Destination::OwnerLibraryNth { .. }
        | Destination::OwnerLibraryBottomRandom
        | Destination::OwnerLibraryShuffled => Zone::Library { owner },
        Destination::OwnerGraveyard => Zone::Graveyard { owner },
        Destination::Battlefield { .. } | Destination::BattlefieldWithEffects { .. } => {
            Zone::Battlefield
        }
        Destination::OneTappedRestOwnerHand => {
            return Err("search destination outside a search".into());
        }
    })
}
/// The zone a move step's members are read in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MoveOrigin {
    Battlefield,
    Graveyard,
    Hand,
    /// CR 701.17c: cards picked from a mill's live result, each in the
    /// public zone its own move reached (graveyard, or face-up exile).
    Milled,
    Exile,
}
fn move_member_present(txn: &RulesTxn, object: ObjectId, origin: MoveOrigin) -> bool {
    txn.current(object).is_ok_and(|o| {
        o.id == object
            && match origin {
                MoveOrigin::Battlefield => o.present_on_battlefield(),
                MoveOrigin::Graveyard => matches!(o.zone, Zone::Graveyard { .. }),
                MoveOrigin::Hand => matches!(o.zone, Zone::Hand { .. }),
                MoveOrigin::Exile => o.zone == Zone::Exile,
                MoveOrigin::Milled => {
                    matches!(o.zone, Zone::Graveyard { .. })
                        || (o.zone == Zone::Exile && o.exiled_face_down.is_none())
                }
            }
    })
}
fn move_event_successor_present(txn: &RulesTxn, id: ObjectId) -> bool {
    txn.current(id).is_ok_and(|row| {
        row.present_on_battlefield()
            || ((matches!(row.zone, Zone::Graveyard { .. })
                || row.zone == Zone::Exile && row.exiled_face_down.is_none())
                && !txn.state.rules.tokens.contains_key(&id.card))
    })
}
fn move_origin(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<MoveOrigin, String> {
    // CR 113.6, 400.7, 702.49a: an ability that functions from its card's
    // hand moves that card only while it is the same object there.
    if let SetExpr::One {
        object: Ref::Source,
    } = what
        && txn
            .entry(txn.kernel_root()?.stack_id)?
            .source_facts
            .as_ref()
            .is_some_and(|fact| matches!(fact.zone, Zone::Hand { .. }))
    {
        return Ok(MoveOrigin::Hand);
    }
    if matches!(
        what,
        SetExpr::Matching {
            zone: ZoneExpr::Hand { .. },
            ..
        }
    ) {
        return Ok(MoveOrigin::Hand);
    }
    if let Some(origin) = picked_from(txn, task, what)? {
        return Ok(origin);
    }
    Ok(if moves_graveyard_cards(txn, task, what)? {
        MoveOrigin::Graveyard
    } else {
        MoveOrigin::Battlefield
    })
}
/// CR 608.2d, 701.17c: where the cards are that an enclosing choice took from
/// a mill's live result or from exiled ones (CR 607.2a).
fn picked_from(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<Option<MoveOrigin>, String> {
    let SetExpr::Pool {
        pool: Ref::BoundVar { id },
    } = what
    else {
        return Ok(None);
    };
    let mut binder = task.clone();
    while binder.path.pop().is_some() {
        if let Node::Choose { var, domain, .. } = txn.node_at(&binder)?.0
            && var == id
        {
            let ChoiceDomain::Objects { set, .. } = domain else {
                return Ok(None);
            };
            return Ok(match set {
                SetExpr::LinkedExile { .. }
                | SetExpr::Past {
                    reached: Some(ZoneExpr::Exile),
                    ..
                } => Some(MoveOrigin::Exile),
                SetExpr::Past {
                    of: Past::Kept { id },
                    reached: None,
                    ..
                } => matches!(txn.kept_verb(&binder, *id)?, Some(Verb::Mill { .. }))
                    .then_some(MoveOrigin::Milled),
                _ => None,
            });
        }
    }
    Ok(None)
}
fn moves_graveyard_cards(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<bool, String> {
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
        // CR 113.6m, 400.7: an ability that functions from its card's
        // graveyard moves that card only while it is the same object there.
        SetExpr::One {
            object: Ref::Source,
        } => txn
            .entry(txn.kernel_root()?.stack_id)?
            .source_facts
            .as_ref()
            .is_some_and(|fact| matches!(fact.zone, Zone::Graveyard { .. })),
        // CR 400.7f: an Aura's successor is found only in its owner's graveyard.
        SetExpr::One {
            object: Ref::SourceSuccessor,
        } => true,
        SetExpr::Targets { slots } => {
            let Some(slot) = slots.first() else {
                return Ok(false);
            };
            return graveyard_target(*slot as usize);
        }
        SetExpr::Matching { zone, .. } => {
            matches!(zone, ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. })
        }
        // CR 400.7e, 603.7c: a taken successor card of a death.
        SetExpr::Past { of, .. } if let Some(taken) = taken_past(txn, *of)? => {
            taken.live(txn).any(|id| {
                txn.current(id)
                    .is_ok_and(|o| matches!(o.zone, Zone::Graveyard { .. }))
            })
        }
        // CR 608.2d: the cards an enclosing object choice took, from the
        // zone that choice read.
        SetExpr::Pool {
            pool: Ref::BoundVar { id },
        } => {
            if let Some(zone) = txn.counted_zone(task, *id)? {
                return Ok(matches!(zone, Zone::Graveyard { .. }));
            }
            let mut binder = task.clone();
            while binder.path.pop().is_some() {
                if let Node::Choose {
                    var,
                    domain: ChoiceDomain::Objects { set, .. },
                    ..
                } = txn.node_at(&binder)?.0
                    && var == id
                {
                    return match set {
                        SetExpr::Matching { .. } | SetExpr::Targets { .. } => {
                            moves_graveyard_cards(txn, &binder, set)
                        }
                        _ => Ok(false),
                    };
                }
            }
            false
        }
        _ => false,
    })
}
/// CR 400.7, 608.2b: the live spell named by the announced slot. The
/// checked owner-hand Move and a resolved change on a spell read this arm
/// of a target as an object.
fn stack_spell_target<'a>(
    txn: &'a RulesTxn,
    frame: &Resolving,
    what: &SetExpr,
) -> Result<Option<&'a StackInstance>, String> {
    let SetExpr::One {
        object: Ref::Target { slot },
    } = what
    else {
        return Ok(None);
    };
    let slot = *slot as usize;
    let invocation = txn.entry(frame.stack_id)?;
    let Some(target) = txn.bound_stack_target(invocation, slot) else {
        return Ok(None);
    };
    if frame.legal_targets.get(slot) != Some(&true) {
        return Ok(None);
    }
    Ok(txn.state.rules.stack.iter().find(|entry| {
        entry.id == *target
            && entry.kind.is_spell()
            && entry
                .source
                .is_some_and(|source| txn.zone(source) == Some(Zone::Stack))
    }))
}
/// CR 701.40a, 701.40e, 701.62a: the card a manifesting `ForEach` binds,
/// when `what` is that member: one card of an unshown library prefix, or
/// the card a manifest dread chose among those its actor looked at. Checked
/// KIR moves no other inspected member by itself.
fn manifest_member(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<Option<ObjectId>, String> {
    let SetExpr::One {
        object: Ref::BoundVar { id },
    } = what
    else {
        return Ok(None);
    };
    let mut binder = task.clone();
    while binder.path.pop().is_some() {
        if let Node::ForEach {
            var,
            over:
                Domain::Objects {
                    set: SetExpr::Revealed { var: pool, .. },
                },
            ..
        } = txn.node_at(&binder)?.0
            && var == id
            && matches!(task.bindings.get(pool), Some(Binding::Inspected { .. }))
            && let Some(Binding::Objects(members)) = task.bindings.get(id)
            && let [member] = members.as_slice()
        {
            return Ok(Some(*member));
        }
    }
    Ok(None)
}

/// CR 400.7: a manifested card is still the card in its owner's library.
fn manifest_member_present(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(|o| o.id == object && matches!(o.zone, Zone::Library { .. }))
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
                role: role @ mtg_contracts::kir::EventObjectRole::ZoneChangeSuccessor,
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
        } => {
            txn.kernel_set(frame, zone, &super::super::bound_values(task, filter)?)?
                .0
        }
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
                !(matches!(origin, MoveOrigin::Graveyard | MoveOrigin::Milled)
                    && txn.state.rules.tokens.contains_key(&id.card))
                    && txn.move_member_present(*id, origin)
            })
            .collect(),
    ))
}
/// CR 702.35a: the source move into its owner's graveyard, which the
/// checker admits only for an exile-functioning trigger's own card.
fn exiled_source_move(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<bool, String> {
    Ok(matches!(
        what,
        SetExpr::One {
            object: Ref::Source
        }
    ) && matches!(
        txn.node_at(task)?.0.verb(),
        Some(Verb::Move {
            to: Destination::OwnerGraveyard,
            ..
        })
    ))
}
/// CR 400.7: still that exiled object; a card cast or returned to exile
/// is a new one.
fn exiled_present(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(|o| o.id == object && o.zone == Zone::Exile)
}
/// CR 607.2a, 400.7: the cards linked to the resolving object's source.
fn linked_members(txn: &RulesTxn) -> Result<Vec<ObjectId>, String> {
    Ok(txn.linked_cards(txn.entry(txn.kernel_root()?.stack_id)?.source_id()?))
}
/// [`linked_members`] matching `filter`, read as cards in exile (CR 406.3).
pub(super) fn linked_matching(
    txn: &RulesTxn,
    task: &Task,
    filter: &Pred,
) -> Result<Vec<ObjectId>, String> {
    let mut members = linked_members(txn)?;
    let Resolved::Present(filter) = txn.measured_filter(task, filter)? else {
        return Ok(vec![]);
    };
    let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    members.retain(|id| {
        txn.current(*id).is_ok_and(|object| {
            filter.is_empty()
                || crate::query::matches_pred(&txn.object_facts(object), you, &filter).is_yes()
        })
    });
    Ok(members)
}

/// CR 712.11: the face a battlefield move brings its cards in with.
fn entering_face(to: &Destination) -> EnteringFace {
    match to {
        Destination::Battlefield {
            face: EntryFace::Transformed,
            ..
        } => EnteringFace::Transformed,
        _ => EnteringFace::Front,
    }
}
fn present_entrants(txn: &RulesTxn, objects: &[ObjectId]) -> Vec<ObjectId> {
    objects
        .iter()
        .copied()
        .filter(|o| txn.current(*o).is_ok() && txn.is_live(txn.state.rules.cards[&o.card].owner))
        .collect()
}
/// CR 110.2a: the player the move names controls the entrant.
fn move_controller(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
) -> Result<Option<Resolved<PlayerId>>, String> {
    Ok(match to {
        Destination::Battlefield { controller, .. }
        | Destination::BattlefieldWithEffects { controller, .. } => {
            Some(txn.measured_player(task, controller)?)
        }
        _ => None,
    })
}

/// CR 110.2a, 608.2f: a move distributed over its members (the owner
/// return of a captured set) moves them all as one set in one event, each
/// under its owner's control. The set it reads, if so.
fn owner_return(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<Option<SetExpr>, String> {
    Ok(match txn.object_action_scope(task)? {
        Some((var, set)) if matches!(what, SetExpr::One { object: Ref::BoundVar { id } } if *id == var) => {
            Some(set.clone())
        }
        _ => None,
    })
}

/// The next entry question of a battlefield move and who answers it: the
/// mover, or in an owner return each entrant's owner, owners in APNAP
/// order (CR 101.4, 110.2a). A later owner has no answer before an
/// earlier owner's last one.
#[allow(clippy::too_many_arguments)]
fn entry_question(
    txn: &RulesTxn,
    task: &Task,
    mover: PlayerId,
    objects: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
) -> Result<Option<(PlayerId, EntryQuestion)>, String> {
    let entrants = txn.present_entrants(objects);
    // CR 800.4a: what was answered for a card that left goes with it.
    let enters = |object: &ObjectId| entrants.contains(object);
    let hosts: Vec<_> = hosts.iter().filter(|(o, _)| enters(o)).copied().collect();
    let paid: Vec<_> = paid.iter().filter(|(o, _)| enters(o)).copied().collect();
    let revealed: Vec<_> = (revealed.iter().filter(|(o, _)| enters(o)).copied()).collect();
    let (node, _) = txn.node_at(task)?;
    let (owners, entering) = match node.verb() {
        Some(Verb::Move { what, to }) => {
            (owner_return(txn, task, what)?.is_some(), entering_face(to))
        }
        _ => (false, EnteringFace::Front),
    };
    if !owners {
        if !txn.is_live(mover) {
            return Ok(None);
        }
        return Ok(txn
            .next_entry_question(
                mover,
                &entrants,
                &hosts,
                &paid,
                &revealed,
                Some(mover),
                entering,
            )?
            .map(|question| (mover, question)));
    }
    let mut asked = None;
    for owner in txn.apnap_seats().collect::<Vec<_>>() {
        let owns = |object: &ObjectId| txn.state.rules.cards[&object.card].owner == owner;
        let found: Vec<_> = entrants.iter().copied().filter(owns).collect();
        let hosts: Vec<_> = hosts.iter().filter(|(o, _)| owns(o)).copied().collect();
        let paid: Vec<_> = paid.iter().filter(|(o, _)| owns(o)).copied().collect();
        let revealed: Vec<_> = revealed.iter().filter(|(o, _)| owns(o)).copied().collect();
        if asked.is_some() {
            if !hosts.is_empty() || !paid.is_empty() || !revealed.is_empty() {
                return Err("owner entry answers out of APNAP order".into());
            }
            continue;
        }
        asked = txn
            .next_entry_question(owner, &found, &hosts, &paid, &revealed, None, entering)?
            .map(|question| (owner, question));
    }
    Ok(asked)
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

fn move_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Moves {
        objects,
        controller,
        hosts,
        paid,
        revealed,
        orders,
    }) = &task.stage
    else {
        return Ok(None);
    };
    if controller.is_none() {
        return Ok(next_library_order(txn, task, objects, orders)?.map(
            |(owner, cards, reason)| {
                let count = cards.len() as u32;
                let candidates = cards
                    .into_iter()
                    .map(|object| Candidate::Object { object })
                    .collect();
                txn.order(owner, reason, candidates, count)
            },
        ));
    }
    let Some(mover) = *controller else {
        return Ok(None);
    };
    Ok(
        entry_question(txn, task, mover, objects, hosts, paid, revealed)?
            .map(|(player, question)| txn.entry_question_decision(player, question)),
    )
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
    order_library_entrants(rules_txn, &to, &mut live, orders)?;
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
        if let Destination::Battlefield {
            controller,
            face: EntryFace::FaceDown(entry),
            ..
        } = &to
        {
            let Resolved::Present(player) = txn.measured_player(task, controller)? else {
                return Err("battlefield move lost its controller".into());
            };
            if live.is_empty() {
                return Ok(None);
            }
            crate::engine::face_down::commit_entry(txn, cause, player, entry, &live).map(Some)
        } else if owners.is_some() {
            // CR 110.2a, 608.2f: one event; each entrant under its owner.
            let Destination::Battlefield {
                tapped, attacking, ..
            } = &to
            else {
                return Err("owner return outside the battlefield".into());
            };
            let attacking = txn.evaluated_entry_attack(task, attacking.as_ref())?;
            let entering = txn.search_entrants(&live, hosts, None, entering_face(&to))?;
            if entering.is_empty() {
                Ok(None)
            } else {
                txn.commit_entry_group(
                    cause,
                    None,
                    &entering,
                    (*tapped, attacking, entering_face(&to)),
                    &[],
                    None,
                    paid,
                    revealed,
                    vec![],
                )
                .map(Some)
            }
        } else if let Some(controller) = move_controller(txn, task, &to)? {
            let (tapped, attacking) = match &to {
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
            let entering = txn.search_entrants(&live, hosts, Some(player), entering_face(&to))?;
            if entering.is_empty() {
                Ok(None)
            } else {
                txn.commit_entry_group(
                    cause,
                    Some(player),
                    &entering,
                    (tapped, attacking, entering_face(&to)),
                    &counters,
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
                occurrences.push(match library_depth(&to) {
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
                _ if to == Destination::OwnerLibraryBottomRandom => Some(EventGroup::Ordered {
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
            if to == Destination::OwnerLibraryShuffled {
                let mut children: Vec<_> = group.into_iter().collect();
                let owners = shuffle_owners(txn, task, &what)?;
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
                .map(|group| match &to {
                    Destination::Exile { counters, .. } => crate::engine::kir::commit_exile_moves(
                        txn, cause, group, &live, counters, &face_down,
                    ),
                    Destination::ExileLinkedToSource { face_down: true } => {
                        crate::engine::kir::commit_exile_moves(
                            txn,
                            cause,
                            group,
                            &live,
                            &[],
                            &face_down,
                        )
                    }
                    _ => txn.commit_batch(cause, group),
                })
                .transpose()
        }
    })?;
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
    let outcome = match (&what, movements.as_slice()) {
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

/// CR 603.7c: the entry of an earlier step when the resolving trigger took it.
fn taken_past(txn: &RulesTxn, of: Past) -> Result<Option<&Taken>, String> {
    of.kept_id()
        .map_or(Ok(None), |id| txn.taken_entry(txn.kernel_root()?, id))
}

/// CR 400.7, 608.2c: the members still where the step read them, owned by
/// a player in the game (CR 800.4a).
fn surviving_move_members(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    objects: &[ObjectId],
) -> Result<Vec<ObjectId>, String> {
    let origin = txn.move_origin(task, what)?;
    let spell = stack_spell_target(txn, txn.kernel_root()?, what)?.and_then(|spell| spell.source);
    let manifested = manifest_member(txn, task, what)?;
    let exiled_source = exiled_source_move(txn, task, what)?;
    let taken = match what {
        SetExpr::Past { of, .. } => taken_past(txn, *of)?,
        _ => None,
    };
    let captured = match what {
        _ if let Some(member) = manifested => vec![member],
        _ if let Some(taken) = taken => taken.live(txn).collect(),
        SetExpr::One {
            object: Ref::BoundVar { .. },
        } => txn.taken_members()?,
        SetExpr::LinkedExile { .. } => linked_members(txn)?,
        _ => vec![],
    };
    Ok(objects
        .iter()
        .copied()
        .filter(|o| {
            (match what {
                _ if taken.is_some() => captured.contains(o),
                SetExpr::Past {
                    reached: Some(ZoneExpr::Exile),
                    ..
                } => txn
                    .current(*o)
                    .is_ok_and(|object| object.zone == Zone::Exile),
                // CR 400.7: still where it was inspected.
                SetExpr::Revealed { .. } => txn.current(*o).is_ok_and(|object| {
                    matches!(object.zone, Zone::Library { .. } | Zone::Hand { .. })
                }),
                _ if manifested.is_some() => {
                    captured.contains(o) && manifest_member_present(txn, *o)
                }
                SetExpr::One {
                    object: Ref::BoundVar { .. },
                }
                | SetExpr::LinkedExile { .. } => captured.contains(o),
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: kir::EventObjectRole::ZoneChangeSuccessor,
                        },
                } => txn.move_event_successor_present(*o),
                SetExpr::One {
                    object: Ref::Target { .. },
                } if spell.is_some() => spell == Some(*o),
                // CR 400.7, 702.35a: an exile ability's card while it is
                // still that exiled object.
                _ if exiled_source => exiled_present(txn, *o),
                _ => txn.move_member_present(*o, origin),
            }) && txn.is_live(txn.state.rules.cards[&o.card].owner)
        })
        .collect())
}

/// CR 401.4: an owner's members already in their library, in its current
/// order, for a move to the top or bottom of that library.
fn library_members(txn: &RulesTxn, owner: PlayerId, live: &[ObjectId]) -> Vec<ObjectId> {
    let library = txn.state.rules.libraries.get(&owner);
    library
        .into_iter()
        .flatten()
        .filter_map(|card| {
            live.iter().copied().find(|o| {
                o.card == *card
                    && txn.state.rules.cards[&o.card].owner == owner
                    && txn.zone(*o) == Some(Zone::Library { owner })
            })
        })
        .collect()
}

/// Each owner with the cards they order, in APNAP order (CR 401.4).
type LibraryOrders = Vec<(PlayerId, Vec<ObjectId>)>;

/// CR 401.7: how far from the top of its owner's library `to` puts a card,
/// if it counts from there. The top is 1.
fn library_depth(to: &Destination) -> Option<u32> {
    match to {
        Destination::OwnerLibraryTop => Some(1),
        Destination::OwnerLibraryNth { depth } => Some(*depth),
        _ => None,
    }
}

/// CR 401.4: put `live`, cards entering their owners' libraries at one
/// place, in the order each owner chose, as one event commits them: each
/// card counted from the top goes above the one before it, and each card
/// put on the bottom beneath it.
fn order_library_entrants(
    txn: &RulesTxn,
    to: &Destination,
    live: &mut [ObjectId],
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<(), String> {
    let counted = library_depth(to).is_some();
    if live.len() < 2 || !counted && *to != Destination::OwnerLibraryBottom {
        return Ok(());
    }
    // Only one merged permanent's cards enter together, and they share an
    // owner (CR 731.3c).
    let owner = txn.state.rules.cards[&live[0].card].owner;
    let ordered = orders
        .iter()
        .find(|(answered, _)| *answered == owner)
        .map(|(_, ordered)| ordered)
        .filter(|ordered| RulesTxn::same_cards(live, ordered))
        .ok_or("missing order of the cards entering a library")?;
    live.copy_from_slice(ordered);
    if counted {
        live.reverse();
    }
    Ok(())
}

/// The owners, in APNAP order, who order two or more cards for this move
/// (CR 401.4, 800.4a), with the cards to order: the ones already in their
/// library, or the ones a merged permanent became (CR 731.3c).
fn library_orders_owed(
    txn: &RulesTxn,
    task: &Task,
    objects: &[ObjectId],
) -> Result<Option<(Reason<Rules>, LibraryOrders)>, String> {
    let (node, _) = txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb() else {
        return Err("missing admitted move".into());
    };
    let reason = match to {
        Destination::OwnerLibraryTop | Destination::OwnerLibraryNth { .. } => {
            Reason::OrderLibraryTop
        }
        Destination::OwnerLibraryBottom => Reason::OrderLibraryBottom,
        _ => return Ok(None),
    };
    let live = surviving_move_members(txn, task, what, objects)?;
    let departed = matches!(
        what,
        SetExpr::One {
            object: Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor,
            },
        }
    );
    let cards = |owner| {
        if !departed {
            return library_members(txn, owner, &live);
        }
        let owned = |o: &ObjectId| txn.state.rules.cards[&o.card].owner == owner;
        live.iter().copied().filter(owned).collect()
    };
    Ok(Some((
        reason,
        txn.apnap_players()
            .into_iter()
            .map(|owner| (owner, cards(owner)))
            .filter(|(_, cards)| cards.len() > 1)
            .collect(),
    )))
}

/// An owner, the cards they order and the question's reason.
type LibraryOrderQuestion = (PlayerId, Vec<ObjectId>, Reason<Rules>);

/// The next owner's order question for this move, if any (CR 401.4).
fn next_library_order(
    txn: &RulesTxn,
    task: &Task,
    objects: &[ObjectId],
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<Option<LibraryOrderQuestion>, String> {
    let Some((reason, owed)) = library_orders_owed(txn, task, objects)? else {
        return Ok(None);
    };
    Ok(owed
        .into_iter()
        .find(|(owner, _)| orders.iter().all(|(answered, _)| answered != owner))
        .map(|(owner, cards)| (owner, cards, reason)))
}

/// CR 400.7, 401.4: members already in their owner's library become one
/// placement per owner, in APNAP order, and leave `live`. Members from
/// other zones keep their zone change.
fn library_placements(
    txn: &RulesTxn,
    to: &Destination,
    live: &mut Vec<ObjectId>,
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<Vec<ProposedEvent>, String> {
    let (end, random) = match to {
        Destination::OwnerLibraryTop => (LibraryEnd::Top, false),
        Destination::OwnerLibraryBottom => (LibraryEnd::Bottom, false),
        Destination::OwnerLibraryBottomRandom => (LibraryEnd::Bottom, true),
        _ => return Ok(vec![]),
    };
    let mut placements = Vec::new();
    for owner in txn.apnap_players() {
        let in_library = library_members(txn, owner, live);
        if in_library.is_empty() {
            continue;
        }
        if live
            .iter()
            .any(|o| txn.state.rules.cards[&o.card].owner == owner && !in_library.contains(o))
        {
            return Err("library placement mixed with a zone change".into());
        }
        let cards = if random {
            // The placement draws the random order once (CR 401.4).
            live.iter()
                .copied()
                .filter(|o| in_library.contains(o))
                .collect()
        } else if in_library.len() == 1 {
            in_library.clone()
        } else {
            let (_, ordered) = orders
                .iter()
                .find(|(answered, _)| *answered == owner)
                .ok_or("missing library order")?;
            if !RulesTxn::same_cards(&in_library, ordered) {
                return Err("stale library order".into());
            }
            ordered.clone()
        };
        live.retain(|o| !in_library.contains(o));
        placements.push(ProposedEvent::PlaceInLibrary {
            owner,
            cards,
            end,
            random,
        });
    }
    Ok(placements)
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
    let Some(controller) = move_controller(txn, task, to)? else {
        return Ok(!objects.is_empty());
    };
    let Resolved::Present(player) = controller else {
        return Ok(false);
    };
    if !txn.is_live(player) {
        return Ok(false);
    }
    // CR 701.40a, 708.3: the printed face cannot restrict entry.
    if matches!(
        to,
        Destination::Battlefield {
            face: EntryFace::FaceDown(_),
            ..
        }
    ) {
        return Ok(!objects.is_empty());
    }
    for object in objects {
        if let Some(entrant) = faces::entrant(txn, object, entering_face(to))?
            && txn
                .entry_hosts(entrant, Some(player))?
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
        controller,
        hosts,
        paid,
        revealed,
        orders,
    } = progress
    else {
        return Err("missing move progress".into());
    };
    let (node, _) = txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb() else {
        return Err("move progress outside a move".into());
    };
    let owners = owner_return(txn, task, what)?;
    let what = owners.as_ref().unwrap_or(what);
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let result = match what.kept_id() {
        Some(id) => txn.kept_result(task, id)?,
        None => None,
    };
    let taken = match what {
        SetExpr::Past { of, .. } => taken_past(txn, *of)?,
        _ => None,
    };
    let linked = if matches!(what, SetExpr::LinkedExile { .. }) {
        linked_members(txn)?
    } else {
        vec![]
    };
    // Only an unfiltered hand or graveyard can suspend a shuffle. Concession
    // can remove frozen members but cannot add a card to that zone.
    if *to == Destination::OwnerLibraryShuffled {
        if !reads_filter(what) {
            return Err("unexpected shuffle progress".into());
        }
        if let Resolved::Present(current) = txn.move_members(task, what)?
            && !current
                .iter()
                .eq(objects.iter().filter(|id| txn.current(**id).is_ok()))
        {
            return Err("invalid frozen shuffle members".into());
        }
    }
    let named = |object: &ObjectId| match what {
        // CR 712.15: transforming since keeps the incarnation.
        _ if let Some(taken) = taken => taken
            .members()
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
        SetExpr::Past { .. } => result.as_ref().is_some_and(|result| {
            result.objects.iter().any(|member| {
                member.destination.is_none() && member.prior == *object
                    || (member.arrivals()).any(|arrival| arrival.successor == *object)
            })
        }),
        SetExpr::Revealed { var, .. } => matches!(task.bindings.get(var),
                Some(Binding::Inspected { cards, .. }) if cards.contains(object)),
        SetExpr::LinkedExile { .. } => linked.contains(object),
        // CR 400.7e: the card the event object became, and only it.
        SetExpr::One {
            object:
                Ref::EventObject {
                    role: role @ mtg_contracts::kir::EventObjectRole::ZoneChangeSuccessor,
                },
        } => entry
            .kind
            .event_binding()
            .is_ok_and(|binding| binding.live_objects(txn, *role).contains(object)),
        _ => true,
    };
    if objects.is_empty()
        || objects.len() > txn.event_group_limit()
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || objects
            .iter()
            .any(|o| !txn.state.rules.cards.contains_key(&o.card) || !named(o))
    {
        return Err("invalid move progress".into());
    }
    if owners.is_some() {
        // CR 101.4: the owner asked is the APNAP-first owner still owed. CR
        // 800.4a: a departure can take that owner, or the last host for their
        // Aura, and leave a later owner first.
        let asked = match controller {
            Some(mover) => entry_question(txn, task, *mover, objects, hosts, paid, revealed)?,
            None => return Err("missing entry controller".into()),
        };
        let mut seats = txn.state.rules.original_seating.iter();
        let departed = seats.any(|&seat| !txn.is_live(seat));
        let stale = |owner| Some(owner) != *controller && !departed;
        if !orders.is_empty() || asked.is_some_and(|(owner, _)| stale(owner)) {
            return Err("invalid owner return progress".into());
        }
        return Ok(());
    }
    match (move_controller(txn, task, to)?, controller) {
        (Some(intended), Some(controller)) if orders.is_empty() => {
            if intended != Resolved::Present(*controller) {
                return Err("invalid move controller".into());
            }
            if txn.is_live(*controller) {
                let entrants = txn.present_entrants(objects);
                txn.next_entry_question(
                    *controller,
                    &entrants,
                    hosts,
                    paid,
                    revealed,
                    Some(*controller),
                    entering_face(to),
                )?;
            }
        }
        (Some(_), None) => {
            return Err("missing entry controller".into());
        }
        (_, None) if !hosts.is_empty() || !paid.is_empty() || !revealed.is_empty() => {
            return Err("entry questions outside a battlefield move".into());
        }
        (_, None) => validate_library_orders(txn, task, what, objects, orders)?,
        _ => return Err("entry questions outside a battlefield move".into()),
    }
    Ok(())
}

/// CR 401.4, 800.4a: the stored orders are the answers of a strict APNAP
/// prefix of the owners still in the game who owe one, each a permutation
/// of that owner's cards. A set is installed only to ask or to resume.
fn validate_library_orders(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    objects: &[ObjectId],
    orders: &[(PlayerId, Vec<ObjectId>)],
) -> Result<(), String> {
    let invalid = || "invalid library order progress".to_owned();
    let owed = library_orders_owed(txn, task, objects)?
        .map(|(_, owed)| owed)
        .unwrap_or_default();
    let seat = |player: PlayerId| txn.apnap_seats().position(|p| p == player);
    if orders.iter().any(|(owner, _)| owner.0 >= 4)
        || !orders
            .windows(2)
            .all(|pair| seat(pair[0].0) < seat(pair[1].0))
    {
        return Err(invalid());
    }
    let answered: Vec<_> = orders
        .iter()
        .filter(|(owner, _)| txn.is_live(*owner))
        .collect();
    if answered.len() > owed.len()
        || answered
            .iter()
            .zip(&owed)
            .any(|((owner, ordered), (expected, cards))| {
                owner != expected || !RulesTxn::same_cards(cards, ordered)
            })
        // Only a Matching set or an owed order makes this progress, unless
        // a member has since left the game with its owner (CR 800.4a).
        || (orders.is_empty()
            && owed.is_empty()
            && !reads_filter(what)
            && objects.iter().all(|object| txn.current(*object).is_ok()))
    {
        return Err(invalid());
    }
    Ok(())
}
