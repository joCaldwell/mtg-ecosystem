//! CR 608.2g, 601.2a-i, 305.2a: an instruction lets its controller cast
//! cards, or play lands, while it resolves. The cards are read once as the step starts; each offer names
//! only a card that is still that object and can be cast now (CR 400.7,
//! 601.2c). The chosen spell becomes the topmost object, no player receives
//! priority, and the resolution continues, which may cast another.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::casting::{ResolutionCast, ResolutionCastEnd, SpellAnnouncement};
use crate::engine::kir::control::execution::{action_spent, spend_action};
use mtg_contracts::kir::{Permit, PermitHolder};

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
    /// CR 118.12, 608.2g: a spell became cast or a land was played, wherever
    /// it is now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) played: bool,
}

impl Task {
    pub(in crate::engine) fn has_play_choice(&self) -> bool {
        matches!(self.stage, Stage::Step(StepProgress::Plays { .. }))
    }

    /// The player this resolution play step lets play a land (CR 305.2a).
    pub(in crate::engine) fn play_chooser(&self) -> Option<PlayerId> {
        match &self.stage {
            Stage::Step(StepProgress::Plays { play }) => Some(play.chooser),
            _ => None,
        }
    }

    /// The cards the open play step is still over, by internal id: an order
    /// that must not be published.
    pub(in crate::engine) fn play_pool(&self) -> &[ObjectId] {
        match &self.stage {
            Stage::Step(StepProgress::Plays { play }) => &play.remaining,
            _ => &[],
        }
    }

    /// The sole play subject, including a face-down card offered only for
    /// decline (CR 406.3). Its identity still requires viewer permission.
    pub(in crate::engine) fn sole_play_card(&self) -> Option<ObjectId> {
        let Stage::Step(StepProgress::Plays { play }) = &self.stage else {
            return None;
        };
        match play.remaining.as_slice() {
            [card] => Some(*card),
            _ => None,
        }
    }

    fn remove_departed_casts(&mut self, lost_stack: &[StackId]) {
        if let Stage::Step(StepProgress::Plays { play }) = &mut self.stage {
            play.cast.retain(|id| !lost_stack.contains(id));
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn begin_plays(&mut self, task: Task, permit: &Permit) -> Result<(), String> {
        begin_plays(self, task, permit)
    }

    /// The step's permit with what it asks of the spell read as the step is
    /// performed (CR 608.2h).
    #[inline]
    fn play_permit(&self, task: &Task) -> Result<Resolved<Permit>, String> {
        play_permit(self, task)
    }

    /// CR 608.2g: the cast of this card and face that the open play step lets
    /// its chooser make now, at the step's price.
    #[inline]
    pub(in crate::engine) fn offered_cast(
        &self,
        task: &Task,
        card: (ObjectId, CardFace),
    ) -> Result<Option<SpellAnnouncement>, String> {
        offered_cast(self, task, card)
    }

    /// The cards and faces the chooser may cast or play now, in a stable
    /// order (CR 709.3, 712.8b, 716.3).
    #[inline]
    fn play_offers(&self, task: &Task, play: &PlayProgress) -> Result<Vec<Action<Rules>>, String> {
        play_offers(self, task, play)
    }

    /// CR 402.3, 406.3, 701.20e: while a face-down card, a card of a
    /// privately looked-at pool or a card in the chooser's own hand remains,
    /// its chooser is always asked, so whether a choice appears reveals
    /// nothing about the card.
    #[inline]
    fn play_prompted(&self, task: &Task, play: &PlayProgress) -> Result<bool, String> {
        play_prompted(self, task, play)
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

    /// CR 608.2g: a spell cast during resolution, or its ended attempt,
    /// returns to the suspended step; no player receives priority.
    #[inline]
    pub(in crate::engine) fn resume_resolution_cast(
        &mut self,
        resume: FrameLink,
        ended: ResolutionCastEnd,
    ) -> Result<(), String> {
        resume_resolution_cast(self, resume, ended)
    }

    /// CR 800.4a, 608.2g: removed spells no longer sit above the resolving
    /// invocation. Reconcile both its stack links and the suspended play step.
    #[inline]
    pub(in crate::engine) fn remove_departed_resolution_casts(&mut self, lost_stack: &[StackId]) {
        remove_departed_resolution_casts(self, lost_stack)
    }

    /// A suspended play step: its chooser controls the resolving owner unless
    /// the step names another player, every spell it cast is one of the owner's stacked children, and it waits for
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

fn begin_plays(txn: &mut RulesTxn, mut task: Task, permit: &Permit) -> Result<(), String> {
    let mut remaining = match txn.evaluated_objects(&task, &permit.cards)? {
        Resolved::Present(objects) => objects,
        Resolved::Absent(_) => vec![],
    };
    remaining.sort();
    remaining.dedup();
    let PermitHolder::Is(who) = &permit.who else {
        return Err("a resolving permit names its player".into());
    };
    // CR 608.2g, 800.4a: a player who left, or was never named, plays nothing.
    let chooser = match txn.evaluated_players(&task, who)? {
        Resolved::Present(players) => players.first().copied(),
        Resolved::Absent(_) => None,
    };
    // CR 603.2h: "do this only once each turn", and it was done.
    let spent = action_spent(txn)?;
    let Some(chooser) = chooser.filter(|player| txn.is_live(*player) && !spent) else {
        return txn.complete_evaluated(
            &task,
            Some(StepResult::default()),
            [InstructionOutcome::Effect { actual: None }],
        );
    };
    task.stage = Stage::Step(StepProgress::Plays {
        play: PlayProgress {
            chooser,
            remaining,
            cast: vec![],
            casting: false,
            played: false,
        },
    });
    txn.install_kernel(task);
    Ok(())
}
fn open_permit<'t>(txn: &'t RulesTxn, task: &Task) -> Result<&'t Permit, String> {
    match txn.node_at(task)?.0 {
        Node::Do(Verb::Play { permit }) => Ok(permit),
        _ => Err("missing admitted resolution play".into()),
    }
}
fn play_permit(txn: &RulesTxn, task: &Task) -> Result<Resolved<Permit>, String> {
    let permit = open_permit(txn, task)?;
    Ok(match txn.measured_filter(task, &permit.spell)? {
        Resolved::Present(spell) => Resolved::Present(Permit {
            spell,
            ..permit.clone()
        }),
        Resolved::Absent(reason) => Resolved::Absent(reason),
    })
}
/// CR 402.3, 701.20e: whether a card of a pool only the chooser sees, their
/// own hand or cards only they looked at, is still there. An empty hand is public.
fn private_pool_remains(txn: &RulesTxn, task: &Task, play: &PlayProgress) -> Result<bool, String> {
    let permit = open_permit(txn, task)?;
    let private = permit.cards.parts().iter().any(|cards| match cards {
        SetExpr::Matching {
            zone: ZoneExpr::Hand { of },
            ..
        } => permit.who == PermitHolder::Is(of.clone()),
        SetExpr::Past {
            of: Past::Shown { var },
            ..
        } => matches!(
            task.bindings.get(var),
            Some(Binding::Inspected {
                shown_to: Shown::Only(_),
                ..
            })
        ),
        _ => false,
    });
    Ok(private
        && play
            .remaining
            .iter()
            .any(|object| txn.current(*object).is_ok()))
}
fn play_open(txn: &RulesTxn, task: &Task, play: &PlayProgress) -> Result<bool, String> {
    let once = open_permit(txn, task)?.plays_one();
    Ok(!play.casting && txn.is_live(play.chooser) && !(once && !play.cast.is_empty()))
}
fn play_prompted(txn: &RulesTxn, task: &Task, play: &PlayProgress) -> Result<bool, String> {
    Ok(play_open(txn, task, play)?
        && (private_pool_remains(txn, task, play)?
            || play.remaining.iter().any(|object| {
                txn.current(*object)
                    .is_ok_and(|o| o.exiled_face_down.is_some())
            })
            || !txn.play_offers(task, play)?.is_empty()))
}
fn offered_cast(
    txn: &RulesTxn,
    task: &Task,
    card: (ObjectId, CardFace),
) -> Result<Option<SpellAnnouncement>, String> {
    let Stage::Step(StepProgress::Plays { play }) = &task.stage else {
        return Ok(None);
    };
    let Resolved::Present(permit) = txn.play_permit(task)? else {
        return Ok(None);
    };
    let owner = txn.kernel_root()?.stack_id;
    txn.resolution_spell_announcement(play.chooser, card, owner, &play.remaining, &permit)
}
fn play_offers(
    txn: &RulesTxn,
    task: &Task,
    play: &PlayProgress,
) -> Result<Vec<Action<Rules>>, String> {
    if !play_open(txn, task, play)? {
        return Ok(vec![]);
    }
    let action = open_permit(txn, task)?.action;
    let frame = Frame::Kernel {
        task: Box::new(task.clone()),
    };
    if let Resolved::Absent(_) = txn.play_permit(task)? {
        return Ok(vec![]);
    }
    let mut offers = vec![];
    for &object in &play.remaining {
        // CR 702.102a: fused only from hand (`allows_cast_origin`).
        for face in [CardFace::Front, CardFace::Back, CardFace::Fused] {
            if action == PlayAction::Play
                && txn.resolution_land_face(play.chooser, (object, face), &frame)?
            {
                offers.extend(Action::play_land(object, face, None));
            } else if txn.offered_cast(task, (object, face))?.is_some() {
                offers.push(Action::cast(object, face));
            }
        }
    }
    Ok(offers)
}
fn play_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Plays { play }) = &task.stage else {
        return Ok(None);
    };
    if !txn.play_prompted(task, play)? {
        return Ok(None);
    }
    let offers = txn.play_offers(task, play)?;
    Ok(Some(
        txn.pick(
            play.chooser,
            Reason::OptionalEffect,
            std::iter::once(Candidate::Flag {
                flag: Flag::Decline,
            })
            .chain(
                offers
                    .into_iter()
                    .map(|action| Candidate::Action { action }),
            )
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
    let prompted = txn.play_prompted(&task, &play)?;
    let input = txn.rules_mut().pending.take();
    if !prompted {
        return txn.finish_plays(&task);
    }
    let input = input.ok_or("missing resolution play decision")?;
    if input.player != play.chooser {
        return Err("resolution play chooser invariant".into());
    }
    let (chosen, land) = match input.one()? {
        Candidate::Flag {
            flag: Flag::Decline,
        } => return txn.finish_plays(&task),
        Candidate::Action { action } if offers.contains(action) => match *action {
            Action::Cast { card } => ((card, CardFace::Front), false),
            Action::CastBackFace { card } => ((card, CardFace::Back), false),
            Action::CastFused { card } => ((card, CardFace::Fused), false),
            Action::PlayLand { object, .. } => ((object, CardFace::Front), true),
            Action::PlayLandBackFace { object, .. } => ((object, CardFace::Back), true),
            _ => return Err("ineligible resolution play".into()),
        },
        _ => return Err("ineligible resolution play".into()),
    };
    if land {
        return play_resolution_land(txn, task, play, chosen, input.decision_id);
    }
    let object = chosen.0;
    let cast = (txn.offered_cast(&task, chosen)?).ok_or("ineligible resolution play")?;
    play.remaining.retain(|candidate| *candidate != object);
    play.casting = true;
    let owner = txn.kernel_root()?.stack_id;
    let mut saved = task;
    saved.stage = Stage::Step(StepProgress::Plays { play });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(saved),
    });
    let resolution = ResolutionCast { owner, resume };
    txn.begin_spell_announcement(cast, Some(resolution))
}
/// CR 305.2a, 305.4, 608.2g: the chosen land is played. A land entry
/// choice suspends this step, which resumes once the land has entered; the
/// permission is then used up unless any number may be played.
fn play_resolution_land(
    txn: &mut RulesTxn,
    task: Task,
    mut play: PlayProgress,
    (object, face): (ObjectId, CardFace),
    decision_id: u64,
) -> Result<(), String> {
    if open_permit(txn, &task)?.plays_one() {
        play.remaining.clear();
    } else {
        play.remaining.retain(|candidate| *candidate != object);
    }
    let player = play.chooser;
    play.played = true;
    spend_action(txn)?;
    let mut resume = task;
    resume.stage = Stage::Step(StepProgress::Plays { play });
    txn.begin_battlefield_entry(
        object,
        BatchCause::LandPlay {
            player,
            decision_id,
            source: object,
            face,
            permission: None,
        },
        Frame::Kernel {
            task: Box::new(resume),
        },
        false,
    )
}
/// CR 400.7h: a later part of the effect finds the spells the cast cards
/// became, each still on the stack.
fn finish_plays(txn: &mut RulesTxn, task: &Task) -> Result<(), String> {
    let Stage::Step(StepProgress::Plays { play }) = &task.stage else {
        return Err("missing resolution play progress".into());
    };
    txn.record_decision(
        task,
        match play.played {
            true => StepDecision::Accepted,
            false => StepDecision::Declined,
        },
    )?;
    let mut result = StepResult {
        amount: Some(Quantity::from(play.cast.len() as i64)),
        ..StepResult::default()
    };
    for spell in &play.cast {
        // This is the live spell itself, not a Move result with a
        // second incarnation (CR 400.7h).
        let object = txn.entry(*spell)?.source_id()?;
        result.objects.push(ResultObject {
            components: Vec::new(),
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
    ended: ResolutionCastEnd,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("invalid resolution cast owner".into());
    };
    let mut task = *task;
    let once = open_permit(txn, &task)?.plays_one();
    let Stage::Step(StepProgress::Plays { play }) = &mut task.stage else {
        return Err("resolution cast owner is not casting".into());
    };
    if !play.casting {
        return Err("resolution cast owner is not casting".into());
    }
    match ended {
        ResolutionCastEnd::Cast(spell) => {
            if once {
                // This permission has been used even if the spell later
                // leaves the game and its link to this resolution is removed.
                play.remaining.clear();
            }
            play.cast.push(spell);
            play.played = true;
        }
        ResolutionCastEnd::Reversed(card) => {
            play.remaining.push(card);
            play.remaining.sort();
        }
        ResolutionCastEnd::Departed => {}
    }
    play.casting = false;
    if play.played {
        spend_action(txn)?;
    }
    txn.rules_mut().pending = None;
    txn.install_kernel(task);
    Ok(())
}
fn remove_departed_resolution_casts(txn: &mut RulesTxn, lost_stack: &[StackId]) {
    if lost_stack.is_empty() {
        return;
    }
    let rules = txn.rules_mut();
    for entry in rules
        .stack
        .iter_mut()
        .chain(rules.cold.detached.values_mut())
    {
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
    // CR 305.2a: a land this step plays may wait on its entry choice.
    let land_entry = matches!(
        &txn.state.rules.frame,
        Frame::BattlefieldEntry { entry }
            if entry.resume == FrameLink(depth)
                && entry.land_player() == Some(play.chooser)
    );
    let mut remaining = play.remaining.clone();
    remaining.sort();
    remaining.dedup();
    let named = match &open_permit(txn, task)?.who {
        PermitHolder::Is(who) => !who.is_you() || play.chooser == owner.controller,
        PermitHolder::Owner => false,
    };
    if !named
        || remaining != play.remaining
        || !play
            .cast
            .iter()
            .all(|child| owner.cast_children.contains(child))
        || play.casting != (depth < txn.state.rules.frames.len() && !land_entry)
    {
        return Err("snapshot resolution play invariant".into());
    }
    if let SetExpr::Past {
        of: Past::Shown { var },
        ..
    } = &open_permit(txn, task)?.cards
        && !matches!(task.bindings.get(var), Some(Binding::Inspected { cards, .. })
            if play.remaining.iter().all(|card| cards.contains(card)))
    {
        return Err("snapshot resolution play pool invariant".into());
    }
    Ok(())
}
