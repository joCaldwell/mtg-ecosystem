//! CR 614.6, 615.5: what a replacement or prevention effect does besides
//! changing its event, and CR 605.3b: what a mana ability does after adding
//! its mana. The instructions run right after the event, before
//! anything else: they are not on the stack, no player gets priority and no
//! state-based action is checked until they are done. The work they interrupt
//! waits in [`BodyLevel`]s, so its own saved frames keep their links.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::matching::{AppliedReplacement, applied_replacement, damage_replacement};
use crate::engine::*;
use copiable_identity::ValuesKey;
use mtg_contracts::kir::{
    CounterKind, Destination, EventChange, EventObjectRole, EventPlayerRole, Node, ReplacedEvent,
};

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

/// CR 614.5: the effects that already changed the event the running body
/// stands for, in the order they applied. None gets a second chance at what
/// the body does.
pub(in crate::engine) fn lineage(txn: &RulesTxn) -> &[ReplacementKey] {
    let running = txn.state.rules.interrupted.last();
    match running.and_then(|level| txn.entry(level.body).ok()) {
        Some(StackInstance {
            kind:
                StackKind::Body {
                    by: BodyCause::Replacement { applied },
                    ..
                },
            ..
        }) => applied,
        _ => &[],
    }
}

/// CR 614.5: the effects a body inherits from an event that `before` had
/// already changed.
pub(in crate::engine) fn descent(txn: &RulesTxn, before: &[ReplacementKey]) -> Vec<ReplacementKey> {
    let effect = |key: &&ReplacementKey| matches!(key, ReplacementKey::Effect { .. });
    let inherited = lineage(txn).iter().chain(before.iter().filter(effect));
    inherited.copied().collect()
}

/// The body of the effect `key`, which applied in `txn`, read against the
/// event `bind` describes: an entry without its identity. `spent` are the
/// other effects that get no chance at what it does.
pub(in crate::engine) fn of_effect(
    txn: &RulesTxn,
    key: &ReplacementKey,
    spent: Vec<ReplacementKey>,
    bind: impl FnOnce(&AppliedReplacement<'_>) -> Result<triggers::EventBinding, String>,
) -> Result<Option<StackInstance>, String> {
    match applied_replacement(txn, key)? {
        Some(effect) => of_applied(txn, key, &effect, spent, bind),
        None => Ok(None),
    }
}

/// [`of_effect`] for an effect already read.
fn of_applied(
    txn: &RulesTxn,
    key: &ReplacementKey,
    effect: &AppliedReplacement<'_>,
    mut spent: Vec<ReplacementKey>,
    bind: impl FnOnce(&AppliedReplacement<'_>) -> Result<triggers::EventBinding, String>,
) -> Result<Option<StackInstance>, String> {
    let Some(then) = &effect.replacement.then else {
        return Ok(None);
    };
    let current = txn.current_source_facts(effect.source).ok();
    let facts = current.or_else(|| effect.source_facts.cloned());
    spent.push(*key);
    let kind = StackKind::Body {
        program: Box::new(SpellProgram::body(Node::clone(then), effect.source_block)),
        binding: bind(effect)?,
        by: BodyCause::Replacement { applied: spent },
    };
    let values = effect.values;
    Ok(Some(entry(
        effect.controller,
        effect.source,
        facts,
        values,
        kind,
    )))
}

fn entry(
    controller: PlayerId,
    source: ObjectId,
    facts: Option<ObjectBefore>,
    values: Option<ValuesKey>,
    kind: StackKind,
) -> StackInstance {
    StackInstance {
        source_transforms: facts.as_ref().map_or(0, |facts| facts.transforms),
        source_facts: facts,
        source_key: values,
        ..StackInstance::ability(StackId(0), controller, Some(source), kind)
    }
}

/// CR 605.3b, 608.2c: the steps of the mana ability `index` of the face
/// `values` names, which `player` activated of `source`. A source its costs
/// moved is read as `last`, what it last was.
pub(in crate::engine) fn of_mana_ability(
    txn: &mut RulesTxn,
    player: PlayerId,
    source: ObjectId,
    (values, index): (ValuesKey, u32),
    then: &SpellProgram,
    last: &ObjectBefore,
    borrowed: Vec<crate::engine::ability_layers::GrantKey>,
) -> Result<StackInstance, String> {
    let facts = (txn.current_source_facts(source).ok())
        .or_else(|| last_known::departed(txn, source).cloned())
        .unwrap_or_else(|| last.clone());
    let kind = StackKind::Body {
        program: Box::new(then.clone()),
        binding: triggers::EventBinding::replaced(None, vec![], None),
        by: BodyCause::ManaAbility {
            index,
            borrowed,
            source_handles: txn.capture_trigger_source_handles(source)?,
        },
    };
    let body = entry(player, source, Some(facts), Some(values), kind);
    txn.count_mana_use(&body)?;
    Ok(body)
}

/// CR 605.4a, 608.2c: what the triggered mana ability `trigger` of `source`
/// does after adding its mana.
pub(in crate::engine) fn of_mana_trigger(
    trigger: &triggers::PendingTrigger,
    source: ObjectId,
    then: SpellProgram,
) -> Result<StackInstance, String> {
    let kind = StackKind::Body {
        program: Box::new(then),
        binding: trigger.binding.clone(),
        by: BodyCause::ManaTrigger {
            source_handles: trigger.source_handles.clone(),
        },
    };
    Ok(entry(
        trigger.controller,
        source,
        trigger.source_facts.clone(),
        trigger.source_key,
        kind,
    ))
}

/// One event the body of a damage effect reads: the simultaneous hits one
/// effect applied to, or those from one source or to one recipient, and how
/// much of them it prevented or replaced.
struct Averted<'a> {
    effect: EffectKey,
    applied: AppliedReplacement<'a>,
    hits: Vec<(&'a effects::PreparedDamage, DamageRecipient)>,
    amount: Quantity,
    incoming: Quantity,
}

/// CR 614.6, 615.5, 615.13: the bodies of the effects that prevented or
/// replaced damage of one event, each once for each event it reads, with all
/// the damage it prevented or replaced there, in the order the effects were applied (CR 616.1). CR
/// 615.12: one that could prevent nothing still does what else it says.
/// Read before the event uses the effects up. CR 800.4a: damage whose
/// recipient has left is neither dealt nor prevented.
pub(in crate::engine) fn damage_bodies(
    txn: &RulesTxn,
    group: &effects::DamageGroup,
) -> Result<Vec<StackInstance>, String> {
    let mut events: Vec<Averted> = Vec::new();
    for (hit, to, a) in group.received() {
        if txn.recipient_chooser(&to)?.is_none() || txn.recipient_chooser(&hit.recipient)?.is_none()
        {
            continue;
        }
        let Some(applied) = damage_replacement(txn, a)? else {
            continue;
        };
        let ReplacedEvent::Damage(event) = &applied.replacement.event else {
            continue;
        };
        if applied.replacement.then.is_none() {
            continue;
        }
        let averted = match applied.replacement.change {
            EventChange::Nothing => &a.before,
            _ => &a.prevented,
        };
        let same = |of: &Averted| {
            of.effect == a.effect
                && of.hits.iter().all(|(other, recipient)| {
                    (!event.each_source || other.source.object == hit.source.object)
                        && (!event.each_recipient || *recipient == to)
                })
        };
        match events.iter_mut().find(|of| same(of)) {
            Some(of) => {
                of.hits.push((hit, to));
                of.amount.add(averted);
                of.incoming.add(&a.before);
            }
            None => events.push(Averted {
                effect: a.effect,
                applied,
                hits: vec![(hit, to)],
                amount: averted.clone(),
                incoming: a.before.clone(),
            }),
        }
    }
    let mut bodies = Vec::new();
    for Averted {
        effect,
        applied,
        hits,
        amount,
        incoming,
    } in events
    {
        let (hit, to) = hits[0];
        let one_source = (hits.iter()).all(|(other, _)| other.source.object == hit.source.object);
        let one_recipient = hits.iter().all(|(_, other)| *other == to);
        let mut objects = vec![];
        let mut player = None;
        if one_source {
            let facts = txn.damage_source_appearance(hit)?;
            objects.push((EventObjectRole::Subject, facts));
        }
        match to {
            _ if !one_recipient => {}
            DamageRecipient::Player { player: id } => {
                player = Some((EventPlayerRole::Other, id));
            }
            DamageRecipient::Permanent { object } => {
                let facts = txn.current_source_facts(object)?;
                objects.push((EventObjectRole::Other, facts));
            }
        }
        let key = ReplacementKey::Effect { effect };
        bodies.extend(of_applied(txn, &key, &applied, vec![], |_| {
            let mut binding = triggers::EventBinding::replaced(player, objects, Some(amount));
            binding
                .amounts
                .insert(mtg_contracts::kir::EventAmountRole::Incoming, incoming);
            Ok(binding)
        })?);
    }
    Ok(bodies)
}

/// CR 614.6: the bodies of the effects that replaced one object's move, in
/// the order they applied, read in `txn`, the state the move was settled in.
pub(in crate::engine) fn move_bodies(
    txn: &RulesTxn,
    moved: ObjectId,
    redirect: Option<&ZoneRedirect>,
) -> Result<Vec<StackInstance>, String> {
    let applied = redirect.map_or(&[][..], |redirect| &redirect.applied);
    let mut bodies = Vec::new();
    for (index, key) in applied.iter().enumerate() {
        bodies.extend(of_effect(
            txn,
            key,
            descent(txn, &applied[..index]),
            |_| {
                let facts = txn.object_before(moved)?;
                let left = facts.zone == Zone::Battlefield;
                Ok(triggers::EventBinding::replaced(
                    left.then_some((EventPlayerRole::ControllerOfEventObject, facts.controller)),
                    left.then_some((EventObjectRole::Subject, facts)),
                    None,
                ))
            },
        )?);
    }
    Ok(bodies)
}

/// CR 701.20a: whether an effect that replaced the move reveals the object.
pub(in crate::engine) fn reveals(
    txn: &RulesTxn,
    redirect: Option<&ZoneRedirect>,
) -> Result<bool, String> {
    for key in redirect.map_or(&[][..], |redirect| &redirect.applied) {
        let applied = applied_replacement(txn, key)?;
        if applied.is_some_and(|applied| {
            matches!(
                applied.replacement.change,
                EventChange::Destination { reveal: true, .. }
            )
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// CR 122.6: the counters the effects that replaced the move with an entry
/// give the entrant.
pub(in crate::engine) fn entry_counters(
    txn: &RulesTxn,
    redirect: Option<&ZoneRedirect>,
) -> Result<Vec<(CounterKind, Quantity)>, String> {
    let mut given = Vec::new();
    for key in redirect.map_or(&[][..], |redirect| &redirect.applied) {
        let Some(applied) = applied_replacement(txn, key)? else {
            continue;
        };
        if let EventChange::Destination {
            to: Destination::Battlefield { counters, .. },
            ..
        } = &applied.replacement.change
        {
            for counter in counters {
                let amount = counter.amount.as_fixed().ok_or("nonfixed entry counters")?;
                given.push((counter.counter.clone(), amount.clone()));
            }
        }
    }
    Ok(given)
}

/// [`queue`] for [`move_bodies`] once the move has happened. CR 400.7j,
/// 731.3c: a body can find every public object a permanent became.
pub(in crate::engine) fn queue_moved(
    txn: &mut RulesTxn,
    mut bodies: Vec<StackInstance>,
    moved: &MoveOutcome,
) -> Result<(), String> {
    for body in &mut bodies {
        let facts = txn.object_before(moved.successor)?;
        if let StackKind::Body { binding, .. } = &mut body.kind
            && facts.zone == Zone::Exile
            && facts.exiled_face_down.is_none()
        {
            let others = moved.landed().filter(|id| *id != moved.successor);
            binding.bind_successor(facts, others.collect());
        }
    }
    queue(txn, bodies)
}

/// Queues bodies whose event has just happened. They start as this rule step
/// ends.
pub(in crate::engine) fn queue(
    txn: &mut RulesTxn,
    bodies: impl IntoIterator<Item = StackInstance>,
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
            target_facts: vec![],
            condition_check: None,
            stack_id: body,
            cursor: 0,
            legal_targets: vec![],
            outcomes: vec![],
            kept: kir::KeptSteps::default(),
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

/// Puts a body set aside back on the work now installed, whose returned
/// frames retire first. Returns whether it runs: nothing does once the game
/// is over.
pub(in crate::engine) fn put_back(txn: &mut RulesTxn, level: BodyLevel) -> Result<bool, String> {
    let runs = !over(&txn.state.rules);
    if runs {
        txn.retire_returned_frames()?;
        install(txn.rules_mut(), level);
    }
    Ok(runs)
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

/// Restore: every body named is a detached entry of its kind and has one
/// place, and each running one is what the work above its level resolves.
pub(in crate::engine) fn validate(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let running = rules.interrupted.iter().rev().zip(rules.levels());
    for (level, (frame, frames)) in running {
        if !frame.holds(frames, level.body) || !txn.is_live(txn.entry(level.body)?.controller) {
            return Err("snapshot replacement body invariant".into());
        }
    }
    let mut named = BTreeSet::new();
    let started = rules.interrupted.iter();
    let ids = started.flat_map(|level| std::iter::once(&level.body).chain(&level.waiting));
    for id in ids.chain(&rules.replacement_bodies) {
        let entry = rules.detached.get(id).ok_or("missing replacement body")?;
        let StackKind::Body { binding, .. } = &entry.kind else {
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
        .filter(|entry| matches!(entry.kind, StackKind::Body { .. }))
        .count();
    let on_stack = |entry: &StackInstance| matches!(entry.kind, StackKind::Body { .. });
    if bodies != named.len() || rules.stack.iter().any(on_stack) {
        return Err("snapshot replacement body invariant".into());
    }
    Ok(())
}
