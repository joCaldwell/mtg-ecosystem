//! One exhaustive traversal of every invocation a `Frame` refers to.
//!
//! CR 608.2h/113.7a: an ability keeps resolving with its source's last-known
//! information. A frame names its invocations by `StackId` and holds progress
//! only: the stack entry, or the detached table once the entry has left the
//! stack, is the single owner of the invocation and of those facts.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! The traversal matches every `Frame`, continuation, completion, owner and
//! origin variant by name, with no wildcard arm and no `..`: a new variant, or
//! a new field on a variant, fails to compile here until it is classified.
//! Structs it reaches by field (`Casting`, `Resolving`, the progress and
//! transaction structs, `ManaActivation`, `TriggerPlacement`) are not
//! destructured, so a second invocation added to one of them must be added
//! here by hand. Traversals with other purposes remain where they are:
//! target-fact refresh in `removal.rs`, retained-payload charging in
//! `spell_cascade_grants.rs` and mana-frame unwrapping in `mana_permanents.rs`.
use super::*;

mod decider;
mod model;
pub use decider::Decider;
pub use model::*;

/// One thing a frame holds: an invocation it will resume, or the prepared
/// entries of a damage transaction, which keep source appearances.
pub enum Held<Damage> {
    Invocation(StackId),
    Damage(Damage),
}

pub(super) type HeldRef<'a> = Held<&'a Vec<effects::PreparedDamage>>;
pub(super) type HeldMut<'a> = Held<&'a mut Vec<effects::PreparedDamage>>;

// The shared and exclusive traversals are one body, so they cannot diverge.
macro_rules! frame_walk {
    ($walk:ident, $Held:ident $(, $mutability:tt)?) => {
        fn $walk<'a>(
            frame: &'a $($mutability)? Frame,
            visit: &mut dyn FnMut($Held<'a>),
        ) {
            match frame {
                Frame::Kernel { task: _ } => {}
                // The replayed step's frame is its parent.
                Frame::ReplacementOrder { order: _ } => {}
                Frame::SettleBatch { batch } => {
                    if let [ProposedEvent::Damage { group }] = & $($mutability)? batch.occurrences[..] {
                        visit($Held::Damage(& $($mutability)? group.entries));
                    }
                    match & $($mutability)? batch.completion {
                        BatchCompletion::Instruction { frame } => visit($Held::Invocation(frame.stack_id)),
                        BatchCompletion::Fight { frame } => visit($Held::Invocation(frame.stack_id)),
                        BatchCompletion::StateBased { resume: _, checked: _, kept: _ }
                        | BatchCompletion::Combat { toughness_sources: _ }
                        | BatchCompletion::Mana { activation: _ }
                        | BatchCompletion::Evaluated { resume: _ } => {}
                    }
                }
                Frame::ManaSourceChoice {
                    player: _,
                    source: _,
                    scope: _,
                    resume: _,
                } => {},
                Frame::LegendRule {
                    resume: _,
                    groups: _,
                    kept: _,
                } => {},
                Frame::RevealAsDrawn {
                    player: _,
                    object: _,
                    batch: _,
                    ability: _,
                    resume: _,
                } => {},
                Frame::ChooseModes { cast: _ }
                | Frame::AdditionalCosts { cast: _ }
                | Frame::AnnounceX { cast: _ } | Frame::AnnounceCounterRemoval { cast: _ }
                | Frame::HybridCost { cast: _ }
                | Frame::ChosenObjectCost { cast: _, counter_source: _ }
                | Frame::EntityTargets { cast: _ }
                | Frame::Divide { cast: _ }
                | Frame::StackTargets { cast: _ }
                | Frame::PlayerTargets { cast: _ }
                | Frame::SpendMana { cast: _ }
                | Frame::Targets { cast: _ }
                | Frame::Mana { cast: _ }
                | Frame::Payment { .. } => {},
                Frame::ResolutionPayment { frame, payment: _ } => visit($Held::Invocation(frame.stack_id)),
                Frame::ManaAbility { activation: _ } | Frame::ManaTrigger { mana: _ } => {}
                Frame::SpecialAction { payment: _ } => {}
                Frame::DeclarationPayment { payment: _ } => {}
                Frame::CounterPlacement { transaction } => visit($Held::Invocation(transaction.frame.stack_id)),
                Frame::TriggerOrder { placement: _ } => {}
                Frame::TriggerTargets {
                    placement: _,
                    stack_id: _,
                }
                | Frame::TriggerDivide {
                    placement: _,
                    stack_id: _,
                } => {},
                Frame::ResolutionChoice { frame, choice: _ } => visit($Held::Invocation(frame.stack_id)),
                Frame::CommanderReturn {
                    object: _,
                    destination: _,
                    continuation,
                } => match & $($mutability)? *continuation {
                    CommanderContinuation::StateBased { resume: _ } => {},
                    CommanderContinuation::StateBasedBatch {
                        remaining: _,
                        choices: _,
                        resume: _,
                    } => {},
                },
                Frame::Stabilize {
                    resume: _,
                    cleanup: _,
                    changed: _,
                } => {},
                Frame::Resolve { frame } => visit($Held::Invocation(frame.stack_id)),
                // No invocation, damage transaction or resumed frame.
                Frame::Setup
                | Frame::LinkedReturn { group: _ }
                | Frame::Attackers
                | Frame::Blockers { remaining: _ }
                | Frame::Damage
                | Frame::DamageChoice { source: _ }
                | Frame::Discard {
                    player: _,
                    count: _,
                }
                | Frame::CleanupClear
                | Frame::Draw
                | Frame::TurnDraw { .. }
                | Frame::UntapStep { choice: _ }
                | Frame::BattlefieldEntry { entry: _ }
                | Frame::Priority
                | Frame::Transition
                | Frame::EnterStep
                | Frame::Fault { reason: _ }
                | Frame::Finished { winner: _ } => {}
            }
        }
    };
}

frame_walk!(walk, HeldRef);
frame_walk!(walk_mut, HeldMut, mut);

macro_rules! procedure_link {
    (mut $frame:ident) => {
        $frame.procedure.as_mut()
    };
    ($frame:ident) => {
        $frame.procedure.as_ref()
    };
}

macro_rules! cast_link {
    (mut $cast:ident) => {
        $cast.resume.as_mut()
    };
    ($cast:ident) => {
        $cast.resume.as_ref()
    };
}

macro_rules! frame_parent {
    ($name:ident $(, $mutable:tt)?) => {
    fn $name(&$($mutable)? self) -> Option<&$($mutable)? FrameLink> {
        match self {
            Self::ResolutionPayment {payment, ..} => Some(&$($mutable)? payment.resume),
            Self::Kernel { task } => Some(&$($mutable)? task.resume),
            Self::Stabilize { resume, .. }
            | Self::LegendRule { resume, .. }
            | Self::RevealAsDrawn { resume, .. } => Some(resume),
            Self::BattlefieldEntry { entry } => Some(&$($mutable)? entry.resume),
            Self::LinkedReturn { group } => Some(&$($mutable)? group.resume),
            Self::ReplacementOrder { order } => Some(&$($mutable)? order.resume),
            Self::ManaSourceChoice { resume, .. } => Some(resume),
            Self::ManaAbility { activation } => Some(&$($mutable)? activation.resume),
            Self::ManaTrigger { mana } => Some(&$($mutable)? mana.resume),
            Self::SettleBatch { batch } => match &$($mutable)? batch.completion {
                BatchCompletion::StateBased { resume, .. } => Some(resume),
                BatchCompletion::Instruction { frame } => procedure_link!($($mutable)? frame),
                BatchCompletion::Mana { activation } => Some(&$($mutable)? activation.resume),
                BatchCompletion::Evaluated { resume } => Some(resume),
                BatchCompletion::Combat { .. } | BatchCompletion::Fight { .. } => None,
            },
            Self::CommanderReturn {
                continuation:
                    CommanderContinuation::StateBased { resume }
                    | CommanderContinuation::StateBasedBatch { resume, .. },
                ..
            } => Some(resume),
            Self::TriggerOrder { placement }
            | Self::TriggerTargets { placement, .. }
            | Self::TriggerDivide { placement, .. } => {
                Some(&$($mutable)? placement.resume)
            }
            Self::CounterPlacement { transaction } => match &$($mutable)? transaction.kernel {
                Some(resume) => Some(resume),
                None => None,
            },
            Self::ResolutionChoice { frame, .. } => procedure_link!($($mutable)? frame),
            // CR 608.2g: a cast during resolution returns to its suspended owner.
            Self::ChooseModes { cast }
            | Self::AdditionalCosts { cast }
            | Self::AnnounceX { cast } | Self::AnnounceCounterRemoval { cast }
            | Self::HybridCost { cast }
            | Self::ChosenObjectCost { cast, .. }
            | Self::EntityTargets { cast }
            | Self::Divide { cast }
            | Self::StackTargets { cast }
            | Self::PlayerTargets { cast }
            | Self::SpendMana { cast }
            | Self::Targets { cast }
            | Self::Mana { cast }
            | Self::Payment { cast, .. } => cast_link!($($mutable)? cast),




            Self::SpecialAction { .. }
            | Self::DeclarationPayment { .. }
            | Self::Setup
            | Self::Attackers
            | Self::Blockers { .. }
            | Self::Damage
            | Self::DamageChoice { .. }
            | Self::Discard { .. }
            | Self::CleanupClear
            | Self::Draw
            | Self::TurnDraw { .. }
            | Self::UntapStep { .. }
            | Self::Priority
            | Self::Transition
            | Self::EnterStep
            | Self::Resolve { .. }
            | Self::Fault { .. }
            | Self::Finished { .. } => None,
        }
    }

    };
}
impl Frame {
    frame_parent!(parent_ref);
    frame_parent!(parent_mut, mut);

    pub fn parent(&self) -> Option<FrameLink> {
        self.parent_ref().copied()
    }

    pub fn for_each_held<'a>(&'a self, frames: &'a [Frame], visit: &mut dyn FnMut(HeldRef<'a>)) {
        let mut frame = self;
        loop {
            walk(frame, visit);
            let Some(parent) = frame.parent() else {
                break;
            };
            frame = &frames[parent.0];
        }
    }

    pub(super) fn for_each_held_mut<'a>(
        &'a mut self,
        mut frames: &'a mut [Frame],
        visit: &mut dyn FnMut(HeldMut<'a>),
    ) {
        let mut frame = self;
        loop {
            let parent = frame.parent();
            walk_mut(frame, visit);
            let Some(parent) = parent else { break };
            let (rest, top) = frames.split_at_mut(parent.0);
            frame = &mut top[0];
            frames = rest;
        }
    }
    /// The announcement this frame is in the middle of, if it is a casting or
    /// activation stage. Every variant is named.
    pub fn announcement(&self) -> Option<&Casting> {
        match self {
            Frame::ChooseModes { cast }
            | Frame::AdditionalCosts { cast }
            | Frame::AnnounceX { cast }
            | Frame::AnnounceCounterRemoval { cast }
            | Frame::HybridCost { cast }
            | Frame::ChosenObjectCost { cast, .. }
            | Frame::EntityTargets { cast }
            | Frame::Divide { cast }
            | Frame::StackTargets { cast }
            | Frame::PlayerTargets { cast }
            | Frame::SpendMana { cast }
            | Frame::Targets { cast }
            | Frame::Mana { cast }
            | Frame::Payment { cast, .. } => Some(cast),
            Frame::SettleBatch { .. }
            | Frame::ReplacementOrder { order: _ }
            | Frame::ManaSourceChoice {
                player: _,
                source: _,
                scope: _,
                resume: _,
            }
            | Frame::LegendRule {
                resume: _,
                groups: _,
                kept: _,
            }
            | Frame::RevealAsDrawn {
                player: _,
                object: _,
                batch: _,
                ability: _,
                resume: _,
            }
            | Frame::ResolutionPayment {
                frame: _,
                payment: _,
            }
            | Frame::SpecialAction { payment: _ }
            | Frame::DeclarationPayment { payment: _ }
            | Frame::Kernel { task: _ }
            | Frame::ManaAbility { activation: _ }
            | Frame::ManaTrigger { mana: _ }
            | Frame::Setup
            | Frame::CounterPlacement { transaction: _ }
            | Frame::TriggerOrder { placement: _ }
            | Frame::TriggerTargets {
                placement: _,
                stack_id: _,
            }
            | Frame::TriggerDivide {
                placement: _,
                stack_id: _,
            }
            | Frame::ResolutionChoice {
                frame: _,
                choice: _,
            }
            | Frame::CommanderReturn {
                object: _,
                destination: _,
                continuation: _,
            }
            | Frame::Attackers
            | Frame::Blockers { remaining: _ }
            | Frame::Damage
            | Frame::DamageChoice { source: _ }
            | Frame::Discard {
                player: _,
                count: _,
            }
            | Frame::CleanupClear
            | Frame::Stabilize {
                resume: _,
                cleanup: _,
                changed: _,
            }
            | Frame::Draw
            | Frame::TurnDraw { .. }
            | Frame::UntapStep { .. }
            | Frame::BattlefieldEntry { entry: _ }
            | Frame::LinkedReturn { group: _ }
            | Frame::Priority
            | Frame::Transition
            | Frame::EnterStep
            | Frame::Resolve { frame: _ }
            | Frame::Fault { reason: _ }
            | Frame::Finished { winner: _ } => None,
        }
    }

    /// The innermost invocation this frame resumes. A failed step's frames
    /// may be half built, so a link that leads nowhere ends the walk.
    pub(super) fn innermost(&self, frames: &[Frame]) -> Option<StackId> {
        let mut frame = self;
        for _ in 0..=frames.len() {
            let mut found = None;
            walk(frame, &mut |held| {
                if let Held::Invocation(id) = held {
                    found = Some(id);
                }
            });
            if found.is_some() {
                return found;
            }
            frame = frames.get(frame.parent()?.0)?;
        }
        None
    }

    /// Whether this frame will resume the invocation `id`.
    pub fn holds(&self, frames: &[Frame], id: StackId) -> bool {
        let mut found = false;
        self.for_each_held(frames, &mut |held| {
            found |= matches!(held, Held::Invocation(held) if held == id);
        });
        found
    }
}

impl RulesTxn {
    /// The single owner of an invocation: its live stack entry, or the
    /// detached entry a frame is still resolving after it left the stack.
    #[inline]
    pub(crate) fn entry(&self, id: StackId) -> Result<&StackInstance, RuleError> {
        entry(self, id)
    }

    /// The batch cause of the instruction a frame is executing.
    #[inline]
    pub(crate) fn instruction_cause(
        &self,
        frame: &Resolving,
        source_block: u32,
    ) -> Result<BatchCause, RuleError> {
        instruction_cause(self, frame, source_block)
    }

    /// Removes the stack entry at `index`. The entry stays owned by the
    /// detached table until the rule step commits; `release_detached` then
    /// keeps it only while the installed frame still resumes it (CR 608.2m).
    #[inline]
    pub(crate) fn unstack(&mut self, index: usize) -> Result<StackId, RuleError> {
        unstack(self, index)
    }

    /// Drops every detached invocation the installed frame no longer resumes.
    #[inline]
    pub(crate) fn release_detached(&mut self) {
        release_detached(self)
    }
}

fn entry(txn: &RulesTxn, id: StackId) -> Result<&StackInstance, RuleError> {
    let rules = &txn.state.rules;
    rules
        .stack
        .iter()
        .rev()
        .find(|entry| entry.id == id)
        .or_else(|| rules.detached.get(&id))
        .ok_or_else(|| "missing invocation owner".into())
}
fn instruction_cause(
    txn: &RulesTxn,
    frame: &Resolving,
    source_block: u32,
) -> Result<BatchCause, RuleError> {
    let entry = txn.entry(frame.stack_id)?;
    Ok(BatchCause::Instruction {
        stack_id: frame.stack_id,
        player: entry.controller,
        source: entry.source,
        cursor: frame.cursor,
        source_block,
    })
}
fn unstack(txn: &mut RulesTxn, index: usize) -> Result<StackId, RuleError> {
    let rules = txn.rules_mut();
    if index >= rules.stack.len() {
        return Err("missing stack entry".into());
    }
    let entry = rules.stack.remove(index);
    let id = entry.id;
    rules.detached.insert(id, entry);
    Ok(id)
}
fn release_detached(txn: &mut RulesTxn) {
    if txn.state.rules.detached.is_empty() {
        return;
    }
    let rules = &txn.state.rules;
    let released = (rules.detached.keys().copied())
        .filter(|id| !rules.resumes(*id))
        .collect::<Vec<_>>();
    for id in released {
        let entry = txn.rules_mut().detached.remove(&id);
        if let Some(cast) = entry.and_then(|entry| entry.kind.frozen_cast()) {
            txn.retire_frozen_cast(cast);
        }
    }
    txn.prune_linked_reads();
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn saved_frame(&self, link: FrameLink) -> Result<&Frame, String> {
        saved_frame(self, link)
    }

    #[inline]
    pub(in crate::engine) fn saved_frame_mut(
        &mut self,
        link: FrameLink,
    ) -> Result<&mut Frame, String> {
        saved_frame_mut(self, link)
    }

    #[inline]
    pub(in crate::engine) fn save_frame(&mut self, frame: Frame) -> FrameLink {
        save_frame(self, frame)
    }

    /// Rule routines may still read the installed frame while preparing its
    /// successor. Drop abandoned branches only once that successor is installed.
    #[inline]
    pub(crate) fn retire_returned_frames(&mut self) -> Result<(), String> {
        retire_returned_frames(self)
    }

    /// CR 605.4a, 610.3: a return or a mana ability's events under way finish
    /// even when the payment they interrupted does not. Takes the topmost such
    /// event, with its question, off that payment, which is then installed.
    #[inline]
    pub(in crate::engine) fn part_interrupting_event(
        &mut self,
    ) -> Result<Option<replacement::body::Work>, String> {
        part_interrupting_event(self)
    }

    /// Puts what [`Self::part_interrupting_event`] took back on what is now
    /// installed.
    #[inline]
    pub(in crate::engine) fn rejoin_interrupting_event(
        &mut self,
        above: replacement::body::Work,
    ) -> Result<(), String> {
        rejoin_interrupting_event(self, above)
    }
}

fn part_interrupting_event(txn: &mut RulesTxn) -> Result<Option<replacement::body::Work>, String> {
    let mut event = &txn.state.rules.frame;
    if let Frame::ReplacementOrder { order } = event {
        event = txn.saved_frame(order.resume)?;
    }
    let interrupts = match event {
        Frame::LinkedReturn { .. } | Frame::ManaTrigger { .. } => true,
        Frame::SettleBatch { batch } => matches!(batch.completion, BatchCompletion::Mana { .. }),
        _ => false,
    };
    if !interrupts {
        return Ok(None);
    }
    txn.retire_returned_frames()?;
    let depth = |frame: &Frame| frame.parent().map(|link| link.0);
    let rules = txn.rules_mut();
    let mut payment = depth(&rules.frame).ok_or("an event interrupted no payment")?;
    if matches!(rules.frame, Frame::ReplacementOrder { .. }) {
        payment = depth(&rules.frames[payment]).ok_or("an event interrupted no payment")?;
    }
    let frames = rules.frames.split_off(payment + 1);
    let below = rules
        .frames
        .pop()
        .ok_or("an event interrupted no payment")?;
    Ok(Some(replacement::body::Work {
        frame: std::mem::replace(&mut rules.frame, below),
        frames,
        pending: rules.pending.take(),
    }))
}
fn rejoin_interrupting_event(
    txn: &mut RulesTxn,
    above: replacement::body::Work,
) -> Result<(), String> {
    txn.retire_returned_frames()?;
    let rules = txn.rules_mut();
    let below = std::mem::replace(&mut rules.frame, above.frame);
    rules.pending = above.pending;
    rules.frames.push(below);
    for mut frame in above.frames {
        frame.parent_mut().ok_or("missing saved parent")?.0 = rules.frames.len() - 1;
        rules.frames.push(frame);
    }
    rules.frame.parent_mut().ok_or("missing saved parent")?.0 = rules.frames.len() - 1;
    Ok(())
}

fn saved_frame(txn: &RulesTxn, link: FrameLink) -> Result<&Frame, String> {
    txn.state
        .rules
        .frames
        .get(link.0)
        .ok_or_else(|| "invalid saved frame link".into())
}
fn saved_frame_mut(txn: &mut RulesTxn, link: FrameLink) -> Result<&mut Frame, String> {
    txn.rules_mut()
        .frames
        .get_mut(link.0)
        .ok_or_else(|| "invalid saved frame link".into())
}
fn save_frame(txn: &mut RulesTxn, frame: Frame) -> FrameLink {
    let frames = &mut txn.rules_mut_preserving_layers().frames;
    let link = FrameLink(frames.len());
    frames.push(frame);
    link
}
fn retire_returned_frames(txn: &mut RulesTxn) -> Result<(), String> {
    let Some(top) = txn.state.rules.frame.parent() else {
        if !txn.state.rules.frames.is_empty() {
            txn.rules_mut().frames.clear();
        }
        return Ok(());
    };
    if top.0 >= txn.state.rules.frames.len() {
        return Err("invalid saved frame link".into());
    }
    if top.0 + 1 == txn.state.rules.frames.len()
        && txn
            .state
            .rules
            .frames
            .iter()
            .enumerate()
            .all(|(depth, frame)| frame.parent().map(|link| link.0) == depth.checked_sub(1))
    {
        return Ok(());
    }
    let rules = txn.rules_mut();
    rules.frames.truncate(top.0 + 1);
    if rules
        .frames
        .iter()
        .enumerate()
        .all(|(depth, frame)| frame.parent().map(|link| link.0) == depth.checked_sub(1))
    {
        return Ok(());
    }
    let mut path = vec![top.0];
    let mut next = top;
    while let Some(parent) = rules.frames[next.0].parent() {
        if parent.0 >= next.0 {
            return Err("invalid saved frame ancestry".into());
        }
        path.push(parent.0);
        next = parent;
    }
    for (depth, from) in path.iter().rev().copied().enumerate() {
        rules.frames.swap(depth, from);
        if let Some(link) = rules.frames[depth].parent_mut() {
            link.0 = depth - 1;
        }
    }
    rules.frames.truncate(path.len());
    rules.frame.parent_mut().ok_or("missing saved parent")?.0 = path.len() - 1;
    Ok(())
}

/// Unwrap owning continuations without copying or mutating them.
pub fn retained_effect_frame<'a>(frames: &'a [Frame], mut frame: &'a Frame) -> &'a Frame {
    loop {
        frame = match frame {
            Frame::ManaAbility { activation } => &frames[activation.resume.0],
            Frame::ManaTrigger { mana } => &frames[mana.resume.0],
            Frame::SettleBatch { batch } => match &batch.completion {
                BatchCompletion::Mana { activation } => &frames[activation.resume.0],
                _ => return frame,
            },
            Frame::ManaSourceChoice { resume, .. }
            | Frame::Stabilize { resume, .. }
            | Frame::LegendRule { resume, .. } => &frames[resume.0],
            Frame::CommanderReturn {
                continuation:
                    CommanderContinuation::StateBased { resume }
                    | CommanderContinuation::StateBasedBatch { resume, .. },
                ..
            } => &frames[resume.0],
            _ => return frame,
        };
    }
}
