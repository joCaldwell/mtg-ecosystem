//! A suspended node names its location in the admitted instruction. Sequences
//! and iterations save their remaining work on the same stack as rule frames.
//! No snapshot supplies an executable node.
//!
//! A value choice binds a CR 205.3m creature type or CR 205.2a card type for
//! its child to read (CR 608.2d). A singleton optional effect is skipped when its chooser leaves
//! (CR 800.4a). When each player or each opponent may draw, collect choices
//! in APNAP order and show earlier answers to the next chooser. Then draw in
//! APNAP order, keeping card identities private. A later instruction can read
//! the players who actually drew (CR 101.4, 121.2c, 608.2e).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{
    ChoiceDomain, ChosenValue, Cond, CreatureType, Domain, ManaRequirement, ResolutionCost,
    Resolved, StepDecision, ValueDomain, ValueKind,
};
mod evaluated;
mod procedure;
use evaluated::{StepDecisions, StepProgress, StepResults};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Binding {
    Player(PlayerId),
    Objects(Vec<ObjectId>),
    Revealed(Vec<ObjectId>),
    /// CR 608.2d: a named value, not an object.
    Value(ChosenValue),
}

/// CR 608.2c-d: `filter` with each value an enclosing choice bound read as
/// the one type atom that value names ([`ChosenValue::atom`]), the same
/// reading a source-linked choice gets.
fn bound_values(task: &Task, filter: &Pred) -> Result<Pred, String> {
    fn bind(pred: &mut Pred, task: &Task) -> Result<(), String> {
        for atom in &mut pred.0 {
            match atom {
                Atom::ChosenValue { var } => {
                    let Some(Binding::Value(value)) = task.bindings.get(var) else {
                        return Err("missing chosen value".into());
                    };
                    *atom = value.atom();
                }
                Atom::AnyOf { alternatives } => {
                    for alternative in alternatives {
                        bind(alternative, task)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    let mut pred = filter.clone();
    bind(&mut pred, task)?;
    Ok(pred)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
enum Stage {
    #[default]
    Run,
    AwaitProcedure,
    Complete {
        outcomes: Vec<InstructionOutcome>,
        results: StepResults,
        /// CR 118.12: each decision step's record, for a later sibling's
        /// "if you do/don't" (`decide`).
        #[serde(default, skip_serializing_if = "StepDecisions::is_empty")]
        decisions: StepDecisions,
        first_batch: u64,
    },
    Step(StepProgress),
    #[serde(untagged)]
    Ask(AskKind),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
enum AskKind {
    Optional {
        chooser: PlayerId,
    },
    /// CR 101.4, 121.2c: finish every optional draw choice before
    /// performing any player's draws in APNAP order.
    OptionalDraws {
        remaining: Vec<PlayerId>,
        choices: Vec<(PlayerId, bool)>,
    },
    /// CR 608.2d: name one value of the node's domain.
    Value {
        chooser: PlayerId,
    },
    ObjectPayment {
        payer: PlayerId,
    },
    #[serde(rename = "life")]
    PayLife {
        payer: PlayerId,
        amount: Quantity,
    },
    #[serde(rename = "choose")]
    Pick {
        chooser: PlayerId,
        remaining: Vec<ObjectId>,
        selected: Vec<ObjectId>,
        minimum: usize,
        maximum: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub(in crate::engine) resume: FrameLink,
    path: Vec<u32>,
    iterations: Vec<u32>,
    #[serde(deserialize_with = "read_bindings")]
    bindings: BTreeMap<u32, Binding>,
    stage: Stage,
}

// A tagged Frame buffers its payload before passing it to Task. Its map
// keys arrive as strings, so decode canonical numeric keys explicitly.
fn read_bindings<'de, D>(decoder: D) -> Result<BTreeMap<u32, Binding>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    BTreeMap::<String, Binding>::deserialize(decoder)?
        .into_iter()
        .map(|(key, value)| {
            let index = key.parse::<u32>().map_err(serde::de::Error::custom)?;
            if key != index.to_string() {
                return Err(serde::de::Error::custom(
                    "noncanonical kernel binding index",
                ));
            }
            Ok((index, value))
        })
        .collect()
}

impl Task {
    fn single_pick(&self) -> Option<(PlayerId, &[ObjectId])> {
        match &self.stage {
            Stage::Ask(AskKind::Pick {
                chooser,
                remaining,
                minimum: 1,
                maximum: 1,
                ..
            }) => Some((*chooser, remaining)),
            _ => None,
        }
    }
    pub(in crate::engine) fn captured_selection(&self) -> Option<&evaluated::CapturedSelection> {
        match &self.stage {
            Stage::Step(StepProgress::SelectCaptured { captured }) => Some(captured),
            _ => None,
        }
    }
    pub(in crate::engine) fn private_library_prefix(&self) -> Option<(PlayerId, &[ObjectId])> {
        match &self.stage {
            Stage::Step(StepProgress::SelectCaptured { captured }) => {
                Some((captured.chooser, &captured.pool))
            }
            Stage::Step(StepProgress::PartitionCaptured { captured }) => {
                Some((captured.chooser, &captured.pool))
            }
            _ => None,
        }
    }
    fn search_progress(&self) -> Option<&evaluated::SearchProgress> {
        match &self.stage {
            Stage::Step(StepProgress::Search { search: progress }) => Some(progress),
            _ => None,
        }
    }
    pub(in crate::engine) fn has_library_choice(&self) -> bool {
        self.private_library_prefix().is_some() || self.search_progress().is_some()
    }
    pub(in crate::engine) fn publicly_reveals(&self, object: ObjectId) -> bool {
        self.bindings
            .values()
            .any(|binding| matches!(binding, Binding::Revealed(cards) if cards.contains(&object)))
    }
    pub(in crate::engine) fn sacrifice_choices(&self) -> &[(PlayerId, ObjectId)] {
        match &self.stage {
            Stage::Step(StepProgress::Collect {
                chosen,
                private: false,
                ..
            }) => chosen,
            _ => &[],
        }
    }

    pub(in crate::engine) fn random_stream(&self) -> Option<u64> {
        match &self.stage {
            Stage::Step(
                StepProgress::Sample {
                    sampling: Some(progress),
                    ..
                }
                | StepProgress::SampleCards {
                    sampling: progress, ..
                },
            ) => Some(progress.stream),
            _ => None,
        }
    }

    fn child(&self, index: u32) -> Self {
        let mut path = self.path.clone();
        path.push(index);
        Self {
            path,
            iterations: self.iterations.clone(),
            bindings: self.bindings.clone(),
            resume: self.resume,
            stage: Stage::Run,
        }
    }

    pub(in crate::engine) fn candidate(&self) -> Option<ObjectId> {
        if self.single_pick().is_some() {
            return None;
        }
        if let Stage::Ask(AskKind::Pick { remaining, .. }) = &self.stage {
            remaining.last().copied()
        } else {
            None
        }
    }

    fn chooser(&self) -> Option<PlayerId> {
        match self.stage {
            Stage::Step(StepProgress::Search {
                search: ref progress,
            }) => Some(progress.chooser),
            Stage::Step(StepProgress::SelectCaptured { ref captured }) => Some(captured.chooser),
            Stage::Step(StepProgress::PartitionCaptured { ref captured }) => Some(captured.chooser),
            Stage::Step(StepProgress::Collect { ref remaining, .. }) => remaining.first().copied(),
            Stage::Step(StepProgress::Plays { ref play }) => Some(play.chooser),
            Stage::Step(StepProgress::Moves {
                ref remaining,
                controller,
                ..
            }) => remaining.first().map(|(owner, _)| *owner).or(controller),
            Stage::Run | Stage::AwaitProcedure | Stage::Complete { .. } | Stage::Step(_) => None,
            Stage::Ask(AskKind::Optional { chooser })
            | Stage::Ask(AskKind::Value { chooser })
            | Stage::Ask(AskKind::Pick { chooser, .. }) => Some(chooser),
            Stage::Ask(AskKind::OptionalDraws { ref remaining, .. }) => remaining.first().copied(),
            Stage::Ask(AskKind::PayLife { payer, .. })
            | Stage::Ask(AskKind::ObjectPayment { payer }) => Some(payer),
        }
    }
}

impl RulesTxn {
    pub(super) fn begin_kernel_control(&mut self, frame: Resolving) -> Result<(), String> {
        let first_batch = self.state.rules.next_batch_id;
        let resume = self.save_frame(Frame::Resolve { frame });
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
        task.resume = self.save_frame(Frame::Kernel {
            task: Box::new(root),
        });
        if let (Node::Do(verb), block) = self.node_at(&task)?
            && verb.is_evaluated()
        {
            return self.evaluate_step(task, &verb.clone(), block);
        }
        self.install_kernel(task);
        Ok(())
    }

    fn install_kernel(&mut self, task: Task) {
        self.rules_mut().frame = Frame::Kernel {
            task: Box::new(task),
        };
    }

    pub(in crate::engine) fn kernel_root(&self) -> Result<&Resolving, String> {
        match self.state.rules.frames.first() {
            Some(Frame::Resolve { frame }) => Ok(frame),
            _ => Err("missing kernel invocation".into()),
        }
    }

    pub(in crate::engine) fn node_at(&self, task: &Task) -> Result<(&Node, u32), String> {
        let frame = self.kernel_root()?;
        let Some(Instruction::Kernel { node, source_block }) = self
            .program_for(self.entry(frame.stack_id)?)?
            .instructions
            .get(frame.cursor as usize)
        else {
            return Err("missing kernel instruction".into());
        };
        let mut node = node;
        for &index in &task.path {
            node = match node {
                Node::Seq(nodes) => nodes.get(index as usize),
                Node::If {
                    then, otherwise, ..
                } => match index {
                    0 => Some(then.as_ref()),
                    1 => otherwise.as_deref(),
                    _ => None,
                },
                // CR 608.2d: option `i` of an instruction choice is at
                // `i + 1`; its (empty) body keeps index 0.
                Node::Choose {
                    domain: ChoiceDomain::Instructions { options },
                    ..
                } if index > 0 => options.get(index as usize - 1),
                Node::ForEach { body, .. }
                | Node::Choose { body, .. }
                | Node::RevealTop { body, .. }
                | Node::Optional { node: body, .. }
                | Node::UnlessPays { node: body, .. }
                | Node::IfPays { node: body, .. }
                    if index == 0 =>
                {
                    Some(body.as_ref())
                }
                _ => None,
            }
            .ok_or("invalid kernel continuation address")?;
        }
        Ok((node, *source_block))
    }

    /// Read the original checked node at a procedure's call site.
    pub(in crate::engine) fn resolving_node(
        &self,
        frame: &Resolving,
    ) -> Result<(&Node, u32), String> {
        if let Some(link) = frame.procedure {
            return self.node_at(self.procedure_task(link)?);
        }
        let instruction = self
            .program_for(self.entry(frame.stack_id)?)?
            .instructions
            .get(frame.cursor as usize)
            .ok_or("missing resolving instruction")?;
        let Instruction::Kernel { node, source_block } = instruction;
        Ok((node, *source_block))
    }

    fn procedure_task(&self, link: FrameLink) -> Result<&Task, String> {
        match self.saved_frame(link)? {
            Frame::Kernel { task } if task.stage == Stage::AwaitProcedure => Ok(task),
            _ => Err("missing evaluated procedure owner".into()),
        }
    }

    pub(in crate::engine) fn validate_procedure_owner(
        &self,
        frame: &Resolving,
    ) -> Result<(), String> {
        let link = frame.procedure.ok_or("missing procedure link")?;
        self.procedure_task(link)?;
        let root = self.kernel_root()?;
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

    pub(in crate::engine) fn active_kernel_node(&self) -> Result<(&Resolving, &Node, u32), String> {
        let Frame::Kernel { task } = &self.state.rules.frame else {
            return Err("missing active kernel task".into());
        };
        let (node, block) = self.node_at(task)?;
        Ok((self.kernel_root()?, node, block))
    }

    /// CR 108.3, 608.2c: a board set whose ownership names the player an
    /// enclosing `ForEach` binds ("all creatures they own"). The rest of the
    /// filter is read as performed, then only that player's cards remain.
    pub(in crate::engine) fn bound_set(
        &self,
        task: &Task,
        zone: &ZoneExpr,
        filter: &Pred,
    ) -> Result<Vec<ObjectId>, String> {
        let mut owners = vec![];
        let mut rest = bound_values(task, filter)?;
        rest.0.retain(|atom| match atom {
            Atom::OwnedBy {
                player:
                    PlayerExpr::Is {
                        who: Ref::BoundVar { id },
                    },
            } => {
                owners.push(*id);
                false
            }
            _ => true,
        });
        let mut objects = self.kernel_set(self.kernel_root()?, zone, &rest)?.0;
        for id in owners {
            let Some(Binding::Player(owner)) = task.bindings.get(&id) else {
                return Err("missing kernel owner binding".into());
            };
            objects.retain(|object| {
                self.state
                    .rules
                    .cards
                    .get(&object.card)
                    .is_some_and(|card| card.owner == *owner)
            });
        }
        Ok(objects)
    }

    pub(in crate::engine) fn control_objects(
        &self,
        task: &Task,
        set: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        let frame = self.kernel_root()?;
        let entry = self.entry(frame.stack_id)?;
        Ok(match set {
            SetExpr::Matching { zone, filter } => self.bound_set(task, zone, filter)?,
            SetExpr::Revealed {
                var,
                filter,
                except,
            } => self.revealed_objects(task, *var, filter, *except)?,
            SetExpr::Result {
                step,
                filter,
                destination,
            } => match self.result_cards(task, *step, filter, destination.as_ref())? {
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
                    self.bound_object_target(entry, slot)
                        .copied()
                        .into_iter()
                        .collect()
                } else {
                    Vec::new()
                }
            }
            SetExpr::One {
                object: Ref::BoundVar { id },
            }
            | SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } => {
                let Some(Binding::Objects(objects)) = task.bindings.get(id) else {
                    return Err("missing kernel object binding".into());
                };
                objects.clone()
            }
            _ => return Err("unsupported kernel object expression".into()),
        })
    }

    fn revealed_objects(
        &self,
        task: &Task,
        var: u32,
        filter: &Pred,
        except: Option<u32>,
    ) -> Result<Vec<ObjectId>, String> {
        let objects = |var| match task.bindings.get(&var) {
            Some(Binding::Revealed(objects)) => Ok(objects.as_slice()),
            _ => Err("missing revealed library binding"),
        };
        let excluded = except.map(objects).transpose()?.unwrap_or_default();
        let you = self.entry(self.kernel_root()?.stack_id)?.controller;
        let mut selected = vec![];
        for &id in objects(var)? {
            if excluded.contains(&id)
                || !self
                    .current(id)
                    .is_ok_and(|obj| matches!(obj.zone, Zone::Library { .. }))
            {
                continue;
            }
            if filter.is_empty()
                || self.damage_fact_matches(filter, you, None, &self.object_before(id)?)
            {
                selected.push(id);
            }
        }
        Ok(selected)
    }

    fn control_players(
        &self,
        task: &Task,
        expression: &PlayerExpr,
    ) -> Result<Vec<PlayerId>, String> {
        let frame = self.kernel_root()?;
        Ok(match expression {
            PlayerExpr::EachPlayer => self.apnap_players(),
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } => {
                let Some(Binding::Player(p)) = task.bindings.get(id) else {
                    return Err("missing kernel player binding".into());
                };
                vec![*p]
            }
            // CR 608.2h: a filtered target's current or last-known
            // controller, captured by the resolving frame.
            PlayerExpr::ControllerOf {
                object: Ref::Target { .. },
            } => match self.kernel_players(frame, expression)? {
                Players::One(player) => vec![player],
                Players::Nobody => vec![],
                Players::EachOpponent => return Err("invalid target controller".into()),
            },
            PlayerExpr::ControllerOf {
                object: Ref::EventStackObject,
            } => vec![self.event_stack_controller(frame.stack_id)?],
            PlayerExpr::OwnerOf { object } | PlayerExpr::ControllerOf { object } => {
                let objects = self.control_objects(task, &SetExpr::One { object: *object })?;
                let [id] = objects.as_slice() else {
                    return Err("kernel reference requires one object".into());
                };
                vec![if matches!(expression, PlayerExpr::OwnerOf { .. }) {
                    self.state
                        .rules
                        .cards
                        .get(&id.card)
                        .ok_or("missing kernel owner")?
                        .owner
                } else {
                    self.current(*id)?.controller
                }]
            }
            _ => match self.kernel_players(frame, expression)? {
                Players::Nobody => vec![],
                Players::One(p) => vec![p],
                Players::EachOpponent => {
                    let controller = self.entry(frame.stack_id)?.controller;
                    self.apnap_seats()
                        .filter(|p| *p != controller && self.is_live(*p))
                        .collect()
                }
            },
        })
    }

    fn chooser(&self, task: &Task, expression: &PlayerExpr) -> Result<Option<PlayerId>, String> {
        match self.control_players(task, expression)?.as_slice() {
            [] => Ok(None),
            [player] => Ok(self.is_live(*player).then_some(*player)),
            _ => Err("kernel choice requires one player".into()),
        }
    }

    pub(in crate::engine) fn control_amount(
        &self,
        task: &Task,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        match amount {
            Amount::Count { set } => {
                Ok(Quantity::from(self.control_objects(task, set)?.len() as i64))
            }
            _ => self.kernel_amount(self.kernel_root()?, amount),
        }
    }

    /// CR 608.2c-608.2h: a condition the resolving ability reads.
    fn condition(&self, task: &Task, cond: &Cond) -> Result<bool, String> {
        self.evaluate_condition(&CondCtx::Resolution { task }, cond)
    }

    fn return_kernel(&mut self, resume: FrameLink) -> Result<(), String> {
        let Frame::Kernel { task } = self.saved_frame(resume)?.clone() else {
            return Err("invalid kernel return frame".into());
        };
        if let Stage::Complete { mut outcomes, .. } = task.stage {
            let outcome = match outcomes.len() {
                0 => InstructionOutcome::Effect { actual: None },
                1 => outcomes.remove(0),
                _ => InstructionOutcome::Kernel { outcomes },
            };
            self.finish_instruction(self.kernel_root()?.clone(), outcome)
        } else {
            self.install_kernel(*task);
            Ok(())
        }
    }

    /// The saved resolving invocation is followed by the task that collects
    /// this instruction's leaf results in execution order, across suspensions.
    fn kernel_results(&mut self) -> Result<&mut Vec<InstructionOutcome>, String> {
        let Some(Frame::Kernel { task }) = self.rules_mut().frames.get_mut(1) else {
            return Err("missing kernel completion".into());
        };
        let Stage::Complete { outcomes, .. } = &mut task.stage else {
            return Err("missing kernel result collector".into());
        };
        Ok(outcomes)
    }

    fn schedule(
        &mut self,
        resume: FrameLink,
        tasks: impl DoubleEndedIterator<Item = Task>,
    ) -> Result<(), String> {
        let mut tasks = tasks.rev().peekable();
        let mut parent = resume;
        while let Some(mut task) = tasks.next() {
            task.resume = parent;
            if tasks.peek().is_none() {
                self.install_kernel(task);
                return Ok(());
            }
            parent = self.save_frame(Frame::Kernel {
                task: Box::new(task),
            });
        }
        self.return_kernel(parent)
    }

    pub(in crate::engine) fn kernel_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        let Some(player) = task.chooser().filter(|p| self.is_live(*p)) else {
            return Ok(None);
        };
        if !self.still_offered(task)? {
            return Ok(None);
        }
        if matches!(task.stage, Stage::Step(StepProgress::Collect { .. })) {
            return self.collect_request(task);
        }
        if let Some(progress) = task.search_progress() {
            return self.search_request(task, progress);
        }
        if let Stage::Step(StepProgress::PartitionCaptured { captured }) = &task.stage {
            return self.partition_request(task, captured).map(Some);
        }
        if let Some(captured) = task.captured_selection() {
            return self.captured_request(task, captured).map(Some);
        }
        if matches!(task.stage, Stage::Step(StepProgress::Moves { .. })) {
            return self.move_request(task);
        }
        if matches!(task.stage, Stage::Step(StepProgress::Plays { .. })) {
            return self.play_request(task);
        }
        if matches!(task.stage, Stage::Ask(AskKind::ObjectPayment { .. })) {
            let (node, _) = self.node_at(task)?;
            let required = matches!(node, Node::IfPays { required: true, .. });
            let decline = (!required).then_some(Candidate::Flag {
                flag: Flag::Decline,
            });
            let candidates = self.object_payment_candidates(player, node)?;
            return Ok(Some(
                self.pick(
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
            let (Node::Choose { domain, .. }, _) = self.node_at(task)? else {
                return Err("missing value choice node".into());
            };
            let (kind, candidates) = match domain {
                ChoiceDomain::Value {
                    kind: ValueDomain::CreatureType,
                } => (
                    ValueKind::CreatureType,
                    CreatureType::all()
                        .map(|kind| Candidate::CreatureType { kind })
                        .collect(),
                ),
                ChoiceDomain::Value {
                    kind: ValueDomain::CardType { among },
                } => (
                    ValueKind::CardType,
                    among
                        .iter()
                        .map(|&kind| Candidate::CardType { kind })
                        .collect(),
                ),
                // CR 608.2d: only the options possible now are offered.
                ChoiceDomain::Instructions { options } => (
                    ValueKind::Instruction,
                    self.possible_options(task, options)?
                        .into_iter()
                        .map(|index| Candidate::Instruction { index })
                        .collect(),
                ),
                ChoiceDomain::Objects { .. } => return Err("missing value choice node".into()),
            };
            return Ok(Some(self.pick(
                player,
                Reason::ChooseValue { kind },
                candidates,
                1,
                1,
            )));
        }
        if let Stage::Ask(AskKind::OptionalDraws { choices, .. }) = &task.stage {
            return Ok(Some(self.pick_flags(
                player,
                Reason::OptionalResolution {
                    previous: choices.clone(),
                },
                &[Flag::Accept, Flag::Decline],
            )));
        }
        if let Some((_, remaining)) = task.single_pick() {
            let candidates: Vec<_> = remaining
                .iter()
                .copied()
                .filter(|object| self.current(*object).is_ok())
                .collect();
            return Ok((!candidates.is_empty())
                .then(|| self.pick_objects(player, Reason::ResolveObjectChoice, candidates, 1)));
        }
        Ok(Some(self.pick_flags(
            player,
            Reason::OptionalEffect,
            &[Flag::Accept, Flag::Decline],
        )))
    }

    /// CR 608.2d, 800.4a: a suspended optional choice is offered only while
    /// accepting it is still possible. A departure while it waits (the
    /// affected player conceding, a target leaving) withdraws the offer, as
    /// a departed chooser does; the continuation then skips the node.
    fn still_offered(&self, task: &Task) -> Result<bool, String> {
        match (&task.stage, self.node_at(task)?.0) {
            (Stage::Ask(AskKind::Optional { .. }), Node::Optional { node, .. }) => {
                self.performable(task, node)
            }
            (Stage::Ask(AskKind::ObjectPayment { payer }), node)
                if Self::is_sacrifice_payment(node) =>
            {
                Ok(!self.object_payment_candidates(*payer, node)?.is_empty())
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
        Self::resolution_object_cost(node)
            .is_some_and(|cost| cost.action == ChosenCostAction::Sacrifice)
    }

    fn object_payment_candidates(
        &self,
        player: PlayerId,
        node: &Node,
    ) -> Result<Vec<ObjectId>, String> {
        let cost = Self::resolution_object_cost(node).ok_or("missing resolution object cost")?;
        match cost.action {
            ChosenCostAction::Sacrifice => return self.controlled_creatures(player),
            ChosenCostAction::Discard => {}
            _ => return Err("unsupported resolution object cost".into()),
        }
        let mut eligible = Vec::new();
        for card in self.action_hand(player) {
            let facts = self.object_facts(self.current(card)?);
            if crate::query::matches_pred(&facts, player, &cost.filter) == crate::query::Tri::Yes {
                eligible.push(card);
            }
        }
        Ok(eligible)
    }

    pub(in crate::engine) fn kernel_choice_context(
        &self,
        task: &Task,
    ) -> Result<(u32, Option<ObjectId>), String> {
        Ok((self.node_at(task)?.1, task.candidate()))
    }

    pub(in crate::engine) fn kernel_charge(&self) -> usize {
        let charge = |frame: &Frame| match frame {
            Frame::Kernel { task } => stored_history::payload_charge(task),
            _ => 0,
        };
        self.state
            .rules
            .frames
            .iter()
            .fold(charge(&self.state.rules.frame), |sum, f| {
                sum.saturating_add(charge(f))
            })
    }

    pub(in crate::engine) fn validate_kernel_task(
        &self,
        task: &Task,
        depth: usize,
    ) -> Result<(), String> {
        let (node, _) = self.node_at(task)?;
        let root = self.kernel_root()?;
        self.validate_resolving(root)?;
        if root
            .condition_check
            .as_ref()
            .is_some_and(|check| !check.passed)
        {
            return Err("snapshot kernel task after failed intervening condition".into());
        }
        if task.chooser().is_some_and(|p| p.0 >= 4) {
            return Err("invalid kernel chooser".into());
        }
        if !matches!(task.stage, Stage::Complete { .. })
            && !matches!(self.state.rules.frames.get(1), Some(Frame::Kernel { task }) if matches!(task.stage, Stage::Complete { .. }))
        {
            return Err("missing kernel completion".into());
        }
        self.validate_step_address(task)?;
        match (&task.stage, node) {
            (Stage::Step(StepProgress::SelectCaptured { captured }), Node::Do(_))
                if depth == self.state.rules.frames.len() =>
            {
                self.validate_captured_selection(task, captured)
            }
            (
                Stage::Step(StepProgress::Search { search: progress }),
                Node::Do(Verb::Search { .. }),
            ) if depth == self.state.rules.frames.len() => self.validate_search(task, progress),
            (Stage::Step(StepProgress::PartitionCaptured { captured }), Node::Do(_))
                if depth == self.state.rules.frames.len() =>
            {
                self.validate_partition(task, captured)
            }
            (Stage::Step(progress), Node::Do(verb @ Verb::Draw { .. }))
                if depth == self.state.rules.frames.len()
                    || matches!(self.state.rules.frame, Frame::CommanderReturn {
                        continuation: CommanderContinuation::ResolutionDraw { resume }, ..
                    } if resume.0 == depth) =>
            {
                self.validate_sequence(task, progress, verb)
            }
            (
                Stage::Step(progress @ StepProgress::Collect { .. }),
                Node::Do(Verb::Sacrifice { .. } | Verb::Discard { .. }),
            ) if depth == self.state.rules.frames.len() => self.validate_collect(task, progress),
            (
                Stage::Step(progress @ StepProgress::Sample { .. }),
                Node::Do(Verb::Discard { random: true, .. }),
            ) if depth == self.state.rules.frames.len() => self.validate_sample(task, progress),
            (Stage::Step(StepProgress::SampleCards { .. }), Node::Do(Verb::Search { .. }))
                if depth == self.state.rules.frames.len() =>
            {
                self.validate_sampled_cards(task)
            }
            (Stage::Step(StepProgress::Plays { play }), Node::Do(Verb::Play { .. })) => {
                self.validate_plays(task, play, depth)
            }
            (Stage::Step(progress @ StepProgress::Moves { .. }), Node::Do(Verb::Move { .. }))
                if depth == self.state.rules.frames.len() =>
            {
                self.validate_moves(task, progress)
            }
            // A specialist transaction holds this saved task as its parent.
            (
                Stage::Step(StepProgress::Damage { .. } | StepProgress::Counters { .. }),
                Node::Do(_),
            ) if self.specialist_resumes(depth) => Ok(()),

            (Stage::Complete { outcomes, .. }, _)
                if task.resume == FrameLink(0)
                    && task.path.is_empty()
                    && task.iterations.is_empty()
                    && task.bindings.is_empty()
                    && depth == 1
                    && depth < self.state.rules.frames.len() =>
            {
                self.validate_step_results(task)?;
                let instruction = &self.program_for(self.entry(root.stack_id)?)?.instructions
                    [root.cursor as usize];
                for outcome in outcomes {
                    self.validate_library_reorder_outcome(root, None, outcome)?;
                    self.validate_counter_outcome(root, instruction, outcome)?;
                }
                Ok(())
            }
            (Stage::AwaitProcedure, Node::Do(verb))
                if depth < self.state.rules.frames.len() && self.procedure_child(depth, verb) =>
            {
                Ok(())
            }
            (Stage::Run, _) => Ok(()),
            // The saved chooser is the one the admitted node names.
            (Stage::Ask(AskKind::Optional { chooser }), Node::Optional { chooser: named, .. }) => {
                if self.control_players(task, named)? != [*chooser] {
                    return Err("kernel chooser differs from its node".into());
                }
                Ok(())
            }
            (
                Stage::Ask(AskKind::Value { chooser }),
                Node::Choose {
                    chooser: named,
                    domain: ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. },
                    ..
                },
            ) if self.control_players(task, named)? == [*chooser] => Ok(()),
            (
                Stage::Ask(AskKind::OptionalDraws { remaining, choices }),
                Node::Optional {
                    chooser: named @ (PlayerExpr::EachPlayer | PlayerExpr::EachOpponent),
                    node,
                },
            ) if matches!(node.verb(), Some(Verb::Draw { player, .. }) if player == named) => {
                let controller = self.entry(root.stack_id)?.controller;
                let mut ordered = choices
                    .iter()
                    .map(|(player, _)| *player)
                    .chain(remaining.iter().copied());
                let mut next = ordered.next();
                for player in self
                    .apnap_seats()
                    .filter(|&player| *named == PlayerExpr::EachPlayer || player != controller)
                {
                    if next == Some(player) {
                        next = ordered.next();
                    }
                }
                if remaining.is_empty() || next.is_some() {
                    return Err("invalid optional draw choices".into());
                }
                Ok(())
            }
            (
                Stage::Ask(AskKind::ObjectPayment { payer }),
                Node::IfPays {
                    payer: named,
                    payment:
                        ResolutionCost::Object {
                            cost: ObjectCost::Chosen(_),
                        },
                    ..
                }
                | Node::UnlessPays {
                    payer: named,
                    payment:
                        ResolutionCost::Object {
                            cost: ObjectCost::Chosen(_),
                        },
                    ..
                },
            ) => {
                if self.control_players(task, named)? != [*payer] {
                    return Err("kernel object payment differs from its node".into());
                }
                Ok(())
            }
            // CR 118.12: the saved payer and amount are the admitted terms.
            (
                Stage::Ask(AskKind::PayLife { payer, amount }),
                Node::UnlessPays {
                    payer: named,
                    payment: ResolutionCost::PayLife { amount: admitted },
                    ..
                }
                | Node::IfPays {
                    payer: named,
                    payment: ResolutionCost::PayLife { amount: admitted },
                    ..
                },
            ) => {
                if self.control_players(task, named)? != [*payer] {
                    return Err("kernel payer differs from its node".into());
                }
                if self.control_amount(task, admitted)? != *amount
                    || !self.state.rules.players[payer.0 as usize].can_pay_life(amount)
                {
                    return Err("kernel life payment differs from its node".into());
                }
                Ok(())
            }
            (
                Stage::Ask(AskKind::Pick {
                    chooser,
                    remaining,
                    selected,
                    minimum,
                    maximum,
                    ..
                }),
                Node::Choose {
                    chooser: named,
                    domain:
                        ChoiceDomain::Objects {
                            set: from,
                            minimum: admitted_minimum,
                            maximum: admitted_maximum,
                        },
                    ..
                },
            ) if minimum <= maximum
                && remaining
                    .iter()
                    .chain(selected)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == remaining.len() + selected.len()
                && !remaining.is_empty()
                && selected.len() < *maximum
                && (task.single_pick().is_some()
                    || selected.len() + remaining.len() > *minimum) =>
            {
                if self.control_players(task, named)? != [*chooser] {
                    return Err("kernel choice differs from its chooser".into());
                }
                let permitted = self.control_objects(task, from)?;
                if task.single_pick().is_some()
                    && (admitted_minimum.as_fixed() != Some(&Quantity::from_u64(1))
                        || admitted_maximum.as_fixed() != Some(&Quantity::from_u64(1)))
                {
                    return Err("kernel choice differs from its bounds".into());
                }
                if remaining
                    .iter()
                    .chain(selected)
                    .any(|id| self.current(*id).is_ok() && !permitted.contains(id))
                {
                    return Err("kernel choice includes an unrelated object".into());
                }
                Ok(())
            }
            _ => Err("invalid kernel suspension".into()),
        }
    }

    pub(in crate::engine) fn step_kernel_task(&mut self, mut task: Task) -> Result<(), String> {
        let (node, block) = self.node_at(&task)?;
        let node = node.clone();
        if let Some((chooser, remaining)) = task.single_pick() {
            let offered = self.is_live(chooser)
                && remaining.iter().any(|object| self.current(*object).is_ok());
            let pending = self.rules_mut().pending.take();
            if !offered {
                return self.return_kernel(task.resume);
            }
            let object = pending.ok_or("missing required object choice")?.object()?;
            let Node::Choose {
                var,
                domain: ChoiceDomain::Objects { set: from, .. },
                ..
            } = &node
            else {
                return Err("missing choose node".into());
            };
            if !remaining.contains(&object) || !self.control_objects(&task, from)?.contains(&object)
            {
                return Err("invalid required object choice".into());
            }
            return self.choose_next(task, *var, chooser, Vec::new(), vec![object], 1, 1);
        }
        match &task.stage {
            Stage::Step(StepProgress::Search { search: progress }) => {
                let progress = progress.clone();
                return self.step_search(task, progress);
            }
            Stage::Step(StepProgress::SelectCaptured { captured }) => {
                let captured = captured.clone();
                return self.step_captured_selection(task, captured, block);
            }
            Stage::Step(StepProgress::PartitionCaptured { captured }) => {
                let captured = captured.clone();
                return self.step_partition(task, captured);
            }
            Stage::Step(StepProgress::Sequence { .. }) => return self.step_sequence(task),
            Stage::Step(StepProgress::Collect { .. }) => return self.step_collect(task),
            Stage::Step(StepProgress::Sample { .. }) => return self.step_sample(task),
            Stage::Step(StepProgress::SampleCards { .. }) => return self.step_sampled_cards(task),
            Stage::Step(StepProgress::Moves { .. }) => return self.step_moves(task),
            Stage::Step(StepProgress::Plays { .. }) => return self.step_plays(task),
            Stage::Step(_) => return Err("a specialist transaction resumes this step".into()),
            _ => {}
        }
        if let Stage::Ask(AskKind::ObjectPayment { payer }) = task.stage {
            let input = self.rules_mut().pending.take();
            let required = matches!(node, Node::IfPays { required: true, .. });
            let (able, paid) = if self.is_live(payer) && self.still_offered(&task)? {
                let candidates = self.object_payment_candidates(payer, &node)?;
                match input.ok_or("missing object payment decision")?.one()? {
                    // CR 118.3: declining a private offer with no eligible
                    // card is being unable to pay.
                    Candidate::Flag {
                        flag: Flag::Decline,
                    } if !required => (!candidates.is_empty(), false),
                    Candidate::Object { object } => {
                        if !candidates.contains(object) {
                            return Err("ineligible kernel object payment".into());
                        }
                        let cost = Self::resolution_object_cost(&node)
                            .ok_or("missing resolution object cost")?;
                        // CR 118.11–12: a replacement of the chosen payment
                        // action does not undo the payment.
                        let frame = self.kernel_root()?.clone();
                        self.settle_resolution_cost(
                            &frame,
                            block,
                            activation_payment::object_cost_event(payer, *object, cost.action),
                        )?;
                        (true, true)
                    }
                    _ => return Err("invalid object payment decision".into()),
                }
            } else {
                (false, false)
            };
            return self.decide(task, &node, able, paid);
        }
        if let Stage::Ask(AskKind::Value { chooser }) = task.stage {
            let input = self.rules_mut().pending.take();
            if !self.is_live(chooser) {
                return self.return_kernel(task.resume);
            }
            let input = input.ok_or("missing value decision")?;
            if let Node::Choose {
                domain: ChoiceDomain::Instructions { options },
                ..
            } = &node
            {
                let Candidate::Instruction { index } = input.one()? else {
                    return Err("expected an instruction option".into());
                };
                // CR 608.2d: the answer is one of the options offered.
                if !self.possible_options(&task, options)?.contains(index) {
                    return Err("instruction option not possible".into());
                }
                let child = task.child(u32::from(*index) + 1);
                self.install_kernel(child);
                return Ok(());
            }
            let value = match input.one()? {
                Candidate::CreatureType { kind } => ChosenValue::CreatureType { kind: *kind },
                Candidate::CardType { kind } => ChosenValue::CardType { kind: *kind },
                _ => return Err("expected a chosen value".into()),
            };
            let Node::Choose {
                var,
                domain: ChoiceDomain::Value { kind },
                ..
            } = node
            else {
                return Err("missing value choice node".into());
            };
            if !value.within(&kind) {
                return Err("chosen value outside its domain".into());
            }
            let mut child = task.child(0);
            child.bindings.insert(var, Binding::Value(value));
            self.install_kernel(child);
            return Ok(());
        }
        if let Some(player) = task.chooser() {
            let offered = self.is_live(player) && self.still_offered(&task)?;
            let perform = if offered {
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing kernel decision")?;
                input.flag(Flag::Accept)?
            } else {
                self.rules_mut().pending = None;
                false
            };
            match std::mem::take(&mut task.stage) {
                Stage::Ask(AskKind::Optional { .. }) => {
                    return self.decide(task, &node, offered, perform);
                }
                Stage::Ask(AskKind::OptionalDraws {
                    mut remaining,
                    mut choices,
                }) => {
                    remaining.remove(0);
                    if offered {
                        choices.push((player, perform));
                    }
                    if remaining.is_empty() {
                        let accepted = choices
                            .into_iter()
                            .filter_map(|(player, chose)| chose.then_some(player))
                            .collect();
                        return self.perform_optional_draws(task.child(0), accepted);
                    }
                    task.stage = Stage::Ask(AskKind::OptionalDraws { remaining, choices });
                    self.install_kernel(task);
                }
                // CR 118.12: "unless" performs the node when the payer
                // declines; "if they do" performs it once they have paid.
                Stage::Ask(AskKind::PayLife { amount, .. }) if perform => {
                    if !self.state.rules.players[player.0 as usize].can_pay_life(&amount) {
                        return Err("unpayable kernel life payment".into());
                    }
                    if amount > Quantity::zero() {
                        let frame = self.kernel_root()?.clone();
                        self.settle_resolution_cost(
                            &frame,
                            block,
                            activation_payment::life_cost_event(player, amount),
                        )?;
                    }
                    return self.decide(task, &node, true, true);
                }
                Stage::Ask(AskKind::PayLife { .. }) => {
                    return self.decide(task, &node, offered, false);
                }
                Stage::Ask(AskKind::Pick {
                    mut remaining,
                    mut selected,
                    minimum,
                    maximum,
                    ..
                }) => {
                    let object = remaining.pop().ok_or("missing kernel candidate")?;
                    if perform {
                        selected.push(object);
                    }
                    let Node::Choose { var, .. } = node else {
                        return Err("missing choose node".into());
                    };
                    self.choose_next(task, var, player, remaining, selected, minimum, maximum)?;
                }
                Stage::Run
                | Stage::AwaitProcedure
                | Stage::Step(_)
                | Stage::Complete { .. }
                | Stage::Ask(AskKind::Value { .. })
                | Stage::Ask(AskKind::ObjectPayment { .. }) => {
                    return Err("unexpected kernel input".into());
                }
            }
            return Ok(());
        }
        match &node {
            Node::Seq(nodes) => {
                self.schedule(task.resume, (0..nodes.len() as u32).map(|i| task.child(i)))?
            }
            Node::If {
                condition,
                otherwise,
                ..
            } => {
                if self.condition(&task, condition)? {
                    self.install_kernel(task.child(0));
                } else if otherwise.is_some() {
                    self.install_kernel(task.child(1));
                } else {
                    self.return_kernel(task.resume)?;
                }
            }
            Node::Optional {
                chooser,
                node: child,
            } => {
                if matches!(chooser, PlayerExpr::EachPlayer | PlayerExpr::EachOpponent) {
                    if !self.performable(&task, child)? {
                        return self.return_kernel(task.resume);
                    }
                    let remaining = self.control_players(&task, chooser)?;
                    if remaining.is_empty() {
                        return self.return_kernel(task.resume);
                    }
                    task.stage = Stage::Ask(AskKind::OptionalDraws {
                        remaining,
                        choices: Vec::new(),
                    });
                    self.install_kernel(task);
                    return Ok(());
                }
                // CR 800.4a: a departed chooser can't take the action.
                let Some(chooser) = self.chooser(&task, chooser)? else {
                    return self.decide(task, &node, false, false);
                };
                // CR 608.2d, 701.26a: no choice is offered to perform an
                // action that cannot be performed.
                if !self.performable(&task, child)? {
                    return self.decide(task, &node, false, false);
                }
                task.stage = Stage::Ask(AskKind::Optional { chooser });
                self.install_kernel(task);
            }
            Node::ForEach { var, over, .. } => {
                let members = match over {
                    Domain::Players { players } => self
                        .control_players(&task, players)?
                        .into_iter()
                        .map(Binding::Player)
                        .collect::<Vec<_>>(),
                    Domain::Objects { set } => self
                        .control_objects(&task, set)?
                        .into_iter()
                        .map(|id| Binding::Objects(vec![id]))
                        .collect(),
                };
                self.schedule(
                    task.resume,
                    members.into_iter().enumerate().map(|(ordinal, member)| {
                        let mut child = task.child(0);
                        child.iterations.push(ordinal as u32);
                        child.bindings.insert(*var, member);
                        child
                    }),
                )?;
            }
            Node::Choose {
                chooser,
                domain: domain @ (ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. }),
                ..
            } => {
                let Some(chooser) = self.chooser(&task, chooser)? else {
                    return self.return_kernel(task.resume);
                };
                // CR 608.2d: with no possible option, the choice does nothing.
                if let ChoiceDomain::Instructions { options } = domain
                    && self.possible_options(&task, options)?.is_empty()
                {
                    return self.return_kernel(task.resume);
                }
                task.stage = Stage::Ask(AskKind::Value { chooser });
                self.install_kernel(task);
            }
            Node::RevealTop {
                var,
                player,
                count,
                until,
                ..
            } => {
                // CR 701.20b: revealing leaves each card in its place.
                // A token that was put in the library is not a card (111.6).
                let Resolved::Present(player) = self.measured_player(&task, player)? else {
                    return self.return_kernel(task.resume);
                };
                if !self.is_live(player) {
                    return self.return_kernel(task.resume);
                }
                // CR 701.20a: "until" reveals through the `count`th
                // matching card, or the whole library when fewer match.
                let you = self.entry(self.kernel_root()?.stack_id)?.controller;
                let library = self.state.rules.libraries[&player].clone();
                let (mut objects, mut found) = (vec![], vec![]);
                for card in library {
                    if self.state.rules.tokens.contains_key(&card) {
                        continue;
                    }
                    let object = self
                        .object_id(card)
                        .ok_or("missing revealed library card")?;
                    objects.push(object);
                    let enough = match until {
                        None => objects.len(),
                        Some(until) => {
                            if self.damage_fact_matches(
                                &until.filter,
                                you,
                                None,
                                &self.object_before(object)?,
                            ) {
                                found.push(object);
                            }
                            found.len()
                        }
                    };
                    if enough >= *count as usize {
                        break;
                    }
                }
                for &object in &objects {
                    self.remember_revealed_library_top(object);
                }
                let mut child = task.child(0);
                child.bindings.insert(*var, Binding::Revealed(objects));
                if let Some(until) = until {
                    child.bindings.insert(until.found, Binding::Revealed(found));
                }
                self.install_kernel(child);
            }
            Node::Choose {
                var,
                chooser,
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum,
                        maximum,
                    },
                ..
            } => {
                let Some(player) = self.chooser(&task, chooser)? else {
                    return self.return_kernel(task.resume);
                };
                let mut objects = self.control_objects(&task, from)?;
                if !matches!(from, SetExpr::Revealed { .. }) {
                    let mut candidates = objects
                        .into_iter()
                        .map(|object| Ok((self.handle_for(player, object)?.0, object)))
                        .collect::<Result<Vec<_>, String>>()?;
                    candidates.sort_by(|left, right| left.0.cmp(&right.0));
                    objects = candidates.into_iter().map(|(_, object)| object).collect();
                }
                let single = minimum.as_fixed() == Some(&Quantity::from_u64(1))
                    && maximum.as_fixed() == Some(&Quantity::from_u64(1));
                let min = self.control_amount(&task, minimum)?;
                let max = self.control_amount(&task, maximum)?;
                if min.is_negative() || max < min {
                    return Err("invalid kernel choice bounds".into());
                }
                let bound =
                    |q: Quantity| (q.to_u32().unwrap_or(u32::MAX) as usize).min(objects.len());
                let (min, max) = (bound(min), bound(max));
                objects.reverse();
                if single && !objects.is_empty() {
                    task.stage = Stage::Ask(AskKind::Pick {
                        chooser: player,
                        remaining: objects,
                        selected: Vec::new(),
                        minimum: min,
                        maximum: max,
                    });
                    self.install_kernel(task);
                } else {
                    self.choose_next(task, *var, player, objects, vec![], min, max)?;
                }
            }
            Node::UnlessPays { payer, payment, .. } | Node::IfPays { payer, payment, .. } => {
                // CR 800.4a: a payer who has left the game pays nothing.
                let Some(player) = self.chooser(&task, payer)? else {
                    return self.decide(task, &node, false, false);
                };
                match payment {
                    // Keep a private discard offer even with no matching card.
                    // CR 400.2: only the payer may see the eligible hand objects.
                    ResolutionCost::Object {
                        cost: ObjectCost::Chosen(_),
                    } => {
                        task.stage = Stage::Ask(AskKind::ObjectPayment { payer: player });
                        self.install_kernel(task);
                    }
                    ResolutionCost::PayLife { amount } => {
                        let amount = self.control_amount(&task, amount)?;
                        if amount.is_negative() {
                            return Err("negative kernel life payment".into());
                        }
                        // CR 119.4: a player can't pay more life than they have.
                        if self.state.rules.players[player.0 as usize].can_pay_life(&amount) {
                            task.stage = Stage::Ask(AskKind::PayLife {
                                payer: player,
                                amount,
                            });
                            self.install_kernel(task);
                        } else {
                            self.decide(task, &node, false, false)?;
                        }
                    }
                    ResolutionCost::Mana { cost } => {
                        // CR 605.3a, 608.2h: the instruction determines this
                        // price before the payer can activate mana abilities.
                        let locked = self.bind_resolution_mana(&task, cost)?;
                        if cost.colored.is_empty()
                            || self.can_pay_for(player, &locked, payments::ManaUse::Resolution)?
                            || self.state.rules.objects.values().any(|object| {
                                self.validate_mana_activation(player, object.id).is_ok()
                            })
                        {
                            self.begin_kernel_payment(task, player, locked)?;
                        } else {
                            self.decide(task, &node, false, false)?;
                        }
                    }
                    _ => return Err("unsupported resolution payment".into()),
                }
            }
            Node::Do(Verb::CopySpell { .. }) => {
                let frame = self.begin_evaluated_procedure(task)?;
                self.begin_spell_copies(frame)?;
            }
            Node::Do(verb) if verb.is_evaluated() => {
                self.evaluate_step(task, verb, block)?;
            }
            Node::Do(verb @ Verb::Continuous { .. }) => {
                let verb = verb.clone();
                self.nested_continuous(task, &verb, block)?;
            }
            Node::Do(_) => return Err("kernel control requires an evaluated verb".into()),
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::PaidMana { payment },
                ..
            } => {
                let player = self.entry(self.kernel_root()?.stack_id)?.controller;
                if self.is_live(player) {
                    self.begin_kernel_payment(task, player, payment.clone())?;
                } else {
                    self.return_kernel(task.resume)?;
                }
            }
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::Moved { step, to },
                ..
            } => {
                self.collect_reflexive_step_move(&task, *step, *to)?;
                self.return_kernel(task.resume)?;
            }
            Node::Delayed { .. } | Node::ChooseSubjects { .. } => {
                return Err("unsupported kernel trigger control".into());
            }
        }
        Ok(())
    }

    /// CR 608.2d: whether an optional body can be performed now, so that
    /// accepting it is a legal choice. A sequence is performable when any of
    /// its verbs is.
    /// * Tap, untap, counters: an object the verb names is on the
    ///   battlefield in a state it can change (CR 701.26a-b, 122.1).
    /// * Transform: the source can transform now (CR 701.27c-f).
    /// * Move: the object's incarnation still exists; a zone change makes a
    ///   new one (CR 400.7).
    /// * Draw, life: a live player and a positive amount. An empty library
    ///   does not make a draw impossible (CR 121.3, 608.2d).
    /// * Mill: a live player whose library holds the whole amount (CR 701.17b).
    /// * A value choice: always (CR 608.2d).
    /// * An instruction choice: when any of its options is (CR 608.2d).
    fn performable(&self, task: &Task, node: &Node) -> Result<bool, String> {
        Ok(match node {
            Node::Seq(nodes) => {
                for node in nodes {
                    if self.performable(task, node)? {
                        return Ok(true);
                    }
                }
                false
            }
            // A local dependent move can only become possible once the
            // earlier step of this optional sequence has been performed.
            Node::Do(Verb::Move {
                what: SetExpr::LiveResult { .. },
                ..
            }) => false,
            Node::Do(Verb::CopySpell { what, copier, .. }) => {
                self.control_players(task, copier)?
                    .into_iter()
                    .any(|player| self.is_live(player))
                    && self.copy_operand_present(self.kernel_root()?, *what)?
            }
            Node::Do(verb) if verb.is_evaluated() => self.evaluated_performable(task, verb)?,
            // CR 608.2d: a value from a nonempty domain can always be chosen.
            Node::Choose {
                domain: ChoiceDomain::Value { .. },
                ..
            } => true,
            Node::Choose {
                domain: ChoiceDomain::Instructions { options },
                ..
            } => !self.possible_options(task, options)?.is_empty(),
            // The checker admits optional bodies of the verbs above only
            // (`kir::optional_feasible`).
            _ => return Err("optional body outside kir::optional_feasible".into()),
        })
    }

    /// CR 608.2d: a player chooses among the options it is possible to
    /// perform; each option is an evaluated verb (`kir::check`), judged by
    /// the same feasibility as an optional instruction.
    fn possible_options(&self, task: &Task, options: &[Node]) -> Result<Vec<u8>, String> {
        let mut possible = Vec::new();
        for (index, option) in options.iter().enumerate() {
            let Node::Do(verb) = option else {
                return Err("instruction option is not an evaluated verb".into());
            };
            if self.evaluated_performable(task, verb)? {
                possible.push(u8::try_from(index).map_err(|_| "too many options")?);
            }
        }
        Ok(possible)
    }

    /// The pending instruction choice's option, named by its verb; options
    /// sharing a verb also name the operands that tell them apart ("Move:
    /// owner library top").
    pub(in crate::engine) fn instruction_option_label(&self, index: u8) -> Option<String> {
        let Frame::Kernel { task } = &self.state.rules.frame else {
            return None;
        };
        let (
            Node::Choose {
                domain: ChoiceDomain::Instructions { options },
                ..
            },
            _,
        ) = self.node_at(task).ok()?
        else {
            return None;
        };
        let values = options
            .iter()
            .map(|option| serde_json::to_value(option.verb()?).ok())
            .collect::<Option<Vec<_>>>()?;
        let value = values.get(usize::from(index))?;
        let verb = value.get("verb")?;
        let mut name = verb.as_str()?.replace('_', " ");
        if let Some(first) = name.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        let shared = values
            .iter()
            .filter(|other| other.get("verb") == Some(verb))
            .count()
            > 1;
        if shared {
            let operands: Vec<String> = value
                .as_object()?
                .iter()
                .filter(|(field, operand)| {
                    *field != "verb"
                        && values
                            .iter()
                            .any(|other| other.get(*field) != Some(*operand))
                })
                .map(|(_, operand)| operand_words(operand))
                .collect();
            if !operands.is_empty() {
                name = format!("{name}: {}", operands.join(", "));
            }
        }
        Some(name)
    }

    pub(in crate::engine) fn kernel_mana_requirement(
        &self,
        resume: FrameLink,
    ) -> Result<(PlayerId, u32, std::borrow::Cow<'_, ManaRequirement>), String> {
        use std::borrow::Cow;
        let Frame::Kernel { task } = self.saved_frame(resume)? else {
            return Err("missing kernel payment parent".into());
        };
        let (node, block) = self.node_at(task)?;
        match node {
            Node::Reflexive {
                when: mtg_contracts::kir::ReflexiveWhen::PaidMana { payment },
                ..
            } => Ok((
                self.entry(self.kernel_root()?.stack_id)?.controller,
                block,
                Cow::Owned(payment.clone().into()),
            )),
            Node::UnlessPays {
                payer,
                payment: ResolutionCost::Mana { cost },
                ..
            }
            | Node::IfPays {
                payer,
                payment: ResolutionCost::Mana { cost },
                ..
            } => {
                let players = self.control_players(task, payer)?;
                let [player] = players.as_slice() else {
                    return Err("invalid kernel payer".into());
                };
                Ok((*player, block, Cow::Borrowed(cost)))
            }
            _ => Err("invalid kernel mana payment parent".into()),
        }
    }

    pub(in crate::engine) fn bind_resolution_mana(
        &self,
        task: &Task,
        requirement: &ManaRequirement,
    ) -> Result<ManaCost, String> {
        Ok(ManaCost {
            generic: self.control_amount(task, &requirement.generic)?,
            colored: requirement.colored.clone(),
        })
    }

    /// CR 118.3, 118.12: `able` is whether the payer could pay: false when
    /// the payment was abandoned or could not be completed.
    pub(in crate::engine) fn finish_kernel_payment(
        &mut self,
        resume: FrameLink,
        payment: Option<&CommittedBatch>,
        able: bool,
    ) -> Result<(), String> {
        let Frame::Kernel { task } = self.saved_frame(resume)?.clone() else {
            return Err("invalid kernel payment parent".into());
        };
        let node = self.node_at(&task)?.0.clone();
        if let Node::Reflexive {
            when: mtg_contracts::kir::ReflexiveWhen::PaidMana { payment: cost },
            ..
        } = node
        {
            if let Some(batch) = payment {
                self.collect_reflexive_payment(&cost, batch)?;
            }
            return self.return_kernel(task.resume);
        }
        self.decide(*task, &node, able, payment.is_some())
    }

    /// CR 118.3, 118.12, 608.2d: settle one decision step, one player's
    /// optional action or a resolution payment, and continue. The one place
    /// a decision is recorded for a later sibling's "if you do/don't"
    /// (`Cond::Decision`). `able` is whether the player could start the
    /// action or payment (CR 118.3): a player who couldn't recorded "can't",
    /// whatever they answered. `accepted` is whether they chose to; a
    /// replacement of what they then did doesn't change it (CR 118.11-12).
    /// An optional action and `IfPays` perform their node when accepted,
    /// `UnlessPays` when not (CR 118.12a).
    fn decide(
        &mut self,
        task: Task,
        node: &Node,
        able: bool,
        accepted: bool,
    ) -> Result<(), String> {
        let decision = match (able, accepted) {
            (false, _) => StepDecision::Unable,
            (true, true) => StepDecision::Accepted,
            (true, false) => StepDecision::Declined,
        };
        let perform = match node {
            Node::Optional { .. } | Node::IfPays { .. } => decision == StepDecision::Accepted,
            Node::UnlessPays { .. } => decision != StepDecision::Accepted,
            _ => return Err("invalid kernel decision node".into()),
        };
        self.record_decision(&task, decision)?;
        if perform {
            self.install_kernel(task.child(0));
            Ok(())
        } else {
            self.return_kernel(task.resume)
        }
    }

    fn choose_next(
        &mut self,
        mut task: Task,
        var: u32,
        chooser: PlayerId,
        remaining: Vec<ObjectId>,
        mut selected: Vec<ObjectId>,
        minimum: usize,
        maximum: usize,
    ) -> Result<(), String> {
        if remaining.is_empty()
            || selected.len() == maximum
            || remaining.len() + selected.len() == minimum
        {
            if remaining.len() + selected.len() == minimum {
                selected.extend(remaining.into_iter().rev());
            }
            let mut child = task.child(0);
            let binding = match self.node_at(&task)?.0 {
                Node::Choose {
                    domain:
                        ChoiceDomain::Objects {
                            set: SetExpr::Revealed { .. },
                            ..
                        },
                    ..
                } => Binding::Revealed(selected),
                _ => Binding::Objects(selected),
            };
            child.bindings.insert(var, binding);
            self.install_kernel(child);
        } else {
            task.stage = Stage::Ask(AskKind::Pick {
                chooser,
                remaining,
                selected,
                minimum,
                maximum,
            });
            self.install_kernel(task);
        }
        Ok(())
    }
}

/// The scalar leaves of a verb operand, as words.
fn operand_words(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.replace('_', " "),
        serde_json::Value::Array(items) => items
            .iter()
            .map(operand_words)
            .collect::<Vec<_>>()
            .join(" "),
        serde_json::Value::Object(fields) => fields
            .values()
            .map(operand_words)
            .collect::<Vec<_>>()
            .join(" "),
        other => other.to_string(),
    }
}
