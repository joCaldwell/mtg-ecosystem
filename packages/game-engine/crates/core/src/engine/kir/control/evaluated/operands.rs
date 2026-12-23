use super::*;
use mtg_contracts::kir::{Fixed, Lasting};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn step_instance(
        &self,
        task: &Task,
    ) -> Result<StepInstance, String> {
        step_instance(self, task)
    }

    #[inline]
    pub(super) fn step_collector(&self) -> Result<(&StepResults, u64), String> {
        step_collector(self)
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
    pub(in crate::engine) fn result_zone(zone: ResultZone) -> Result<Zone, String> {
        result_zone(zone)
    }

    /// CR 118.12: record a decision step once, in the root collector.
    #[inline]
    pub(in crate::engine::kir::control) fn record_decision(
        &mut self,
        task: &Task,
        decision: StepDecision,
    ) -> Result<(), String> {
        record_decision(self, task, decision)
    }

    /// CR 118.12: an earlier sibling decision step's record, `None` when a
    /// conditional step decided nothing. A reader that runs before its
    /// decision settled is an invariant error.
    #[inline]
    pub(in crate::engine) fn read_decision(
        &self,
        task: &Task,
        step: u32,
    ) -> Result<Option<StepDecision>, String> {
        read_decision(self, task, step)
    }

    /// CR 608.2c: the sequence whose earlier steps a reader at `task` reads,
    /// and the reader's member index in it. The reader is a member of that
    /// sequence, or sits inside one member through single-child control
    /// bodies only (`If`, `Optional`, `IfPays`, `UnlessPays`) or an owner
    /// return; it never reads across another sequence, any other `ForEach`
    /// or a `Choose`.
    #[inline]
    pub(super) fn enclosing_seq(&self, task: &Task) -> Option<(Task, u32)> {
        enclosing_seq(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn read_step_result(
        &self,
        task: &Task,
        step: u32,
    ) -> Result<Option<&StepResult>, String> {
        read_step_result(self, task, step)
    }

    /// CR 111.1, 120.8: the actual objects of this step in the current iteration.
    #[inline]
    pub(in crate::engine) fn step_objects(
        &self,
        task: &Task,
        step: u32,
    ) -> Result<Vec<ObjectId>, String> {
        step_objects(self, task, step)
    }

    /// A result set's recorded result with the verb that produced it, which
    /// a per-player `ForEach` body member also reads.
    #[inline]
    pub(super) fn read_result_set_by(
        &self,
        task: &Task,
        step: u32,
    ) -> Result<(Option<&StepResult>, EvaluatedVerb), String> {
        read_result_set_by(self, task, step)
    }

    #[inline]
    pub(super) fn present_operand<T>(
        slot: &OperandSlot,
        value: Resolved<T>,
    ) -> Result<Option<T>, String> {
        present_operand(slot, value)
    }

    #[inline]
    pub(in crate::engine) fn denoted_players(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        denoted_players(self, task, player)
    }

    #[inline]
    pub(super) fn evaluated_players(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        evaluated_players(self, task, player)
    }

    /// CR 800.4i: how many players who have left the game a counted group still
    /// includes, because its test is something that happened to them this turn.
    #[inline]
    pub(in crate::engine::kir::control) fn departed_members(
        &self,
        task: &Task,
        players: &PlayerExpr,
    ) -> Result<usize, String> {
        departed_members(self, task, players)
    }

    // CR 608.2b, 800.4i: a reference still denotes a player who was a legal
    // target at resolution start. Information reads can use departure LKI.
    #[inline]
    pub(in crate::engine::kir::control) fn measured_player(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<PlayerId>, String> {
        measured_player(self, task, player)
    }

    /// CR 508.4, 608.2h: what an entrant put onto the battlefield attacking
    /// attacks, read as the step is performed.
    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_entry_attack(
        &self,
        task: &Task,
        attack: Option<&mtg_contracts::kir::AttackEntry>,
    ) -> Result<Option<EntryAttack>, String> {
        evaluated_entry_attack(self, task, attack)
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
    pub(super) fn grant_play(
        &mut self,
        task: Task,
        operands: Evaluated<'_>,
        block: u32,
    ) -> Result<(), String> {
        grant_play(self, task, operands, block)
    }

    /// CR 611.2a-c, 613.1, 400.7: the continuous effect a step inside an
    /// evaluated program creates. A bound pool names the exact successors
    /// still in their recorded public zone; a matching set, as one member
    /// of an enclosing `ForEach`, captures the objects present as the step
    /// is performed. With no recipient it creates nothing.
    #[inline]
    pub(in crate::engine) fn nested_continuous_kind(
        &self,
        task: &Task,
        verb: &Verb,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        nested_continuous_kind(self, task, verb)
    }

    #[inline]
    pub(in crate::engine) fn nested_continuous(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        nested_continuous(self, task, verb, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_effect(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        nested_effect(self, task, verb, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_add_phases(
        &mut self,
        task: Task,
        phases: &[mtg_contracts::kir::PhaseKind],
    ) -> Result<(), String> {
        nested_add_phases(self, task, phases)
    }

    #[inline]
    pub(in crate::engine) fn nested_set_day_night(
        &mut self,
        task: Task,
        to: mtg_contracts::kir::DayNight,
        block: u32,
    ) -> Result<(), String> {
        nested_set_day_night(self, task, to, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_add_turns(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        count: u32,
    ) -> Result<(), String> {
        nested_add_turns(self, task, player, count)
    }

    #[inline]
    pub(in crate::engine) fn nested_lose_mana(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        block: u32,
    ) -> Result<(), String> {
        nested_lose_mana(self, task, player, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_add_skips(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        skip: turns::NewSkip,
    ) -> Result<(), String> {
        nested_add_skips(self, task, player, skip)
    }

    #[inline]
    pub(in crate::engine) fn nested_attach(
        &mut self,
        task: Task,
        what: Ref,
        to: Ref,
        block: u32,
    ) -> Result<(), String> {
        nested_attach(self, task, what, to, block)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn live_result(
        &self,
        task: &Task,
        step: u32,
        zone: ResultZone,
        filter: &Pred,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        live_result(self, task, step, zone, filter)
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
    pub(super) fn evaluated_set(
        &self,
        task: &Task,
        zone: &ZoneExpr,
        filter: &Pred,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        evaluated_set(self, task, zone, filter)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_amount(
        &self,
        task: &Task,
        amount: &Amount,
    ) -> Result<Resolved<Quantity>, String> {
        evaluated_amount(self, task, amount)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_performable(
        &self,
        task: &Task,
        verb: &Verb,
    ) -> Result<bool, String> {
        evaluated_performable(self, task, verb)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn evaluate_step(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        evaluate_step(self, task, verb, block)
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

fn step_collector(txn: &RulesTxn) -> Result<(&StepResults, u64), String> {
    let Some(Frame::Kernel { task }) = txn.state.rules.frames.get(1) else {
        return Err("missing step collector".into());
    };
    match &task.stage {
        Stage::Complete {
            results,
            first_batch,
            ..
        } => Ok((results, *first_batch)),
        _ => Err("invalid step collector".into()),
    }
}

fn complete_evaluated(
    txn: &mut RulesTxn,
    task: &Task,
    result: Option<StepResult>,
    outcomes: impl IntoIterator<Item = InstructionOutcome>,
) -> Result<(), String> {
    if let Some(result) = result {
        record_evaluated_result(txn, task, result)?;
    }
    txn.kernel_results()?.extend(outcomes);
    txn.return_kernel(task.resume)
}

pub(super) fn record_evaluated_result(
    txn: &mut RulesTxn,
    task: &Task,
    result: StepResult,
) -> Result<(), String> {
    let step = txn.step_instance(task)?;
    let Some(Frame::Kernel { task: root }) = txn.rules_mut().frames.get_mut(1) else {
        return Err("missing step collector".into());
    };
    let Stage::Complete { results, .. } = &mut root.stage else {
        return Err("invalid step collector".into());
    };
    if results
        .0
        .insert((step.path, step.iterations), result)
        .is_some()
    {
        return Err("step already performed".into());
    }
    Ok(())
}

/// CR 603.12, 603.12a: the action at `step`, just before the trigger, was
/// performed when its result amount is positive: tokens created (CR 111.1),
/// cards milled (CR 701.17b), permanents sacrificed, or objects moved to
/// exile or the battlefield (`kir::performed_producer`). A declined "may"
/// leaves no result. One instruction is one occurrence, so the trigger
/// fires once, on the result's first event.
fn collect_reflexive_step(txn: &mut RulesTxn, task: &Task, step: u32) -> Result<(), String> {
    let (parent, current) = txn
        .enclosing_seq(task)
        .ok_or("reflexive trigger outside sequence")?;
    let (Node::Seq(nodes), _) = txn.node_at(&parent)? else {
        return Err("reflexive trigger outside sequence".into());
    };
    if step.checked_add(1) != Some(current) {
        return Err("reflexive trigger producer is not adjacent".into());
    }
    let verb = nodes
        .get(step as usize)
        .ok_or("missing reflexive trigger producer")
        .and_then(|node| kir::performed_producer(node).map_err(|rejection| rejection.detail()))?;
    let to = match verb {
        Verb::Move { to, .. } => Some(RulesTxn::result_zone(
            kir::move_result_zone(to).ok_or("reflexive movement without a result zone")?,
        )?),
        _ => None,
    };
    let Some(result) = txn.read_step_result(task, step)? else {
        return Ok(());
    };
    if result
        .amount
        .as_ref()
        .is_none_or(|amount| *amount <= Quantity::zero())
    {
        return Ok(());
    }
    // CR 614.6: a keyword action is performed wherever a replacement sent
    // what it moved, so only a move reads its one movement.
    let Some(to) = to else {
        let event = result
            .events
            .first()
            .cloned()
            .ok_or("performed step without an event")?;
        return txn.collect_reflexive_performed(event, None);
    };
    let ([event], [member]) = (result.events.as_slice(), result.objects.as_slice()) else {
        return Err("reflexive move requires one moved object".into());
    };
    let (event, member) = (event.clone(), member.clone());
    let actual = txn
        .kernel_results()?
        .iter()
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

/// The one zone a fixed result zone names. A mill's cards have none: each
/// is wherever its own move put it (CR 701.17c).
fn result_zone(zone: ResultZone) -> Result<Zone, String> {
    match zone {
        ResultZone::Battlefield => Ok(Zone::Battlefield),
        ResultZone::Exile => Ok(Zone::Exile),
        ResultZone::Stack => Ok(Zone::Stack),
        ResultZone::MillDestination => Err("a mill result has no single zone".into()),
    }
}

/// CR 400.7: whether an object at `at` may be a `zone` result's member. A
/// milled card is found only in a public zone, its owner's graveyard or
/// exile under a replacement (CR 701.17c, 614.1a), never face down.
fn in_result_zone(zone: ResultZone, object: &Object) -> bool {
    match zone {
        ResultZone::MillDestination => {
            matches!(object.zone, Zone::Graveyard { .. })
                || (object.zone == Zone::Exile && object.exiled_face_down.is_none())
        }
        fixed => result_zone(fixed).is_ok_and(|expected| object.zone == expected),
    }
}

fn record_decision(txn: &mut RulesTxn, task: &Task, decision: StepDecision) -> Result<(), String> {
    let Some(Frame::Kernel { task: root }) = txn.rules_mut().frames.get_mut(1) else {
        return Err("missing step collector".into());
    };
    let Stage::Complete { decisions, .. } = &mut root.stage else {
        return Err("invalid step collector".into());
    };
    if decisions
        .0
        .insert((task.path.clone(), task.iterations.clone()), decision)
        .is_some()
    {
        return Err("step already decided".into());
    }
    Ok(())
}

/// CR 118.12: the decision step `step` of the reader's sequence recorded.
/// `None` when that step is conditional and its condition did not hold, so
/// nothing was decided (`kir::decided_step`).
fn read_decision(txn: &RulesTxn, task: &Task, step: u32) -> Result<Option<StepDecision>, String> {
    let (mut parent, current) = txn.enclosing_seq(task).ok_or("decision outside sequence")?;
    let (Node::Seq(nodes), _) = txn.node_at(&parent)? else {
        return Err("decision outside sequence".into());
    };
    if step >= current {
        return Err("decision does not precede its reader".into());
    }
    let Some((_, below)) = nodes.get(step as usize).and_then(kir::decided_step) else {
        return Err("missing decision step".into());
    };
    parent.path.push(step);
    parent.path.extend_from_slice(below);
    let Some(Frame::Kernel { task: root }) = txn.state.rules.frames.get(1) else {
        return Err("missing step collector".into());
    };
    let Stage::Complete { decisions, .. } = &root.stage else {
        return Err("invalid step collector".into());
    };
    match decisions.0.get(&(parent.path, parent.iterations)) {
        Some(decision) => Ok(Some(*decision)),
        None if !below.is_empty() => Ok(None),
        None => Err("decision step was not decided".into()),
    }
}

fn enclosing_seq(txn: &RulesTxn, task: &Task) -> Option<(Task, u32)> {
    let mut parent = task.clone();
    loop {
        let current = parent.path.pop()?;
        match txn.node_at(&parent).ok()?.0 {
            node if node.reads_outer_capture() => {}
            Node::Seq(_) => return Some((parent, current)),
            node if node.attachment_operands().is_some() => {}
            // CR 110.2a, 608.2f: one action at one address, with no member
            // iteration, whose set may be an earlier step's result.
            node if node.returned_to_owners().is_some() => {}
            Node::If { .. }
            | Node::Optional { .. }
            | Node::IfPays { .. }
            | Node::UnlessPays { .. } => {}
            _ => return None,
        }
    }
}

/// CR 608.2c, 608.2h: [`enclosing_seq`], also from a per-player `ForEach`
/// body: each member reads the step's result as it settled when that step
/// ended, under the sequence's own iterations.
fn result_seq(txn: &RulesTxn, task: &Task) -> Option<(Task, u32)> {
    let mut parent = task.clone();
    loop {
        let current = parent.path.pop()?;
        match txn.node_at(&parent).ok()?.0 {
            node if node.reads_outer_capture() => {}
            Node::Seq(_) => return Some((parent, current)),
            Node::If { .. }
            | Node::Optional { .. }
            | Node::IfPays { .. }
            | Node::UnlessPays { .. } => {}
            Node::ForEach {
                over: Domain::Players { .. },
                ..
            } => {
                parent.iterations.pop()?;
            }
            _ => return None,
        }
    }
}

fn step_objects(txn: &RulesTxn, task: &Task, step: u32) -> Result<Vec<ObjectId>, String> {
    Ok(txn
        .read_step_result(task, step)?
        .into_iter()
        .flat_map(|r| &r.objects)
        .map(|hit| hit.prior)
        .collect())
}

fn read_step_result<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
    step: u32,
) -> Result<Option<&'txn StepResult>, String> {
    Ok(read_in_seq(txn, txn.enclosing_seq(task), step)?.0)
}

fn read_result_set_by<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
    step: u32,
) -> Result<(Option<&'txn StepResult>, EvaluatedVerb), String> {
    let (result, verb) = read_in_seq(txn, result_seq(txn, task), step)?;
    Ok((result, verb.ok_or("numeric step has no result set")?))
}

fn read_in_seq(
    txn: &RulesTxn,
    found: Option<(Task, u32)>,
    step: u32,
) -> Result<(Option<&StepResult>, Option<EvaluatedVerb>), String> {
    let (mut parent, current) = found.ok_or("step result outside sequence")?;
    let (Node::Seq(nodes), _) = txn.node_at(&parent)? else {
        return Err("step result outside sequence".into());
    };
    if step >= current {
        return Err("step result does not dominate its reader".into());
    }
    let node = nodes.get(step as usize).ok_or("missing step producer")?;
    let (verb, child) = if node.projects_number() || node.projects_players() {
        (None, None)
    } else {
        let (signature, child) = kir::step_producer(node).ok_or("missing step producer")?;
        (Some(signature.verb), child)
    };
    parent.path.push(step);
    parent.path.extend(child);
    let result = txn
        .step_collector()?
        .0
        .0
        .get(&(parent.path, parent.iterations));
    if result.is_none() && node.verb().and_then(kir::group_movement_player).is_some() {
        return Err("missing settled group movement result".into());
    }
    Ok((result, verb))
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

fn denoted_players(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    denoted_players_in_frame(txn, txn.kernel_root()?, Some(task), player)
}

pub(in crate::engine::kir) fn denoted_players_in_frame(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let players = match player {
        PlayerExpr::Is {
            who: Ref::Controller { .. },
        } => vec![entry.controller],
        PlayerExpr::Is {
            who: Ref::BoundVar { id },
        } => match task.and_then(|task| task.bindings.get(id)) {
            Some(Binding::Players(players)) => players.clone(),
            _ => return Err("missing kernel player binding".into()),
        },
        PlayerExpr::Is {
            who: Ref::ActivePlayer,
        } => txn.state.rules.active.into_iter().collect(),
        PlayerExpr::EachPlayer => txn.apnap_players(),
        PlayerExpr::OpponentsOf { player } => {
            match denoted_players_in_frame(txn, frame, task, player)? {
                Resolved::Present(players) => match players.as_slice() {
                    [player] => txn
                        .apnap_players()
                        .into_iter()
                        .filter(|other| other != player)
                        .collect(),
                    [] => Vec::new(),
                    _ => return Err("opponents require one reference player".into()),
                },
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        PlayerExpr::Union { members } => {
            let mut present = false;
            let mut absent = None;
            let mut union = Vec::new();
            for member in members {
                match denoted_players_in_frame(txn, frame, task, member)? {
                    Resolved::Present(players) => {
                        present = true;
                        union.extend(players);
                    }
                    Resolved::Absent(reason) => {
                        absent.get_or_insert(reason);
                    }
                }
            }
            if !present {
                return Ok(Resolved::Absent(absent.ok_or("empty union of players")?));
            }
            txn.apnap_seats().filter(|p| union.contains(p)).collect()
        }
        PlayerExpr::Where {
            players,
            var,
            condition,
        } => {
            let players = match denoted_players_in_frame(txn, frame, task, players)? {
                Resolved::Present(players) => players,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            let task = task.ok_or("player filter requires a resolving task")?;
            let mut selected = Vec::new();
            for player in players {
                if txn.evaluate_condition(
                    &condition::CondCtx::Resolution {
                        task: &task.with_player(*var, player)?,
                    },
                    condition,
                )? {
                    selected.push(player);
                }
            }
            selected
        }
        PlayerExpr::Is {
            who: Ref::EventPlayer { role },
        } => {
            // CR 603.2, 508.5: the attack on an enchanted player records
            // the attacking player in the occurrence's binding.
            let player = entry
                .kind
                .event_binding()?
                .role_player(*role)
                .filter(|player| {
                    *role != kir::EventPlayerRole::AttackingOpponent || *player != entry.controller
                });
            let Some(player) = player else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            vec![player]
        }
        // CR 702.174k, 800.4d: a chosen opponent who left gets nothing.
        PlayerExpr::Is {
            who: Ref::ChosenOpponent,
        } => match history_query::chosen_opponent(txn, entry)? {
            None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
            Some(player) if !txn.is_live(player) => {
                return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
            }
            Some(player) => vec![player],
        },
        PlayerExpr::Is {
            who: Ref::Target { slot },
        } => {
            let Some(&player) = txn.bound_player_target(entry, *slot as usize) else {
                return Ok(Resolved::Absent(AbsentReason::NotChosen));
            };
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            vec![player]
        }
        PlayerExpr::Is {
            who: Ref::CostResult {
                role: StepRole::Player,
            },
        } => {
            let facts = txn
                .paid_cost_object(entry)
                .ok_or("missing paid cost result")?;
            vec![facts.controller]
        }
        PlayerExpr::Is {
            who: Ref::StepResult { step, .. },
        } => {
            let task = task.ok_or("player step result requires a resolving task")?;
            let Some(result) = txn.read_step_result(task, *step)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            result.players.clone()
        }
        PlayerExpr::ControllerOf {
            object: Ref::EventStackObject,
        } => {
            vec![txn.event_stack_controller(frame.stack_id)?]
        }
        // CR 603.7c, 608.2h: the departed target's captured controller.
        PlayerExpr::ControllerOf {
            object: Ref::Captured,
        } => vec![txn.captured_controller(frame)?],
        PlayerExpr::OwnerOf {
            object: Ref::BoundVar { id },
        } => {
            let Some(Binding::Objects(objects)) = task.and_then(|task| task.bindings.get(id))
            else {
                return Err("missing owner binding".into());
            };
            // CR 108.3: the card's owner is fixed even if the object leaves
            // during an entry choice. Move membership is checked separately.
            // CR 608.2f: an owner of several bound cards acts once.
            let owners = objects
                .iter()
                .map(|object| txn.state.rules.cards.get(&object.card).map(|c| c.owner))
                .collect::<Option<BTreeSet<_>>>()
                .ok_or("missing owned card")?;
            txn.apnap_seats().filter(|p| owners.contains(p)).collect()
        }
        PlayerExpr::OwnerOf {
            object: Ref::EventObject { role },
        } => {
            let binding = txn.entry(frame.stack_id)?.kind.event_binding()?;
            let Some(owner) = binding.owner(*role) else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            vec![owner]
        }
        PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => {
            let owner = matches!(player, PlayerExpr::OwnerOf { .. });
            if let Ref::Target { slot } = object {
                if frame.legal_targets.get(*slot as usize) != Some(&true) {
                    return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                }
                let target = txn.kernel_target_facts(frame, *slot)?;
                vec![if owner {
                    target.object().ok_or("missing target object facts")?.owner
                } else {
                    target.controller()
                }]
            } else {
                let Some(facts) = measured_object(txn, frame, task, object)? else {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                };
                vec![if owner { facts.owner } else { facts.controller }]
            }
        }
        _ => return Err("kernel player expression has no audited evaluation".into()),
    };
    Ok(Resolved::Present(players))
}

fn evaluated_players(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    if let Some(members) = txn.player_action_members(task)? {
        let mut players = BTreeSet::new();
        for (_, member) in members {
            if let Resolved::Present(resolved) = txn.evaluated_players(&member, player)? {
                players.extend(resolved);
            }
        }
        return Ok(Resolved::Present(
            txn.apnap_seats()
                .filter(|seat| players.contains(seat))
                .collect(),
        ));
    }
    let mut players = match txn.denoted_players(task, player)? {
        Resolved::Present(players) => players,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    if !players.is_empty() {
        players.retain(|player| txn.is_live(*player));
        if players.is_empty() {
            return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
        }
    }
    Ok(Resolved::Present(players))
}

fn departed_members(txn: &RulesTxn, task: &Task, players: &PlayerExpr) -> Result<usize, String> {
    let mut count = 0;
    if let PlayerExpr::Where {
        players: group,
        var,
        condition,
    } = players
        && let Cond::Compare {
            left: Amount::History { .. },
            cmp: mtg_contracts::kir::Cmp::AtLeast,
            right: Amount::Fixed { value },
        } = condition.as_ref()
        && *value > Quantity::default()
        && (group.is_opponents_of_you() || **group == PlayerExpr::EachPlayer)
    {
        let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
        for seat in txn.apnap_seats() {
            if !txn.is_live(seat)
                && (seat != you || **group == PlayerExpr::EachPlayer)
                && txn.condition(&task.with_player(*var, seat)?, condition)?
            {
                count += 1;
            }
        }
    }
    Ok(count)
}

/// CR 508.4a: a named player that denotes nothing gives no attack. CR
/// 702.49c, 506.4c: "the same as" the creature a cost returned reads its
/// recorded attack; one not attacking, or whose planeswalker was removed
/// from combat, gives none.
fn evaluated_entry_attack(
    txn: &RulesTxn,
    task: &Task,
    attack: Option<&mtg_contracts::kir::AttackEntry>,
) -> Result<Option<EntryAttack>, String> {
    use mtg_contracts::kir::AttackEntry;
    let defender = |defender| Some(EntryAttack::Defender { defender });
    Ok(match attack {
        None => None,
        Some(AttackEntry::Chosen { player: None }) => Some(EntryAttack::Chosen { player: None }),
        Some(AttackEntry::Chosen {
            player: Some(player),
        }) => match measured_player(txn, task, &PlayerExpr::Is { who: *player })? {
            Resolved::Present(player) => Some(EntryAttack::Chosen {
                player: Some(player),
            }),
            Resolved::Absent(_) => None,
        },
        Some(AttackEntry::Player { player }) => {
            match measured_player(txn, task, &PlayerExpr::Is { who: *player })? {
                Resolved::Present(player) => defender(AttackDefender {
                    player,
                    planeswalker: None,
                }),
                Resolved::Absent(_) => None,
            }
        }
        Some(AttackEntry::SameAs {
            object: Ref::CostResult {
                role: StepRole::Objects,
            },
        }) => {
            let entry = txn.entry(txn.kernel_root()?.stack_id)?;
            txn.paid_cost_attack(entry).and_then(defender)
        }
        Some(AttackEntry::SameAs { .. }) => return Err("unaudited attack-like object".into()),
    })
}
fn measured_player(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Resolved<PlayerId>, String> {
    match denoted_players_in_frame(txn, txn.kernel_root()?, Some(task), player)? {
        Resolved::Present(players) => match players.as_slice() {
            [player] => Ok(Resolved::Present(*player)),
            [] => Ok(Resolved::Absent(AbsentReason::NoMatchingPlayer)),
            _ => Err("player measure requires one player".into()),
        },
        Resolved::Absent(reason) => Ok(Resolved::Absent(reason)),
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
        Ref::CostResult {
            role: StepRole::Objects,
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
        Ref::StepResult {
            step,
            role: StepRole::Objects,
        } => {
            let task = task.ok_or("object step result requires a resolving task")?;
            let Some(result) = txn.read_step_result(task, *step)? else {
                return Ok(None);
            };
            let member = match result.objects.as_slice() {
                [] => return Ok(None),
                [member] => member,
                _ => return Err("expected one measured step object".into()),
            };
            if member.destination == Some(Zone::Battlefield) {
                let successor = member
                    .successor
                    .ok_or("battlefield result without successor")?;
                if txn.current(successor)?.zone != Zone::Battlefield {
                    return Err("measured battlefield result left before the read".into());
                }
                return txn.object_before(successor).map(Some);
            }
            if txn.current(member.prior).is_ok() {
                return txn.object_before(member.prior).map(Some);
            }
            // CR 608.2h: an object moved from a public zone to a hidden
            // one is read from its last-known information. Only a card
            // hidden in its origin and destination and never revealed has
            // no public information, so nothing is read (cf. CR 701.9c).
            // A public-origin member without it stays an error.
            if let Some(known) = member
                .last_known
                .as_deref()
                .or(member.public_card.as_deref())
            {
                return Ok(Some(known.clone()));
            }
            if member.destination.is_some_and(hidden_zone) {
                return Ok(None);
            }
            Err("missing last-known step object".into())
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
                if !onto_battlefield(txn, task)?
                    || txn.state.rules.cards[&card.card].owner == entry.controller =>
            {
                card
            }
            _ => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
        },
        Ref::CostResult {
            role: StepRole::Objects,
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
        SetExpr::Pool {
            pool:
                Ref::StepResult {
                    step,
                    role: StepRole::Objects,
                },
        } => {
            let Some(result) = txn.read_step_result(task, *step)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            result.objects.iter().map(|object| object.prior).collect()
        }
        SetExpr::Pool { .. } => txn.control_objects(task, set)?,
        // CR 607.2a, 113.7a: the invocation's source, even one gone since
        // it was activated, names the incarnation whose cards it reads.
        SetExpr::LinkedExile { .. } => super::movement::linked_members(txn)?,
        // CR 608.2b: an unchosen or illegal member is simply not acted on.
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(txn.kernel_root()?, slots)?,
        SetExpr::EventMembers { role } => {
            let entry = txn.entry(txn.kernel_root()?.stack_id)?;
            let StackKind::Triggered { witness, .. } = &entry.kind else {
                return Err("event members outside a triggered ability".into());
            };
            witness.live_event_members(txn, *role)?
        }
        SetExpr::Captured {} => txn.resolution_capture_members(txn.kernel_root()?)?,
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
        SetExpr::LiveResult { step, zone, filter } => {
            return txn.live_result(task, *step, *zone, filter);
        }
        SetExpr::Revealed {
            var,
            filter,
            except,
        } => txn.revealed_objects(task, *var, filter, *except)?,
        SetExpr::Result { .. } => {
            return Err("read-only step result used for an object action".into());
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

fn grant_play(
    txn: &mut RulesTxn,
    task: Task,
    operands: Evaluated<'_>,
    block: u32,
) -> Result<(), String> {
    use mtg_contracts::kir::PlayZone;
    let Evaluated::GrantPlay {
        what,
        action,
        cost,
        spend,
        until,
    } = operands
    else {
        return Err("expected a play permission".into());
    };
    let zone = match what {
        SetExpr::LiveResult {
            zone: ResultZone::Exile,
            ..
        } => PlayZone::Exile,
        _ => PlayZone::OwnGraveyard,
    };
    let (mut objects, filter) = match what {
        // CR 611.2c: a rules change stays live, a granted ability captures
        // its recipients just like a targeted grant.
        SetExpr::Matching { filter, .. } if cost.is_none() => (vec![], Some(filter.clone())),
        _ => (
            match txn.evaluated_objects(&task, what)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            },
            None,
        ),
    };
    // CR 111.7: a token that left the battlefield ceases to exist, so no
    // permission ever names one.
    objects.retain(|object| !txn.state.rules.tokens.contains_key(&object.card));
    objects.sort();
    objects.dedup();
    if objects.is_empty() && filter.is_none() {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    }
    let frame = txn.kernel_root()?.clone();
    let actual = txn.create_resolved_effect(
        (&frame, &task.path),
        ResolvedEffectKind::PlayPermission {
            zone,
            objects,
            filter,
            cost: cost.cloned(),
            spend,
            action,
        },
        until,
        block,
    )?;
    txn.complete_evaluated(
        &task,
        None,
        [InstructionOutcome::Effect {
            actual: Some(actual),
        }],
    )
}

fn nested_continuous_kind(
    txn: &RulesTxn,
    task: &Task,
    verb: &Verb,
) -> Result<Option<ResolvedEffectKind>, String> {
    use mtg_contracts::kir::{
        Change, ChangeOp, ChosenValue, ColorsValue, SubtypeFamily, SubtypesValue,
    };
    let Verb::Continuous(Lasting {
        hold: Fixed { what, .. },
        changes,
    }) = verb
    else {
        return Err("unexpected nested continuous effect".into());
    };
    let spell = txn.stack_spell_target(txn.kernel_root()?, what)?;
    let mut targets = match what {
        SetExpr::Matching { zone, filter } => txn.bound_set(task, zone, filter)?,
        // CR 109.2b: the spell arm of a checked target.
        _ if spell.is_some() => spell.and_then(|spell| spell.source).into_iter().collect(),
        _ => match txn.evaluated_objects(task, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => return Ok(None),
        },
    };
    // CR 400.7, 611.2c, 702.26e: capture the current incarnation in
    // the result zone, otherwise a present permanent or targeted spell.
    targets.retain(|target| {
        txn.current(*target).is_ok_and(|o| match what {
            SetExpr::LiveResult { zone, .. } => {
                in_result_zone(*zone, o) && o.exiled_face_down.is_none()
            }
            _ => {
                o.present_on_battlefield()
                    || spell.is_some_and(|spell| spell.source == Some(*target))
            }
        })
    });
    // CR 701.47a: "If it isn't a [subtype], it becomes a [subtype]" (amass's
    // bound Army): a member that already has every added subtype gets no
    // effect. A "[type] in addition" setter (CR 205.1b) shares this shape but
    // is never optional (`kir::optional_feasible`).
    let additions: Option<Vec<&String>> = changes
        .iter()
        .map(|change| match change {
            Change::Subtypes {
                op: ChangeOp::Add,
                family: SubtypeFamily::Creature,
                subtypes: SubtypesValue::Listed { subtypes },
            } => Some(subtypes),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .map(|lists| lists.into_iter().flatten().collect());
    if let Some(subtypes) = additions {
        targets.retain(|target| {
            txn.characteristics(*target)
                .is_ok_and(|c| subtypes.iter().any(|subtype| !c.has_subtype(subtype)))
        });
    }
    targets.sort_unstable();
    targets.dedup();
    if targets.is_empty() {
        return Ok(None);
    }
    // CR 608.2b, 400.7: the original as the step is performed.
    if let [Change::Copy { of, exceptions }] = changes.as_slice() {
        let original = match txn.evaluated_object(task, of)? {
            Resolved::Present(object) => Some(object),
            Resolved::Absent(_) => None,
        };
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        return txn.copy_effect(&targets, original, exceptions, entry);
    }
    let mut resolved = Vec::with_capacity(changes.len());
    for change in changes {
        resolved.push(match change {
            // CR 108.3: each member's owner, whom the layer reads.
            Change::Controller {
                player:
                    PlayerExpr::OwnerOf {
                        object: Ref::Recipient,
                    },
            } => ResolvedChange::Owners,
            Change::Controller { player } => {
                let [recipient] = txn.control_players(task, player)?[..] else {
                    return Ok(None);
                };
                if !txn.is_live(recipient) {
                    return Ok(None);
                }
                ResolvedChange::Controller { player: recipient }
            }
            // CR 608.2d, 608.2h: the colours the enclosing choice named, saved
            // as the effect begins.
            Change::Colors {
                op,
                colors: ColorsValue::Chosen { var },
            } => {
                let Some(Binding::Value(ChosenValue::Colors { colors })) = task.bindings.get(var)
                else {
                    return Err("missing chosen colors".into());
                };
                ResolvedChange::Colors {
                    op: *op,
                    colors: colors.clone(),
                }
            }
            // CR 608.2d, 608.2h: the type the enclosing choice named, saved
            // as the effect begins.
            Change::Subtypes {
                op,
                family,
                subtypes: SubtypesValue::Chosen { var },
            } => {
                let subtype = match task.bindings.get(var) {
                    Some(Binding::Value(value)) => value.subtype(),
                    _ => None,
                };
                let subtype = subtype.ok_or("missing chosen subtype")?;
                ResolvedChange::Types {
                    types: Change::Subtypes {
                        op: *op,
                        family: *family,
                        subtypes: SubtypesValue::list([subtype]),
                    },
                }
            }
            // CR 608.2d, 105.4: the colour the enclosing choice named, saved
            // as its protection keyword.
            Change::ColorProtection {
                colors: ColorsValue::Chosen { var },
            } => {
                let Some(Binding::Value(ChosenValue::Colors { colors })) = task.bindings.get(var)
                else {
                    return Err("missing chosen colors".into());
                };
                ResolvedChange::AddKeywords {
                    keywords: colors
                        .iter()
                        .map(|c| {
                            mtg_contracts::fixed_color_protection::keyword_for_color(*c)
                                .copied()
                                .ok_or("protection colour")
                        })
                        .collect::<Result<_, _>>()?,
                }
            }
            Change::GrantAbility { .. } => ResolvedChange::GrantAbility {
                step: txn.grant_step(txn.kernel_root()?.stack_id, |step| step == verb)?,
            },
            // CR 608.2h, 611.2c: save a settled count as the effect begins.
            Change::PowerToughness { power, toughness } if !change.fixed_amounts() => {
                let delta = |amount: &Amount| {
                    if let Some(value) = amount.as_fixed() {
                        return Ok(Some(value.clone()));
                    }
                    let (negated, count) = amount.sign_split();
                    Ok::<_, String>(match txn.evaluated_amount(task, count)? {
                        Resolved::Present(count) => Some(
                            crate::engine::kir::exec::continuous::signed_delta(negated, count),
                        ),
                        Resolved::Absent(_) => None,
                    })
                };
                let (Some(power), Some(toughness)) = (delta(power)?, delta(toughness)?) else {
                    return Ok(None);
                };
                ResolvedChange::PowerToughness {
                    deltas: vec![VisiblePtDelta { power, toughness }; targets.len()],
                }
            }
            // CR 107.1b, 611.2d, 613.4b: a base stat keeps its sign.
            Change::SetPowerToughness { power, toughness } => {
                let mut stats = [None, None];
                for (stat, amount) in stats.iter_mut().zip([power, toughness]) {
                    let Some(amount) = amount else { continue };
                    let Resolved::Present(value) = txn.evaluated_amount(task, amount)? else {
                        return Ok(None);
                    };
                    *stat = Some(value);
                }
                let [power, toughness] = stats;
                ResolvedChange::SetPowerToughness { power, toughness }
            }
            change => RulesTxn::fixed_resolved_change(change, targets.len())?
                .ok_or("nested continuous amount")?,
        });
    }
    Ok(Some(ResolvedEffectKind::Continuous {
        targets,
        changes: resolved,
        announced_x: None,
    }))
}

fn nested_continuous(
    txn: &mut RulesTxn,
    task: Task,
    verb: &Verb,
    block: u32,
) -> Result<(), String> {
    let Some(kind) = txn.nested_continuous_kind(&task, verb)? else {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    };
    let Verb::Continuous(Lasting {
        hold: Fixed { until, .. },
        ..
    }) = verb
    else {
        return Err("unexpected nested continuous effect".into());
    };
    // CR 608.2c, 611.2c: the step's objects are the set the effect
    // captured ("them"), all on the battlefield as it begins.
    let targets = match &kind {
        ResolvedEffectKind::Continuous { targets, .. } => targets.as_slice(),
        ResolvedEffectKind::Copy { target, .. } => std::slice::from_ref(target),
        _ => return Err("unexpected nested continuous effect".into()),
    };
    let result = battlefield_result(txn, targets)?;
    let frame = txn.kernel_root()?.clone();
    let actual = txn.create_resolved_effect((&frame, &task.path), kind, until, block)?;
    txn.complete_evaluated(
        &task,
        Some(result),
        [InstructionOutcome::Effect {
            actual: Some(actual),
        }],
    )
}

/// CR 506.4, 611.2, 614.1: a combat restriction, a resolving replacement or
/// an installed rule at a nested address, read as at top level from the instruction's
/// resolving frame. Its origin records the task's address; the checker
/// admits it only where each enclosing node performs it at most once.
fn nested_effect(txn: &mut RulesTxn, task: Task, verb: &Verb, block: u32) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let (kinds, until) = match verb {
        // CR 608.2b, 611.2c: one restriction per legal member of a target
        // set, as at top level.
        Verb::SetCombatRules {
            affects,
            rules,
            until,
        } => (
            txn.combat_rule_kinds(&frame, Some(&task), affects, rules)?,
            until,
        ),
        Verb::InstallReplacement {
            replacement: rule,
            until,
        } => (
            replacement::installed(txn, &frame, Some(&task), rule)?,
            until,
        ),
        Verb::InstallRule { rule, until } => (
            txn.installed_rule_kinds(&frame, Some(&task), rule, until)?,
            until,
        ),
        _ => return Err("unexpected nested effect".into()),
    };
    if kinds.is_empty() {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    }
    let mut outcomes = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let actual = txn.create_resolved_effect((&frame, &task.path), kind, until, block)?;
        outcomes.push(InstructionOutcome::Effect {
            actual: Some(actual),
        });
    }
    txn.complete_evaluated(&task, None, outcomes)
}

/// CR 500.8: "if you do, ... after this phase" or "after this main phase,
/// there is an additional combat phase".
fn nested_add_phases(
    txn: &mut RulesTxn,
    task: Task,
    phases: &[mtg_contracts::kir::PhaseKind],
) -> Result<(), String> {
    txn.add_phases(phases);
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 732.1: "if it's night, it becomes day".
fn nested_set_day_night(
    txn: &mut RulesTxn,
    task: Task,
    to: mtg_contracts::kir::DayNight,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    day_night::set(txn, to, cause)?;
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 500.7: "if you do, take an extra turn after this one".
fn nested_add_turns(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    count: u32,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        txn.add_turns(&players, count)?;
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 106.4: "that player loses all unspent mana".
fn nested_lose_mana(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    block: u32,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        emptying::lose_all(txn, &players, cause)?;
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 614.10: "if you do, you skip your next turn".
fn nested_add_skips(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    skip: turns::NewSkip,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        txn.add_skips(&players, skip)?;
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 701.3a-b: resolve both operands in the same continuation.
fn nested_attach(
    txn: &mut RulesTxn,
    task: Task,
    what: Ref,
    to: Ref,
    block: u32,
) -> Result<(), String> {
    let actual = super::super::attach::attach_during_resolution(txn, &task, &what, &to, block)?;
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual }])
}

fn live_result(
    txn: &RulesTxn,
    task: &Task,
    step: u32,
    zone: ResultZone,
    filter: &Pred,
) -> Result<Resolved<Vec<ObjectId>>, String> {
    let Some(result) = txn.read_step_result(task, step)? else {
        return Ok(Resolved::Absent(AbsentReason::NotPerformed));
    };
    let Resolved::Present(filter) = txn.measured_filter(task, filter)? else {
        return Ok(Resolved::Present(vec![]));
    };
    let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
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
            .filter(|(id, reached)| {
                txn.current(*id).is_ok_and(|object| {
                    in_result_zone(zone, object)
                        && reached.is_none_or(|at| object.zone == at)
                        && match zone {
                            ResultZone::Battlefield => object.present_on_battlefield(),
                            ResultZone::Exile | ResultZone::MillDestination => {
                                !txn.state.rules.tokens.contains_key(&id.card)
                            }
                            // CR 400.7h: the spell the cast card became.
                            ResultZone::Stack => true,
                        }
                        && (filter.is_empty()
                            || crate::query::matches_pred(&txn.object_facts(object), you, &filter)
                                .is_yes())
                })
            })
            .map(|(id, _)| id)
            .collect(),
    ))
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
    // CR 400.3, 404.2: the cards in one denoted player's hand or
    // graveyard, read in object order with the filter's characteristics.
    if let ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of } = zone {
        if rest
            .iter()
            .any(|atom| crate::engine::kir::named_controller(atom).is_some())
        {
            return Err("an owned-zone set has no controller filter".into());
        }
        let owner = match txn.measured_player(task, of)? {
            Resolved::Present(owner) => owner,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        };
        let at = if matches!(zone, ZoneExpr::Hand { .. }) {
            Zone::Hand { owner }
        } else {
            Zone::Graveyard { owner }
        };
        let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
        let rest = Pred(rest);
        return Ok(Resolved::Present(
            txn.state
                .rules
                .objects
                .values()
                .filter(|object| {
                    object.zone == at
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

fn evaluated_amount(
    txn: &RulesTxn,
    task: &Task,
    amount: &Amount,
) -> Result<Resolved<Quantity>, String> {
    let frame = txn.kernel_root()?;
    let value = match amount {
        Amount::Count {
            set:
                SetExpr::Result {
                    step,
                    filter,
                    destination,
                },
        } => match txn.result_cards(task, *step, filter, destination.as_ref())? {
            Resolved::Present(objects) => Quantity::from(objects.len() as i64),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::Count {
            set: set @ SetExpr::Pool {
                pool: Ref::StepResult { .. },
            },
        } => match txn.evaluated_objects(task, set)? {
            Resolved::Present(objects) => Quantity::from(objects.len() as i64),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::Var {
            of: Ref::BoundVar { id },
        } => super::super::bound_number(task, *id)?,
        // CR 701.38a: the votes a finished vote's word received.
        Amount::Votes { var, word } => super::super::bound_votes(task, *var, *word)?,
        // CR 608.2d: read only per recipient (`recipient_amount`).
        Amount::Share { .. } => return Err("divided share outside its recipient".into()),
        Amount::Var {
            of: Ref::EventAmount,
        } => match txn
            .entry(frame.stack_id)?
            .kind
            .event_binding()?
            .role_amount(kir::EventAmountRole::Occurrence)
        {
            Some(amount) => amount.clone(),
            None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
        },
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
        } => match txn.evaluated_set(task, zone, filter)? {
            Resolved::Present(objects) => Quantity::from(objects.len() as i64),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: zone @ (ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of }),
                    filter,
                },
        } => {
            let owner = match txn.measured_player(task, of)? {
                Resolved::Present(owner) => owner,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            let count = if matches!(zone, ZoneExpr::Hand { .. }) {
                txn.player_hand_count(owner)
            } else {
                txn.count_graveyard(
                    owner,
                    txn.entry(frame.stack_id)?.controller,
                    &super::bound_values(task, filter)?,
                )
            };
            Quantity::from(i64::try_from(count).map_err(|_| "zone count exceeds object limit")?)
        }
        // CR 608.2h, 701.39a: the greatest or least current stat among the
        // matching permanents, signed (CR 107.1b); zero when none match,
        // which a choice over the same set never acts on.
        extreme @ (Amount::Greatest { .. } | Amount::Least { .. })
            if let Some((
                extremum,
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
                stat,
            )) = extreme.extremum_stat() =>
        {
            match txn.evaluated_set(task, zone, filter)? {
                Resolved::Present(objects) => txn.extreme_stat(objects, stat, extremum)?,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        // CR 608.2h: the greatest value of `of` with each player bound in
        // turn as `var`; zero when no player is denoted.
        Amount::Greatest {
            var,
            over: Domain::Players { players },
            of,
        } => {
            let players = match txn.evaluated_players(task, players)? {
                Resolved::Present(players) => players,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            let mut greatest = Quantity::zero();
            for player in players {
                match txn.evaluated_amount(&task.with_player(*var, player)?, of)? {
                    Resolved::Present(value) => greatest = greatest.max(value),
                    Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                }
            }
            greatest
        }
        Amount::CountersOn {
            object: Ref::Target { slot },
            counter,
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            txn.kernel_target_facts(frame, *slot)?
                .counter_balance(counter.as_ref())
        }
        Amount::CountersOn { object, counter } => {
            let Some(facts) = measured_object(txn, frame, Some(task), object)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            facts.counter_balance(counter.as_ref())
        }
        // CR 107.1b: arithmetic stays signed until the verb reads it.
        Amount::Sum { terms } => {
            let mut sum = Quantity::zero();
            // A term's absence (an illegal target's stat) is the sum's.
            for term in terms {
                match txn.evaluated_amount(task, term)? {
                    Resolved::Present(value) => sum.add(&value),
                    absent @ Resolved::Absent(_) => return Ok(absent),
                }
            }
            sum
        }
        Amount::Difference {
            minuend,
            subtrahend,
        } => {
            match (
                txn.evaluated_amount(task, minuend)?,
                txn.evaluated_amount(task, subtrahend)?,
            ) {
                (Resolved::Present(mut left), Resolved::Present(right)) => {
                    left.subtract(&right);
                    left
                }
                (absent @ Resolved::Absent(_), _) | (_, absent @ Resolved::Absent(_)) => {
                    return Ok(absent);
                }
            }
        }
        Amount::Times { factor, of } => {
            let Resolved::Present(mut value) = txn.evaluated_amount(task, of)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            value.multiply(factor);
            value
        }
        // CR 107.1a: the printed rounding of an exact half or third.
        Amount::Fraction {
            of,
            divisor,
            round_up,
        } => {
            let Resolved::Present(value) = txn.evaluated_amount(task, of)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            value.divided(*divisor, *round_up)
        }
        Amount::Var {
            of:
                Ref::StepResult {
                    step,
                    role: StepRole::Amount,
                },
        } => {
            let Some(amount) = txn
                .read_step_result(task, *step)?
                .and_then(|result| result.amount.clone())
            else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            amount
        }
        Amount::StatOf {
            object: Ref::Target { slot },
            stat,
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            let facts = txn.kernel_target_facts(frame, *slot)?;
            match stat {
                Stat::ManaValue => facts.mana_value().clone(),
                Stat::Power => facts.power().cloned().unwrap_or_default(),
                Stat::Toughness => facts.toughness().cloned().unwrap_or_default(),
            }
        }
        // CR 202.3e: a spell's mana value counts its X while on the stack.
        Amount::StatOf {
            object:
                Ref::EventObject {
                    role: kir::EventObjectRole::CastSpell,
                },
            stat: Stat::ManaValue,
        } => txn.entry(frame.stack_id)?.kind.cast_mana_value()?,
        // CR 105.2, 202.2, 608.2h: the object's colours after continuous
        // effects, as it is now in its expected zone, else as it last
        // existed there; never as it was when the event happened.
        Amount::Distinct {
            set: SetExpr::One { object },
            characteristic,
        } => {
            let Some(facts) = measured_object(txn, frame, Some(task), object)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            crate::engine::effects::distinct_values(
                *characteristic,
                std::iter::once(&facts.characteristics),
            )?
        }
        // CR 105.2, 608.2h: the colours among the permanents the set
        // matches as the step is performed, each after continuous effects.
        Amount::Distinct {
            set:
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
            characteristic,
        } => match txn.evaluated_set(task, zone, filter)? {
            Resolved::Present(objects) => {
                let members = objects
                    .into_iter()
                    .map(|object| txn.characteristics(object))
                    .collect::<Result<Vec<_>, _>>()?;
                crate::engine::effects::distinct_values(*characteristic, &members)?
            }
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::StatOf { object, stat } => {
            let Some(facts) = measured_object(txn, frame, Some(task), object)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            stat_of(txn, &facts, *stat)
        }
        Amount::Count { set }
            if !matches!(
                set,
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { .. } | ZoneExpr::Graveyard { .. },
                    ..
                }
            ) =>
        {
            Quantity::from(txn.control_objects(task, set)?.len() as i64)
        }
        // CR 102.2-102.3, 800.4a: the players of the set still in the game,
        // and those who left whom the turn's history still places in it.
        Amount::CountPlayers { players } => match txn.evaluated_players(task, players)? {
            Resolved::Present(live) => {
                Quantity::from((live.len() + txn.departed_members(task, players)?) as i64)
            }
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::LifeOf { player } => {
            let player = match txn.measured_player(task, player)? {
                Resolved::Present(player) => &txn.state.rules.players[player.0 as usize],
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            player
                .last_known
                .as_ref()
                .map_or(&player.life, |last| &last.life)
                .clone()
        }
        // CR 122.1: the counters a player has, or a group's added together;
        // one who has left has none.
        Amount::PlayerCounters { player, counter } if player.is_group() => {
            match txn.evaluated_players(task, player)? {
                Resolved::Present(players) => txn.player_counter_sum(&players, *counter),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        Amount::PlayerCounters { player, counter } => match txn.measured_player(task, player)? {
            Resolved::Present(player) => txn.player_counter_total(player, *counter),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        _ => txn.kernel_amount(frame, amount)?,
    };
    Ok(Resolved::Present(value))
}

/// CR 120.4: the step deals damage when every hit's amount is present
/// and some hit has a positive amount and a live recipient.
fn damage_performable(
    txn: &RulesTxn,
    task: &Task,
    source: &Ref,
    hits: &[DamageHit],
) -> Result<bool, String> {
    let mut positive = vec![];
    for hit in hits {
        let Resolved::Present(n) = txn.evaluated_amount(task, &hit.amount)? else {
            return Ok(false);
        };
        if n > Quantity::zero() {
            positive.push(hit);
        }
    }
    if txn.damage_source_facts(task, source)?.is_none() {
        return Ok(false);
    }
    for hit in positive {
        if !txn.evaluated_recipients(task, &hit.to)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the step can be performed, answered before any choice. An absent
/// amount in any damage hit or counter part makes the whole step not
/// performable; that reading holds because the KIR checker refuses a part
/// amount that reads a target when another target can stay legal (CR 608.2b),
/// so no admitted step drops one part while performing others. This is not
/// the "if you do" reader (CR 118.12), which asks whether the player chose
/// the step or began paying it.
fn evaluated_performable(txn: &RulesTxn, task: &Task, verb: &Verb) -> Result<bool, String> {
    let (signature, operands) = verb.evaluated().ok_or("missing verb signature")?;
    if let Evaluated::Move { what, to } = operands {
        return txn.move_performable(task, what, to);
    }
    // CR 120.3: an object-distributed step deals damage when some member
    // would deal its own.
    if let Evaluated::Damage { source, hits } = operands {
        if let Some(members) = txn.object_action_members(task)? {
            for (_, member) in &members {
                if damage_performable(txn, member, source, hits)? {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        return damage_performable(txn, task, source, hits);
    }
    // CR 122.6, 608.2c: the step places counters when every part's amount
    // is present and some part has a positive amount and a recipient.
    if let Evaluated::Counters { parts } = operands {
        let mut positive = vec![];
        for part in parts {
            if part.amount.reads_per_recipient(&part.counter) {
                for id in txn.counter_recipients(task, &part.on)? {
                    if super::perform::recipient_amount(txn, task, part, id)? > Quantity::zero() {
                        positive.push(part);
                        break;
                    }
                }
                continue;
            }
            let Resolved::Present(n) = txn.evaluated_amount(task, &part.amount)? else {
                return Ok(false);
            };
            if n > Quantity::zero() {
                positive.push(part);
            }
        }
        for part in positive {
            if !txn.counter_recipients(task, &part.on)?.is_empty() {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let amount = match operands.amount() {
        Some(amount) => match txn.evaluated_amount(task, amount)? {
            // CR 119.5: a life total can become zero or less.
            Resolved::Present(n)
                if n > Quantity::zero() || signature.verb == EvaluatedVerb::SetLife =>
            {
                Some(n)
            }
            _ => return Ok(false),
        },
        None => None,
    };
    Ok(match operands {
        Evaluated::PlayerAmount { player, .. } if signature.verb == EvaluatedVerb::Mill => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            !players.is_empty()
                && players.into_iter().all(|player| {
                    let library = txn
                        .state
                        .rules
                        .objects
                        .values()
                        .filter(|o| o.zone == Zone::Library { owner: player })
                        .count();
                    amount
                        .as_ref()
                        .is_some_and(|amount| Quantity::from(library as i64) >= *amount)
                })
        }
        Evaluated::Discard { player, .. } => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            !players.is_empty()
                && players.into_iter().all(|player| {
                    amount.as_ref().is_none_or(|amount| {
                        Quantity::from(txn.action_hand(player).len() as i64) >= *amount
                    })
                })
        }
        Evaluated::Tokens { .. } => super::perform::token_creations(txn, task, operands)?
            .is_some_and(|wave| !wave.events.is_empty()),
        Evaluated::PlayerAmount { player, .. } => {
            matches!(txn.evaluated_players(task, player)?, Resolved::Present(players) if !players.is_empty())
        }
        Evaluated::Damage { .. } => unreachable!("damage returns early"),
        Evaluated::Counters { .. } => unreachable!("counters return early"),
        Evaluated::ExistingCounters { on, players, .. } => {
            let (objects, players) = txn.existing_counter_holders(task, on, players)?;
            !objects.is_empty() || !players.is_empty()
        }
        Evaluated::Move { .. } => unreachable!("moves return early"),
        Evaluated::TapStatus { what, tap } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| txn.current(id).is_ok_and(|object|
                        object.present_on_battlefield() && object.tapped != tap)))
        }
        // CR 702.26b: a present permanent can still phase out.
        Evaluated::PhaseOut { what }
        | Evaluated::ClearStatus {
            what,
            status: kir::ClearedStatus::Damage,
        } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| txn.current(id).is_ok_and(Object::present_on_battlefield)))
        }
        // CR 701.12a: only a whole exchange can happen.
        Evaluated::ExchangeControl { what } => exchanged_control(txn, task, what)?.is_some(),
        // CR 506.4: a permanent in combat can still leave it.
        Evaluated::ClearStatus {
            what,
            status: kir::ClearedStatus::Combat,
        } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| combat::in_combat(txn, id)))
        }
        // CR 701.27d-g: a member can still turn over.
        Evaluated::ChangeFace { what } => !txn.turning_members(task, what)?.is_empty(),
        Evaluated::Destroy { what, .. } => {
            let Resolved::Present(objects) = txn.evaluated_objects(task, what)? else {
                return Ok(false);
            };
            for object in objects {
                // CR 702.26b: a phased-out permanent can't be destroyed.
                if txn
                    .current(object)
                    .is_ok_and(|o| o.present_on_battlefield())
                    && !txn.has_keyword(object, KeywordAbility::Indestructible)?
                {
                    return Ok(true);
                }
            }
            false
        }
        Evaluated::GrantPlay { what, .. }
        | Evaluated::Play { what, .. }
        | Evaluated::CopyCard { what, .. } => {
            matches!(txn.evaluated_objects(task, what)?, Resolved::Present(objects) if !objects.is_empty())
        }
        Evaluated::Counter { .. }
        | Evaluated::Search { .. }
        | Evaluated::Shuffle { .. }
        | Evaluated::PartitionLibrary { .. } => true,
        Evaluated::Sacrifice { player, .. } => {
            let Resolved::Present(players) = txn.evaluated_players(task, player)? else {
                return Ok(false);
            };
            let mut any = false;
            for player in players {
                any |= !txn
                    .kernel_sacrifice_candidates(task, &operands, player)?
                    .is_empty();
            }
            any
        }
    })
}

fn evaluate_step(txn: &mut RulesTxn, task: Task, verb: &Verb, block: u32) -> Result<(), String> {
    let (signature, operands) = verb.evaluated().ok_or("missing verb signature")?;
    if let Verb::Draw { amount, .. } = verb
        && let Some(members) = txn.player_action_members(&task)?
    {
        // CR 608.2h, 121.2c: every member's count is read, in APNAP
        // order, before the first of them draws; each member then
        // completes all its draws before the next begins. A member whose
        // count is 0 draws nothing at its turn.
        let mut staged = Vec::with_capacity(members.len());
        for (player, mut member) in members {
            let total = member_draw_count(txn, &member, signature, amount)?;
            member.stage = Stage::Step(StepProgress::Sequence {
                players: vec![PlayerDrawAttempts {
                    player,
                    attempted: Quantity::zero(),
                    failed: Quantity::zero(),
                }],
                at: 0,
                total,
                chosen: Vec::new(),
                settled_counts: vec![None],
                result: StepResult {
                    amount: Some(Quantity::zero()),
                    ..StepResult::default()
                },
                last: None,
            });
            staged.push(member);
        }
        return txn.schedule(task.resume, staged.into_iter());
    }
    if let Evaluated::Tokens { .. } = operands {
        return super::perform::perform_tokens(txn, &task, operands, block);
    }
    if let Evaluated::PartitionLibrary {
        player,
        amount,
        destination,
    } = operands
    {
        return txn.begin_partition(task, player, amount, destination);
    }
    if let Evaluated::Move { what, to } = operands {
        return txn.begin_move(task, what, to, block);
    }
    if let Evaluated::Search { player, search } = operands {
        return txn.begin_search(task, player, search);
    }
    if let Evaluated::Shuffle { player } = operands {
        return txn.evaluate_shuffle(task, player, block);
    }
    if let Evaluated::CopyCard { what, count } = operands {
        return super::perform::perform_card_copies(txn, &task, what, count, block);
    }
    if let Evaluated::Play { what, .. } = operands {
        return txn.begin_plays(task, what);
    }
    if matches!(operands, Evaluated::GrantPlay { .. }) {
        return txn.grant_play(task, operands, block);
    }
    if let Evaluated::ExchangeControl { what } = operands {
        // A lone instruction is performed without its task running.
        txn.install_kernel(task.clone());
        let outcome =
            super::super::super::exec::exchange_control::exchange_control(txn, &task, what, block)?;
        return txn.complete_evaluated(&task, None, [outcome]);
    }
    if let Evaluated::TapStatus { what, tap } = operands {
        let objects = match txn.evaluated_objects(&task, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => {
                return txn.complete_evaluated(
                    &task,
                    None,
                    [InstructionOutcome::Effect { actual: None }],
                );
            }
        };
        return kernel_tap_objects(txn, &task, objects, tap, block);
    }
    if matches!(
        operands,
        Evaluated::PhaseOut { .. }
            | Evaluated::ClearStatus { .. }
            | Evaluated::ChangeFace { .. }
            | Evaluated::Counter { .. }
            | Evaluated::Destroy { .. }
    ) {
        return txn.evaluate_procedure(task, operands, block);
    }
    let quantity = signature
        .slots
        .iter()
        .find(|slot| slot.quantity.is_some())
        .ok_or("invalid evaluated signature")?;
    let empty_outcome = match signature.verb {
        EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife | EvaluatedVerb::SetLife => {
            InstructionOutcome::Life { actual: None }
        }
        EvaluatedVerb::Damage => InstructionOutcome::Damage { actual: None },
        _ => InstructionOutcome::Effect { actual: None },
    };
    // CR 608.2c, 608.2f, 608.2h: an amount that reads the player member
    // is read for every live member, in APNAP order, before the one
    // simultaneous life change. A member whose amount is 0 changes nothing.
    if let Evaluated::PlayerAmount { player, amount } = operands
        && matches!(
            signature.verb,
            EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife | EvaluatedVerb::SetLife
        )
        && amount.as_fixed().is_none()
        && let Some(members) = txn.player_action_members(&task)?
    {
        let mut changes = Vec::new();
        for (_, member) in members {
            let read = txn.evaluated_amount(&member, amount)?;
            let Some(each) = RulesTxn::present_operand(quantity, read)? else {
                continue;
            };
            let each = quantity_rule(quantity, each)?;
            if let Resolved::Present(players) = txn.evaluated_players(&member, player)? {
                changes.extend(life_changes(txn, signature.verb, players, &each));
            }
        }
        let result = StepResult {
            amount: Some(Quantity::zero()),
            ..StepResult::default()
        };
        if changes.is_empty() {
            return txn.complete_evaluated(&task, Some(result), [empty_outcome]);
        }
        return commit_life_changes(txn, &task, signature.verb, changes, result, block);
    }
    let amount = match operands.amount() {
        Some(amount) => txn.evaluated_amount(&task, amount)?,
        // A whole-zone action has no quantity operand.
        None => Resolved::Present(Quantity::zero()),
    };
    let Some(amount) = RulesTxn::present_operand(quantity, amount)? else {
        return txn.complete_evaluated(&task, None, [empty_outcome]);
    };
    let amount = quantity_rule(quantity, amount)?;
    let Evaluated::PlayerAmount { player, .. } = operands else {
        return txn.perform_step(task, signature, &operands, amount, block, empty_outcome);
    };
    let recipient = &signature.slots[0];
    let Some(players) =
        RulesTxn::present_operand(recipient, txn.evaluated_players(&task, player)?)?
    else {
        return txn.complete_evaluated(&task, None, [empty_outcome]);
    };
    let result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    if matches!(
        signature.verb,
        EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife | EvaluatedVerb::SetLife
    ) {
        let changes = life_changes(txn, signature.verb, players, &amount);
        if changes.is_empty() {
            return txn.complete_evaluated(&task, Some(result), [empty_outcome]);
        }
        return commit_life_changes(txn, &task, signature.verb, changes, result, block);
    }
    if amount == Quantity::zero() || players.is_empty() {
        return txn.complete_evaluated(&task, Some(result), [empty_outcome]);
    }
    match signature.distribution {
        Distribution::EachSimultaneous if signature.verb == EvaluatedVerb::Mill => {
            txn.perform_mill(&task, players, &amount, block)
        }
        Distribution::EachSimultaneous if signature.verb == EvaluatedVerb::ExileLibraryTop => {
            txn.perform_library_exile(&task, players, &amount, block)
        }
        Distribution::Single if signature.verb == EvaluatedVerb::AdditionalLandPlays => {
            let frame = txn.kernel_root()?.clone();
            if players.as_slice() != [txn.entry(frame.stack_id)?.controller] {
                return Err("invalid additional land-play recipient".into());
            }
            let actual = txn.create_resolved_effect(
                (&frame, &task.path),
                ResolvedEffectKind::AdditionalLandPlays { count: amount },
                &Until::EndOfTurn,
                block,
            )?;
            txn.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::Effect {
                    actual: Some(actual),
                }],
            )
        }
        Distribution::EachSequential => {
            txn.begin_draw_sequence(task, players, amount, Vec::new(), result)
        }
        _ => Err("unsupported evaluated distribution".into()),
    }
}

/// CR 107.1b: read a signed statistic and apply the quantity rule at use.
/// CR 608.2h: one member's draw count, read once before any member draws.
/// An absent count draws nothing.
pub(super) fn member_draw_count(
    txn: &RulesTxn,
    member: &Task,
    signature: &mtg_contracts::kir::VerbSignature,
    amount: &Amount,
) -> Result<Quantity, String> {
    let quantity = signature
        .slots
        .iter()
        .find(|slot| slot.quantity.is_some())
        .ok_or("invalid evaluated signature")?;
    let read = txn.evaluated_amount(member, amount)?;
    match RulesTxn::present_operand(quantity, read)? {
        Some(count) => quantity_rule(quantity, count),
        None => Ok(Quantity::zero()),
    }
}

fn quantity_rule(quantity: &OperandSlot, amount: Quantity) -> Result<Quantity, String> {
    match quantity.quantity {
        Some(QuantityDomain::NonNegative | QuantityDomain::Positive) => {
            Ok(amount.max(Quantity::zero()))
        }
        // CR 107.1b: the effect sets a life total.
        Some(QuantityDomain::Signed) => Ok(amount),
        None => Err("invalid evaluated quantity policy".into()),
    }
}

/// CR 119.3, 119.5: the change `verb` makes to each player's life total,
/// none where it stays the same. A set total is compared with each player's
/// own, so one instruction can hold gains and losses.
fn life_changes(
    txn: &RulesTxn,
    verb: EvaluatedVerb,
    players: Vec<PlayerId>,
    amount: &Quantity,
) -> Vec<ProposedEvent> {
    let change = |player: PlayerId| {
        let amount = amount.clone();
        match verb {
            EvaluatedVerb::SetLife => super::super::super::exec::exchange_life::life_change(
                player,
                &txn.state.rules.players[usize::from(player.0)].life,
                &amount,
            ),
            _ if amount == Quantity::zero() => None,
            EvaluatedVerb::GainLife => Some(ProposedEvent::GainLife { player, amount }),
            _ => Some(ProposedEvent::LoseLife { player, amount }),
        }
    };
    players.into_iter().filter_map(change).collect()
}

/// CR 119.3, 608.2f: each player's life change, all in one event.
fn commit_life_changes(
    txn: &mut RulesTxn,
    task: &Task,
    verb: EvaluatedVerb,
    proposed: Vec<ProposedEvent>,
    result: StepResult,
    block: u32,
) -> Result<(), String> {
    let group = match proposed.as_slice() {
        [only] => EventGroup::Occurrence {
            proposed: only.clone(),
        },
        _ => EventGroup::Simultaneous {
            occurrences: proposed,
        },
    };
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let batch = if verb == EvaluatedVerb::SetLife {
        publish::table_events::commit_set_life(txn, cause, group)?
    } else {
        txn.commit_batch(cause, group)?
    };
    let mut result = result;
    let mut outcomes = Vec::new();
    for event in batch.occurrences {
        result.events.push(event.id);
        match &event.actual {
            EventFacts {
                life: Some(change), ..
            } => {
                result.players.push(change.player);
                result
                    .amount
                    .as_mut()
                    .expect("life projection")
                    .add(&change.amount());
            }
            EventFacts {
                prevented: true, ..
            } => {}
            _ => return Err("unexpected life change receipt".into()),
        }
        outcomes.push(InstructionOutcome::Life {
            actual: Some(event.actual),
        });
    }
    txn.complete_evaluated(task, Some(result), outcomes)
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn stat_of(
        &self,
        facts: &ObjectBefore,
        stat: mtg_contracts::kir::Stat,
    ) -> Quantity {
        stat_of(self, facts, stat)
    }

    /// CR 608.2h: a resolving kernel amount's read of a referenced object's
    /// stat (the paid cost object, the event object), current in its expected
    /// zone, else last known, as the evaluated reader measures it. An event
    /// object it can't read gives 0; a missing cost result is an error.
    #[inline]
    pub(in crate::engine::kir) fn measured_stat(
        &self,
        frame: &Resolving,
        object: &Ref,
        stat: mtg_contracts::kir::Stat,
    ) -> Result<Quantity, String> {
        measured_stat(self, frame, object, stat)
    }
}

fn measured_stat(
    txn: &RulesTxn,
    frame: &Resolving,
    object: &Ref,
    stat: mtg_contracts::kir::Stat,
) -> Result<Quantity, String> {
    use mtg_contracts::kir::Stat;
    if let (
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        },
        Stat::ManaValue,
    ) = (object, stat)
    {
        return txn.entry(frame.stack_id)?.kind.cast_mana_value();
    }
    let Some(facts) = measured_object(txn, frame, None, object)? else {
        return Ok(Quantity::zero());
    };
    Ok(stat_of(txn, &facts, stat))
}

/// The one read of a measured object's stat, for kernel and evaluated amounts.
fn stat_of(txn: &RulesTxn, facts: &ObjectBefore, stat: mtg_contracts::kir::Stat) -> Quantity {
    use mtg_contracts::kir::Stat;
    match stat {
        Stat::Power => facts.characteristics.power.clone().unwrap_or_default(),
        Stat::Toughness => facts.characteristics.toughness.clone().unwrap_or_default(),
        Stat::ManaValue => txn.mana_value_of(facts.object, &facts.characteristics),
    }
}

/// CR 608.2h: retain the exact battlefield incarnations and their settled count.
fn battlefield_result(txn: &RulesTxn, targets: &[ObjectId]) -> Result<StepResult, String> {
    let mut result = StepResult {
        amount: Some(Quantity::from(targets.len() as i64)),
        ..StepResult::default()
    };
    for &object in targets {
        result.objects.push(ResultObject {
            components: Vec::new(),
            prior: object,
            successor: None,
            controller_before: txn.current(object)?.controller,
            destination: None,
            public_card: None,
            last_known: None,
        });
    }
    Ok(result)
}

fn kernel_tap_objects(
    txn: &mut RulesTxn,
    task: &Task,
    objects: Vec<ObjectId>,
    tap: bool,
    source_block: u32,
) -> Result<(), String> {
    let mut occurrences = Vec::new();
    let mut seen = BTreeSet::new();
    for object in objects.into_iter().filter(|id| seen.insert(*id)) {
        let Ok(current) = txn.current(object) else {
            continue;
        };
        if current.present_on_battlefield() && current.tapped != tap {
            occurrences.push(if tap {
                ProposedEvent::Tap { object }
            } else {
                ProposedEvent::Untap { object }
            });
        }
    }
    let mut changed = vec![];
    if !occurrences.is_empty() {
        let batch = txn.commit_batch(
            txn.instruction_cause(txn.kernel_root()?, source_block)?,
            EventGroup::Simultaneous { occurrences },
        )?;
        // CR 701.26a-b: project committed status changes, never the offered pool.
        for receipt in batch.occurrences {
            if receipt.actual.tapped == Some(tap) {
                changed.push(receipt.actual.object.ok_or("missing tap object")?);
            }
        }
    }
    changed.sort_unstable();
    let result = battlefield_result(txn, &changed)?;
    txn.complete_evaluated(
        task,
        Some(result),
        [InstructionOutcome::Effect { actual: None }],
    )
}
