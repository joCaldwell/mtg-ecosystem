//! Settle a simultaneous proposal on one common prior (CR 616.1, 700.1).
//! A pending batch keeps its proposal and producer across a rule boundary.
//! It revalidates on departure, then uses the same atomic commit as a batch
//! that did not need to suspend.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Node, Ref, SetExpr, Verb};

/// Permission derived from the checked producer of a retained destruction.
#[derive(Clone, Copy)]
pub(super) struct RegenerationPermission {
    allowed: bool,
}

impl RegenerationPermission {
    pub(super) fn allows(self) -> bool {
        self.allowed
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "completion", rename_all = "snake_case", deny_unknown_fields)]
pub enum BatchCompletion {
    /// CR 701.8: resume destruction with the movements that actually settled.
    Instruction { frame: Resolving },
    StateBased {
        resume: FrameLink,
        checked: Vec<ObjectId>,
        kept: Vec<ObjectId>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingBatch {
    pub(super) completion: BatchCompletion,
    cause: BatchCause,
    occurrences: Vec<ProposedEvent>,
}

impl BatchCompletion {
    pub(super) fn frame_mut(&mut self) -> Option<&mut Resolving> {
        match self {
            Self::Instruction { frame, .. } => Some(frame),
            _ => None,
        }
    }

    fn complete(self, game: &mut RulesTxn, batch: Option<&CommittedBatch>) -> Result<(), String> {
        let occurrences = batch.map_or(&[][..], |b| b.occurrences.as_slice());
        match self {
            Self::StateBased {
                resume, checked, ..
            } => {
                game.consume_checked_deathtouch(&checked)?;
                if matches!(game.state.rules.frame, Frame::SettleBatch { .. }) {
                    game.rules_mut().frame = game.saved_frame(resume)?.clone();
                }
                if let Some(batch) = batch
                    && game.finish_committed_player_losses(batch)?
                {
                    return Ok(());
                }
                game.rules_mut().frame = game.saved_frame(resume)?.clone();
            }
            Self::Instruction { frame } => {
                let mut movements = vec![];
                let mut destroyed_creatures = 0;
                for occurrence in occurrences {
                    let Some(movement) = &occurrence.actual.movement else {
                        continue;
                    };
                    if occurrence.before.objects.iter().any(|o| {
                        o.object == movement.previous
                            && o.characteristics.has_type(CardKind::Creature)
                    }) {
                        destroyed_creatures += 1;
                    }
                    movements.push(movement.clone());
                }
                return game.finish_instruction(
                    frame,
                    InstructionOutcome::SetMoved {
                        movements,
                        destroyed_creatures,
                    },
                );
            }
        }
        Ok(())
    }
}

impl PendingBatch {
    fn object(event: &ProposedEvent) -> Option<ObjectId> {
        match event {
            ProposedEvent::Sacrifice { object, .. }
            | ProposedEvent::Move { object, .. }
            | ProposedEvent::DestroyPermanent { object }
            | ProposedEvent::StateBasedGraveyard { object, .. }
            | ProposedEvent::CeaseToken { object }
            | ProposedEvent::CeaseSpellCopy { object }
            | ProposedEvent::Attach { object, .. } => Some(*object),
            _ => None,
        }
    }
    fn authorize(&self, game: &RulesTxn) -> Result<RegenerationPermission, String> {
        if self.occurrences.len() > game.event_group_limit() {
            return Err("event batch retention bounds".into());
        }
        let mut seen = BTreeSet::new();
        for event in &self.occurrences {
            if let Some(object) = Self::object(event)
                && !seen.insert(object)
            {
                return Err("duplicate object in retained wave".into());
            }
        }
        match &self.completion {
            BatchCompletion::Instruction { frame } => {
                game.validate_resolving(frame)?;
                let (node, block) = game.resolving_node(frame)?;
                let Node::Do(Verb::Destroy {
                    what,
                    regeneration_forbidden,
                }) = node
                else {
                    return Err("destruction batch requires a destruction instruction".into());
                };
                let targets = match what {
                    SetExpr::One {
                        object: Ref::Target { slot },
                    } => Some(game.legal_kernel_object_targets(frame, std::slice::from_ref(slot))?),
                    SetExpr::Targets { slots } => {
                        Some(game.legal_kernel_object_targets(frame, slots)?)
                    }
                    SetExpr::Matching { .. } => None,
                    _ => return Err("unsupported destruction batch operands".into()),
                };
                if self.cause != game.instruction_cause(frame, block)?
                    || !self.occurrences.iter().all(|event| {
                        matches!(event, ProposedEvent::DestroyPermanent { object }
                            if targets.as_ref().is_none_or(|ids| ids.contains(object)))
                    })
                {
                    return Err("event batch producer mismatch".into());
                }
                Ok(RegenerationPermission {
                    allowed: !regeneration_forbidden,
                })
            }
            BatchCompletion::StateBased {
                resume, checked, ..
            } => {
                if self.cause != BatchCause::StateBased
                    || !matches!(
                        game.saved_frame(*resume)?,
                        Frame::Stabilize { changed: true, .. }
                    )
                    || !checked.windows(2).all(|w| w[0] < w[1])
                {
                    return Err("event batch producer mismatch".into());
                }
                for event in &self.occurrences {
                    match event {
                        ProposedEvent::StateBasedGraveyard { .. }
                        | ProposedEvent::Move {
                            destination: Zone::Graveyard { .. },
                            ..
                        }
                        | ProposedEvent::CeaseToken { .. }
                        | ProposedEvent::CeaseSpellCopy { .. }
                        | ProposedEvent::Attach { target: None, .. }
                        | ProposedEvent::Lose { .. }
                        | ProposedEvent::RemoveCounters { .. } => {}
                        ProposedEvent::Sacrifice { object, .. }
                            if game.saga_sacrifice(game.current(*object)?, None)?.as_ref()
                                == Some(event) => {}
                        _ => return Err("event batch producer mismatch".into()),
                    }
                }
                Ok(RegenerationPermission { allowed: true })
            }
        }
    }

    fn commit(
        self,
        game: &mut RulesTxn,
        regeneration: Option<RegenerationPermission>,
    ) -> Result<(), String> {
        let batch = if self.occurrences.is_empty() {
            None
        } else {
            Some(game.commit_settled_batch(
                self.cause,
                EventGroup::Simultaneous {
                    occurrences: self.occurrences,
                },
                regeneration,
            )?)
        };
        self.completion.complete(game, batch.as_ref())
    }
}

impl RulesTxn {
    pub(super) fn settle_event_batch(
        &mut self,
        cause: BatchCause,
        occurrences: Vec<ProposedEvent>,
        completion: BatchCompletion,
    ) -> Result<(), String> {
        if occurrences.len() > self.event_group_limit() {
            return Err(self.capacity_error(RuleFault::EventGroupCapacityExceeded {
                requested: occurrences.len(),
                capacity: self.event_group_limit(),
            }));
        }
        let batch = PendingBatch {
            completion,
            cause,
            occurrences,
        };
        if !self.destruction_wave_has_shield(&batch.occurrences)? {
            return batch.commit(self, None);
        }
        self.rules_mut().frame = Frame::SettleBatch {
            batch: Box::new(batch),
        };
        Ok(())
    }

    // A concession can interleave before the group commits (CR 104.3a,
    // 800.4a). Recheck the proposed members. The eventual batch will use the
    // effects that still apply on its revalidated prior.
    pub(super) fn revalidate_pending_batch(&mut self) -> Result<(), String> {
        let Frame::SettleBatch { batch } = &self.state.rules.frame else {
            return Ok(());
        };
        let mut batch = batch.clone();
        let mut aura_sbas = vec![];
        let mut legend_moves = BTreeSet::new();
        if let BatchCompletion::StateBased { kept, .. } = &batch.completion {
            self.attachment_sbas(&mut aura_sbas)?;
            for group in self.legend_groups()? {
                let kept_here = group.iter().filter(|o| kept.contains(o)).count();
                if kept_here == 1 {
                    legend_moves.extend(group.into_iter().filter(|o| !kept.contains(o)));
                }
            }
        }
        let count = batch.occurrences.len();
        for event in std::mem::take(&mut batch.occurrences) {
            let keep = match &event {
                ProposedEvent::Sacrifice { object, .. } => {
                    if let Ok(o) = self.current(*object) {
                        self.saga_sacrifice(o, None)?.as_ref() == Some(&event)
                    } else {
                        false
                    }
                }
                ProposedEvent::DestroyPermanent { object } => self
                    .current(*object)
                    .is_ok_and(|o| o.present_on_battlefield()),
                ProposedEvent::StateBasedGraveyard { object, reason } => {
                    self.creature_sba_reason(*object)? == Some(*reason)
                }
                ProposedEvent::Move { object, .. } => {
                    aura_sbas.contains(&event) || legend_moves.contains(object)
                }
                ProposedEvent::Attach { .. } => aura_sbas.contains(&event),
                ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseSpellCopy { object } => {
                    self.current(*object)
                        .is_ok_and(|o| self.cessation(o).as_ref() == Some(&event))
                }
                ProposedEvent::Lose { player, .. } => self.is_live(*player),
                ProposedEvent::RemoveCounters { object, .. } => self
                    .current(*object)
                    .is_ok_and(|o| Self::annihilation(o).as_ref() == Some(&event)),
                _ => return Err("unsupported retained event batch leaf".into()),
            };
            if keep {
                batch.occurrences.push(event);
            }
        }
        if batch.occurrences.len() != count {
            self.rules_mut().pending = None;
        }
        self.rules_mut().frame = Frame::SettleBatch { batch };
        Ok(())
    }

    pub(super) fn pending_batch_charge(&self) -> usize {
        let frame = frame::retained_effect_frame(&self.state.rules.frames, &self.state.rules.frame);
        if matches!(frame, Frame::SettleBatch { .. }) {
            stored_history::payload_charge(frame)
        } else {
            0
        }
    }

    pub(super) fn validate_pending_batch(&self) -> Result<(), String> {
        if let Frame::SettleBatch { batch } =
            frame::retained_effect_frame(&self.state.rules.frames, &self.state.rules.frame)
        {
            batch.authorize(self)?;
        }
        Ok(())
    }

    pub(super) fn settle_pending_batch(&mut self, batch: PendingBatch) -> Result<(), String> {
        let permission = batch.authorize(self)?;
        batch.commit(self, Some(permission))
    }
}
