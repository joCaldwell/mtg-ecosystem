//! Move origin classification, presence checks, stack/linked/manifest sources, and surviving members.

use mtg_contracts::kir::{
    self, ChoiceDomain, Destination, Domain, EntryFace, Node, Past, Ref, Resolved, SetExpr, Verb,
    ZoneExpr,
};

use super::super::super::{Binding, Task};
use super::super::Taken;
use super::library::library_depth;
use crate::engine::{
    AttachmentHost, Object, ObjectId, PlayerId, ProposedEvent, Resolving, RulesTxn, StackInstance,
    TargetUse, Zone, faces::EnteringFace, kir::EntryTerms,
};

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
    /// The event that puts `object` where `to` says.
    pub(in crate::engine) fn moving_event(
        &self,
        object: ObjectId,
        to: &Destination,
    ) -> Result<ProposedEvent, String> {
        Ok(match library_depth(to) {
            Some(depth) => ProposedEvent::PutInOwnerLibrary { object, depth },
            None => ProposedEvent::Move {
                object,
                destination: move_zone(self, object, to)?,
            },
        })
    }

    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn move_zone(
        &self,
        object: ObjectId,
        to: &Destination,
    ) -> Result<Zone, String> {
        move_zone(self, object, to)
    }

    /// The incarnation `object` still is, in the zone it was read from: a
    /// phased-out permanent is treated as though it does not exist (CR
    /// 702.26b) and an object that changed zones is a new one (CR 400.7).
    #[inline]
    pub(super) fn move_member_present(&self, object: ObjectId, origin: MoveOrigin) -> bool {
        move_member_present(self, object, origin)
    }

    #[inline]
    pub(super) fn move_event_successor_present(&self, id: ObjectId) -> bool {
        move_event_successor_present(self, id)
    }

    /// Whether the step's members are permanents, graveyard cards or its
    /// hand source card, by the audited `what`.
    #[inline]
    pub(super) fn move_origin(&self, task: &Task, what: &SetExpr) -> Result<MoveOrigin, String> {
        move_origin(self, task, what)
    }

    /// CR 110.2a, 614.12: the incoming controller answers entry questions.
    #[inline]
    pub(super) fn present_entrants(&self, objects: &[ObjectId]) -> Vec<ObjectId> {
        present_entrants(self, objects)
    }
}

/// A set whose members a predicate names as the move is performed,
/// alone or as a union part (CR 608.2h).
pub(super) fn reads_filter(what: &SetExpr) -> bool {
    what.parts()
        .iter()
        .any(|part| matches!(part, SetExpr::Matching { .. }))
}

fn move_zone(txn: &RulesTxn, object: ObjectId, to: &Destination) -> Result<Zone, String> {
    let owner = txn.state.rules.cards[&object.card].owner;
    Ok(match to {
        Destination::Exile { .. } | Destination::ExileUntilSourceLeaves => Zone::Exile,
        Destination::OwnerHand => Zone::Hand { owner },
        Destination::Library { .. } => Zone::Library { owner },
        Destination::OwnerGraveyard => Zone::Graveyard { owner },
        Destination::Command => Zone::Command { owner },
        Destination::Battlefield { .. } => Zone::Battlefield,
    })
}

/// The zone a move step's members are read in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MoveOrigin {
    Battlefield,
    Graveyard,
    /// CR 601.2c: the exact set of zones in the target declaration.
    Target(mtg_contracts::TargetZones),
    /// CR 400.7: the source of the exact targeted stack instance, if live.
    Spell(Option<ObjectId>),
    Hand,
    Library,
    /// CR 400.7j, 608.2c: what an earlier step acted on, wherever that step
    /// left it. Any further move would have made it a new object.
    Result,
    Exile,
    Command,
}

fn move_member_present(txn: &RulesTxn, object: ObjectId, origin: MoveOrigin) -> bool {
    txn.current(object).is_ok_and(|o| {
        o.id == object
            && match origin {
                MoveOrigin::Battlefield => o.present_on_battlefield(),
                MoveOrigin::Graveyard => matches!(o.zone, Zone::Graveyard { .. }),
                MoveOrigin::Spell(spell) => spell == Some(object),
                MoveOrigin::Target(zones) => {
                    zones.battlefield && o.present_on_battlefield()
                        || !txn.state.rules.tokens.contains_key(&object.card)
                            && (zones.graveyard && matches!(o.zone, Zone::Graveyard { .. })
                                || zones.exile
                                    && o.zone == Zone::Exile
                                    && o.exiled_face_down.is_none())
                }
                MoveOrigin::Hand => matches!(o.zone, Zone::Hand { .. }),
                MoveOrigin::Library => matches!(o.zone, Zone::Library { .. }),
                MoveOrigin::Exile => o.zone == Zone::Exile,
                MoveOrigin::Command => matches!(o.zone, Zone::Command { .. }),
                // CR 111.8: a token that left the battlefield can't move.
                MoveOrigin::Result => {
                    o.present_on_battlefield()
                        || (o.zone != Zone::Battlefield
                            && !txn.state.rules.tokens.contains_key(&object.card))
                }
            }
    })
}

/// Checked in debug builds: a move leaves out only what is gone. An object that
/// is still the same one has not moved (CR 400.7), so leaving it out means it
/// was looked for in the wrong zone, and the player would see nothing happen.
pub(super) fn passed_over_only_gone(txn: &RulesTxn, found: &[ObjectId], kept: &[ObjectId]) -> bool {
    found.iter().filter(|id| !kept.contains(id)).all(|id| {
        !move_member_present(txn, *id, MoveOrigin::Result)
            || !txn.is_live(txn.state.rules.cards[&id.card].owner)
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
    if let SetExpr::Matching { zone, .. } = what {
        match zone {
            ZoneExpr::Hand { .. } => return Ok(MoveOrigin::Hand),
            ZoneExpr::Library { .. } => return Ok(MoveOrigin::Library),
            ZoneExpr::Exile => return Ok(MoveOrigin::Exile),
            _ => {}
        }
    }
    if matches!(
        what,
        SetExpr::Past {
            of: Past::Step { .. },
            ..
        }
    ) || what.event_cards()
    {
        return Ok(MoveOrigin::Result);
    }
    if let Some(origin) = picked_from(txn, task, what)? {
        return Ok(origin);
    }
    public_origin(txn, task, what)
}

/// CR 608.2d, 701.17c: where the cards are that an enclosing choice took from
/// a hand, the command zone, an earlier step's result or exiled cards (CR 607.2a).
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
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { .. },
                    ..
                } => Some(MoveOrigin::Hand),
                SetExpr::Matching {
                    zone: ZoneExpr::Command { .. },
                    ..
                } => Some(MoveOrigin::Command),
                SetExpr::Matching {
                    zone: ZoneExpr::Exile,
                    ..
                } => Some(MoveOrigin::Exile),
                set if set.reads_links() => Some(MoveOrigin::Exile),
                SetExpr::Past {
                    of: Past::Step { .. },
                    ..
                } => Some(MoveOrigin::Result),
                set if set.event_cards() || set.shown_cards().is_some() => Some(MoveOrigin::Result),
                _ => None,
            });
        }
    }
    Ok(None)
}

/// CR 401.4: whether an enclosing choice already put `what` in order, the
/// first card picked on top.
pub(super) fn picked_in_order(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<bool, String> {
    let SetExpr::Pool {
        pool: Ref::BoundVar { id },
    } = what
    else {
        return Ok(false);
    };
    let mut binder = task.clone();
    while binder.path.pop().is_some() {
        let node = txn.node_at(&binder)?.0;
        if matches!(node.unnamed(), Node::Choose { var, .. } if var == id) {
            return Ok(node.card_pick().is_some_and(|pick| pick.ordered()));
        }
    }
    Ok(false)
}

/// The public zone the members of `what` are in.
fn public_origin(txn: &RulesTxn, task: &Task, what: &SetExpr) -> Result<MoveOrigin, String> {
    let announced = |slot: usize| {
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        txn.program_for(entry)?
            .targets
            .get(slot)
            .and_then(mtg_contracts::TargetSpec::object_zones)
            .ok_or_else(|| String::from("missing object target"))
    };
    let graveyard = match what {
        SetExpr::One {
            object: Ref::Target { slot, member },
        } => {
            use mtg_contracts::TargetRoute;
            let frame = txn.kernel_root()?;
            let entry = txn.entry(frame.stack_id)?;
            let target = txn
                .program_for(entry)?
                .targets
                .get(*slot as usize)
                .ok_or("missing move target")?;
            match target.route() {
                Some(TargetRoute::StackOrBattlefield)
                    if entry.targets.stack(TargetUse::of(slot, member)).is_none() =>
                {
                    return Ok(MoveOrigin::Battlefield);
                }
                Some(TargetRoute::Stack | TargetRoute::StackOrBattlefield) => {
                    let spell = stack_spell_target(txn, frame, what)?;
                    return Ok(MoveOrigin::Spell(
                        spell.map(StackInstance::source_id).transpose()?,
                    ));
                }
                _ => return announced(*slot as usize).map(MoveOrigin::Target),
            }
        }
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
            object: Ref::NEXT_OF_SOURCE,
        } => true,
        SetExpr::Targets { slots } => {
            let mut origins = slots.iter().map(|slot| announced(*slot as usize));
            let first = origins.next().ok_or("empty move target group")??;
            return origins
                .try_fold(first, |mut all, one| {
                    let one = one?;
                    all.battlefield |= one.battlefield;
                    all.graveyard |= one.graveyard;
                    all.exile |= one.exile;
                    Ok(all)
                })
                .map(MoveOrigin::Target);
        }
        SetExpr::Matching { zone, .. } => {
            matches!(zone, ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. })
        }
        // CR 608.2d: the cards an enclosing object choice took, from the
        // zone that choice read.
        SetExpr::Pool {
            pool: Ref::BoundVar { id },
        } => {
            if let Some(zone) = txn.counted_zone(task, *id)? {
                return Ok(match zone {
                    Zone::Graveyard { .. } => MoveOrigin::Graveyard,
                    _ => MoveOrigin::Battlefield,
                });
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
                            public_origin(txn, &binder, set)
                        }
                        _ => Ok(MoveOrigin::Battlefield),
                    };
                }
            }
            false
        }
        _ => false,
    };
    Ok(if graveyard {
        MoveOrigin::Graveyard
    } else {
        MoveOrigin::Battlefield
    })
}

/// CR 400.7, 608.2b: the live spell named by the announced slot. The
/// checked owner-hand Move and a resolved change on a spell read this arm
/// of a target as an object.
pub(super) fn stack_spell_target<'a>(
    txn: &'a RulesTxn,
    frame: &Resolving,
    what: &SetExpr,
) -> Result<Option<&'a StackInstance>, String> {
    let SetExpr::One {
        object: Ref::Target { slot, member },
    } = what
    else {
        return Ok(None);
    };
    let at = TargetUse::of(slot, member);
    let invocation = txn.entry(frame.stack_id)?;
    let Some(target) = invocation.targets.stack(at).filter(|_| frame.legal(at)) else {
        return Ok(None);
    };
    Ok(txn.state.rules.stack.iter().find(|entry| {
        entry.id == target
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
pub(super) fn manifest_member(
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
                    set:
                        SetExpr::Past {
                            of: Past::Shown { var: pool },
                            ..
                        },
                },
            ..
        } = txn.node_at(&binder)?.0
            && var == id
            && matches!(task.bindings.get(pool), Some(Binding::Inspected { .. }))
            && let Some([member]) = task.objects(*id).as_deref()
        {
            return Ok(Some(*member));
        }
    }
    Ok(None)
}

/// CR 400.7: a manifested card is still the card in its owner's library.
pub(super) fn manifest_member_present(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(|o| o.id == object && matches!(o.zone, Zone::Library { .. }))
}

/// CR 702.35a: the source move into its owner's graveyard, which the
/// checker admits only for an exile-functioning trigger's own card; or the
/// move of the card its ability's cost exiled (CR 702.167a).
pub(super) fn exiled_source_move(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<bool, String> {
    if let SetExpr::One {
        object: Ref::NEXT_OF_SOURCE,
    } = what
    {
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        return Ok(entry.kind.activated().is_some());
    }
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
pub(super) fn exiled_present(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.current(object)
        .is_ok_and(|o| o.id == object && o.zone == Zone::Exile)
}

/// CR 607.2a, 400.7: the cards linked to the resolving object's source.
pub(super) fn linked_members(txn: &RulesTxn) -> Result<Vec<ObjectId>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(txn.linked_cards(entry.source_id()?, Some(entry)))
}

/// How a battlefield move brings its cards in under `under`: the face they
/// show (CR 712.11), and the host its words name, which is no host unless it
/// is one permanent on the battlefield (CR 301.5e, 303.4i).
pub(super) fn entry_terms(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
    under: Option<PlayerId>,
) -> Result<EntryTerms<'static>, String> {
    let mut terms = EntryTerms {
        under,
        ..EntryTerms::default()
    };
    if let Destination::Battlefield { face, attached, .. } = to {
        if *face == EntryFace::Transformed {
            terms.face = EnteringFace::Transformed;
        }
        if let Some(host) = attached {
            terms.onto = Some(one_present(txn, task, host)?.map(AttachmentHost::Object));
        }
    }
    Ok(terms)
}

/// CR 301.5e, 303.4i: the host an entry's words name, if it is one permanent
/// on the battlefield.
pub(in crate::engine::kir::control::evaluated) fn one_present(
    txn: &RulesTxn,
    task: &Task,
    host: &SetExpr,
) -> Result<Option<ObjectId>, String> {
    let Resolved::Present(hosts) = txn.evaluated_objects(task, host)? else {
        return Ok(None);
    };
    let present = |id: &ObjectId| txn.current(*id).is_ok_and(Object::present_on_battlefield);
    Ok(match hosts[..] {
        [host] if present(&host) => Some(host),
        _ => None,
    })
}

fn present_entrants(txn: &RulesTxn, objects: &[ObjectId]) -> Vec<ObjectId> {
    objects
        .iter()
        .copied()
        .filter(|o| txn.current(*o).is_ok() && txn.is_live(txn.state.rules.cards[&o.card].owner))
        .collect()
}

/// CR 110.2a: the player the move names controls the entrant.
pub(super) fn move_controller(
    txn: &RulesTxn,
    task: &Task,
    to: &Destination,
) -> Result<Option<Resolved<PlayerId>>, String> {
    Ok(match to {
        Destination::Battlefield { controller, .. } => Some(txn.measured_player(task, controller)?),
        _ => None,
    })
}

/// CR 110.2a, 608.2f: a move distributed over its members (the owner
/// return of a captured set) moves them all as one set in one event, each
/// under its owner's control. The set it reads, if so.
pub(super) fn owner_return(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
) -> Result<Option<SetExpr>, String> {
    Ok(match txn.object_action_scope(task)? {
        Some((var, set)) if matches!(what, SetExpr::One { object: Ref::BoundVar { id } } if *id == var) => {
            Some(set.clone())
        }
        _ => None,
    })
}

/// CR 603.7c: the entry of an earlier step when the resolving trigger took it.
pub(super) fn taken_past(txn: &RulesTxn, of: Past) -> Result<Option<&Taken>, String> {
    of.kept_id()
        .map_or(Ok(None), |id| txn.taken_entry(txn.kernel_root()?, id))
}

/// CR 400.7, 608.2c: the members still where the step read them, owned by
/// a player in the game (CR 800.4a).
pub(super) fn surviving_move_members(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    objects: &[ObjectId],
) -> Result<Vec<ObjectId>, String> {
    let live = survivors(txn, task, what, objects)?;
    debug_assert!(passed_over_only_gone(txn, objects, &live), "{what:?}");
    Ok(live)
}

fn survivors(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    objects: &[ObjectId],
) -> Result<Vec<ObjectId>, String> {
    // CR 608.2c, 700.1: a union's members are each where their part was read.
    if let SetExpr::Union { parts } = what {
        let survivors = (parts.iter())
            .map(|part| survivors(txn, task, part, objects))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok((objects.iter().copied())
            .filter(|o| survivors.iter().any(|part| part.contains(o)))
            .collect());
    }
    let origin = txn.move_origin(task, what)?;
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
        set if set.reads_links() => linked_members(txn)?,
        _ => vec![],
    };
    let live = objects
        .iter()
        .copied()
        .filter(|o| {
            (match what {
                _ if taken.is_some() => captured.contains(o),
                // CR 400.7: still where it was inspected.
                what if what.shown_cards().is_some() => txn.current(*o).is_ok_and(|object| {
                    matches!(
                        object.zone,
                        Zone::Library { .. } | Zone::Hand { .. } | Zone::Graveyard { .. }
                    )
                }),
                _ if manifested.is_some() => {
                    captured.contains(o) && manifest_member_present(txn, *o)
                }
                SetExpr::One {
                    object: Ref::BoundVar { .. },
                } => captured.contains(o),
                set if set.reads_links() => captured.contains(o),
                SetExpr::One {
                    object:
                        Ref::EventObject {
                            role: kir::EventObjectRole::ZoneChangeSuccessor,
                        },
                } => txn.move_event_successor_present(*o),
                // CR 400.7, 702.35a: an exile ability's card while it is
                // still that exiled object.
                _ if exiled_source => exiled_present(txn, *o),
                _ => txn.move_member_present(*o, origin),
            }) && txn.is_live(txn.state.rules.cards[&o.card].owner)
        })
        .collect();
    Ok(live)
}
