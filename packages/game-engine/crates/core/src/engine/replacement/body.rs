//! CR 614.6, 615.5: what a replacement or prevention effect does besides
//! changing its event. Its instructions run right after the event, before
//! anything else: they are not on the stack, no player gets priority and no
//! state-based action is checked until they are done. The work they interrupt
//! waits in [`BodyLevel`]s, so its own saved frames keep their links.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::engine::*;
use mtg_contracts::kir::{EventAmountRole, EventObjectRole, Node};

/// The frames of one run of work, with the input accepted for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub frame: Frame,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<Frame>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingInput>,
}

/// A running body and the work it interrupted. A departure sets bodies aside
/// ([`set_aside`]); `work` is then the body's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyLevel {
    pub body: StackId,
    /// The bodies that run after it, before the work resumes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<StackId>,
    pub work: Work,
}

impl RulesTables {
    /// Every run of work, the current one first and the one all bodies
    /// interrupted last.
    pub fn levels(&self) -> impl Iterator<Item = (&Frame, &[Frame])> {
        let interrupted = self.interrupted.iter().rev().map(|level| &level.work);
        std::iter::once((&self.frame, self.frames.as_slice()))
            .chain(interrupted.map(|work| (&work.frame, work.frames.as_slice())))
    }

    /// The work at `level` of [`Self::levels`].
    pub(in crate::engine) fn level_mut(
        &mut self,
        level: usize,
    ) -> Option<(&mut Frame, &mut [Frame])> {
        if level == 0 {
            return Some((&mut self.frame, &mut self.frames));
        }
        let work = &mut self.interrupted.iter_mut().rev().nth(level - 1)?.work;
        Some((&mut work.frame, &mut work.frames))
    }

    /// The work no body started: the stack belongs to it.
    pub fn base_level(&self) -> (&Frame, &[Frame]) {
        self.interrupted
            .first()
            .map_or((&self.frame, &self.frames), |level| {
                (&level.work.frame, &level.work.frames)
            })
    }

    /// Every frame of every level.
    pub fn all_frames(&self) -> impl Iterator<Item = &Frame> {
        self.levels()
            .flat_map(|(frame, frames)| std::iter::once(frame).chain(frames))
    }

    /// Whether some work still resumes or will start the invocation `id`.
    pub fn resumes(&self, id: StackId) -> bool {
        self.levels().any(|(frame, frames)| frame.holds(frames, id))
            || self.replacement_bodies.contains(&id)
            || self
                .interrupted
                .iter()
                .any(|level| level.waiting.contains(&id))
    }

    pub(in crate::engine) fn for_each_held_mut(
        &mut self,
        visit: &mut dyn FnMut(frame::HeldMut<'_>),
    ) {
        self.frame.for_each_held_mut(&mut self.frames, visit);
        if !self.interrupted.is_empty() {
            for BodyLevel { work, .. } in &mut self.interrupted {
                work.frame.for_each_held_mut(&mut work.frames, visit);
            }
        }
    }
}

/// One effect's body for one event, read before the event uses the effect up.
pub(in crate::engine) struct PreparedBody {
    /// CR 616.1: when more than one effect applied, the order they did.
    order: (u64, u8, EffectKey),
    entry: StackInstance,
}

/// A body of `source` read against `binding`, as an entry without its
/// identity.
fn prepare(
    txn: &RulesTxn,
    controller: PlayerId,
    source: ObjectId,
    last_known: Option<&ObjectBefore>,
    key: Option<copiable_identity::ValuesKey>,
    line: (Node, u32),
    binding: triggers::EventBinding,
) -> StackInstance {
    let current = txn.current_source_facts(source).ok();
    let facts = current.or_else(|| last_known.cloned());
    let (node, source_block) = line;
    let program = SpellProgram {
        optional_additional_costs: vec![],
        additional_costs: vec![],
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Any,
        variable_target_count: None,
        division: None,
        targets: vec![],
        instructions: vec![Instruction::Kernel { node, source_block }],
    };
    let kind = StackKind::Replacement {
        program: Box::new(program),
        binding,
    };
    StackInstance {
        source_transforms: facts.as_ref().map_or(0, |facts| facts.transforms),
        source_facts: facts,
        source_key: key,
        ..StackInstance::ability(StackId(0), controller, Some(source), kind)
    }
}

/// CR 615.5, 615.13: the bodies of the prevention effects applied to one
/// damage event, each once with all the damage it prevented there.
pub(in crate::engine) fn damage_bodies(
    txn: &RulesTxn,
    group: &effects::DamageGroup,
) -> Result<Vec<StackInstance>, String> {
    use mtg_contracts::kir::{EventChange, ReplacedEvent, Replacement};
    let mut totals: BTreeMap<EffectKey, Quantity> = BTreeMap::new();
    for a in group
        .applications
        .iter()
        .filter(|a| a.prevented > Quantity::zero())
    {
        totals.entry(a.effect).or_default().add(&a.prevented);
    }
    let mut bodies = Vec::new();
    for (key, prevented) in totals {
        let bind = |recipient: Option<ObjectId>| {
            let facts = recipient.and_then(|object| txn.current_source_facts(object).ok());
            triggers::EventBinding::replaced(
                facts.map(|facts| (EventObjectRole::Damaged, facts)),
                (EventAmountRole::Occurrence, prevented.clone()),
            )
        };
        let body = match key {
            EffectKey::Resolved { id } => {
                let effect = txn
                    .state
                    .rules
                    .effects
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or("missing applied prevention effect")?;
                let ResolvedEffectKind::Replacement {
                    replacement, bound, ..
                } = &effect.kind
                else {
                    continue;
                };
                let (ReplacedEvent::Damage(event), Some(then)) =
                    (&replacement.event, &replacement.then)
                else {
                    continue;
                };
                let recipient = match damage_rules::bound_recipient(event, bound) {
                    Some(TargetEntity::Object { object }) => Some(object),
                    _ => None,
                };
                let origin = &effect.origin;
                PreparedBody {
                    order: (effect.timestamp, 0, key),
                    entry: prepare(
                        txn,
                        origin.controller,
                        origin.source,
                        origin.source_facts.as_deref(),
                        Some(origin.face_key()),
                        (Node::clone(then), origin.source_block),
                        bind(recipient),
                    ),
                }
            }
            EffectKey::StaticAbility { source, ability } => {
                let Some((
                    holder,
                    Replacement {
                        change: EventChange::Prevent { .. },
                        then: Some(then),
                        ..
                    },
                )) = txn.live_damage_rule(source, ability)?
                else {
                    continue;
                };
                let labels = txn.copiable_definition(source)?.source_labels.as_ref();
                let block = labels.and_then(|labels| labels.statics.get(ability as usize));
                PreparedBody {
                    order: (
                        holder.keyword_timestamp.unwrap_or(0),
                        holder.keyword_rank,
                        key,
                    ),
                    entry: prepare(
                        txn,
                        holder.controller,
                        source,
                        None,
                        txn.values_key(source).ok(),
                        (Node::clone(then), block.copied().unwrap_or(0)),
                        bind(Some(source)),
                    ),
                }
            }
            _ => continue,
        };
        bodies.push(body);
    }
    bodies.sort_by_key(|body| body.order);
    Ok(bodies.into_iter().map(|body| body.entry).collect())
}

/// Queues bodies whose event has just happened. They start as this rule step
/// ends.
pub(in crate::engine) fn queue(
    txn: &mut RulesTxn,
    bodies: Vec<StackInstance>,
) -> Result<(), String> {
    for body in bodies {
        let id = StackId(txn.state.rules.next_stack_id);
        let rules = txn.rules_mut();
        rules.next_stack_id = (id.0.checked_add(1)).ok_or("stack identity resource limit")?;
        rules.detached.insert(id, StackInstance { id, ..body });
        rules.replacement_bodies.push(id);
    }
    Ok(())
}

/// Whether the game is over, so that nothing more happens in it.
fn over(rules: &RulesTables) -> bool {
    matches!(
        rules.frame,
        Frame::Finished { .. } | Frame::Draw | Frame::Fault { .. }
    )
}

/// The next of `waiting` to run. CR 800.4a: a player who has left controls
/// nothing, so theirs are dropped.
fn next_body(txn: &RulesTxn, waiting: &mut Vec<StackId>) -> Result<Option<StackId>, String> {
    while !waiting.is_empty() {
        let id = waiting.remove(0);
        if txn.is_live(txn.entry(id)?.controller) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn resolve(body: StackId) -> Frame {
    Frame::Resolve {
        frame: Resolving {
            procedure: None,
            entrant_draw: None,
            fight: None,
            target_facts: vec![],
            condition_check: None,
            stack_id: body,
            cursor: 0,
            legal_targets: vec![],
            outcomes: vec![],
        },
    }
}

/// Puts `work` in place of the current work and returns the latter.
fn swap_work(rules: &mut RulesTables, work: Work) -> Work {
    Work {
        frame: std::mem::replace(&mut rules.frame, work.frame),
        frames: std::mem::replace(&mut rules.frames, work.frames),
        pending: std::mem::replace(&mut rules.pending, work.pending),
    }
}

fn install(rules: &mut RulesTables, level: BodyLevel) {
    let work = swap_work(rules, level.work);
    rules.interrupted.push(BodyLevel { work, ..level });
}

/// Ends a rule step: the bodies its events queued interrupt the work it left.
/// Once the game is over, none runs and none resumes.
pub(in crate::engine) fn start_queued(txn: &mut RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    if rules.replacement_bodies.is_empty() && (rules.interrupted.is_empty() || !over(rules)) {
        return Ok(());
    }
    let mut waiting = std::mem::take(&mut txn.rules_mut().replacement_bodies);
    if over(&txn.state.rules) {
        txn.rules_mut().interrupted.clear();
        return Ok(());
    }
    if let Some(body) = next_body(txn, &mut waiting)? {
        let work = Work {
            frame: resolve(body),
            frames: vec![],
            pending: None,
        };
        install(
            txn.rules_mut(),
            BodyLevel {
                body,
                waiting,
                work,
            },
        );
    }
    Ok(())
}

/// A body has performed its last instruction: the next one starts, or the
/// interrupted work resumes where it stopped.
pub(in crate::engine) fn finish(txn: &mut RulesTxn, body: StackId) -> Result<(), String> {
    let mut level = (txn.rules_mut().interrupted.pop()).ok_or("a body interrupted no work")?;
    if level.body != body {
        return Err("another body is running".into());
    }
    if let Some(next) = next_body(txn, &mut level.waiting)? {
        level.body = next;
        let rules = txn.rules_mut();
        rules.frame = resolve(next);
        rules.interrupted.push(level);
    } else {
        swap_work(txn.rules_mut(), level.work);
    }
    Ok(())
}

/// Reinstalls the work every body interrupted and returns the bodies with
/// their own work, the first to start first, so that a departure sees that
/// work as it would without them. CR 800.4a: a body whose controller left
/// ends there; what waited for it still runs.
pub(in crate::engine) fn set_aside(txn: &mut RulesTxn) -> Result<Vec<BodyLevel>, String> {
    if txn.state.rules.interrupted.is_empty() {
        return Ok(vec![]);
    }
    let mut running = Vec::new();
    while let Some(level) = txn.rules_mut().interrupted.pop() {
        let work = swap_work(txn.rules_mut(), level.work);
        running.push(BodyLevel { work, ..level });
    }
    let mut kept = Vec::<BodyLevel>::new();
    let mut orphans = Vec::new();
    for mut level in running {
        if txn.is_live(txn.entry(level.body)?.controller) {
            kept.push(level);
        } else {
            let above = kept.last_mut().map(|above| &mut above.waiting);
            above.unwrap_or(&mut orphans).append(&mut level.waiting);
        }
    }
    if !orphans.is_empty() {
        txn.rules_mut().replacement_bodies.append(&mut orphans);
    }
    kept.reverse();
    Ok(kept)
}

/// Puts a body set aside back on the work now installed. Returns whether it
/// runs: nothing does once the game is over.
pub(in crate::engine) fn put_back(txn: &mut RulesTxn, level: BodyLevel) -> bool {
    let runs = !over(&txn.state.rules);
    if runs {
        install(txn.rules_mut(), level);
    }
    runs
}

/// Copies of the game that each install one interrupted work in place of the
/// current one, for the checks that read one run of work. The first has the
/// work no body started, which owns the stack. Each still lists every level.
pub(in crate::engine) fn views(txn: &RulesTxn) -> Vec<RulesTxn> {
    let levels = 0..txn.state.rules.interrupted.len();
    let view = |level: usize| {
        let mut view = txn.fork();
        let rules = view.rules_mut();
        let work = &mut rules.cold.interrupted[level].work;
        std::mem::swap(&mut rules.frame, &mut work.frame);
        std::mem::swap(&mut rules.frames, &mut work.frames);
        std::mem::swap(&mut rules.pending, &mut work.pending);
        view
    };
    levels.map(view).collect()
}

/// Restore: every body named is a live-controlled detached entry of its kind
/// and has one place.
pub(in crate::engine) fn validate(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let mut named = BTreeSet::new();
    let started = rules.interrupted.iter();
    let ids = started.flat_map(|level| std::iter::once(&level.body).chain(&level.waiting));
    for id in ids.chain(&rules.replacement_bodies) {
        let entry = rules.detached.get(id).ok_or("missing replacement body")?;
        let StackKind::Replacement { binding, .. } = &entry.kind else {
            return Err("snapshot replacement body invariant".into());
        };
        if !named.insert(*id) {
            return Err("snapshot replacement body invariant".into());
        }
        for facts in binding.all_facts().chain(&entry.source_facts) {
            txn.validate_fact_identity(facts)?;
        }
    }
    let bodies = (rules.detached.values())
        .filter(|entry| matches!(entry.kind, StackKind::Replacement { .. }))
        .count();
    let on_stack = |entry: &StackInstance| matches!(entry.kind, StackKind::Replacement { .. });
    if bodies != named.len() || rules.stack.iter().any(on_stack) {
        return Err("snapshot replacement body invariant".into());
    }
    Ok(())
}
