//! CR 608.2g, 601.2a-i: an instruction lets its controller cast cards while
//! it resolves. The cards are read once as the step starts; each offer names
//! only a card that is still that object and can be cast now (CR 400.7,
//! 601.2c). The chosen spell becomes the topmost object, no player receives
//! priority, and the resolution continues, which may cast another.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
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

impl RulesTxn {
    pub(super) fn begin_plays(&mut self, mut task: Task, what: &SetExpr) -> Result<(), String> {
        let mut remaining = match self.evaluated_objects(&task, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => vec![],
        };
        remaining.sort();
        remaining.dedup();
        let chooser = self.entry(self.kernel_root()?.stack_id)?.controller;
        task.stage = Stage::Step(StepProgress::Plays {
            play: PlayProgress {
                chooser,
                remaining,
                cast: vec![],
                casting: false,
            },
        });
        self.install_kernel(task);
        Ok(())
    }

    fn play_operands(&self, task: &Task) -> Result<(PlayAction, bool, bool, bool), String> {
        match self.node_at(task)?.0 {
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

    /// The cards the chooser may cast now, in a stable order.
    fn play_offers(&self, task: &Task, play: &PlayProgress) -> Result<Vec<ObjectId>, String> {
        let (_, _, any_number, _) = self.play_operands(task)?;
        if play.casting || !self.is_live(play.chooser) || (!any_number && !play.cast.is_empty()) {
            return Ok(vec![]);
        }
        let owner = self.kernel_root()?.stack_id;
        let mut offers = vec![];
        for &object in &play.remaining {
            if self
                .resolution_spell_announcement(play.chooser, object, owner, &play.remaining)?
                .is_some()
            {
                offers.push(object);
            }
        }
        Ok(offers)
    }

    pub(in crate::engine::kir::control) fn play_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        let Stage::Step(StepProgress::Plays { play }) = &task.stage else {
            return Ok(None);
        };
        let offers = self.play_offers(task, play)?;
        if offers.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            self.pick(
                play.chooser,
                Reason::OptionalEffect,
                std::iter::once(Candidate::Flag {
                    flag: Flag::Decline,
                })
                .chain(
                    offers
                        .into_iter()
                        .map(|object| Candidate::Object { object }),
                )
                .collect(),
                1,
                1,
            ),
        ))
    }

    /// Accept the chooser's card and begin casting it, or finish the step.
    pub(in crate::engine::kir::control) fn step_plays(&mut self, task: Task) -> Result<(), String> {
        let Stage::Step(StepProgress::Plays { mut play }) = task.stage.clone() else {
            return Err("missing resolution play progress".into());
        };
        let offers = self.play_offers(&task, &play)?;
        let input = self.rules_mut().pending.take();
        if offers.is_empty() {
            return self.finish_plays(&task);
        }
        let input = input.ok_or("missing resolution play decision")?;
        if input.player != play.chooser {
            return Err("resolution play chooser invariant".into());
        }
        let object = match input.one()? {
            Candidate::Flag {
                flag: Flag::Decline,
            } => return self.finish_plays(&task),
            Candidate::Object { object } if offers.contains(object) => *object,
            _ => return Err("ineligible resolution play".into()),
        };
        let (action, without_mana_cost, _, graveyard_exile) = self.play_operands(&task)?;
        if action != PlayAction::Cast && action != PlayAction::Play {
            return Err("unsupported resolution play action".into());
        }
        play.remaining.retain(|candidate| *candidate != object);
        play.casting = true;
        let chooser = play.chooser;
        let owner = self.kernel_root()?.stack_id;
        let mut saved = task;
        saved.stage = Stage::Step(StepProgress::Plays { play });
        let resume = self.save_frame(Frame::Kernel {
            task: Box::new(saved),
        });
        self.announce_resolution_spell(
            chooser,
            object,
            ResolutionCast {
                owner,
                resume,
                without_mana_cost,
                graveyard_exile,
            },
        )
    }

    fn finish_plays(&mut self, task: &Task) -> Result<(), String> {
        self.complete_evaluated(task, None, [InstructionOutcome::Effect { actual: None }])
    }

    /// CR 608.2g: a spell cast during resolution (or its rewound attempt)
    /// returns to the suspended step; no player receives priority.
    pub(in crate::engine) fn resume_resolution_cast(
        &mut self,
        resume: FrameLink,
        cast: Option<StackId>,
    ) -> Result<(), String> {
        let Frame::Kernel { task } = self.saved_frame(resume)?.clone() else {
            return Err("invalid resolution cast owner".into());
        };
        let mut task = *task;
        let Stage::Step(StepProgress::Plays { play }) = &mut task.stage else {
            return Err("resolution cast owner is not casting".into());
        };
        if !play.casting {
            return Err("resolution cast owner is not casting".into());
        }
        play.casting = false;
        play.cast.extend(cast);
        self.rules_mut().pending = None;
        self.install_kernel(task);
        Ok(())
    }

    /// A suspended play step: its chooser controls the resolving owner, every
    /// spell it cast is one of the owner's stacked children, and it waits for
    /// a cast exactly when a later frame holds that announcement.
    pub(in crate::engine::kir::control) fn validate_plays(
        &self,
        task: &Task,
        play: &PlayProgress,
        depth: usize,
    ) -> Result<(), String> {
        let owner = self.entry(self.kernel_root()?.stack_id)?;
        let mut remaining = play.remaining.clone();
        remaining.sort();
        remaining.dedup();
        if play.chooser != owner.controller
            || remaining != play.remaining
            || !play
                .cast
                .iter()
                .all(|child| owner.cast_children.contains(child))
            || play.casting != (depth < self.state.rules.frames.len())
        {
            return Err("snapshot resolution play invariant".into());
        }
        self.play_operands(task).map(|_| ())
    }
}
