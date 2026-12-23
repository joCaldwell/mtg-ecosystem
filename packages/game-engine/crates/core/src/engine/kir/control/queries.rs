use super::*;

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir) fn begin_kernel_control(
        &mut self,
        frame: Resolving,
    ) -> Result<(), String> {
        begin_kernel_control(self, frame)
    }

    #[inline]
    pub(super) fn install_kernel(&mut self, task: Task) {
        install_kernel(self, task)
    }

    #[inline]
    pub(in crate::engine) fn active_kernel_task(&self) -> Option<&Task> {
        active_kernel_task(self)
    }

    #[inline]
    pub(in crate::engine) fn kernel_root(&self) -> Result<&Resolving, String> {
        kernel_root(self)
    }

    #[inline]
    pub(in crate::engine) fn node_at(&self, task: &Task) -> Result<(&Node, u32), String> {
        node_at(self, task)
    }

    /// Read the original checked node at a procedure's call site.
    #[inline]
    pub(in crate::engine) fn resolving_node(
        &self,
        frame: &Resolving,
    ) -> Result<(&Node, u32), String> {
        resolving_node(self, frame)
    }

    /// CR 608.2h: the members of a set the performing instruction names, none
    /// when what it names is gone.
    #[inline]
    pub(in crate::engine) fn instruction_objects(
        &self,
        frame: &Resolving,
        set: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        instruction_objects(self, frame, set)
    }

    #[inline]
    pub(super) fn procedure_task(&self, link: FrameLink) -> Result<&Task, String> {
        procedure_task(self, link)
    }

    #[inline]
    pub(in crate::engine) fn validate_procedure_owner(
        &self,
        frame: &Resolving,
    ) -> Result<(), String> {
        validate_procedure_owner(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn active_kernel_node(&self) -> Result<(&Resolving, &Node, u32), String> {
        active_kernel_node(self)
    }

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
    pub(super) fn revealed_objects(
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
    pub(super) fn inspected_offer(&self, eligible: &[ObjectId]) -> Vec<ObjectId> {
        inspected_offer(self, eligible)
    }

    #[inline]
    pub(super) fn control_players(
        &self,
        task: &Task,
        expression: &PlayerExpr,
    ) -> Result<Vec<PlayerId>, String> {
        control_players(self, task, expression)
    }

    #[inline]
    pub(super) fn player_action_scope(
        &self,
        task: &Task,
    ) -> Result<Option<(u32, &PlayerExpr)>, String> {
        player_action_scope(self, task)
    }

    #[inline]
    pub(super) fn player_action_members(
        &self,
        task: &Task,
    ) -> Result<Option<Vec<(PlayerId, Task)>>, String> {
        player_action_members(self, task)
    }

    #[inline]
    pub(super) fn saved_member_tasks(
        &self,
        task: &Task,
        members: &[PlayerId],
    ) -> Result<Vec<Task>, String> {
        saved_member_tasks(self, task, members)
    }

    #[inline]
    pub(super) fn object_action_scope(
        &self,
        task: &Task,
    ) -> Result<Option<(u32, &SetExpr)>, String> {
        object_action_scope(self, task)
    }

    #[inline]
    pub(super) fn object_action_members(
        &self,
        task: &Task,
    ) -> Result<Option<Vec<(ObjectId, Task)>>, String> {
        object_action_members(self, task)
    }

    #[inline]
    pub(super) fn saved_source_tasks(
        &self,
        task: &Task,
        sources: &[ObjectId],
    ) -> Result<Vec<Task>, String> {
        saved_source_tasks(self, task, sources)
    }

    #[inline]
    pub(super) fn chooser(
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
    pub(super) fn condition(&self, task: &Task, cond: &Cond) -> Result<bool, String> {
        condition(self, task, cond)
    }

    #[inline]
    pub(super) fn return_kernel(&mut self, resume: FrameLink) -> Result<(), String> {
        return_kernel(self, resume)
    }

    /// The saved resolving invocation is followed by the task that collects
    /// this instruction's leaf results in execution order, across suspensions.
    #[inline]
    pub(super) fn kernel_results(&mut self) -> Result<&mut Vec<InstructionOutcome>, String> {
        kernel_results(self)
    }

    #[inline]
    pub(super) fn schedule(
        &mut self,
        resume: FrameLink,
        tasks: impl DoubleEndedIterator<Item = Task>,
    ) -> Result<(), String> {
        schedule(self, resume, tasks)
    }

    #[inline]
    pub(in crate::engine) fn kernel_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        kernel_request(self, task)
    }

    /// CR 608.2d, 800.4a: a suspended optional choice is offered only while
    /// accepting it is still possible. A departure while it waits (the
    /// affected player conceding, a target leaving) withdraws the offer, as
    /// a departed chooser does; the continuation then skips the node.
    #[inline]
    pub(super) fn still_offered(&self, task: &Task) -> Result<bool, String> {
        still_offered(self, task)
    }

    #[inline]
    pub(super) fn resolution_object_cost(node: &Node) -> Option<&ChosenObjectCost> {
        resolution_object_cost(node)
    }

    #[inline]
    pub(super) fn is_sacrifice_payment(node: &Node) -> bool {
        is_sacrifice_payment(node)
    }

    #[inline]
    pub(super) fn object_payment_candidates(
        &self,
        player: PlayerId,
        node: &Node,
    ) -> Result<Vec<ObjectId>, String> {
        object_payment_candidates(self, player, node)
    }

    #[inline]
    pub(in crate::engine) fn kernel_choice_context(
        &self,
        task: &Task,
    ) -> Result<(u32, Option<ObjectId>), String> {
        kernel_choice_context(self, task)
    }

    #[inline]
    pub(in crate::engine) fn kernel_charge(&self) -> usize {
        kernel_charge(self)
    }
}

fn inspected_offer(txn: &RulesTxn, eligible: &[ObjectId]) -> Vec<ObjectId> {
    eligible
        .iter()
        .copied()
        .filter(|object| txn.current(*object).is_ok())
        .collect()
}

fn begin_kernel_control(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let first_batch = txn.state.rules.next_batch_id;
    let resume = txn.save_frame(Frame::Resolve { frame });
    let root = Task {
        resume,
        path: Vec::new(),
        iterations: Vec::new(),
        bindings: BTreeMap::new(),
        stage: Stage::Complete {
            outcomes: Vec::new(),
            results: StepResults::default(),
            decisions: StepDecisions::default(),
            first_batch,
        },
    };
    let mut task = Task {
        stage: Stage::Run,
        ..root.clone()
    };
    task.resume = txn.save_frame(Frame::Kernel {
        task: Box::new(root),
    });
    if let (Node::Do(verb), block) = txn.node_at(&task)?
        && verb.is_evaluated()
    {
        return txn.evaluate_step(task, &verb.clone(), block);
    }
    txn.install_kernel(task);
    Ok(())
}

fn install_kernel(txn: &mut RulesTxn, task: Task) {
    txn.rules_mut().frame = Frame::Kernel {
        task: Box::new(task),
    };
}

// A replacement pauses the producer without changing its inspection scope.
fn active_kernel_task(txn: &RulesTxn) -> Option<&Task> {
    let mut frame = &txn.state.rules.frame;
    if let Frame::ReplacementOrder { order } = frame {
        frame = txn.saved_frame(order.resume).ok()?;
    }
    match frame {
        Frame::Kernel { task } => Some(task),
        _ => None,
    }
}

fn kernel_root(txn: &RulesTxn) -> Result<&Resolving, String> {
    match txn.state.rules.frames.first() {
        Some(Frame::Resolve { frame }) => Ok(frame),
        _ => Err("missing kernel invocation".into()),
    }
}

fn node_at<'txn>(txn: &'txn RulesTxn, task: &Task) -> Result<(&'txn Node, u32), String> {
    node_at_path(txn, task.path())
}

/// Read an instruction or one of its ancestors without cloning task bindings.
pub(super) fn node_at_path<'txn>(
    txn: &'txn RulesTxn,
    path: &[u32],
) -> Result<(&'txn Node, u32), String> {
    let frame = txn.kernel_root()?;
    let Some(Instruction::Kernel { node, source_block }) = txn
        .program_for(txn.entry(frame.stack_id)?)?
        .instructions
        .get(frame.cursor as usize)
    else {
        return Err("missing kernel instruction".into());
    };
    let node = node.at(path).ok_or("invalid kernel continuation address")?;
    Ok((node, *source_block))
}

/// Whether this step puts counters on what each player chose for themself.
pub(in crate::engine) fn places_own_choice(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    let Some(SetExpr::Pool {
        pool: Ref::BoundVar { id },
    }) = txn
        .node_at(task)?
        .0
        .verb()
        .and_then(Verb::sole_counter_part)
        .map(|part| &part.on)
    else {
        return Ok(false);
    };
    for depth in (0..task.path().len()).rev() {
        if let Node::Choose { var, chooser, .. } = node_at_path(txn, &task.path()[..depth])?.0
            && var == id
        {
            return Ok(matches!(chooser, ChoiceBy::Each { decider: None, .. }));
        }
    }
    Ok(false)
}

fn resolving_node<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
) -> Result<(&'txn Node, u32), String> {
    if let Some(link) = frame.procedure {
        return txn.node_at(txn.procedure_task(link)?);
    }
    let instruction = txn
        .program_for(txn.entry(frame.stack_id)?)?
        .instructions
        .get(frame.cursor as usize)
        .ok_or("missing resolving instruction")?;
    let Instruction::Kernel { node, source_block } = instruction;
    Ok((node, *source_block))
}

fn instruction_objects(
    txn: &RulesTxn,
    frame: &Resolving,
    set: &SetExpr,
) -> Result<Vec<ObjectId>, String> {
    let task = txn.procedure_task(frame.procedure.ok_or("missing procedure link")?)?;
    Ok(match txn.evaluated_objects(task, set)? {
        Resolved::Present(objects) => objects,
        Resolved::Absent(_) => vec![],
    })
}

fn procedure_task(txn: &RulesTxn, link: FrameLink) -> Result<&Task, String> {
    match txn.saved_frame(link)? {
        Frame::Kernel { task } if task.stage == Stage::AwaitProcedure => Ok(task),
        _ => Err("missing evaluated procedure owner".into()),
    }
}

fn validate_procedure_owner(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let link = frame.procedure.ok_or("missing procedure link")?;
    txn.procedure_task(link)?;
    let root = txn.kernel_root()?;
    if frame.stack_id != root.stack_id
        || frame.cursor != root.cursor
        || frame.legal_targets != root.legal_targets
        || frame.outcomes != root.outcomes
        || frame.condition_check != root.condition_check
    {
        return Err("snapshot procedure invocation invariant".into());
    }
    Ok(())
}

fn active_kernel_node(txn: &RulesTxn) -> Result<(&Resolving, &Node, u32), String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Err("missing active kernel task".into());
    };
    let (node, block) = txn.node_at(task)?;
    Ok((txn.kernel_root()?, node, block))
}

fn bound_set(
    txn: &RulesTxn,
    task: &Task,
    zone: &ZoneExpr,
    filter: &Pred,
) -> Result<Vec<ObjectId>, String> {
    let mut owners = vec![];
    // CR 608.2b: a comparison an illegal target would supply matches nothing.
    let Resolved::Present(mut rest) = txn.measured_filter(task, &bound_values(task, filter)?)?
    else {
        return Ok(vec![]);
    };
    let excluded = super::pool_exclusions(txn, task, &mut rest)?;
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
    let mut objects = if matches!(zone, ZoneExpr::Graveyard { of } if of.is_you()) {
        let owner = txn.entry(frame.stack_id)?.controller;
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

impl RulesTxn {
    /// CR 400.7: the public zone of this lexical capture, recovered from
    /// the checked program without testing the printed predicate again.
    #[inline]
    pub(super) fn counted_zone(&self, task: &Task, id: u32) -> Result<Option<Zone>, String> {
        counted_zone(self, task, id)
    }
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
        SetExpr::Captured {} => txn.resolution_capture_members(frame)?,
        SetExpr::Matching { zone, filter } => txn.bound_set(task, zone, filter)?,
        SetExpr::DamageSources { filter } => {
            let sources = txn.damage_sources(filter, entry.controller)?;
            sources.into_keys().collect()
        }
        // CR 607.2a: the cards this object's linked ability exiled.
        SetExpr::LinkedExile { .. } => txn.linked_cards(entry.source_id()?),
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
        SetExpr::Result {
            step,
            filter,
            destination,
        } => match txn.result_cards(task, *step, filter, destination.as_ref())? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => vec![],
        },
        SetExpr::LiveResult { step, zone, filter } => {
            match txn.live_result(task, *step, *zone, filter)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            }
        }
        // CR 608.2c: what an earlier step of the same sequence acted on.
        SetExpr::Pool {
            pool:
                Ref::StepResult {
                    role: mtg_contracts::kir::StepRole::Objects,
                    ..
                },
        } => match txn.evaluated_objects(task, set)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => vec![],
        },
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
            over: Domain::Players { players },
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
/// in the one event. A direct sequence's step may be the owner return
/// (CR 608.2c, 110.2a); every other such action is the whole instruction.
fn object_action_scope<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<Option<(u32, &'txn SetExpr)>, String> {
    let mut root = task.clone();
    root.path.clear();
    Ok(match txn.node_at(&root)?.0 {
        Node::Seq(steps) => match task.path.as_slice() {
            [index, 0] => steps
                .get(*index as usize)
                .and_then(Node::returned_to_owners),
            _ => None,
        },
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
                | Ref::StepResult {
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
        Amount::Count { set } => Ok(Quantity::from(txn.control_objects(task, set)?.len() as i64)),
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

fn return_kernel(txn: &mut RulesTxn, resume: FrameLink) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("invalid kernel return frame".into());
    };
    if let Stage::Complete { mut outcomes, .. } = task.stage {
        let outcome = match outcomes.len() {
            0 => InstructionOutcome::Effect { actual: None },
            1 => outcomes.remove(0),
            _ => InstructionOutcome::Kernel { outcomes },
        };
        txn.finish_instruction(txn.kernel_root()?.clone(), outcome)
    } else {
        txn.install_kernel(*task);
        Ok(())
    }
}

fn kernel_results(txn: &mut RulesTxn) -> Result<&mut Vec<InstructionOutcome>, String> {
    let Some(Frame::Kernel { task }) = txn.rules_mut().frames.get_mut(1) else {
        return Err("missing kernel completion".into());
    };
    let Stage::Complete { outcomes, .. } = &mut task.stage else {
        return Err("missing kernel result collector".into());
    };
    Ok(outcomes)
}

fn schedule(
    txn: &mut RulesTxn,
    resume: FrameLink,
    tasks: impl DoubleEndedIterator<Item = Task>,
) -> Result<(), String> {
    let mut tasks = tasks.rev().peekable();
    let mut parent = resume;
    while let Some(mut task) = tasks.next() {
        task.resume = parent;
        if tasks.peek().is_none() {
            txn.install_kernel(task);
            return Ok(());
        }
        parent = txn.save_frame(Frame::Kernel {
            task: Box::new(task),
        });
    }
    txn.return_kernel(parent)
}

fn kernel_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    // CR 401.4: each owner in turn orders their own cards.
    if matches!(
        task.stage,
        Stage::Step(StepProgress::Moves {
            controller: None,
            ..
        })
    ) {
        return txn.move_request(task);
    }
    if let Stage::Order { remaining, .. } = &task.stage {
        return in_turn::request(txn, remaining);
    }
    let Some(player) = task.chooser().filter(|p| txn.is_live(*p)) else {
        return Ok(None);
    };
    if !txn.still_offered(task)? {
        return Ok(None);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Divide { .. })) {
        return txn.division_request(task, player);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Mana { .. })) {
        return txn.mana_request(task);
    }
    if matches!(task.stage, Stage::Step(StepProgress::Collect { .. })) {
        return txn.collect_request(task);
    }
    if let Some(progress) = task.search_progress() {
        return txn.search_request(task, progress);
    }
    if let Stage::Step(StepProgress::PartitionCaptured { captured }) = &task.stage {
        return txn.partition_request(task, captured).map(Some);
    }
    if matches!(task.stage, Stage::Step(StepProgress::Moves { .. })) {
        return txn.move_request(task);
    }
    if matches!(task.stage, Stage::Step(StepProgress::Plays { .. })) {
        return txn.play_request(task);
    }
    if matches!(task.stage, Stage::Ask(AskKind::ObjectPayment { .. })) {
        let (node, _) = txn.node_at(task)?;
        let required = matches!(node, Node::IfPays { required: true, .. });
        let decline = (!required).then_some(Candidate::Flag {
            flag: Flag::Decline,
        });
        let candidates = txn.object_payment_candidates(player, node)?;
        return Ok(Some(
            txn.pick(
                player,
                if required {
                    Reason::Sacrifice
                } else {
                    Reason::OptionalEffect
                },
                decline
                    .into_iter()
                    .chain(
                        candidates
                            .into_iter()
                            .map(|object| Candidate::Object { object }),
                    )
                    .collect(),
                1,
                1,
            ),
        ));
    }
    if matches!(task.stage, Stage::Ask(AskKind::Value { .. })) {
        let (Node::Choose { domain, .. }, _) = txn.node_at(task)? else {
            return Err("missing value choice node".into());
        };
        let (kind, candidates, minimum, maximum) = match domain {
            ChoiceDomain::Value {
                kind: ValueDomain::CounterKind,
            } => (
                ValueKind::CounterKind,
                task.movable_kinds(txn)?
                    .into_iter()
                    .map(|counter| Candidate::CounterKind { counter })
                    .collect(),
                1,
                1,
            ),
            ChoiceDomain::Value {
                kind: ValueDomain::CreatureType,
            } => (
                ValueKind::CreatureType,
                CreatureType::all()
                    .map(|kind| Candidate::CreatureType { kind })
                    .collect(),
                1,
                1,
            ),
            ChoiceDomain::Value {
                kind: ValueDomain::BasicLandType,
            } => (
                ValueKind::BasicLandType,
                BasicLandType::ALL
                    .map(|kind| Candidate::BasicLandType { kind })
                    .into(),
                1,
                1,
            ),
            ChoiceDomain::Value {
                kind: ValueDomain::CardType { among },
            } => (
                ValueKind::CardType,
                among
                    .iter()
                    .map(|&kind| Candidate::CardType { kind })
                    .collect(),
                1,
                1,
            ),
            // CR 105.4: the five colors; colorless is not a color.
            &ChoiceDomain::Value {
                kind: ValueDomain::Colors { minimum, maximum },
            } => (
                ValueKind::Colors,
                [Color::W, Color::U, Color::B, Color::R, Color::G]
                    .into_iter()
                    .map(|color| Candidate::Color { color })
                    .collect(),
                minimum,
                maximum,
            ),
            // CR 608.2d, 800.4a: a concession can remove the last
            // possible option while the chooser is deciding.
            ChoiceDomain::Instructions { options } => {
                let possible = txn.possible_options(task, options)?;
                if possible.is_empty() {
                    return Ok(None);
                }
                (
                    ValueKind::Instruction,
                    possible
                        .into_iter()
                        .map(|index| Candidate::Instruction { index })
                        .collect(),
                    1,
                    1,
                )
            }
            ChoiceDomain::Objects { .. }
            | ChoiceDomain::Division { .. }
            | ChoiceDomain::PerType { .. }
            | ChoiceDomain::Players { .. }
            | ChoiceDomain::Words { .. }
            | ChoiceDomain::Value {
                kind: ValueDomain::Coin { .. } | ValueDomain::Die { .. },
            } => {
                return Err("missing value choice node".into());
            }
        };
        return Ok(Some(txn.pick(
            player,
            Reason::ChooseValue { kind: kind.into() },
            candidates,
            minimum,
            maximum,
        )));
    }
    if matches!(task.stage, Stage::Ask(AskKind::Each { .. })) {
        return txn.each_request(task, player);
    }
    // CR 701.38a: the voter names one of the vote's words; the ballots
    // already cast are public in the vote record (CR 101.4b).
    if matches!(task.stage, Stage::Ask(AskKind::Vote { .. })) {
        let (
            Node::Choose {
                domain: ChoiceDomain::Words { words },
                ..
            },
            _,
        ) = txn.node_at(task)?
        else {
            return Err("missing vote node".into());
        };
        let candidates = (0..words.len())
            .map(|index| {
                u8::try_from(index)
                    .map(|index| Candidate::Instruction { index })
                    .map_err(|_| "too many vote words".to_string())
            })
            .collect::<Result<_, _>>()?;
        return Ok(Some(txn.pick(
            player,
            Reason::ChooseValue {
                kind: mtg_view::ChooseValueKind::Vote,
            },
            candidates,
            1,
            1,
        )));
    }
    if let Stage::Ask(AskKind::OptionalDraws { choices, .. }) = &task.stage {
        let reason = Reason::OptionalResolution {
            previous: choices.clone(),
        };
        // CR 107.1c: "up to N" names any count from 0 to N.
        if matches!(txn.node_at(task)?.0, Node::Optional { up_to: true, .. }) {
            return Ok(Some(txn.decision(
                player,
                reason,
                vec![],
                Shape::Number {
                    min: Quantity::zero(),
                    max: Some(txn.optional_draw_count(task)?),
                },
            )));
        }
        return Ok(Some(txn.pick_flags(
            player,
            reason,
            &[Flag::Accept, Flag::Decline],
        )));
    }
    if let Stage::Ask(AskKind::PickPlayers {
        candidates,
        minimum,
        maximum,
        ..
    }) = &task.stage
    {
        // CR 608.2d, 800.4a: one answer names every chosen player; a
        // player who has left is not offered.
        let offered: Vec<_> = candidates
            .iter()
            .filter(|player| txn.is_live(**player))
            .map(|&player| Candidate::Player { player })
            .collect();
        let maximum = (*maximum).min(offered.len());
        let bound = |n: usize| u32::try_from(n).map_err(|_| "too many player candidates");
        return Ok(Some(txn.pick(
            player,
            Reason::ResolveEntityChoice,
            offered,
            bound((*minimum).min(maximum))?,
            bound(maximum)?,
        )));
    }
    if let Stage::Ask(AskKind::PickInspected {
        eligible,
        minimum,
        maximum,
        ..
    }) = &task.stage
    {
        // CR 701.20e: one question, even when no card qualifies, so the
        // other players learn nothing from whether it is asked.
        // CR 800.4a: a card that left the game is not offered.
        let offered = txn.inspected_offer(eligible);
        let maximum = (*maximum).min(offered.len());
        let bound = |n: usize| u32::try_from(n).map_err(|_| "too many inspected candidates");
        return Ok(Some(
            txn.pick(
                player,
                if txn.node_at(task)?.0.pile_partition().is_some() {
                    Reason::SeparatePiles
                } else {
                    Reason::ChooseInspected
                },
                offered
                    .into_iter()
                    .map(|object| Candidate::Object { object })
                    .collect(),
                bound((*minimum).min(maximum))?,
                bound(maximum)?,
            ),
        ));
    }
    if let Some((_, remaining, minimum, maximum)) = task.object_pick() {
        let (objects, minimum, maximum) =
            offered_pick(txn, task, txn.node_at(task)?.0, remaining, minimum, maximum)?;
        let candidates: Vec<_> = objects
            .into_iter()
            .map(|object| Candidate::Object { object })
            .collect();
        let bound = |n| u32::try_from(n).map_err(|_| "too many public candidates");
        return Ok(if candidates.is_empty() {
            None
        } else {
            Some(txn.pick(
                player,
                if minimum == 1 && maximum == 1 {
                    Reason::ResolveObjectChoice
                } else {
                    Reason::ResolveEntityChoice
                },
                candidates,
                bound(minimum)?,
                bound(maximum)?,
            ))
        });
    }
    Ok(Some(txn.pick_flags(
        player,
        Reason::OptionalEffect,
        &[Flag::Accept, Flag::Decline],
    )))
}

/// CR 608.2d, 609.3, 800.4a: keep the original order and exclude
/// newly eligible objects. Only surviving legal choices count toward bounds.
pub(super) fn offered_pick(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    remaining: &[ObjectId],
    minimum: usize,
    maximum: usize,
) -> Result<(Vec<ObjectId>, usize, usize), String> {
    let Node::Choose {
        domain: ChoiceDomain::Objects { set, .. },
        ..
    } = node
    else {
        return Err("missing object choice".into());
    };
    let permitted: BTreeSet<_> = txn.control_objects(task, set)?.into_iter().collect();
    let objects: Vec<_> = remaining
        .iter()
        .copied()
        .filter(|id| txn.current(*id).is_ok() && permitted.contains(id))
        .collect();
    let size = objects.len();
    Ok((objects, minimum.min(size), maximum.min(size)))
}

fn still_offered(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    match (&task.stage, txn.node_at(task)?.0) {
        (Stage::Ask(AskKind::Optional { .. }), Node::Optional { node, .. }) => {
            txn.performable(task, node)
        }
        (Stage::Ask(AskKind::PickPlayers { candidates, .. }), _) => {
            Ok(candidates.iter().any(|player| txn.is_live(*player)))
        }
        (Stage::Ask(AskKind::Divide { candidates, .. }), _) => Ok(txn.division_offered(candidates)),
        // CR 701.20e, 800.4a: asked while any inspected card remains, even
        // when none qualifies.
        (
            Stage::Ask(AskKind::PickInspected { .. }),
            Node::Choose {
                domain:
                    ChoiceDomain::Objects {
                        set: SetExpr::Revealed { var, except, .. },
                        ..
                    },
                ..
            },
        ) => Ok(!txn
            .revealed_objects(task, *var, &Pred::default(), *except)?
            .is_empty()),
        (Stage::Ask(AskKind::Pick { .. }), node) if node.attachment_operands().is_some() => {
            execution::current_pick(txn, task, node)
        }
        (Stage::Ask(AskKind::ObjectPayment { payer }), node)
            if RulesTxn::is_sacrifice_payment(node) =>
        {
            Ok(!txn.object_payment_candidates(*payer, node)?.is_empty())
        }
        _ => Ok(true),
    }
}

fn resolution_object_cost(node: &Node) -> Option<&ChosenObjectCost> {
    match node {
        Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. } => match payment {
            ResolutionCost::Object {
                cost: ObjectCost::Chosen(cost),
            } => Some(cost),
            _ => None,
        },
        _ => None,
    }
}

fn is_sacrifice_payment(node: &Node) -> bool {
    RulesTxn::resolution_object_cost(node)
        .is_some_and(|cost| cost.action == ChosenCostAction::Sacrifice)
}

fn object_payment_candidates(
    txn: &RulesTxn,
    player: PlayerId,
    node: &Node,
) -> Result<Vec<ObjectId>, String> {
    let cost = RulesTxn::resolution_object_cost(node).ok_or("missing resolution object cost")?;
    // CR 118.12a: the activation cost's candidates for any action; "another"
    // excludes the resolving source. A resolution payment keeps no receipt,
    // so a token may pay a return (it then ceases to exist, CR 111.7).
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
    txn.eligible_cost_objects(player, source, cost, false, false)
}

fn kernel_choice_context(txn: &RulesTxn, task: &Task) -> Result<(u32, Option<ObjectId>), String> {
    let (node, block) = txn.node_at(task)?;
    Ok((block, task.candidate(node)))
}

fn kernel_charge(txn: &RulesTxn) -> usize {
    let charge = |frame: &Frame| match frame {
        Frame::Kernel { task } => stored_history::payload_charge(task),
        _ => 0,
    };
    (txn.state.rules.all_frames()).fold(0, |sum, f| sum.saturating_add(charge(f)))
}
