//! Control-set queries, distributed action scopes, amounts, and conditions.

use std::collections::BTreeSet;

use mtg_contracts::kir::{
    Amount, Atom, Cond, Domain, Node, PlayerExpr, Pred, Ref, Resolved, SetExpr, ZoneExpr,
};

use super::super::{Binding, Task, bound_number, bound_player, bound_values, pool_exclusions};
use crate::engine::{ObjectId, PlayerId, Quantity, RulesTxn, Zone, condition::CondCtx};

impl RulesTxn {
    /// CR 108.3, 608.2c: a board set whose ownership names the player an
    /// enclosing `ForEach` binds ("all creatures they own"). The rest of the
    /// filter is read as performed, then only that player's cards remain.
    #[inline]
    pub(in crate::engine) fn bound_set(
        &self,
        task: &Task,
        zone: &ZoneExpr,
        filter: &Pred,
    ) -> Result<Vec<ObjectId>, String> {
        bound_set(self, task, zone, filter)
    }

    #[inline]
    pub(in crate::engine) fn control_objects(
        &self,
        task: &Task,
        set: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        control_objects(self, task, set)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn revealed_objects(
        &self,
        task: &Task,
        var: u32,
        filter: &Pred,
        except: Option<u32>,
    ) -> Result<Vec<ObjectId>, String> {
        revealed_objects(self, task, var, filter, except)
    }

    /// CR 800.4a: the eligible inspected cards that are still in the game.
    #[inline]
    pub(in crate::engine::kir::control) fn inspected_offer(
        &self,
        eligible: &[ObjectId],
    ) -> Vec<ObjectId> {
        inspected_offer(self, eligible)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn control_players(
        &self,
        task: &Task,
        expression: &PlayerExpr,
    ) -> Result<Vec<PlayerId>, String> {
        control_players(self, task, expression)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn player_action_scope(
        &self,
        task: &Task,
    ) -> Result<Option<(u32, &PlayerExpr)>, String> {
        player_action_scope(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn player_action_members(
        &self,
        task: &Task,
    ) -> Result<Option<Vec<(PlayerId, Task)>>, String> {
        player_action_members(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn saved_member_tasks(
        &self,
        task: &Task,
        members: &[PlayerId],
    ) -> Result<Vec<Task>, String> {
        saved_member_tasks(self, task, members)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn object_action_scope(
        &self,
        task: &Task,
    ) -> Result<Option<(u32, &SetExpr)>, String> {
        object_action_scope(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn object_action_members(
        &self,
        task: &Task,
    ) -> Result<Option<Vec<(ObjectId, Task)>>, String> {
        object_action_members(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn saved_source_tasks(
        &self,
        task: &Task,
        sources: &[ObjectId],
    ) -> Result<Vec<Task>, String> {
        saved_source_tasks(self, task, sources)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn chooser(
        &self,
        task: &Task,
        expression: &PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        chooser(self, task, expression)
    }

    /// CR 107.1b: an amount an effect uses; a negative result is 0.
    #[inline]
    pub(in crate::engine) fn control_amount(
        &self,
        task: &Task,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        control_amount(self, task, amount)
    }

    /// CR 107.1b: an amount a comparison uses keeps its sign.
    #[inline]
    pub(in crate::engine) fn signed_control_amount(
        &self,
        task: &Task,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        signed_control_amount(self, task, amount)
    }

    /// CR 608.2c-608.2h: a condition the resolving ability reads.
    #[inline]
    pub(in crate::engine::kir::control) fn condition(
        &self,
        task: &Task,
        cond: &Cond,
    ) -> Result<bool, String> {
        condition(self, task, cond)
    }

    /// CR 400.7: the public zone of this lexical capture, recovered from
    /// the checked program without testing the printed predicate again.
    #[inline]
    pub(in crate::engine::kir::control) fn counted_zone(
        &self,
        task: &Task,
        id: u32,
    ) -> Result<Option<Zone>, String> {
        counted_zone(self, task, id)
    }
}

fn inspected_offer(txn: &RulesTxn, eligible: &[ObjectId]) -> Vec<ObjectId> {
    eligible
        .iter()
        .copied()
        .filter(|object| txn.current(*object).is_ok())
        .collect()
}

fn bound_set(
    txn: &RulesTxn,
    task: &Task,
    zone: &ZoneExpr,
    filter: &Pred,
) -> Result<Vec<ObjectId>, String> {
    // CR 402.3, 608.2d: a card of one player's hand, or in the command zone,
    // is read by its own facts.
    if let ZoneExpr::Hand { .. } | ZoneExpr::Command { .. } = zone {
        return Ok(match txn.evaluated_set(task, zone, filter)? {
            Resolved::Present(cards) => cards,
            Resolved::Absent(_) => vec![],
        });
    }
    let mut owners = vec![];
    // CR 608.2b: a comparison an illegal target would supply matches nothing.
    let Resolved::Present(mut rest) = txn.measured_filter(task, &bound_values(task, filter)?)?
    else {
        return Ok(vec![]);
    };
    let excluded = pool_exclusions(txn, task, &mut rest)?;
    rest.0.retain(|atom| match atom {
        Atom::OwnedBy {
            player: PlayerExpr::Is {
                who: Ref::BoundVar { id },
            },
        } => {
            owners.push(*id);
            false
        }
        _ => true,
    });
    // CR 404.1: the owner's subset of the same public graveyards.
    // The shared kernel query evaluates each candidate's move history.
    let frame = txn.kernel_root()?;
    let mut objects = if let ZoneExpr::Graveyard { of } = zone {
        let Resolved::Present(owner) = txn.measured_player(task, of)? else {
            return Ok(vec![]);
        };
        let mut cards = txn.kernel_set(frame, &ZoneExpr::Graveyards, &rest)?.0;
        cards.retain(|id| {
            txn.current(*id)
                .is_ok_and(|o| o.zone == Zone::Graveyard { owner })
        });
        cards
    } else {
        // CR 101.4: a member bound by a choice for each player names the
        // controller its slot reads.
        match crate::engine::kir::resolved_kernel_set(txn, frame, Some(task), zone, &rest)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => Vec::new(),
        }
    };
    objects.retain(|object| !excluded.contains(object));
    for id in owners {
        let Some(Binding::Players(owners)) = task.bindings.get(&id) else {
            return Err("missing kernel owner binding".into());
        };
        objects.retain(|object| {
            txn.state
                .rules
                .cards
                .get(&object.card)
                .is_some_and(|card| owners.contains(&card.owner))
        });
    }
    Ok(objects)
}

fn counted_zone(txn: &RulesTxn, task: &Task, id: u32) -> Result<Option<Zone>, String> {
    let mut prefix = task.clone();
    while prefix.path.pop().is_some() {
        let zone = match txn.node_at(&prefix)?.0 {
            Node::BindObjects { var, set, .. } if *var == id => match set {
                SetExpr::Matching { zone, .. } => zone,
                SetExpr::LinkedExile { .. } => return Ok(Some(Zone::Exile)),
                _ => continue,
            },
            _ => continue,
        };
        return Ok(Some(match zone {
            ZoneExpr::Battlefield => Zone::Battlefield,
            ZoneExpr::Graveyard { of } if of.is_you() => Zone::Graveyard {
                owner: txn.entry(txn.kernel_root()?.stack_id)?.controller,
            },
            _ => return Err("invalid count zone".into()),
        }));
    }
    Ok(None)
}

fn control_objects(txn: &RulesTxn, task: &Task, set: &SetExpr) -> Result<Vec<ObjectId>, String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    Ok(match set {
        SetExpr::Matching { zone, filter } => txn.bound_set(task, zone, filter)?,
        SetExpr::DamageSources { filter } => {
            let sources = txn.damage_sources(filter, entry.controller)?;
            sources.into_keys().collect()
        }
        // The checker proves that each part names a distinct public zone.
        SetExpr::Union { parts } => {
            let mut objects = vec![];
            for part in parts {
                objects.extend(txn.control_objects(task, part)?);
            }
            objects
        }
        SetExpr::Revealed {
            var,
            filter,
            except,
        } => txn.revealed_objects(task, *var, filter, *except)?,
        SetExpr::One {
            object: Ref::Source,
        } => vec![entry.source_id()?],
        SetExpr::One {
            object: Ref::Target { slot },
        } => {
            let slot = *slot as usize;
            if frame.legal_targets.get(slot) == Some(&true) {
                txn.bound_object_target(entry, slot)
                    .copied()
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            }
        }
        // CR 608.2b: the announced targets that are still legal.
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(frame, slots)?,
        SetExpr::One {
            object: Ref::BoundVar { id },
        }
        | SetExpr::Pool {
            pool: Ref::BoundVar { id },
        } => {
            let objects = match task.bindings.get(id) {
                Some(Binding::Objects(objects)) => objects.clone(),
                // CR 608.2d: a division's chosen members.
                Some(Binding::Shares(shares)) => shares.iter().map(|(object, _)| *object).collect(),
                _ => return Err("missing kernel object binding".into()),
            };
            if let Some(zone) = txn.counted_zone(task, *id)? {
                return Ok(objects
                    .iter()
                    .copied()
                    .filter(|id| {
                        txn.current(*id).is_ok_and(|object| {
                            object.zone == zone
                                && (zone != Zone::Battlefield || object.present_on_battlefield())
                        })
                    })
                    .collect());
            }
            objects
        }
        // CR 608.2c: what an earlier step of the same resolution acted on,
        // the cards this object's linked abilities exiled (CR 607.2a), or
        // one object the event or an earlier choice names.
        SetExpr::Past { .. } | SetExpr::LinkedExile { .. } | SetExpr::One { .. } => {
            match txn.evaluated_objects(task, set)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            }
        }
        _ => return Err("unsupported kernel object expression".into()),
    })
}

fn revealed_objects(
    txn: &RulesTxn,
    task: &Task,
    var: u32,
    filter: &Pred,
    except: Option<u32>,
) -> Result<Vec<ObjectId>, String> {
    let objects = |var| match task.bindings.get(&var) {
        Some(Binding::Inspected { cards, .. }) => Ok(cards.as_slice()),
        _ => Err("missing inspected binding"),
    };
    let excluded = except.map(objects).transpose()?.unwrap_or_default();
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let you = entry.controller;
    // CR 608.2c-d: an enclosing choice's value, and CR 607.2d, 113.7a: the
    // source's linked choice, as last known once the source has left.
    let bound = bound_values(task, filter)?;
    let filter = if !bound.reads_source_type() {
        bound
    } else {
        let chosen = txn
            .source_facts(entry)?
            .entry_selection
            .and_then(|s| s.chosen_type());
        bound.with_source_choice(chosen.as_ref())
    };
    // CR 107.3a: "mana value X or less" reads the announced X.
    let Resolved::Present(filter) = txn.measured_filter(task, &filter)? else {
        return Ok(vec![]);
    };
    let mut selected = vec![];
    for &id in objects(var)? {
        // CR 400.7: a current incarnation is still where it was inspected,
        // a library position or a hand.
        if excluded.contains(&id)
            || !txn
                .current(id)
                .is_ok_and(|obj| matches!(obj.zone, Zone::Library { .. } | Zone::Hand { .. }))
        {
            continue;
        }
        if filter.is_empty() || txn.damage_fact_matches(&filter, you, None, &txn.object_before(id)?)
        {
            selected.push(id);
        }
    }
    Ok(selected)
}

fn control_players(
    txn: &RulesTxn,
    task: &Task,
    expression: &PlayerExpr,
) -> Result<Vec<PlayerId>, String> {
    Ok(match txn.denoted_players(task, expression)? {
        Resolved::Present(players) => players,
        Resolved::Absent(_) => vec![],
    })
}

/// CR 608.2e: the task for a distributed action has the leaf's address
/// and no individual member. A member task has the same address, one
/// player binding, and its stable ordinal in the turn's seating order.
fn player_action_scope<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<Option<(u32, &'txn PlayerExpr)>, String> {
    let mut root = task.clone();
    root.path.clear();
    let node = txn.node_at(&root)?.0;
    let scope = match (node, task.path.as_slice()) {
        (Node::Seq(_), [index, 0])
            if let Some(child) = node.child(*index)
                && child.distributes_tokens() =>
        {
            child
        }
        (Node::Choose { body, .. }, [0, 0]) if node.distributes_selection() => body.as_ref(),
        (_, [0, ..]) => node,
        _ => return Ok(None),
    };
    Ok(match scope {
        Node::ForEach {
            var,
            over: Domain::Players { players, .. },
            body,
        } if mtg_contracts::kir::distributes_player_actions(*var, body) => Some((*var, players)),
        _ => None,
    })
}

fn player_action_members(
    txn: &RulesTxn,
    task: &Task,
) -> Result<Option<Vec<(PlayerId, Task)>>, String> {
    let Some((var, players)) = txn.player_action_scope(task)? else {
        return Ok(None);
    };
    if task.bindings.contains_key(&var) {
        return Ok(None);
    }
    let players = txn.control_players(task, players)?;
    let mut members = Vec::new();
    for (ordinal, player) in txn.apnap_seats().enumerate() {
        if players.contains(&player) && txn.is_live(player) {
            let mut member = task.with_player(var, player)?;
            member.iterations.push(ordinal as u32);
            members.push((player, member));
        }
    }
    Ok(Some(members))
}

/// CR 608.2c, 608.2h: the member tasks of a player action whose members
/// were fixed when its amounts were read, each with the binding and seat
/// ordinal [`player_action_members`] gave it. Every seat still in the game
/// and in the domain was read, so it is among them; a member who has since
/// left still names its own seat (CR 800.4a). Any other list rejects.
fn saved_member_tasks(
    txn: &RulesTxn,
    task: &Task,
    members: &[PlayerId],
) -> Result<Vec<Task>, String> {
    let Some((var, players)) = txn.player_action_scope(task)? else {
        return Err("saved members outside a player action".into());
    };
    let domain = txn.control_players(task, players)?;
    let seats: Vec<PlayerId> = txn.apnap_seats().collect();
    let mut previous = None;
    let mut tasks = Vec::with_capacity(members.len());
    for &player in members {
        let ordinal = seats
            .iter()
            .position(|seat| *seat == player)
            .ok_or("saved member is not a seat")?;
        if previous.is_some_and(|previous| previous >= ordinal)
            || !(domain.contains(&player) || !txn.is_live(player))
        {
            return Err("saved members differ from their player action".into());
        }
        previous = Some(ordinal);
        let mut member = task.with_player(var, player)?;
        member.iterations.push(ordinal as u32);
        tasks.push(member);
    }
    if seats
        .iter()
        .any(|seat| txn.is_live(*seat) && domain.contains(seat) && !members.contains(seat))
    {
        return Err("saved members differ from their player action".into());
    }
    Ok(tasks)
}

/// CR 120.3, 608.2h: the task for an object-distributed action has the
/// leaf's address and no member; its members each deal their own damage
/// in the one event. An owner return may stand inside other instructions
/// (CR 608.2c, 110.2a); every other such action is the whole instruction.
fn object_action_scope<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<Option<(u32, &'txn SetExpr)>, String> {
    let mut root = task.clone();
    // An owner return moves its whole set at once wherever it stands (CR
    // 110.2a, 608.2f): in a sequence, or under an "if you do".
    if task.path.len() > 1
        && root.path.pop() == Some(0)
        && let Some(scope) = txn.node_at(&root)?.0.returned_to_owners()
    {
        return Ok(Some(scope));
    }
    root.path.clear();
    Ok(match txn.node_at(&root)?.0 {
        _ if task.path.first() != Some(&0) => None,
        Node::ForEach {
            var,
            over: Domain::Objects { set },
            body,
        } if mtg_contracts::kir::distributes_object_actions(*var, body) => Some((*var, set)),
        _ => None,
    })
}

/// One reader task per member of an object-distributed action, in the
/// domain's order, each binding that member and its ordinal.
fn object_action_members(
    txn: &RulesTxn,
    task: &Task,
) -> Result<Option<Vec<(ObjectId, Task)>>, String> {
    let Some((var, set)) = txn.object_action_scope(task)? else {
        return Ok(None);
    };
    if task.bindings.contains_key(&var) {
        return Ok(None);
    }
    let objects = txn.control_objects(task, set)?;
    Ok(Some(
        objects
            .iter()
            .map(|&object| (object, source_task(task, var, object, &objects)))
            .collect(),
    ))
}

fn source_task(task: &Task, var: u32, object: ObjectId, sources: &[ObjectId]) -> Task {
    let mut member = task.clone();
    member.bindings.insert(var, Binding::Objects(vec![object]));
    let ordinal = sources.iter().position(|each| *each == object).unwrap_or(0);
    member.iterations.push(ordinal as u32);
    member
}

/// CR 608.2h, 800.4a: the reader tasks of the sources an object-distributed
/// action fixed when its amounts were read. The members still in the domain
/// are its members now, in its order, and any other source has left the
/// battlefield. Any other list rejects.
fn saved_source_tasks(
    txn: &RulesTxn,
    task: &Task,
    sources: &[ObjectId],
) -> Result<Vec<Task>, String> {
    let Some((var, set)) = txn.object_action_scope(task)? else {
        return Err("saved sources outside an object action".into());
    };
    let domain = txn.control_objects(task, set)?;
    let unique: BTreeSet<&ObjectId> = sources.iter().collect();
    let present: Vec<ObjectId> = sources
        .iter()
        .copied()
        .filter(|object| domain.contains(object))
        .collect();
    if unique.len() != sources.len()
        || present != domain
        || sources.iter().any(|object| {
            !domain.contains(object)
                && txn
                    .current(*object)
                    .is_ok_and(|o| o.id == *object && o.present_on_battlefield())
        })
    {
        return Err("saved sources differ from their object action".into());
    }
    Ok(sources
        .iter()
        .map(|&object| source_task(task, var, object, sources))
        .collect())
}

fn chooser(
    txn: &RulesTxn,
    task: &Task,
    expression: &PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    match txn.control_players(task, expression)?.as_slice() {
        [] => Ok(None),
        [player] => Ok(txn.is_live(*player).then_some(*player)),
        _ => Err("kernel choice requires one player".into()),
    }
}

fn control_amount(txn: &RulesTxn, task: &Task, amount: &Amount) -> Result<Quantity, String> {
    Ok(signed_control_amount(txn, task, amount)?.max(Quantity::zero()))
}

fn signed_control_amount(txn: &RulesTxn, task: &Task, amount: &Amount) -> Result<Quantity, String> {
    let evaluated = match amount {
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
        } => filter.0.iter().any(|atom| {
            matches!(
                atom,
                Atom::ControlledBy {
                    player: PlayerExpr::Is {
                        who: Ref::BoundVar { .. }
                    }
                }
            )
        }),
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { .. },
                    ..
                },
        }
        | Amount::LifeOf { .. }
        | Amount::Sum { .. }
        | Amount::Difference { .. }
        | Amount::PlayerCounters { .. }
        | Amount::Var {
            of:
                Ref::EventAmount
                | Ref::Past {
                    role: mtg_contracts::kir::StepRole::Amount,
                    ..
                },
        }
        | Amount::Votes { .. } => true,
        // CR 701.38a: a multiple of a vote's tally reads its binding.
        Amount::Times { of, .. } => matches!(**of, Amount::Votes { .. }),
        _ => false,
    };
    if evaluated {
        return match txn.evaluated_amount(task, amount)? {
            Resolved::Present(amount) => Ok(amount),
            Resolved::Absent(_) => Err("condition amount read an absent operand".into()),
        };
    }
    match amount {
        // CR 705.2, 706.2: a coin flip or die roll an enclosing choice
        // bound.
        Amount::Var {
            of: Ref::BoundVar { id },
        } => bound_number(task, *id),
        Amount::Count { set } => Ok(match txn.counted_objects(task, set)? {
            Resolved::Present(objects) => Quantity::from(objects.len() as i64),
            Resolved::Absent(_) => Quantity::zero(),
        }),
        // CR 608.2h: a player filter's member reads its own history.
        Amount::History { query } => {
            use mtg_contracts::kir::HistoryPlayer as P;
            let bound = match query.player {
                P::BoundVar { id } => Some(bound_player(task, id)?),
                P::Any | P::Controller | P::Opponents | P::EventPlayer | P::CandidateController => {
                    None
                }
            };
            crate::engine::kir::frame_history(txn, txn.kernel_root()?, query, bound)
        }
        // CR 608.2c: the players the control expression denotes now, as the
        // choice over them reads them.
        Amount::CountPlayers { players } => Ok(Quantity::from(
            (txn.control_players(task, players)?.len() + txn.departed_members(task, players)?)
                as i64,
        )),
        _ => txn.kernel_amount(txn.kernel_root()?, amount),
    }
}

fn condition(txn: &RulesTxn, task: &Task, cond: &Cond) -> Result<bool, String> {
    txn.evaluate_condition(&CondCtx::Resolution { task }, cond)
}
