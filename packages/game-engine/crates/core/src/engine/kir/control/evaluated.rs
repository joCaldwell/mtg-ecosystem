//! Evaluate the checked operands once, then apply the verb's distribution.
use super::*;
use mtg_contracts::kir::{
    self, Absent, AbsentReason, Atom, DamageTo, Distribution, Evaluated, EvaluatedVerb,
    OperandSlot, PlayAction, QuantityDomain, Resolved, ResultZone, Stat, StepDecision, StepRole,
    Until,
};
mod hidden;
use hidden::departed_facts;
mod movement;
mod partition;
use partition::CapturedPartition;
mod perform;
mod play;
use play::PlayProgress;
mod sampled_cards;
mod search;
pub(super) use search::SearchProgress;
mod selection;
pub(in crate::engine) use selection::CapturedSelection;

#[derive(Clone, Debug, PartialEq, Eq)]
struct StepInstance {
    stack: StackId,
    instruction: u32,
    path: Vec<u32>,
    iterations: Vec<u32>,
}

type StepKey = (Vec<u32>, Vec<u32>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ResultObject {
    prior: ObjectId,
    successor: Option<ObjectId>,
    controller_before: PlayerId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination: Option<Zone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    public_card: Option<Box<ObjectBefore>>,
    /// CR 608.2h: the object as it last existed in the public zone it left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_known: Option<Box<ObjectBefore>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StepResult {
    events: Vec<OccurrenceId>,
    objects: Vec<ResultObject>,
    players: Vec<PlayerId>,
    amount: Option<Quantity>,
}

// JSON cannot encode the compound addresses as map keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<(StepKey, StepResult)>")]
pub(super) struct StepResults(BTreeMap<StepKey, StepResult>);

impl Serialize for StepResults {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(&self.0)
    }
}

impl TryFrom<Vec<(StepKey, StepResult)>> for StepResults {
    type Error = &'static str;
    fn try_from(rows: Vec<(StepKey, StepResult)>) -> Result<Self, Self::Error> {
        let mut map = BTreeMap::new();
        for (key, result) in rows {
            if map.insert(key, result).is_some() {
                return Err("duplicate step result address");
            }
        }
        Ok(Self(map))
    }
}

/// CR 118.12: each decision step's does / doesn't / can't, read by a later
/// sibling's `Cond::Decision`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Vec<(StepKey, StepDecision)>")]
pub(super) struct StepDecisions(BTreeMap<StepKey, StepDecision>);

impl StepDecisions {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for StepDecisions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(&self.0)
    }
}

impl TryFrom<Vec<(StepKey, StepDecision)>> for StepDecisions {
    type Error = &'static str;
    fn try_from(rows: Vec<(StepKey, StepDecision)>) -> Result<Self, Self::Error> {
        let mut map = BTreeMap::new();
        for (key, decision) in rows {
            if map.insert(key, decision).is_some() {
                return Err("duplicate step decision address");
            }
        }
        Ok(Self(map))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "progress", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum StepProgress {
    SelectCaptured {
        captured: CapturedSelection,
    },
    Search {
        search: SearchProgress,
    },
    /// CR 608.2g: casting cards of the step one at a time while resolving.
    Plays {
        play: PlayProgress,
    },
    PartitionCaptured {
        captured: CapturedPartition,
    },
    Sequence {
        players: Vec<PlayerDrawAttempts>,
        at: usize,
        total: Quantity,
        settled_counts: Vec<Option<Quantity>>,
        result: StepResult,
        last: Option<InstructionOutcome>,
    },
    /// CR 120.3: the step's one damage event is resolving in its damage
    /// transaction. The recipients and amount were read once at first read.
    Damage {
        recipients: Vec<TargetEntity>,
        amount: Quantity,
    },
    /// CR 122.6: the step's one counter placement is being committed.
    Counters {
        recipients: Vec<ObjectId>,
        amount: Quantity,
    },
    /// CR 101.4: collect choices in APNAP order before a simultaneous move.
    /// Discard choices and their earlier picks stay private (CR 101.4a).
    Collect {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        count: Quantity,
        private: bool,
    },
    /// One seeded word at a time, with the sampled membership held privately
    /// until each denoted player has a complete selection (CR 701.9b).
    Sample {
        remaining: Vec<PlayerId>,
        chosen: Vec<(PlayerId, ObjectId)>,
        count: Quantity,
        sampling: Option<crate::engine::seat_sample::SeatSampleProgress>,
    },
    /// CR 608.2d: use the same seeded seat stream with a once-read pool.
    SampleCards {
        player: PlayerId,
        pool: Vec<ObjectId>,
        sampling: crate::engine::seat_sample::SeatSampleProgress,
    },
    /// The chosen objects move in one simultaneous event.
    /// CR 400.3, 608.2h: the members a zone change read once, waiting for
    /// each commander owner's choice in APNAP order (CR 903.9b) or for the
    /// entering cards' entry questions (CR 303.4f, 614.12).
    Moves {
        objects: Vec<ObjectId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        remaining: Vec<(PlayerId, ObjectId)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        choices: Vec<(ObjectId, bool)>,
        /// CR 110.2a: the player under whose control the cards enter.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        controller: Option<PlayerId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hosts: Vec<(ObjectId, AttachmentHost)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        paid: Vec<(ObjectId, bool)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        revealed: Vec<(ObjectId, Option<ObjectId>)>,
    },
}

impl RulesTxn {
    fn step_instance(&self, task: &Task) -> Result<StepInstance, String> {
        let root = self.kernel_root()?;
        Ok(StepInstance {
            stack: root.stack_id,
            instruction: root.cursor,
            path: task.path.clone(),
            iterations: task.iterations.clone(),
        })
    }

    fn step_collector(&self) -> Result<(&StepResults, u64), String> {
        let Some(Frame::Kernel { task }) = self.state.rules.frames.get(1) else {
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
        &mut self,
        task: &Task,
        result: Option<StepResult>,
        outcomes: impl IntoIterator<Item = InstructionOutcome>,
    ) -> Result<(), String> {
        if let Some(result) = result {
            let step = self.step_instance(task)?;
            let Some(Frame::Kernel { task: root }) = self.rules_mut().frames.get_mut(1) else {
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
        }
        self.kernel_results()?.extend(outcomes);
        self.return_kernel(task.resume)
    }

    /// CR 603.12, 608.2c: the result of the earlier action supplies the event.
    pub(super) fn collect_reflexive_step_move(
        &mut self,
        task: &Task,
        step: u32,
        to: ResultZone,
    ) -> Result<(), String> {
        let Some(result) = self.read_step_result(task, step)? else {
            return Ok(());
        };
        let ([event], [member]) = (result.events.as_slice(), result.objects.as_slice()) else {
            return Ok(());
        };
        let (event, member) = (event.clone(), member.clone());
        let actual = self
            .kernel_results()?
            .iter()
            .flat_map(InstructionOutcome::moves)
            .find(|movement| {
                movement.previous == member.prior
                    && Some(movement.successor) == member.successor
                    && Some(movement.destination) == member.destination
                    && movement.destination == Self::result_zone(to)
            })
            .cloned()
            .ok_or("missing actual for reflexive move")?;
        self.collect_reflexive_move(event, actual)
    }

    pub(in crate::engine) fn result_zone(zone: ResultZone) -> Zone {
        match zone {
            ResultZone::Battlefield => Zone::Battlefield,
            ResultZone::Exile => Zone::Exile,
        }
    }

    /// CR 118.12: record a decision step once, in the root collector.
    pub(super) fn record_decision(
        &mut self,
        task: &Task,
        decision: StepDecision,
    ) -> Result<(), String> {
        let Some(Frame::Kernel { task: root }) = self.rules_mut().frames.get_mut(1) else {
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

    /// CR 118.12: an earlier sibling decision step's record. A reader that
    /// runs before its decision settled is an invariant error.
    pub(in crate::engine) fn read_decision(
        &self,
        task: &Task,
        step: u32,
    ) -> Result<StepDecision, String> {
        let (mut parent, current) = self
            .enclosing_seq(task)
            .ok_or("decision outside sequence")?;
        let (Node::Seq(nodes), _) = self.node_at(&parent)? else {
            return Err("decision outside sequence".into());
        };
        if step >= current {
            return Err("decision does not precede its reader".into());
        }
        if !nodes.get(step as usize).is_some_and(kir::records_decision) {
            return Err("missing decision step".into());
        }
        parent.path.push(step);
        let Some(Frame::Kernel { task: root }) = self.state.rules.frames.get(1) else {
            return Err("missing step collector".into());
        };
        let Stage::Complete { decisions, .. } = &root.stage else {
            return Err("invalid step collector".into());
        };
        decisions
            .0
            .get(&(parent.path, parent.iterations))
            .copied()
            .ok_or_else(|| "decision step was not decided".into())
    }

    /// CR 608.2c: the sequence whose earlier steps a reader at `task` reads,
    /// and the reader's member index in it. The reader is a member of that
    /// sequence, or sits inside one member through single-child control
    /// bodies only (`If`, `Optional`, `IfPays`, `UnlessPays`); it never
    /// reads across another sequence, a `ForEach` or a `Choose`.
    fn enclosing_seq(&self, task: &Task) -> Option<(Task, u32)> {
        let mut parent = task.clone();
        loop {
            let current = parent.path.pop()?;
            match self.node_at(&parent).ok()?.0 {
                Node::Seq(_) => return Some((parent, current)),
                Node::If { .. }
                | Node::Optional { .. }
                | Node::IfPays { .. }
                | Node::UnlessPays { .. } => {}
                _ => return None,
            }
        }
    }

    fn read_step_result(&self, task: &Task, step: u32) -> Result<Option<&StepResult>, String> {
        let (mut parent, current) = self
            .enclosing_seq(task)
            .ok_or("step result outside sequence")?;
        let (Node::Seq(nodes), _) = self.node_at(&parent)? else {
            return Err("step result outside sequence".into());
        };
        if step >= current {
            return Err("step result does not dominate its reader".into());
        }
        let (_, child) = nodes
            .get(step as usize)
            .and_then(kir::step_producer)
            .ok_or("missing step producer")?;
        parent.path.push(step);
        parent.path.extend(child);
        Ok(self
            .step_collector()?
            .0
            .0
            .get(&(parent.path, parent.iterations)))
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
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        let frame = self.kernel_root()?;
        let entry = self.entry(frame.stack_id)?;
        let players = match player {
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => {
                let Some(player) = entry.kind.event_binding()?.role_player(*role) else {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                };
                vec![player]
            }
            PlayerExpr::Is {
                who: Ref::Target { slot },
            } => {
                let Some(&player) = self.bound_player_target(entry, *slot as usize) else {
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
                let facts = entry
                    .sacrificed
                    .as_ref()
                    .ok_or("missing sacrifice cost result")?;
                vec![facts.controller]
            }
            PlayerExpr::Is {
                who: Ref::StepResult { step, .. },
            } => {
                let Some(result) = self.read_step_result(task, *step)? else {
                    return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                };
                result.players.clone()
            }
            PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => {
                let owner = matches!(player, PlayerExpr::OwnerOf { .. });
                if let Ref::Target { slot } = object {
                    if frame.legal_targets.get(*slot as usize) != Some(&true) {
                        return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                    }
                    vec![if owner {
                        let id = self
                            .bound_object_target(entry, *slot as usize)
                            .ok_or("missing target object")?;
                        self.state.rules.cards[&id.card].owner
                    } else {
                        self.kernel_target_facts(frame, *slot)?.controller()
                    }]
                } else {
                    let Some(facts) = self.measured_object(task, object)? else {
                        return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                    };
                    vec![if owner { facts.owner } else { facts.controller }]
                }
            }
            _ => self.control_players(task, player)?,
        };
        Ok(Resolved::Present(players))
    }

    fn evaluated_players(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        let mut players = match self.denoted_players(task, player)? {
            Resolved::Present(players) => players,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        };
        if !players.is_empty() {
            players.retain(|player| self.is_live(*player));
            if players.is_empty() {
                return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
            }
        }
        Ok(Resolved::Present(players))
    }

    // CR 608.2b, 800.4i: a reference still denotes a player who was a legal
    // target at resolution start. Information reads can use departure LKI.
    pub(super) fn measured_player(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<PlayerId>, String> {
        match self.denoted_players(task, player)? {
            Resolved::Present(players) => {
                let [player] = players.as_slice() else {
                    return Err("player measure requires one player".into());
                };
                Ok(Resolved::Present(*player))
            }
            Resolved::Absent(reason) => Ok(Resolved::Absent(reason)),
        }
    }

    fn measured_object(&self, task: &Task, object: &Ref) -> Result<Option<ObjectBefore>, String> {
        let entry = self.entry(self.kernel_root()?.stack_id)?;
        match object {
            Ref::Source => self.source_facts(entry).map(Some),
            Ref::CostResult {
                role: StepRole::Objects,
            } => entry
                .sacrificed
                .clone()
                .map(Some)
                .ok_or_else(|| "missing sacrifice cost result".into()),
            Ref::EventObject { .. } => {
                let binding = entry.kind.event_binding()?;
                let Some(object) = binding.object.as_deref() else {
                    return Ok(None);
                };
                // CR 608.2h: the event object is read as it is now while
                // that incarnation exists. Once it has left (always, after a
                // leaves-the-battlefield event, CR 603.10a) it is read from
                // last known information, which for such an event is the
                // object as it last existed on the battlefield.
                Ok(Some(
                    self.current_source_facts(object.object)
                        .unwrap_or_else(|_| {
                            binding.last_known.as_deref().unwrap_or(object).clone()
                        }),
                ))
            }
            // CR 608.2h: "If the effect requires information from a specific
            // object, including the source of the ability itself, the effect
            // uses the current information of that object if it's in the
            // public zone it was expected to be in; if it's no longer in that
            // zone, or if the effect has moved it from a public zone to a
            // hidden zone, the effect uses the object's last known
            // information." The one object an earlier step acted on is read
            // as it is now while that incarnation exists; once the step
            // moved it, from its facts just before the move.
            Ref::StepResult {
                step,
                role: StepRole::Objects,
            } => {
                let Some(result) = self.read_step_result(task, *step)? else {
                    return Ok(None);
                };
                let member = match result.objects.as_slice() {
                    [] => return Ok(None),
                    [member] => member,
                    _ => return Err("expected one measured step object".into()),
                };
                if self.current(member.prior).is_ok() {
                    return self.object_before(member.prior).map(Some);
                }
                member
                    .last_known
                    .as_deref()
                    .cloned()
                    .map(Some)
                    .ok_or_else(|| "missing last-known step object".into())
            }
            Ref::BoundVar { id } => {
                let Some(Binding::Objects(ids)) = task.bindings.get(id) else {
                    return Err("missing measured binding".into());
                };
                let [id] = ids.as_slice() else {
                    return Err("expected one measured object".into());
                };
                self.current(*id)
                    .ok()
                    .map(|_| self.object_before(*id))
                    .transpose()
            }
            _ => Err("unsupported measured object".into()),
        }
    }

    /// The object a reference names: the exact incarnation, never a new one
    /// (CR 400.7). An illegal or unchosen target names nothing (CR 608.2b).
    pub(super) fn evaluated_object(
        &self,
        task: &Task,
        object: &Ref,
    ) -> Result<Resolved<ObjectId>, String> {
        let frame = self.kernel_root()?;
        let entry = self.entry(frame.stack_id)?;
        Ok(Resolved::Present(match object {
            Ref::Source => entry.source_id()?,
            Ref::AttachedTo => match self.source_host(entry)? {
                Some(host) => host,
                None => return Ok(Resolved::Absent(AbsentReason::Unattached)),
            },
            Ref::CostResult {
                role: StepRole::Objects,
            } => {
                entry
                    .sacrificed
                    .as_ref()
                    .ok_or("missing sacrifice cost result")?
                    .object
            }
            Ref::Target { slot } => {
                if frame.legal_targets.get(*slot as usize) != Some(&true) {
                    return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                }
                match self.bound_object_target(entry, *slot as usize) {
                    Some(id) => *id,
                    None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
                }
            }
            Ref::EventObject {
                role: kir::EventObjectRole::ZoneChangeSuccessor,
            } => {
                let StackKind::Triggered {
                    witness: TriggerEventWitness::ZoneChange { change, .. },
                    ..
                } = &entry.kind
                else {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                };
                if self.zone(change.successor) != Some(change.destination) {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                }
                change.successor
            }
            Ref::EventObject { .. } => match entry.kind.event_binding()?.object.as_deref() {
                Some(facts) => facts.object,
                None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
            },
            Ref::BoundVar { id } => match task.bindings.get(id) {
                Some(Binding::Objects(ids)) if ids.len() == 1 => ids[0],
                _ => return Err("expected one bound object".into()),
            },
            _ => return Err("unsupported evaluated object".into()),
        }))
    }

    /// CR 608.2h, 109.5: the members of a set as the step is performed. A
    /// controller term may name any one player the step denotes.
    pub(super) fn evaluated_objects(
        &self,
        task: &Task,
        set: &SetExpr,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        Ok(Resolved::Present(match set {
            SetExpr::One { object } => match self.evaluated_object(task, object)? {
                Resolved::Present(id) => vec![id],
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            SetExpr::Matching { zone, filter } => return self.evaluated_set(task, zone, filter),
            SetExpr::Pool {
                pool:
                    Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
            } => {
                let Some(result) = self.read_step_result(task, *step)? else {
                    return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                };
                result.objects.iter().map(|object| object.prior).collect()
            }
            SetExpr::Pool { .. } => self.control_objects(task, set)?,
            // CR 608.2b: an unchosen or illegal member is simply not acted on.
            SetExpr::Targets { slots } => {
                self.legal_kernel_object_targets(self.kernel_root()?, slots)?
            }
            SetExpr::LiveResult { step, zone, filter } => {
                return self.live_result(task, *step, *zone, filter);
            }
            SetExpr::Revealed {
                var,
                filter,
                except,
            } => self.revealed_objects(task, *var, filter, *except)?,
            SetExpr::Result { .. } => {
                return Err("read-only step result used for an object action".into());
            }
        }))
    }

    fn grant_play(
        &mut self,
        task: Task,
        what: &SetExpr,
        action: PlayAction,
        until: &Until,
        block: u32,
    ) -> Result<(), String> {
        use mtg_contracts::kir::PlayZone;
        let zone = match what {
            SetExpr::LiveResult {
                zone: ResultZone::Exile,
                ..
            } => PlayZone::Exile,
            _ => PlayZone::OwnGraveyard,
        };
        let (mut objects, filter) = match what {
            SetExpr::Matching { filter, .. } => (vec![], Some(filter.clone())),
            _ => (
                match self.evaluated_objects(&task, what)? {
                    Resolved::Present(objects) => objects,
                    Resolved::Absent(_) => vec![],
                },
                None,
            ),
        };
        objects.sort();
        objects.dedup();
        if objects.is_empty() && filter.is_none() {
            return self.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        }
        let frame = self.kernel_root()?.clone();
        let actual = self.create_resolved_effect(
            &frame,
            ResolvedEffectKind::PlayPermission {
                zone,
                objects,
                filter,
                action,
            },
            until,
            block,
        )?;
        self.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::Effect {
                actual: Some(actual),
            }],
        )
    }

    /// CR 611.2a-c, 613.1, 400.7: the continuous effect a step inside an
    /// evaluated program creates. A bound pool names the exact successors
    /// still in their recorded public zone; a matching set, as one member
    /// of an enclosing `ForEach`, captures the objects present as the step
    /// is performed. With no recipient it creates nothing.
    pub(in crate::engine) fn nested_continuous_kind(
        &self,
        task: &Task,
        verb: &Verb,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        use mtg_contracts::kir::{Change, SubtypeFamily, SubtypeOp};
        let Verb::Continuous { what, changes, .. } = verb else {
            return Err("unexpected nested continuous effect".into());
        };
        let mut targets = match what {
            SetExpr::Matching { zone, filter } => self.bound_set(task, zone, filter)?,
            _ => match self.evaluated_objects(task, what)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => return Ok(None),
            },
        };
        // CR 400.7, 611.2c, 702.26e: only battlefield incarnations present
        // as the effect begins are captured.
        targets.retain(|target| {
            self.current(*target)
                .is_ok_and(|o| o.present_on_battlefield())
        });
        // CR 205.3d: creature-type additions alone change only a creature
        // that lacks one of them.
        let additions: Option<Vec<&String>> = changes
            .iter()
            .map(|change| match change {
                Change::Subtypes {
                    op: SubtypeOp::Add,
                    family: SubtypeFamily::Creature,
                    subtypes,
                } => Some(subtypes),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()
            .map(|lists| lists.into_iter().flatten().collect());
        if let Some(subtypes) = additions {
            targets.retain(|target| {
                self.characteristics(*target).is_ok_and(|c| {
                    c.has_type(CardKind::Creature)
                        && subtypes.iter().any(|subtype| !c.has_subtype(subtype))
                })
            });
        }
        targets.sort_unstable();
        targets.dedup();
        if targets.is_empty() {
            return Ok(None);
        }
        let mut resolved = Vec::with_capacity(changes.len());
        for change in changes {
            resolved.push(match change {
                Change::Controller { player } => {
                    let [recipient] = self.control_players(task, player)?[..] else {
                        return Ok(None);
                    };
                    if !self.is_live(recipient) {
                        return Ok(None);
                    }
                    ResolvedChange::Controller { player: recipient }
                }
                change => Self::fixed_resolved_change(change)?.ok_or("nested continuous amount")?,
            });
        }
        Ok(Some(ResolvedEffectKind::Continuous {
            targets,
            changes: resolved,
            announced_x: None,
        }))
    }

    pub(in crate::engine) fn nested_continuous(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        let Some(kind) = self.nested_continuous_kind(&task, verb)? else {
            return self.complete_evaluated(
                &task,
                None,
                [InstructionOutcome::Effect { actual: None }],
            );
        };
        let Verb::Continuous { until, .. } = verb else {
            return Err("unexpected nested continuous effect".into());
        };
        // CR 608.2c, 611.2c: the step's objects are the set the effect
        // captured ("them"), all on the battlefield as it begins.
        let ResolvedEffectKind::Continuous { targets, .. } = &kind else {
            return Err("unexpected nested continuous effect".into());
        };
        let mut result = StepResult {
            amount: Some(Quantity::from(targets.len() as i64)),
            ..StepResult::default()
        };
        for &object in targets {
            result.objects.push(ResultObject {
                prior: object,
                successor: None,
                controller_before: self.current(object)?.controller,
                destination: None,
                public_card: None,
                last_known: None,
            });
        }
        let frame = self.kernel_root()?.clone();
        let actual = self.create_resolved_effect(&frame, kind, until, block)?;
        self.complete_evaluated(
            &task,
            Some(result),
            [InstructionOutcome::Effect {
                actual: Some(actual),
            }],
        )
    }

    pub(in crate::engine::kir::control) fn live_result(
        &self,
        task: &Task,
        step: u32,
        zone: ResultZone,
        filter: &Pred,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        let Some(result) = self.read_step_result(task, step)? else {
            return Ok(Resolved::Absent(AbsentReason::NotPerformed));
        };
        let Resolved::Present(filter) = self.measured_filter(task, filter)? else {
            return Ok(Resolved::Present(vec![]));
        };
        let you = self.entry(self.kernel_root()?.stack_id)?.controller;
        let expected = Self::result_zone(zone);
        Ok(Resolved::Present(
            result
                .objects
                .iter()
                .filter(|member| member.destination == Some(expected))
                .filter_map(|member| member.successor)
                .filter(|id| {
                    self.current(*id).is_ok_and(|object| {
                        object.zone == expected
                            && match zone {
                                ResultZone::Battlefield => object.present_on_battlefield(),
                                ResultZone::Exile => {
                                    !self.state.rules.tokens.contains_key(&id.card)
                                }
                            }
                            && (filter.is_empty()
                                || crate::query::matches_pred(
                                    &self.object_facts(object),
                                    you,
                                    &filter,
                                )
                                .is_yes())
                    })
                })
                .collect(),
        ))
    }

    /// CR 608.2h: a comparison bound that names a number ("less than this
    /// spell's mana value") is read once, as the step is performed.
    pub(in crate::engine::kir::control) fn measured_filter(
        &self,
        task: &Task,
        filter: &Pred,
    ) -> Result<Resolved<Pred>, String> {
        let mut measured = filter.clone();
        for atom in &mut measured.0 {
            match atom {
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. }
                    if value.as_fixed().is_none() =>
                {
                    match self.evaluated_amount(task, value)? {
                        Resolved::Present(bound) => *value = Amount::fixed(bound),
                        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                    }
                }
                _ => {}
            }
        }
        Ok(Resolved::Present(measured))
    }

    fn evaluated_set(
        &self,
        task: &Task,
        zone: &ZoneExpr,
        filter: &Pred,
    ) -> Result<Resolved<Vec<ObjectId>>, String> {
        let mut controllers: Option<Vec<PlayerId>> = None;
        let mut rest = Vec::new();
        let filter = &super::bound_values(task, filter)?;
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player }
                    if !player.is_you()
                        && !matches!(player, PlayerExpr::EachOpponent | PlayerExpr::EachPlayer) =>
                {
                    let players = match self.denoted_players(task, player)? {
                        Resolved::Present(players) => players,
                        // CR 608.2b: an illegal target cannot supply
                        // information even when the remaining filter can match.
                        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                    };
                    controllers = Some(match controllers {
                        Some(seen) => seen.into_iter().filter(|p| players.contains(p)).collect(),
                        None => players,
                    });
                }
                atom => rest.push(atom.clone()),
            }
        }
        // CR 400.3, 404.2: the cards in one denoted player's hand or
        // graveyard, read in object order with the filter's characteristics.
        if let ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of } = zone {
            if controllers.is_some() {
                return Err("an owned-zone set has no controller filter".into());
            }
            let owner = match self.measured_player(task, of)? {
                Resolved::Present(owner) => owner,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            let at = if matches!(zone, ZoneExpr::Hand { .. }) {
                Zone::Hand { owner }
            } else {
                Zone::Graveyard { owner }
            };
            let you = self.entry(self.kernel_root()?.stack_id)?.controller;
            let rest = Pred(rest);
            return Ok(Resolved::Present(
                self.state
                    .rules
                    .objects
                    .values()
                    .filter(|object| {
                        object.zone == at
                            && crate::query::matches_pred(&self.object_facts(object), you, &rest)
                                .is_yes()
                    })
                    .map(|object| object.id)
                    .collect(),
            ));
        }
        let (objects, _) = self.kernel_set(self.kernel_root()?, zone, &Pred(rest))?;
        Ok(Resolved::Present(match controllers {
            Some(players) => objects
                .into_iter()
                .filter(|id| {
                    self.current(*id)
                        .is_ok_and(|object| players.contains(&object.controller))
                })
                .collect(),
            None => objects,
        }))
    }

    fn evaluated_amount(&self, task: &Task, amount: &Amount) -> Result<Resolved<Quantity>, String> {
        let frame = self.kernel_root()?;
        let value = match amount {
            Amount::Var {
                of: Ref::CostResult {
                    role: StepRole::Amount,
                },
            } => {
                self.entry(frame.stack_id)?
                    .sacrificed
                    .as_ref()
                    .ok_or("missing sacrifice cost result")?;
                Quantity::from(1)
            }
            Amount::Count {
                set:
                    SetExpr::Result {
                        step,
                        filter,
                        destination,
                    },
            } => match self.result_cards(task, *step, filter, destination.as_ref())? {
                Resolved::Present(objects) => Quantity::from(objects.len() as i64),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            Amount::Count {
                set:
                    set @ SetExpr::Pool {
                        pool: Ref::StepResult { .. },
                    },
            } => match self.evaluated_objects(task, set)? {
                Resolved::Present(objects) => Quantity::from(objects.len() as i64),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            Amount::Var {
                of: Ref::EventAmount,
            } => match &self.entry(frame.stack_id)?.kind.event_binding()?.amount {
                Some(amount) => amount.clone(),
                None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
            },
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
            } => match self.evaluated_set(task, zone, filter)? {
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
                let owner = match self.measured_player(task, of)? {
                    Resolved::Present(owner) => owner,
                    Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                };
                let count = if matches!(zone, ZoneExpr::Hand { .. }) {
                    self.player_hand_count(owner)
                } else {
                    self.count_graveyard(
                        owner,
                        self.entry(frame.stack_id)?.controller,
                        &super::bound_values(task, filter)?,
                    )
                };
                Quantity::from(i64::try_from(count).map_err(|_| "zone count exceeds object limit")?)
            }
            Amount::Greatest {
                set:
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                stat,
            } => match self.evaluated_set(task, zone, filter)? {
                Resolved::Present(objects) => self.greatest_stat(objects, *stat)?,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            },
            Amount::CountersOn {
                object: Ref::Target { slot },
                counter,
            } => {
                if frame.legal_targets.get(*slot as usize) != Some(&true) {
                    return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                }
                self.kernel_target_facts(frame, *slot)?
                    .counter_balance(counter.as_ref())
            }
            Amount::CountersOn { object, counter } => {
                let Some(facts) = self.measured_object(task, object)? else {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                };
                facts.counter_balance(counter.as_ref())
            }
            // CR 107.1b: arithmetic stays signed until the verb reads it.
            Amount::Sum { terms } => {
                let mut sum = Quantity::zero();
                for term in terms {
                    let Resolved::Present(value) = self.evaluated_amount(task, term)? else {
                        return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                    };
                    sum.add(&value);
                }
                sum
            }
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                let (Resolved::Present(mut left), Resolved::Present(right)) = (
                    self.evaluated_amount(task, minuend)?,
                    self.evaluated_amount(task, subtrahend)?,
                ) else {
                    return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                };
                left.subtract(&right);
                left
            }
            Amount::Times { factor, of } => {
                let Resolved::Present(mut value) = self.evaluated_amount(task, of)? else {
                    return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                };
                value.multiply(factor);
                value
            }
            // CR 107.1a: the printed rounding of an exact half.
            Amount::Half { of, round_up } => {
                let Resolved::Present(value) = self.evaluated_amount(task, of)? else {
                    return Ok(Resolved::Absent(AbsentReason::NotPerformed));
                };
                value.halved(*round_up)
            }
            Amount::Var {
                of:
                    Ref::StepResult {
                        step,
                        role: StepRole::Amount,
                    },
            } => {
                let Some(amount) = self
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
                let facts = self.kernel_target_facts(frame, *slot)?;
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
            } => self.entry(frame.stack_id)?.kind.cast_mana_value()?,
            Amount::StatOf { object, stat } => {
                let Some(facts) = self.measured_object(task, object)? else {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                };
                match stat {
                    Stat::Power => facts.characteristics.power.unwrap_or_default(),
                    Stat::Toughness => facts.characteristics.toughness.unwrap_or_default(),
                    Stat::ManaValue => facts.characteristics.printed_mana_value(),
                }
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
                Quantity::from(self.control_objects(task, set)?.len() as i64)
            }
            // CR 102.2-102.3, 800.4a: the players of the set still in the game.
            Amount::CountPlayers { players, such_that } => {
                let players = match self.denoted_players(task, players)? {
                    Resolved::Present(players) => players,
                    Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                };
                let value = match such_that {
                    Some(test) => match self.evaluated_amount(task, &test.value)? {
                        Resolved::Present(value) => Some(value),
                        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                    },
                    None => None,
                };
                let live = players.into_iter().filter(|p| self.is_live(*p)).collect();
                // CR 608.2c: a measure's "of the chosen type" reads this
                // task's binding before any player is measured.
                let test = match such_that {
                    Some(test) => Some(match &test.measure {
                        PlayerMeasure::Controls { filter } => PlayerTest {
                            measure: PlayerMeasure::Controls {
                                filter: super::bound_values(task, filter)?,
                            },
                            ..test.clone()
                        },
                        PlayerMeasure::HandSize => test.clone(),
                    }),
                    None => None,
                };
                self.count_players(frame, live, test.as_ref(), value.as_ref())?
            }
            Amount::LifeOf { player } => {
                let player = match self.measured_player(task, player)? {
                    Resolved::Present(player) => &self.state.rules.players[player.0 as usize],
                    Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
                };
                player
                    .last_known
                    .as_ref()
                    .map_or(&player.life, |last| &last.life)
                    .clone()
            }
            _ => self.kernel_amount(frame, amount)?,
        };
        Ok(Resolved::Present(value))
    }

    pub(super) fn evaluated_performable(&self, task: &Task, verb: &Verb) -> Result<bool, String> {
        let (signature, operands) = verb.evaluated().ok_or("missing verb signature")?;
        if let Evaluated::Move { what, to } = operands {
            return self.move_performable(task, what, to);
        }
        let amount = match operands.amount() {
            Some(amount) => match self.evaluated_amount(task, amount)? {
                Resolved::Present(n) if n > Quantity::zero() => Some(n),
                _ => return Ok(false),
            },
            None => None,
        };
        Ok(match operands {
            Evaluated::PlayerAmount { player, .. } if signature.verb == EvaluatedVerb::Mill => {
                let Resolved::Present(players) = self.evaluated_players(task, player)? else {
                    return Ok(false);
                };
                !players.is_empty()
                    && players.into_iter().all(|player| {
                        let library = self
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
                let Resolved::Present(players) = self.evaluated_players(task, player)? else {
                    return Ok(false);
                };
                !players.is_empty()
                    && players.into_iter().all(|player| {
                        amount.as_ref().is_none_or(|amount| {
                            Quantity::from(self.action_hand(player).len() as i64) >= *amount
                        })
                    })
            }
            Evaluated::PlayerAmount { player, .. }
            | Evaluated::Tokens {
                controller: player, ..
            } => {
                matches!(self.evaluated_players(task, player)?, Resolved::Present(players) if !players.is_empty())
            }
            Evaluated::Damage { source, to, .. } => {
                self.damage_source_facts(task, source)?.is_some()
                    && !self.evaluated_recipients(task, to)?.is_empty()
            }
            Evaluated::Counters { on, .. } => !self.counter_recipients(task, on)?.is_empty(),
            Evaluated::Move { .. } => unreachable!("moves return early"),
            Evaluated::TapStatus { what, tap } => {
                matches!(self.evaluated_objects(task, what)?, Resolved::Present(objects) if
                    objects.iter().any(|&id| self.current(id).is_ok_and(|object|
                        object.present_on_battlefield() && object.tapped != tap)))
            }
            // CR 701.27c-f: the source can still turn over.
            Evaluated::ChangeFace { .. } => {
                self.source_transformable(self.entry(self.kernel_root()?.stack_id)?)?
            }
            Evaluated::Destroy { what, .. } => {
                let Resolved::Present(objects) = self.evaluated_objects(task, what)? else {
                    return Ok(false);
                };
                for object in objects {
                    if self.zone(object) == Some(Zone::Battlefield)
                        && !self.has_keyword(object, KeywordAbility::Indestructible)?
                    {
                        return Ok(true);
                    }
                }
                false
            }
            Evaluated::GrantPlay { what, .. } | Evaluated::Play { what, .. } => {
                matches!(self.evaluated_objects(task, what)?, Resolved::Present(objects) if !objects.is_empty())
            }
            Evaluated::Counter { .. }
            | Evaluated::Search { .. }
            | Evaluated::Shuffle { .. }
            | Evaluated::PartitionLibrary { .. }
            | Evaluated::CapturedPrefix { .. } => true,
            Evaluated::Sacrifice { player, .. } => {
                let Resolved::Present(players) = self.evaluated_players(task, player)? else {
                    return Ok(false);
                };
                let mut any = false;
                for player in players {
                    any |= !self
                        .kernel_sacrifice_candidates(task, &operands, player)?
                        .is_empty();
                }
                any
            }
        })
    }

    pub(super) fn evaluate_step(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        let (signature, operands) = verb.evaluated().ok_or("missing verb signature")?;
        if let Evaluated::CapturedPrefix {
            player,
            amount,
            selection,
        } = operands
        {
            return self.begin_captured_selection(task, player, amount, selection);
        }
        if let Evaluated::PartitionLibrary {
            player,
            amount,
            destination,
        } = operands
        {
            return self.begin_partition(task, player, amount, destination);
        }
        if let Evaluated::Move { what, to } = operands {
            return self.begin_move(task, what, to, block);
        }
        if let Evaluated::Search { player, search } = operands {
            return if search.random {
                self.begin_sampled_cards(task, player, search)
            } else {
                self.begin_search(task, player, search)
            };
        }
        if let Evaluated::Shuffle { player } = operands {
            return self.evaluate_shuffle(task, player, block);
        }
        if let Evaluated::Play { what, .. } = operands {
            return self.begin_plays(task, what);
        }
        if let Evaluated::GrantPlay {
            what,
            action,
            until,
        } = operands
        {
            return self.grant_play(task, what, action, until, block);
        }
        if matches!(
            operands,
            Evaluated::TapStatus { .. }
                | Evaluated::ChangeFace { .. }
                | Evaluated::Counter { .. }
                | Evaluated::Destroy { .. }
        ) {
            return self.evaluate_procedure(task, operands, block);
        }
        let quantity = signature
            .slots
            .iter()
            .find(|slot| slot.quantity.is_some())
            .ok_or("invalid evaluated signature")?;
        let empty_outcome = match signature.verb {
            EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife => {
                InstructionOutcome::Life { actual: None }
            }
            EvaluatedVerb::Damage => InstructionOutcome::Damage { actual: None },
            _ => InstructionOutcome::Effect { actual: None },
        };
        let amount = match operands.amount() {
            Some(amount) => self.evaluated_amount(&task, amount)?,
            // A whole-zone action has no quantity operand.
            None => Resolved::Present(Quantity::zero()),
        };
        let Some(amount) = Self::present_operand(quantity, amount)? else {
            return self.complete_evaluated(&task, None, [empty_outcome]);
        };
        // CR 107.1b: read a signed statistic and apply the quantity rule at use.
        let amount = match quantity.quantity {
            Some(QuantityDomain::NonNegative | QuantityDomain::Positive) => {
                amount.max(Quantity::zero())
            }
            _ => return Err("invalid evaluated quantity policy".into()),
        };
        let Evaluated::PlayerAmount { player, .. } = operands else {
            return self.perform_step(task, signature, &operands, amount, block, empty_outcome);
        };
        let recipient = &signature.slots[0];
        let Some(players) =
            Self::present_operand(recipient, self.evaluated_players(&task, player)?)?
        else {
            return self.complete_evaluated(&task, None, [empty_outcome]);
        };
        let result = StepResult {
            amount: Some(Quantity::zero()),
            ..StepResult::default()
        };
        if amount == Quantity::zero() || players.is_empty() {
            return self.complete_evaluated(&task, Some(result), [empty_outcome]);
        }
        match signature.distribution {
            Distribution::EachSimultaneous if signature.verb == EvaluatedVerb::Mill => {
                self.perform_mill(&task, players, &amount, block)
            }
            Distribution::EachSimultaneous if signature.verb == EvaluatedVerb::ExileLibraryTop => {
                self.perform_library_exile(&task, players, &amount, block)
            }
            Distribution::Single if signature.verb == EvaluatedVerb::AdditionalLandPlays => {
                let frame = self.kernel_root()?.clone();
                if players.as_slice() != [self.entry(frame.stack_id)?.controller] {
                    return Err("invalid additional land-play recipient".into());
                }
                let actual = self.create_resolved_effect(
                    &frame,
                    ResolvedEffectKind::AdditionalLandPlays { count: amount },
                    &Until::EndOfTurn,
                    block,
                )?;
                self.complete_evaluated(
                    &task,
                    None,
                    [InstructionOutcome::Effect {
                        actual: Some(actual),
                    }],
                )
            }
            Distribution::EachSequential => self.begin_draw_sequence(task, players, amount, result),
            Distribution::EachSimultaneous => {
                let proposed = players
                    .into_iter()
                    .map(|player| match signature.verb {
                        EvaluatedVerb::GainLife => ProposedEvent::GainLife {
                            player,
                            amount: amount.clone(),
                        },
                        _ => ProposedEvent::LoseLife {
                            player,
                            amount: amount.clone(),
                        },
                    })
                    .collect::<Vec<_>>();
                let group = match proposed.as_slice() {
                    [only] => EventGroup::Occurrence {
                        proposed: only.clone(),
                    },
                    _ => EventGroup::Simultaneous {
                        occurrences: proposed,
                    },
                };
                let cause = self.instruction_cause(self.kernel_root()?, block)?;
                let batch = self.commit_batch(cause, group)?;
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
                self.complete_evaluated(&task, Some(result), outcomes)
            }
            _ => Err("unsupported evaluated distribution".into()),
        }
    }

    fn begin_draw_sequence(
        &mut self,
        mut task: Task,
        players: Vec<PlayerId>,
        amount: Quantity,
        result: StepResult,
    ) -> Result<(), String> {
        let settled_counts = vec![None; players.len()];
        task.stage = Stage::Step(StepProgress::Sequence {
            players: players
                .into_iter()
                .map(|player| PlayerDrawAttempts {
                    player,
                    attempted: Quantity::zero(),
                    failed: Quantity::zero(),
                })
                .collect(),
            at: 0,
            total: amount,
            settled_counts,
            result,
            last: None,
        });
        self.step_sequence(task)
    }

    pub(super) fn perform_optional_draws(
        &mut self,
        task: Task,
        mut players: Vec<PlayerId>,
    ) -> Result<(), String> {
        let Node::Do(Verb::Draw { amount, .. }) = self.node_at(&task)?.0 else {
            return Err("optional draw group has no draw body".into());
        };
        let Resolved::Present(amount) = self.evaluated_amount(&task, amount)? else {
            return self.return_kernel(task.resume);
        };
        players.retain(|&player| self.is_live(player));
        if players.is_empty() || amount <= Quantity::zero() {
            return self.return_kernel(task.resume);
        }
        self.begin_draw_sequence(
            task,
            players,
            amount,
            StepResult {
                amount: Some(Quantity::zero()),
                ..StepResult::default()
            },
        )
    }

    fn draw_player(task: &Task) -> Result<PlayerId, String> {
        let Stage::Step(StepProgress::Sequence { players, at, .. }) = &task.stage else {
            return Err("missing draw sequence".into());
        };
        players
            .get(*at)
            .map(|p| p.player)
            .ok_or("missing draw player".into())
    }

    pub(super) fn step_sequence(&mut self, mut task: Task) -> Result<(), String> {
        let player = Self::draw_player(&task)?;
        if !self.is_live(player) {
            return self.draw_result(task, None, None);
        }
        let cause = self.draw_cause(&task, player)?;
        let Stage::Step(StepProgress::Sequence {
            at,
            total,
            settled_counts,
            ..
        }) = &mut task.stage
        else {
            return Err("missing draw sequence".into());
        };
        if settled_counts[*at].is_none() {
            // CR 121.2a, 121.6a: settle this player's count once, before
            // inspecting the library or offering an individual replacement.
            settled_counts[*at] =
                Some(self.settle_draw_instruction(cause, player, total.clone())?);
        }
        let object = self
            .top_library_card(player)
            .and_then(|card| self.object_id(card));
        if let Some(object) = object
            && self.state.rules.commanders.history(object.card).is_some()
        {
            let resume = self.save_frame(Frame::Kernel {
                task: Box::new(task),
            });
            self.rules_mut().frame = Frame::CommanderReturn {
                object,
                destination: Zone::Hand { owner: player },
                continuation: CommanderContinuation::ResolutionDraw { resume },
            };
            return Ok(());
        }
        self.commit_draw(task, false)
    }

    pub(in crate::engine) fn saved_draw_player(&self, link: FrameLink) -> Result<PlayerId, String> {
        let Frame::Kernel { task } = self.saved_frame(link)? else {
            return Err("missing saved draw sequence".into());
        };
        Self::draw_player(task)
    }

    pub(in crate::engine) fn finish_commander_draw(
        &mut self,
        link: FrameLink,
        to_command: Option<bool>,
    ) -> Result<(), String> {
        let Frame::Kernel { task } = self.saved_frame(link)?.clone() else {
            return Err("missing saved draw sequence".into());
        };
        match to_command {
            Some(to_command) => self.commit_draw(*task, to_command),
            None => self.draw_result(*task, None, None),
        }
    }

    fn draw_cause(&self, task: &Task, player: PlayerId) -> Result<BatchCause, String> {
        let step = self.step_instance(task)?;
        let (_, source_block) = self.node_at(task)?;
        Ok(BatchCause::InstructionDraw {
            stack_id: step.stack,
            source: self.entry(step.stack)?.source,
            cursor: step.instruction,
            player,
            source_block,
        })
    }

    // CR 121.2, 121.4: one batch per attempt. The caller also persists its
    // projection and advances the sequence within this same RulesTxn.
    fn commit_draw(&mut self, task: Task, to_command: bool) -> Result<(), String> {
        let player = Self::draw_player(&task)?;
        let cause = self.draw_cause(&task, player)?;
        let controller_before = self
            .top_library_card(player)
            .and_then(|card| self.object_id(card))
            .map(|object| self.current(object).map(|prior| prior.controller))
            .transpose()?;
        let (_, journal) = self.with_actual_journal(|this| {
            this.commit(ProposedEvent::DrawAttempt { player, to_command }, cause)
        })?;
        let [actual] = journal.actuals.as_slice() else {
            return Err("unexpected draw actual count".into());
        };
        self.draw_result(task, Some(actual), controller_before)
    }

    fn draw_result(
        &mut self,
        mut task: Task,
        actual: Option<&Actual>,
        controller_before: Option<PlayerId>,
    ) -> Result<(), String> {
        let Stage::Step(StepProgress::Sequence {
            players,
            at,
            settled_counts,
            result,
            last,
            ..
        }) = &mut task.stage
        else {
            return Err("missing draw progress".into());
        };
        let player = players[*at].player;
        let one = Quantity::from(1);
        if let Some(actual) = actual {
            let Some(Facet::Draw {
                player: drawn_for,
                status,
            }) = actual.facet(FacetKind::Draw)
            else {
                return Err("missing draw settlement".into());
            };
            if *drawn_for != player {
                return Err("draw settlement player changed".into());
            }
            let movement = actual.zone_change().cloned();
            players[*at].attempted.add(&one);
            result.events.push(actual.id.occurrence.clone());
            if *status == DrawStatus::Failed {
                players[*at].failed.add(&one);
            }
            if *status == DrawStatus::Completed {
                let movement = movement.as_ref().ok_or("missing completed draw movement")?;
                result.amount.as_mut().expect("draw projection").add(&one);
                result.objects.push(ResultObject {
                    prior: movement.previous,
                    successor: Some(movement.successor),
                    controller_before: controller_before.ok_or("missing draw prior controller")?,
                    destination: Some(movement.destination),
                    public_card: None,
                    last_known: None,
                });
                if !result.players.contains(&player) {
                    result.players.push(player);
                }
            }
            *last = Some(InstructionOutcome::Drawn {
                player,
                movement,
                failed: *status == DrawStatus::Failed,
            });
        } else {
            *last = Some(InstructionOutcome::PlayerActionSkipped { player });
        }
        if actual.is_none() || settled_counts[*at].as_ref() == Some(&players[*at].attempted) {
            *at += 1;
            if *at == players.len() {
                let (verb, _) = self.node_at(&task)?;
                let Some((_, Evaluated::PlayerAmount { player, amount })) =
                    verb.verb().and_then(Verb::evaluated)
                else {
                    return Err("missing admitted draw".into());
                };
                let Stage::Step(StepProgress::Sequence {
                    players,
                    result,
                    last,
                    ..
                }) = task.stage.clone()
                else {
                    unreachable!("completed sequence");
                };
                let outcome = if *player == PlayerExpr::EachPlayer {
                    InstructionOutcome::EachPlayerDrawAttempts { players }
                } else if matches!(player, PlayerExpr::Is { .. })
                    && amount.as_fixed() == Some(&one)
                    && players.iter().all(|row| row.attempted <= one)
                {
                    last.ok_or("missing single draw outcome")?
                } else if let [row] = players.as_slice() {
                    InstructionOutcome::DrawAttempts {
                        player: row.player,
                        attempted: row.attempted.clone(),
                        failed: row.failed.clone(),
                    }
                } else {
                    InstructionOutcome::EachPlayerDrawAttempts { players }
                };
                return self.complete_evaluated(&task, Some(result), [outcome]);
            }
        }
        self.install_kernel(task);
        Ok(())
    }

    pub(super) fn validate_sequence(
        &self,
        task: &Task,
        progress: &StepProgress,
        verb: &Verb,
    ) -> Result<(), String> {
        let StepProgress::Sequence {
            players,
            at,
            total,
            settled_counts,
            result,
            last,
        } = progress
        else {
            return Err("missing draw sequence progress".into());
        };
        let Some((
            _,
            Evaluated::PlayerAmount {
                player: operand,
                amount,
            },
        )) = verb.evaluated()
        else {
            return Err("missing sequence signature".into());
        };
        if *at >= players.len()
            || settled_counts.len() != players.len()
            || *total <= Quantity::zero()
        {
            return Err("invalid draw sequence position or count".into());
        }
        let mut attempts = Quantity::zero();
        let mut unique = BTreeSet::new();
        for (index, row) in players.iter().enumerate() {
            let count = settled_counts[index].as_ref();
            if row.attempted.is_negative()
                || row.failed.is_negative()
                || row.failed > row.attempted
                || count.is_some_and(|count| count < total || &row.attempted > count)
                || (count.is_none() && row.attempted != Quantity::zero())
                || !unique.insert(row.player)
                || !self.state.rules.original_seating.contains(&row.player)
                || (index < *at && self.is_live(row.player) && count != Some(&row.attempted))
                || (index == *at && count == Some(&row.attempted))
                || (index > *at && count.is_some())
            {
                return Err("invalid draw sequence prefix".into());
            }
            attempts.add(&row.attempted);
        }
        if amount.as_fixed().is_some_and(|fixed| fixed != total)
            || (amount.is_announced_x()
                && self
                    .announced_x(self.entry(self.kernel_root()?.stack_id)?)?
                    .as_ref()
                    != Some(total))
            || attempts != Quantity::from(result.events.len() as i64)
            || (last.is_none() != (attempts == Quantity::zero() && *at == 0))
            || result.amount.as_ref() != Some(&Quantity::from(result.objects.len() as i64))
        {
            return Err("invalid draw sequence progress".into());
        }
        if let Resolved::Present(expected) = self.evaluated_players(task, operand)? {
            let mut actual = players
                .iter()
                .filter(|p| self.is_live(p.player))
                .map(|p| p.player);
            let mut parent = task.clone();
            let optional_group = parent.path.pop() == Some(0)
                && matches!(
                    self.node_at(&parent)?.0,
                    Node::Optional {
                        chooser: PlayerExpr::EachPlayer | PlayerExpr::EachOpponent,
                        ..
                    }
                );
            if optional_group {
                let mut next = actual.next();
                for player in expected {
                    if next == Some(player) {
                        next = actual.next();
                    }
                }
                if next.is_some() {
                    return Err("invalid optional draw sequence recipient".into());
                }
            } else if !expected.into_iter().eq(actual) {
                return Err("invalid draw sequence recipient".into());
            }
        }
        let (completed, first_batch) = self.step_collector()?;
        let last_completed = completed
            .0
            .values()
            .filter_map(|prior| prior.events.last().map(|event| event.batch))
            .max();
        if result.events.iter().any(|event| !event.path.is_empty())
            || result
                .events
                .first()
                .zip(last_completed)
                .is_some_and(|(first, last)| first.batch <= last)
        {
            return Err("draw sequence events overlap completed work".into());
        }
        self.validate_result(result, first_batch, EvaluatedVerb::Draw)
    }

    /// The saved task a suspended draw or specialist transaction resumes.
    fn specialist_resume(&self, frame: &Frame) -> Option<FrameLink> {
        match frame {
            Frame::CommanderReturn {
                continuation: CommanderContinuation::ResolutionDraw { resume },
                ..
            } => Some(*resume),
            Frame::SettleBatch { batch } => match &batch.completion {
                BatchCompletion::Evaluated { resume } => Some(*resume),
                _ => None,
            },
            Frame::CounterPlacement { transaction } => transaction.kernel,
            _ => None,
        }
    }

    /// The current frame is the specialist transaction that resumes the task
    /// saved at `depth`.
    pub(super) fn specialist_resumes(&self, depth: usize) -> bool {
        self.specialist_resume(&self.state.rules.frame)
            .is_some_and(|resume| resume.0 == depth)
            && !matches!(self.state.rules.frame, Frame::CommanderReturn { .. })
    }

    fn step_order(&self, task: &Task) -> Result<Vec<(u32, u32)>, String> {
        let mut prefix = task.clone();
        prefix.path.clear();
        let mut iterations = task.iterations.iter().copied();
        let mut order = Vec::new();
        for &index in &task.path {
            let iteration = match self.node_at(&prefix)?.0 {
                Node::ForEach { over, .. } => {
                    let ordinal = iterations.next().ok_or("missing step iteration")?;
                    let limit = match over {
                        Domain::Players { .. } => self.state.rules.original_seating.len(),
                        Domain::Objects { .. } => self.state.rules.cards.len(),
                    };
                    if ordinal as usize >= limit {
                        return Err("invalid step iteration ordinal".into());
                    }
                    ordinal
                }
                _ => 0,
            };
            order.push((index, iteration));
            prefix.path.push(index);
        }
        if iterations.next().is_some() {
            return Err("unexpected step iteration ordinal".into());
        }
        Ok(order)
    }

    pub(super) fn validate_step_address(&self, task: &Task) -> Result<(), String> {
        self.step_order(task)?;
        let mut scope = BTreeMap::new();
        let mut prefix = task.clone();
        prefix.path.clear();
        for &index in &task.path {
            match self.node_at(&prefix)?.0 {
                Node::ForEach { var, over, .. } => {
                    let kind = match over {
                        Domain::Players { .. } => kir::RefKind::Player,
                        Domain::Objects { .. } => kir::RefKind::Object,
                    };
                    scope.insert(*var, kind);
                }
                Node::Choose {
                    var,
                    domain: ChoiceDomain::Value { .. },
                    ..
                } => {
                    scope.insert(*var, kir::RefKind::ChosenValue);
                }
                Node::Choose {
                    var,
                    domain: ChoiceDomain::Objects { set: from, .. },
                    ..
                } => {
                    let kind = if matches!(from, SetExpr::Revealed { .. }) {
                        kir::RefKind::RevealedLibrary
                    } else {
                        kir::RefKind::Pool
                    };
                    scope.insert(*var, kind);
                }
                Node::RevealTop { var, until, .. } => {
                    scope.insert(*var, kir::RefKind::RevealedLibrary);
                    if let Some(until) = until {
                        scope.insert(until.found, kir::RefKind::RevealedLibrary);
                    }
                }
                _ => {}
            }
            prefix.path.push(index);
        }
        if scope.len() != task.bindings.len() {
            return Err("unexpected lexical step bindings".into());
        }
        for (var, kind) in scope {
            let valid = match task.bindings.get(&var) {
                Some(Binding::Player(player_id)) => {
                    kind == kir::RefKind::Player
                        && self.state.rules.original_seating.contains(player_id)
                }
                Some(Binding::Objects(objects)) => {
                    (kind == kir::RefKind::Pool
                        || kind == kir::RefKind::Object && objects.len() == 1)
                        && objects.iter().collect::<BTreeSet<_>>().len() == objects.len()
                }
                Some(Binding::Revealed(objects)) => {
                    kind == kir::RefKind::RevealedLibrary
                        && objects.iter().collect::<BTreeSet<_>>().len() == objects.len()
                }
                Some(Binding::Value(_)) => kind == kir::RefKind::ChosenValue,
                None => false,
            };
            if !valid {
                return Err("invalid lexical step binding".into());
            }
        }
        Ok(())
    }

    pub(super) fn validate_step_results(&self, root: &Task) -> Result<(), String> {
        let Stage::Complete {
            results,
            decisions,
            first_batch,
            ..
        } = &root.stage
        else {
            return Err("invalid result collector".into());
        };
        if *first_batch > self.state.rules.next_batch_id {
            return Err("invalid result batch boundary".into());
        }
        let mut events = BTreeSet::new();
        let active = match &self.state.rules.frame {
            Frame::Kernel { task } => Some(task.as_ref()),
            frame => match self.specialist_resume(frame) {
                Some(resume) => match self.saved_frame(resume)? {
                    Frame::Kernel { task } => Some(task.as_ref()),
                    _ => return Err("missing saved kernel step".into()),
                },
                None => None,
            },
        };
        self.validate_saved_step_results(root, results, *first_batch, &mut events, active)?;
        for (path, iterations) in decisions.0.keys() {
            let mut address = root.clone();
            address.path.clone_from(path);
            address.iterations.clone_from(iterations);
            if !kir::records_decision(self.node_at(&address)?.0) {
                return Err("decision does not name a decision step".into());
            }
            if let Some(active) = active
                && self.step_order(&address)? >= self.step_order(active)?
            {
                return Err("decision does not precede current work".into());
            }
        }
        Ok(())
    }

    fn validate_saved_step_results(
        &self,
        root: &Task,
        results: &StepResults,
        first_batch: u64,
        events: &mut BTreeSet<(u64, Vec<u32>)>,
        active: Option<&Task>,
    ) -> Result<(), String> {
        for ((path, iterations), result) in &results.0 {
            let mut address = root.clone();
            address.path.clone_from(path);
            address.iterations.clone_from(iterations);
            let node = self.node_at(&address)?.0;
            let signature = node
                .verb()
                .and_then(kir::producer_signature)
                .ok_or("result does not name an evaluated step")?;
            let order = self.step_order(&address)?;
            if let Some(active) = active
                && order >= self.step_order(active)?
            {
                return Err("step result does not precede current work".into());
            }
            if !signature.projections.contains(&StepRole::Objects) && !result.objects.is_empty() {
                return Err("step result has objects outside its projection".into());
            }
            if result
                .events
                .iter()
                .any(|id| !events.insert((id.batch, id.path.clone())))
            {
                return Err("duplicate step event".into());
            }
            self.validate_result(result, first_batch, signature.verb)?;
        }
        Ok(())
    }

    fn validate_result(
        &self,
        result: &StepResult,
        first_batch: u64,
        verb: EvaluatedVerb,
    ) -> Result<(), String> {
        // CR 400.7: drawn and sacrificed objects are new incarnations; a
        // damaged permanent or a counter recipient stays the same object.
        let moved = matches!(
            verb,
            EvaluatedVerb::Draw
                | EvaluatedVerb::Sacrifice
                | EvaluatedVerb::Discard
                | EvaluatedVerb::Mill
                | EvaluatedVerb::ExileLibraryTop
                | EvaluatedVerb::Move
        );
        let rules = &self.state.rules;
        if result
            .events
            .iter()
            .any(|event| event.batch < first_batch || event.batch >= rules.next_batch_id)
            || !result
                .events
                .windows(2)
                .all(|pair| (&pair[0].batch, &pair[0].path) < (&pair[1].batch, &pair[1].path))
            || result.amount.as_ref().is_none_or(Quantity::is_negative)
            || result.players.iter().collect::<BTreeSet<_>>().len() != result.players.len()
            || result
                .players
                .iter()
                .any(|p| !rules.original_seating.contains(p))
            || result.objects.iter().any(|object| {
                !rules.original_seating.contains(&object.controller_before)
                    || object.destination.is_some() != moved
                    || match (moved, object.successor) {
                        (true, Some(next)) => {
                            next.card != object.prior.card
                                || object.prior.incarnation.checked_add(1) != Some(next.incarnation)
                        }
                        (false, None) => false,
                        _ => true,
                    }
                    || !rules.cards.contains_key(&object.prior.card)
            })
        {
            return Err("invalid evaluated step result".into());
        }
        Ok(())
    }
}
