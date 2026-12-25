//! CR 608.2c, 608.2h: what the named steps of one resolving spell or ability
//! did ([`Node::Keep`]). The resolving frame owns the entries; this module
//! alone writes, finds and proves them.
use super::*;
use std::borrow::Cow;

/// What one performance of a named step did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct KeptStep {
    id: u32,
    /// The program instruction and the address in it of the named step.
    cursor: u32,
    path: Vec<u32>,
    /// The pass of each enclosing loop.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    iterations: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) result: Option<StepResult>,
    /// CR 118.12: does, doesn't or can't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decision: Option<StepDecision>,
    /// CR 701.23a: who searched their library in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    searched: Vec<PlayerId>,
}

/// The entries of one resolution, in performed order.
pub(in crate::engine) type KeptSteps = Shared<Vec<KeptStep>>;

/// Whether a resolution has performed no named step yet.
pub(in crate::engine) fn nothing_kept(kept: &KeptSteps) -> bool {
    kept.is_empty()
}

/// One thing a step did, for the entry of each name it stands under.
#[derive(Clone)]
enum Did {
    Result(StepResult),
    Decision(StepDecision),
    /// CR 701.23a: this player searched their library, in every step around it.
    Searched(PlayerId),
}

impl Did {
    /// Whether the step at `below` of `named` does this for its entry.
    fn is_at(&self, named: &Node, below: &[u32]) -> bool {
        match self {
            Self::Result(_) => result_below(named).as_deref() == Some(below),
            Self::Decision(_) => {
                kir::decided_step(named).is_some_and(|(_, address)| address == below)
            }
            Self::Searched(_) => true,
        }
    }
}

/// The address below `named` of the step whose result its entry holds.
fn result_below(named: &Node) -> Option<Vec<u32>> {
    if let Some(below) = named.done_by() {
        return Some(below);
    }
    if matches!(named, Node::Pay(_)) || named.projects_number() || named.projects_players() {
        return Some(vec![]);
    }
    Some(kir::step_producer_verb(named)?.below)
}

impl StepResult {
    /// CR 608.2c: adds what another pass of the same step did.
    fn gather(&mut self, pass: &Self) {
        self.events.extend_from_slice(&pass.events);
        for member in &pass.objects {
            if !self.objects.contains(member) {
                self.objects.push(member.clone());
            }
        }
        for player in &pass.players {
            if !self.players.contains(player) {
                self.players.push(*player);
            }
        }
        if let Some(amount) = &pass.amount {
            self.amount.get_or_insert_with(Quantity::zero).add(amount);
        }
    }
}

impl Resolving {
    /// The newest entry `id` a reader in these loop passes sees: a later
    /// pass never reads an earlier pass's.
    pub(super) fn kept_step(&self, iterations: &[u32], id: u32) -> Option<&KeptStep> {
        (self.kept.iter().rev())
            .find(|entry| entry.id == id && iterations.starts_with(&entry.iterations))
    }

    /// CR 608.2c: what the step `id` did, for a reader in these passes. Read
    /// from outside a loop around the step, the entry gathers every pass.
    /// `None` when it was not performed there.
    pub(super) fn kept_result(&self, iterations: &[u32], id: u32) -> Option<Cow<'_, StepResult>> {
        if let Some(entry) = self.kept_step(iterations, id) {
            return entry.result.as_ref().map(Cow::Borrowed);
        }
        let mut passes = (self.passes(iterations, id)).filter_map(|entry| entry.result.as_ref());
        let first = passes.next()?;
        let mut rest = passes.peekable();
        if rest.peek().is_none() {
            return Some(Cow::Borrowed(first));
        }
        let mut all = first.clone();
        for pass in rest {
            all.gather(pass);
        }
        Some(Cow::Owned(all))
    }

    /// CR 608.2c, 701.23a: who searched their library in the step `id`, for a
    /// reader in these passes, in the order they first did.
    fn searchers(&self, iterations: &[u32], id: u32) -> Vec<PlayerId> {
        let around = self.kept_step(iterations, id).into_iter();
        let mut players = vec![];
        for player in (around.chain(self.passes(iterations, id))).flat_map(|entry| &entry.searched)
        {
            if !players.contains(player) {
                players.push(*player);
            }
        }
        players
    }

    /// The entries of `id` in the passes inside `iterations`.
    fn passes(&self, iterations: &[u32], id: u32) -> impl Iterator<Item = &KeptStep> {
        (self.kept.iter())
            .filter(move |entry| entry.id == id && entry.iterations.starts_with(iterations))
    }

    /// This invocation as a suspended step's own transaction holds it. The
    /// entries stay with the resolution.
    pub(in crate::engine) fn suspended(&self) -> Self {
        Self {
            kept: KeptSteps::default(),
            ..self.clone()
        }
    }

    /// The batch of the last event an entry holds.
    pub(super) fn last_kept_batch(&self) -> Option<u64> {
        (self.kept.iter())
            .filter_map(|entry| entry.result.as_ref()?.events.last())
            .map(|event| event.batch)
            .max()
    }

    /// CR 608.2h: the permanents an entry can still be asked about.
    pub(in crate::engine) fn keeps(&self, object: ObjectId) -> bool {
        (self.kept.iter())
            .filter_map(|entry| entry.result.as_ref())
            .flat_map(|result| &result.objects)
            .any(|member| {
                member.prior == object || member.arrivals().any(|part| part.successor == object)
            })
    }
}

/// A named step in its program: its instruction, its address in it, and the
/// step as written.
pub(in crate::engine) struct NamedStep<'p> {
    pub(in crate::engine) cursor: u32,
    pub(in crate::engine) path: Vec<u32>,
    pub(in crate::engine) node: &'p Node,
}

impl<'p> NamedStep<'p> {
    /// The step `id` of `program` that a reader in the instruction `reader`
    /// names.
    pub(in crate::engine) fn find(program: &'p SpellProgram, reader: u32, id: u32) -> Option<Self> {
        let instructions = program.instructions.iter().take(reader as usize + 1);
        instructions.enumerate().find_map(|(cursor, instruction)| {
            let Instruction::Kernel { node, .. } = instruction;
            let (path, node) = node.find_kept(id)?;
            Some(Self {
                cursor: cursor as u32,
                path,
                node,
            })
        })
    }

    /// The verb that supplies the entry's result, and the address it acts at.
    pub(in crate::engine) fn producer(mut self) -> Option<(&'p Verb, Self)> {
        let producer = kir::step_producer_verb(self.node)?;
        self.path.extend(producer.below);
        Some((producer.verb, self))
    }

    /// What the step leaves for a later reader of `program`.
    pub(in crate::engine) fn supply(&self, program: &'p SpellProgram) -> Option<kir::Supply> {
        let kept = |id| {
            Self::find(program, self.cursor, id)
                .and_then(|earlier| earlier.supply(program))
                .is_some_and(|supply| supply.one)
        };
        kir::supplies(
            self.node,
            kir::Singles {
                kept: &kept,
                ..kir::Singles::NONE
            },
        )
    }
}

impl RulesTxn {
    /// The number a finished step made, if it made one.
    pub(in crate::engine) fn kept_amount(
        &self,
        task: &Task,
        id: u32,
    ) -> Result<Option<Quantity>, String> {
        let kept = self.kept_result(task, id)?;
        Ok(kept.and_then(|result| result.amount.clone()))
    }

    /// CR 608.2c: what the named step `id` did in the reader's loop pass,
    /// `None` when it was not performed.
    #[inline]
    pub(in crate::engine::kir::control) fn kept_result(
        &self,
        task: &Task,
        id: u32,
    ) -> Result<Option<Cow<'_, StepResult>>, String> {
        kept_result(self, task, id)
    }

    /// CR 608.2c: the players the named step `id` reports: who searched their
    /// library in it, else whom it acted on.
    pub(super) fn kept_players(&self, task: &Task, id: u32) -> Result<Vec<PlayerId>, String> {
        let searched = self.kernel_root()?.searchers(&task.iterations, id);
        if !searched.is_empty() {
            return Ok(searched);
        }
        let kept = self.kept_result(task, id)?;
        Ok(kept
            .map(|result| result.players.clone())
            .unwrap_or_default())
    }

    /// CR 118.12: what was decided at the named step `id`, `None` when
    /// nothing was offered.
    #[inline]
    pub(in crate::engine) fn kept_decision(
        &self,
        task: &Task,
        id: u32,
    ) -> Result<Option<StepDecision>, String> {
        kept_decision(self, task, id)
    }

    /// CR 111.1, 120.8: the actual objects of the named step `id`.
    #[inline]
    pub(in crate::engine) fn kept_objects(
        &self,
        task: &Task,
        id: u32,
    ) -> Result<Vec<ObjectId>, String> {
        kept_objects(self, task, id)
    }

    /// CR 400.7j: those objects and the ones they became.
    #[inline]
    pub(in crate::engine::kir::control) fn kept_incarnations(
        &self,
        task: &Task,
        id: u32,
    ) -> Result<Vec<ObjectId>, String> {
        kept_incarnations(self, task, id)
    }

    /// CR 400.7j, 603.7c: the one permanent, still there, that the named step
    /// `id` of `frame` left or that its trigger took.
    #[inline]
    pub(in crate::engine) fn earlier_permanent(
        &self,
        frame: &Resolving,
        id: u32,
    ) -> Result<Option<ObjectId>, String> {
        earlier_permanent(self, frame, id)
    }

    /// The verb the named step `id` performed.
    #[inline]
    pub(super) fn kept_verb(&self, task: &Task, id: u32) -> Result<Option<&Verb>, String> {
        kept_verb(self, task, id)
    }

    /// CR 118.12: record what was decided at `task`.
    #[inline]
    pub(in crate::engine::kir::control) fn record_decision(
        &mut self,
        task: &Task,
        decision: StepDecision,
    ) -> Result<(), String> {
        record(self, task, Did::Decision(decision))
    }

    /// CR 701.23a: record that `player` searches their library at `task`.
    /// Whether that is new: a step a loop repeats before the one shuffle is
    /// one search (CR 701.23h).
    #[inline]
    pub(in crate::engine::kir::control) fn record_search(
        &mut self,
        task: &Task,
        player: PlayerId,
    ) -> Result<bool, String> {
        let did = Did::Searched(player);
        let names = names_at(self, task, &did)?;
        let kept = &self.kernel_root()?.kept;
        let new = !(kept.iter()).any(|entry| {
            names.iter().any(|(id, _)| *id == entry.id) && entry.searched.contains(&player)
        });
        record(self, task, did)?;
        Ok(new)
    }

    /// Record what the step at `task` did.
    #[inline]
    pub(super) fn record_result(&mut self, task: &Task, result: StepResult) -> Result<(), String> {
        record(self, task, Did::Result(result))
    }

    /// Add to what the named step at `task` did so far.
    #[inline]
    pub(super) fn add_result(&mut self, task: &Task, more: &StepResult) -> Result<(), String> {
        add_result(self, task, more)
    }

    /// Prove every entry of `frame`, the resolution this level performs.
    #[inline]
    pub(in crate::engine) fn validate_kept(&self, frame: &Resolving) -> Result<(), String> {
        validate_kept(self, frame)
    }
}

fn kept_result<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
    id: u32,
) -> Result<Option<Cow<'txn, StepResult>>, String> {
    let frame = txn.kernel_root()?;
    if let Some(result) = frame.kept_result(&task.iterations, id) {
        return Ok(Some(result));
    }
    // CR 603.7c: a delayed trigger's text reads what the trigger took.
    Ok(txn
        .taken_entry(frame, id)?
        .map(|taken| Cow::Borrowed(taken.result())))
}

fn kept_decision(txn: &RulesTxn, task: &Task, id: u32) -> Result<Option<StepDecision>, String> {
    let entry = txn.kernel_root()?.kept_step(&task.iterations, id);
    Ok(entry.and_then(|entry| entry.decision))
}

fn earlier_permanent(
    txn: &RulesTxn,
    frame: &Resolving,
    id: u32,
) -> Result<Option<ObjectId>, String> {
    let members: Vec<_> = match txn.taken_entry(frame, id)? {
        Some(taken) => taken.live(txn).collect(),
        None => {
            let result = frame.kept_result(&[], id);
            (result.iter().flat_map(|result| &result.objects))
                .flat_map(|member| {
                    let still = member.destination.is_none().then_some(member.prior);
                    let moved = member.arrivals().map(|part| part.successor);
                    still.into_iter().chain(moved)
                })
                .collect()
        }
    };
    let mut there = members.into_iter().filter(|&id| {
        txn.current(id)
            .is_ok_and(|object| object.present_on_battlefield())
    });
    let found = there.next();
    match there.next() {
        None => Ok(found),
        Some(_) => Err("expected one earlier permanent".into()),
    }
}

fn kept_objects(txn: &RulesTxn, task: &Task, id: u32) -> Result<Vec<ObjectId>, String> {
    let result = kept_result(txn, task, id)?;
    let objects = result.iter().flat_map(|result| &result.objects);
    Ok(objects.map(|hit| hit.prior).collect())
}

fn kept_incarnations(txn: &RulesTxn, task: &Task, id: u32) -> Result<Vec<ObjectId>, String> {
    let result = kept_result(txn, task, id)?;
    let objects = result.iter().flat_map(|result| &result.objects);
    Ok(objects
        .flat_map(|hit| {
            let became = hit.components.iter().map(|part| part.successor);
            [Some(hit.prior), hit.successor]
                .into_iter()
                .flatten()
                .chain(became)
        })
        .collect())
}

fn kept_verb<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
    id: u32,
) -> Result<Option<&'txn Verb>, String> {
    let frame = txn.kernel_root()?;
    let entry = (frame.kept_step(&task.iterations, id))
        .or_else(|| frame.passes(&task.iterations, id).next());
    let Some(entry) = entry else {
        return Ok(None);
    };
    let named = named_step(txn, frame, entry)?;
    Ok(kir::step_producer_verb(named).map(|producer| producer.verb))
}

/// The instruction an entry's step belongs to.
fn instruction<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
    cursor: u32,
) -> Result<&'txn Node, String> {
    let program = txn.program_for(txn.entry(frame.stack_id)?)?;
    let Instruction::Kernel { node, .. } = program
        .instructions
        .get(cursor as usize)
        .ok_or("missing named instruction")?;
    Ok(node)
}

fn named_step<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
    entry: &KeptStep,
) -> Result<&'txn Node, String> {
    let node = instruction(txn, frame, entry.cursor)?;
    if node.kept_at(&entry.path) != Some(entry.id) {
        return Err("entry does not name its step".into());
    }
    Ok(node.at(&entry.path).ok_or("missing named step")?)
}

fn add_result(txn: &mut RulesTxn, task: &Task, more: &StepResult) -> Result<(), String> {
    let Some(Frame::Resolve { frame }) = txn.rules_mut().frames.first_mut() else {
        return Err("missing kernel invocation".into());
    };
    let cursor = frame.cursor;
    let entries = frame.kept.iter_mut().filter(|entry| {
        (entry.cursor, &entry.path, &entry.iterations) == (cursor, &task.path, &task.iterations)
    });
    for result in entries.filter_map(|entry| entry.result.as_mut()) {
        result.gather(more);
    }
    Ok(())
}

/// The names of the steps around `task` that what it `did` belongs to, with
/// their addresses.
fn names_at(txn: &RulesTxn, task: &Task, did: &Did) -> Result<Vec<(u32, Vec<u32>)>, String> {
    let frame = txn.kernel_root()?;
    let node = instruction(txn, frame, frame.cursor)?;
    let mut names = vec![];
    for depth in 0..=task.path.len() {
        let (at, below) = task.path.split_at(depth);
        if let Some(id) = node.kept_at(at)
            && let Some(named) = node.at(at)
            && did.is_at(named, below)
        {
            names.push((id, at.to_vec()));
        }
    }
    Ok(names)
}

/// Saves what the step at `task` did under each name it stands for; an
/// unnamed step saves nothing.
fn record(txn: &mut RulesTxn, task: &Task, did: Did) -> Result<(), String> {
    let names = names_at(txn, task, &did)?;
    if names.is_empty() {
        return Ok(());
    }
    let cursor = txn.kernel_root()?.cursor;
    let Some(Frame::Resolve { frame }) = txn.rules_mut().frames.first_mut() else {
        return Err("missing kernel invocation".into());
    };
    let kept = &mut *frame.kept;
    for (id, path) in names {
        let at = kept.iter().rposition(|entry| {
            (entry.cursor, &entry.path, &entry.iterations) == (cursor, &path, &task.iterations)
        });
        let at = at.unwrap_or_else(|| {
            kept.push(KeptStep {
                id,
                cursor,
                path,
                iterations: task.iterations.clone(),
                result: None,
                decision: None,
                searched: vec![],
            });
            kept.len() - 1
        });
        let entry = &mut kept[at];
        let twice = match did.clone() {
            Did::Result(result) => entry.result.replace(result).is_some(),
            Did::Decision(decision) => entry.decision.replace(decision).is_some(),
            Did::Searched(player) => {
                if !entry.searched.contains(&player) {
                    entry.searched.push(player);
                }
                false
            }
        };
        if twice {
            return Err("step already performed".into());
        }
    }
    Ok(())
}

/// Every entry names a step before the current position, and holds what that
/// step's kind can do and what history says it did.
fn validate_kept(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let root = txn
        .kernel_root()
        .is_ok_and(|root| std::ptr::eq(root, frame));
    let work = txn.current_work().ok().filter(|_| root);
    if !frame.kept.is_sorted_by_key(|entry| entry.cursor)
        || frame.kept.last().is_some_and(|entry| {
            entry.cursor > frame.cursor || entry.cursor == frame.cursor && work.is_none()
        })
    {
        return Err("entry does not precede current work".into());
    }
    let next = txn.state.rules.next_batch_id;
    let begun = work.map_or(next, |(first, _)| first);
    let addresses = (frame.kept.iter())
        .map(|entry| (entry.cursor, &entry.path, &entry.iterations))
        .collect::<BTreeSet<_>>();
    if addresses.len() != frame.kept.len() {
        return Err("duplicate step entry address".into());
    }
    let mut events = BTreeSet::new();
    for entries in frame.kept.chunk_by(|a, b| a.cursor == b.cursor) {
        let cursor = entries[0].cursor;
        if cursor == frame.cursor {
            let active = work.and_then(|(_, active)| active);
            validate_entries(txn, frame, entries, &(begun..next), active, &mut events)?;
        } else {
            // Each address is read as its own instruction reads it.
            let then = txn.resolving_at(frame, cursor);
            validate_entries(&then, frame, entries, &(0..begun), None, &mut events)?;
        }
    }
    for (cursor, outcome) in frame.outcomes.iter().enumerate() {
        validate_performed(txn, frame, cursor as u32, outcome)?;
    }
    txn.validate_taken_from(frame)
}

/// CR 608.2c: a plain named move that happened has an entry with exactly
/// the objects it put where it says; one a replacement effect sent elsewhere
/// (CR 614.6, 903.9b) was not moved "this way".
fn validate_performed(
    txn: &RulesTxn,
    frame: &Resolving,
    cursor: u32,
    outcome: &InstructionOutcome,
) -> Result<(), String> {
    let node = instruction(txn, frame, cursor)?;
    let Some(id) = node.kept() else {
        return Ok(());
    };
    let Some(Verb::Move { to, .. }) = node.verb() else {
        return Ok(());
    };
    if outcome.moves().next().is_none() {
        return Ok(());
    }
    let mut moved = BTreeSet::new();
    for movement in outcome.moves() {
        if txn.move_zone(movement.previous, to)? == movement.destination {
            moved.insert((movement.previous, Some(movement.successor)));
        }
    }
    let entry = frame
        .kept_step(&[], id)
        .and_then(|entry| entry.result.as_ref());
    let kept = (entry.into_iter().flat_map(|result| &result.objects))
        .map(|object| (object.prior, object.successor))
        .collect::<BTreeSet<_>>();
    if kept != moved {
        return Err("entry differs from its instruction's movements".into());
    }
    Ok(())
}

fn validate_entries(
    txn: &RulesTxn,
    frame: &Resolving,
    entries: &[KeptStep],
    batches: &std::ops::Range<u64>,
    active: Option<&Task>,
    events: &mut BTreeSet<OccurrenceId>,
) -> Result<(), String> {
    let active = active.map(|active| txn.step_order(active)).transpose()?;
    for entry in entries {
        let named = named_step(txn, frame, entry)?;
        let address = |below: Vec<u32>| Task {
            resume: FrameLink(0),
            path: [entry.path.as_slice(), &below].concat(),
            iterations: entry.iterations.clone(),
            bindings: BTreeMap::new(),
            stage: Stage::Run,
        };
        let precedes = |task: &Task| {
            let order = txn.step_order(task)?;
            match &active {
                Some(active) if order >= *active => {
                    Err(String::from("entry does not precede current work"))
                }
                _ => Ok(()),
            }
        };
        if !entry.searched.is_empty() && !named.searches_library() {
            return Err("entry names no search".into());
        }
        if entry.result.is_none() && entry.decision.is_none() && entry.searched.is_empty() {
            return Err("empty step entry".into());
        }
        if entry.decision.is_some() {
            let (_, below) = kir::decided_step(named).ok_or("entry names no decision step")?;
            precedes(&address(below.to_vec()))?;
        }
        if let Some(result) = &entry.result {
            let task = address(result_below(named).ok_or("entry names no producing step")?);
            precedes(&task)?;
            super::invariants::validate_step_result(txn, &task, result, batches, events)?;
        }
    }
    Ok(())
}
