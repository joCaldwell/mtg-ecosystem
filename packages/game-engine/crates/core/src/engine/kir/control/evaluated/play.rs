//! CR 608.2g, 601.2a-i: an instruction lets its controller cast cards while
//! it resolves. The cards are read once as the step starts; each offer names
//! only a card that is still that object and can be cast now (CR 400.7,
//! 601.2c). The chosen spell becomes the topmost object, no player receives
//! priority, and the resolution continues, which may cast another.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::casting::ResolutionCast;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine::kir::control) struct PlayProgress {
    pub(in crate::engine::kir::control) chooser: PlayerId,
    pub(super) remaining: Vec<ObjectId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) cast: Vec<StackId>,
    /// The chosen card is being cast; its announcement returns here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) casting: bool,
}

impl Task {
    pub(in crate::engine) fn has_play_choice(&self) -> bool {
        matches!(self.stage, Stage::Step(StepProgress::Plays { .. }))
    }

    fn remove_departed_casts(&mut self, lost_stack: &[StackId]) {
        if let Stage::Step(StepProgress::Plays { play }) = &mut self.stage {
            play.cast.retain(|id| !lost_stack.contains(id));
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn begin_plays(&mut self, task: Task, what: &SetExpr) -> Result<(), String> {
        begin_plays(self, task, what)
    }

    #[inline]
    fn play_operands(&self, task: &Task) -> Result<(PlayAction, bool, bool, bool), String> {
        play_operands(self, task)
    }

    /// The quality the cast spell must have, tested on the face being cast:
    /// a filtered zone's "spell with [quality]" or an exiled result's
    /// "if the resulting spell's mana value ..." (CR 601.3e, 702.85a,
    /// 701.57a). A bound that names a number is read as the step is
    /// performed (CR 608.2h); an empty filter admits every face.
    #[inline]
    fn play_spell(&self, task: &Task) -> Result<Resolved<Pred>, String> {
        play_spell(self, task)
    }

    /// The cards and faces the chooser may cast now, in a stable order
    /// (CR 709.3, 712.8b, 716.3).
    #[inline]
    fn play_offers(
        &self,
        task: &Task,
        play: &PlayProgress,
    ) -> Result<Vec<(ObjectId, CardFace)>, String> {
        play_offers(self, task, play)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn play_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        play_request(self, task)
    }

    /// Accept the chooser's card and begin casting it, or finish the step.
    #[inline]
    pub(in crate::engine::kir::control) fn step_plays(&mut self, task: Task) -> Result<(), String> {
        step_plays(self, task)
    }

    #[inline]
    fn finish_plays(&mut self, task: &Task) -> Result<(), String> {
        finish_plays(self, task)
    }

    /// CR 608.2g: a spell cast during resolution (or its rewound attempt)
    /// returns to the suspended step; no player receives priority.
    #[inline]
    pub(in crate::engine) fn resume_resolution_cast(
        &mut self,
        resume: FrameLink,
        cast: Option<StackId>,
    ) -> Result<(), String> {
        resume_resolution_cast(self, resume, cast)
    }

    /// CR 800.4a, 608.2g: removed spells no longer sit above the resolving
    /// invocation. Reconcile both its stack links and the suspended play step.
    #[inline]
    pub(in crate::engine) fn remove_departed_resolution_casts(&mut self, lost_stack: &[StackId]) {
        remove_departed_resolution_casts(self, lost_stack)
    }

    /// A suspended play step: its chooser controls the resolving owner, every
    /// spell it cast is one of the owner's stacked children, and it waits for
    /// a cast exactly when a later frame holds that announcement.
    #[inline]
    pub(in crate::engine::kir::control) fn validate_plays(
        &self,
        task: &Task,
        play: &PlayProgress,
        depth: usize,
    ) -> Result<(), String> {
        validate_plays(self, task, play, depth)
    }
}

fn begin_plays(txn: &mut RulesTxn, mut task: Task, what: &SetExpr) -> Result<(), String> {
    // CR 601.3e, 709.3a, 716.3a: "a spell with [quality] from [zone]"
    // asks of the spell each face would be, so the zone keeps only its
    // controller atoms and each offer tests the face being cast.
    let unfiltered;
    let what = match what {
        SetExpr::Matching { zone, filter } => {
            unfiltered = SetExpr::Matching {
                zone: zone.clone(),
                filter: Pred(
                    filter
                        .0
                        .iter()
                        .filter(|atom| matches!(atom, Atom::ControlledBy { .. }))
                        .cloned()
                        .collect(),
                ),
            };
            &unfiltered
        }
        other => other,
    };
    let mut remaining = match txn.evaluated_objects(&task, what)? {
        Resolved::Present(objects) => objects,
        Resolved::Absent(_) => vec![],
    };
    remaining.sort();
    remaining.dedup();
    let chooser = txn.entry(txn.kernel_root()?.stack_id)?.controller;
    task.stage = Stage::Step(StepProgress::Plays {
        play: PlayProgress {
            chooser,
            remaining,
            cast: vec![],
            casting: false,
        },
    });
    txn.install_kernel(task);
    Ok(())
}
fn play_operands(txn: &RulesTxn, task: &Task) -> Result<(PlayAction, bool, bool, bool), String> {
    match txn.node_at(task)?.0 {
        Node::Do(Verb::Play {
            action,
            without_mana_cost,
            any_number,
            graveyard_exile,
            ..
        }) => Ok((*action, *without_mana_cost, *any_number, *graveyard_exile)),
        _ => Err("missing admitted resolution play".into()),
    }
}
fn play_spell(txn: &RulesTxn, task: &Task) -> Result<Resolved<Pred>, String> {
    let Node::Do(Verb::Play { what, .. }) = txn.node_at(task)?.0 else {
        return Err("missing admitted resolution play".into());
    };
    match what {
        SetExpr::Matching { filter, .. } | SetExpr::LiveResult { filter, .. } => {
            let quality = Pred(
                filter
                    .0
                    .iter()
                    .filter(|atom| !matches!(atom, Atom::ControlledBy { .. }))
                    .cloned()
                    .collect(),
            );
            txn.measured_filter(task, &quality)
        }
        _ => Ok(Resolved::Present(Pred::default())),
    }
}
fn play_offers(
    txn: &RulesTxn,
    task: &Task,
    play: &PlayProgress,
) -> Result<Vec<(ObjectId, CardFace)>, String> {
    let (_, _, any_number, _) = txn.play_operands(task)?;
    if play.casting || !txn.is_live(play.chooser) || (!any_number && !play.cast.is_empty()) {
        return Ok(vec![]);
    }
    let owner = txn.kernel_root()?.stack_id;
    let Resolved::Present(spell) = txn.play_spell(task)? else {
        return Ok(vec![]);
    };
    let spell = (!spell.is_empty()).then_some(spell);
    let mut offers = vec![];
    for &object in &play.remaining {
        for face in [CardFace::Front, CardFace::Back] {
            if txn
                .resolution_spell_announcement(
                    play.chooser,
                    (object, face),
                    owner,
                    &play.remaining,
                    spell.as_ref(),
                )?
                .is_some()
            {
                offers.push((object, face));
            }
        }
    }
    Ok(offers)
}
fn play_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Plays { play }) = &task.stage else {
        return Ok(None);
    };
    let offers = txn.play_offers(task, play)?;
    if offers.is_empty() {
        return Ok(None);
    }
    Ok(Some(
        txn.pick(
            play.chooser,
            Reason::OptionalEffect,
            std::iter::once(Candidate::Flag {
                flag: Flag::Decline,
            })
            .chain(offers.into_iter().map(|(card, face)| Candidate::Action {
                action: match face {
                    CardFace::Front => Action::Cast { card },
                    CardFace::Back => Action::CastBackFace { card },
                },
            }))
            .collect(),
            1,
            1,
        ),
    ))
}
fn step_plays(txn: &mut RulesTxn, task: Task) -> Result<(), String> {
    let Stage::Step(StepProgress::Plays { mut play }) = task.stage.clone() else {
        return Err("missing resolution play progress".into());
    };
    let offers = txn.play_offers(&task, &play)?;
    let input = txn.rules_mut().pending.take();
    if offers.is_empty() {
        return txn.finish_plays(&task);
    }
    let input = input.ok_or("missing resolution play decision")?;
    if input.player != play.chooser {
        return Err("resolution play chooser invariant".into());
    }
    let chosen = match input.one()? {
        Candidate::Flag {
            flag: Flag::Decline,
        } => return txn.finish_plays(&task),
        Candidate::Action {
            action: Action::Cast { card },
        } => (*card, CardFace::Front),
        Candidate::Action {
            action: Action::CastBackFace { card },
        } => (*card, CardFace::Back),
        _ => return Err("ineligible resolution play".into()),
    };
    if !offers.contains(&chosen) {
        return Err("ineligible resolution play".into());
    }
    let object = chosen.0;
    let spell = match txn.play_spell(&task)? {
        Resolved::Present(spell) => (!spell.is_empty()).then_some(spell),
        Resolved::Absent(_) => return Err("ineligible resolution play".into()),
    };
    let (action, without_mana_cost, _, graveyard_exile) = txn.play_operands(&task)?;
    if action != PlayAction::Cast && action != PlayAction::Play {
        return Err("unsupported resolution play action".into());
    }
    play.remaining.retain(|candidate| *candidate != object);
    play.casting = true;
    let chooser = play.chooser;
    let owner = txn.kernel_root()?.stack_id;
    let mut saved = task;
    saved.stage = Stage::Step(StepProgress::Plays { play });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(saved),
    });
    txn.announce_resolution_spell(
        chooser,
        chosen,
        spell.as_ref(),
        ResolutionCast {
            owner,
            resume,
            without_mana_cost,
            graveyard_exile,
        },
    )
}
/// CR 400.7h: a later part of the effect finds the spells the cast cards
/// became, each still on the stack.
fn finish_plays(txn: &mut RulesTxn, task: &Task) -> Result<(), String> {
    let Stage::Step(StepProgress::Plays { play }) = &task.stage else {
        return Err("missing resolution play progress".into());
    };
    let mut result = StepResult {
        amount: Some(Quantity::from(play.cast.len() as i64)),
        ..StepResult::default()
    };
    for spell in &play.cast {
        // This is the live spell itself, not a Move result with a
        // second incarnation (CR 400.7h).
        let object = txn.entry(*spell)?.source_id()?;
        result.objects.push(ResultObject {
            prior: object,
            successor: None,
            controller_before: play.chooser,
            destination: None,
            public_card: None,
            last_known: None,
        });
    }
    txn.complete_evaluated(
        task,
        Some(result),
        [InstructionOutcome::Effect { actual: None }],
    )
}
fn resume_resolution_cast(
    txn: &mut RulesTxn,
    resume: FrameLink,
    cast: Option<StackId>,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("invalid resolution cast owner".into());
    };
    let mut task = *task;
    let used_single_cast = cast.is_some() && !txn.play_operands(&task)?.2;
    let Stage::Step(StepProgress::Plays { play }) = &mut task.stage else {
        return Err("resolution cast owner is not casting".into());
    };
    if !play.casting {
        return Err("resolution cast owner is not casting".into());
    }
    if used_single_cast {
        // This permission has been used even if the spell later leaves
        // the game and its link to this resolution is removed.
        play.remaining.clear();
    }
    play.casting = false;
    play.cast.extend(cast);
    txn.rules_mut().pending = None;
    txn.install_kernel(task);
    Ok(())
}
fn remove_departed_resolution_casts(txn: &mut RulesTxn, lost_stack: &[StackId]) {
    if lost_stack.is_empty() {
        return;
    }
    let rules = txn.rules_mut();
    for entry in rules.stack.iter_mut().chain(rules.detached.values_mut()) {
        entry.cast_children.retain(|id| !lost_stack.contains(id));
    }
    for frame in rules
        .frames
        .iter_mut()
        .chain(std::iter::once(&mut rules.frame))
    {
        if let Frame::Kernel { task } = frame {
            task.remove_departed_casts(lost_stack);
        }
    }
}
fn validate_plays(
    txn: &RulesTxn,
    task: &Task,
    play: &PlayProgress,
    depth: usize,
) -> Result<(), String> {
    let owner = txn.entry(txn.kernel_root()?.stack_id)?;
    let mut remaining = play.remaining.clone();
    remaining.sort();
    remaining.dedup();
    if play.chooser != owner.controller
        || remaining != play.remaining
        || !play
            .cast
            .iter()
            .all(|child| owner.cast_children.contains(child))
        || play.casting != (depth < txn.state.rules.frames.len())
    {
        return Err("snapshot resolution play invariant".into());
    }
    txn.play_operands(task).map(|_| ())
}
