//! Zone-change replacement before commit. Automatic destination changes read
//! the prior incarnation. Regeneration replaces destruction before any
//! replacement of the contained move. The group authenticates destruction
//! shields against its common prior and commits once (CR 614.1a, 614.5,
//! 616.1g, 701.8, 701.19, 702.84a). The move records its original destination.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "completion", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupFinish {
    Instruction {
        frame: Resolving,
        result: GroupResult,
    },
    Cleanup,
    /// CR 701.21a: an evaluated kernel sacrifice; its saved task resumes
    /// with the permanents actually sacrificed.
    Kernel {
        resume: FrameLink,
    },
    StateBased {
        resume: FrameLink,
        checked: Vec<ObjectId>,
        kept: Vec<ObjectId>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupResult {
    Effect,
    ActualEffect,
    DestroySet,
    Sacrifice { player: PlayerId },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneChangeGroup {
    pub(super) finish: GroupFinish,
    cause: BatchCause,
    group: EventGroup,
    pub(super) shields: Vec<regeneration::ShieldMember>,
}

impl GroupFinish {
    pub(super) fn frame_mut(&mut self) -> Option<&mut Resolving> {
        match self {
            Self::Instruction { frame, .. } => Some(frame),
            _ => None,
        }
    }
    fn complete(self, game: &mut RulesTxn, batch: Option<&CommittedBatch>) -> Result<(), String> {
        let occurrences = batch.map_or(&[][..], |b| b.occurrences.as_slice());
        let single = batch.and_then(|b| b.result(&[]));
        match self {
            Self::Cleanup => game.rules_mut().frame = Frame::CleanupClear,
            Self::Kernel { resume } => return game.finish_kernel_moves(resume, batch),
            Self::StateBased {
                resume, checked, ..
            } => {
                game.consume_checked_deathtouch(&checked)?;
                if matches!(game.state.rules.frame, Frame::ZoneChangeGroup { .. }) {
                    game.rules_mut().frame = game.saved_frame(resume)?.clone();
                }
                if let Some(batch) = batch
                    && game.finish_committed_player_losses(batch)?
                {
                    return Ok(());
                }
                game.rules_mut().frame = game.saved_frame(resume)?.clone();
            }
            Self::Instruction { frame, result } => {
                let outcome = match result {
                    GroupResult::DestroySet => {
                        let mut movements = vec![];
                        let mut destroyed_creatures = 0;
                        for r in occurrences {
                            if let EventFacts {
                                movement: Some(movement),
                                ..
                            } = &r.actual
                            {
                                if r.before.objects.iter().any(|o| {
                                    o.object == movement.previous
                                        && o.characteristics.has_type(CardKind::Creature)
                                }) {
                                    destroyed_creatures += 1;
                                }
                                movements.push(movement.clone());
                            }
                        }
                        InstructionOutcome::SetMoved {
                            movements,
                            destroyed_creatures,
                        }
                    }
                    GroupResult::Sacrifice { player } => {
                        let movement = match single {
                            Some(EventFacts {
                                movements,
                                action: Some(ZoneAction::Sacrifice { player: actor }),
                                ..
                            }) if *actor == player => {
                                let [movement] = movements.as_slice() else {
                                    return Err("missing sacrificed permanent".into());
                                };
                                Some(movement.clone())
                            }
                            None if occurrences.is_empty() => None,
                            _ => return Err("unexpected sacrifice result".into()),
                        };
                        if movement.is_some() {
                            let entry = game.entry(frame.stack_id)?;
                            if let Some(Instruction::Kernel {
                                node: mtg_contracts::kir::Node::SacrificeForTappedReturn { .. },
                                source_block,
                            }) = game
                                .program_for(entry)?
                                .instructions
                                .get(frame.cursor as usize)
                            {
                                return game.return_announced_creatures(frame, *source_block);
                            }
                        }
                        InstructionOutcome::Sacrificed { player, movement }
                    }
                    GroupResult::ActualEffect => InstructionOutcome::Effect {
                        actual: single.cloned(),
                    },
                    GroupResult::Effect => InstructionOutcome::Effect { actual: None },
                };
                return game.finish_instruction(frame, outcome);
            }
        }
        Ok(())
    }
}

impl ZoneChangeGroup {
    pub(super) fn leaves(group: &EventGroup) -> Result<&[ProposedEvent], String> {
        match group {
            EventGroup::Occurrence { proposed } => Ok(std::slice::from_ref(proposed)),
            EventGroup::Simultaneous { occurrences } => Ok(occurrences),
            EventGroup::Ordered { .. } => Err("replacement wave must have one common prior".into()),
        }
    }

    fn object(event: &ProposedEvent) -> Option<ObjectId> {
        match event {
            ProposedEvent::Sacrifice { object, .. }
            | ProposedEvent::DiscardCard { object, .. }
            | ProposedEvent::Move { object, .. }
            | ProposedEvent::DestroyPermanent { object }
            | ProposedEvent::DestroyCreature { object }
            | ProposedEvent::StateBasedGraveyard { object, .. }
            | ProposedEvent::CeaseToken { object }
            | ProposedEvent::CeaseSpellCopy { object }
            | ProposedEvent::Attach { object, .. } => Some(*object),
            _ => None,
        }
    }
    pub(super) fn validate(&self, game: &RulesTxn) -> Result<(), String> {
        let leaves = Self::leaves(&self.group)?;
        let limit = game.event_group_limit();
        if leaves.len() > limit || self.shields.len() > limit {
            return Err("zone change group retention bounds".into());
        }
        let mut seen = BTreeSet::new();
        for event in leaves {
            if matches!(self.finish, GroupFinish::StateBased { .. })
                && let ProposedEvent::Sacrifice { object, .. } = event
                && game.saga_sacrifice(game.current(*object)?, None)?.as_ref() != Some(event)
            {
                return Err("retained state-based sacrifice requires a finished Saga".into());
            }
            if let Some(object) = Self::object(event)
                && !seen.insert(object)
            {
                return Err("duplicate object in retained wave".into());
            }
        }
        let expected_shields = game.regeneration_members(&self.group, &self.finish)?;
        if self.shields != expected_shields {
            return Err("regeneration wave member invariant".into());
        }
        let producing = match &self.finish {
            GroupFinish::Kernel { resume } => game.validate_kernel_moves(&self.cause, leaves, *resume)?,
            GroupFinish::Instruction { frame, result } => {
                game.validate_resolving(frame)?;
                let entry = game.entry(frame.stack_id)?;
                let i = game.program_for(entry)?.instructions.get(frame.cursor as usize).ok_or("missing retained instruction")?;
                let kind = match result {
                    GroupResult::Effect => game.target_destroy_domain(entry, i)? == Some(TargetDomain::BattlefieldCreature),
                    GroupResult::ActualEffect => game.target_destroy_domain(entry, i)? == Some(TargetDomain::BattlefieldPermanent),
                    GroupResult::DestroySet => matches!(i, kernel!(Destroy {what: mtg_contracts::kir::SetExpr::Matching {..} | mtg_contracts::kir::SetExpr::Targets {..}, ..}) | Instruction::Kernel { node: mtg_contracts::kir::Node::RemoveTargets { removal: mtg_contracts::kir::GroupRemoval::Destroy, .. }, .. }),
                    GroupResult::Sacrifice {player} if matches!(i, Instruction::Kernel { node: mtg_contracts::kir::Node::SacrificeForTappedReturn { .. }, .. }) => *player == entry.controller,
                    GroupResult::Sacrifice {..} => false,
                };
                kind && self.cause == game.instruction_cause(frame,i.source_block())? && leaves.iter().all(|e| match (i,e) {
                    (i,ProposedEvent::DestroyPermanent {object}) if i.target_destroy().is_some() => i.target_destroy().is_some_and(|(slot,..)| game.bound_object_target(entry,slot as usize) == Some(object) && frame.legal_targets.get(slot as usize) == Some(&true)),
                    (i,ProposedEvent::DestroyCreature {object}) if i.target_destroy().is_some() => i.target_destroy().is_some_and(|(slot,..)| entry.targets.get(slot as usize) == Some(object) && frame.legal_targets.get(slot as usize) == Some(&true)),
                    (kernel!(Destroy {what: mtg_contracts::kir::SetExpr::Matching {..}, ..}),ProposedEvent::DestroyPermanent {..}) => true,
                    (kernel!(Destroy {what: mtg_contracts::kir::SetExpr::Targets { slots }, ..}), ProposedEvent::DestroyPermanent {object}) => game.legal_kernel_object_targets(frame, slots).is_ok_and(|targets| targets.contains(object)),
                    // CR 608.2b: a group destroys only its legal announced members.
                    (Instruction::Kernel { node: mtg_contracts::kir::Node::RemoveTargets { removal: mtg_contracts::kir::GroupRemoval::Destroy, .. }, .. },ProposedEvent::DestroyPermanent {object}) => entry.targets.iter().zip(&frame.legal_targets).any(|(target, legal)| target == object && *legal),
                    (_,ProposedEvent::Sacrifice {player,..}) => matches!(result, GroupResult::Sacrifice {player:p} if p == player),
                    _ => false,
                })
            }
            GroupFinish::Cleanup => {
                self.cause == BatchCause::Cleanup && leaves.iter().all(|e| {
                    matches!(e, ProposedEvent::DiscardCard { object, player }
                        if *player == game.state.rules.turn_owner && game.zone(*object) == Some(Zone::Hand { owner: *player }))
                })
            }
            GroupFinish::StateBased {resume,checked,..} => self.cause == BatchCause::StateBased && matches!(game.saved_frame(*resume)?, Frame::Stabilize {changed:true,..}) && checked.windows(2).all(|w| w[0] < w[1]) && leaves.iter().all(|e| matches!(e, ProposedEvent::StateBasedGraveyard {..} | ProposedEvent::Move {destination: Zone::Graveyard {..},..} | ProposedEvent::CeaseToken {..} | ProposedEvent::CeaseSpellCopy {..} | ProposedEvent::Attach {target:None,..} | ProposedEvent::Lose {..} | ProposedEvent::RemoveCounters {..} | ProposedEvent::Sacrifice {..})),
        };
        if !producing {
            return Err("zone change group producer mismatch".into());
        }
        Ok(())
    }

    fn authorize(&self, game: &RulesTxn, group: &EventGroup) -> Result<(), String> {
        if group != &self.group {
            return Err("zone change group preparation mismatch".into());
        }
        self.validate(game)
    }
}

impl RulesTxn {
    /// CR 614.1a, 614.6, 702.84a: settle the destination on the proposed
    /// member's prior incarnation. Command-zone replacement may already
    /// have been chosen by the commander owner (CR 903.9b, 616.1).
    pub(super) fn zone_redirect(
        &self,
        object: ObjectId,
        destination: Zone,
    ) -> Result<Option<ZoneRedirect>, String> {
        let prior = self.current(object)?;
        if prior.zone != Zone::Battlefield {
            return Ok(None);
        }
        let effect = if matches!(destination, Zone::Graveyard { .. }) {
            self.state.rules.effects.iter().find(|effect| {
                matches!(&effect.kind, ResolvedEffectKind::ExileDamaged { targets } if targets.contains(&object))
            }).map(|effect| effect.id)
        } else {
            None
        };
        let exile_on_leave = prior.exile_on_leave
            && !matches!(
                destination,
                Zone::Battlefield | Zone::Exile | Zone::Command { .. }
            );
        Ok(
            (exile_on_leave || effect.is_some()).then_some(ZoneRedirect {
                proposed_destination: destination,
                destination: Zone::Exile,
                effect,
            }),
        )
    }

    pub(super) fn complete_zone_change_group(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        finish: GroupFinish,
    ) -> Result<(), String> {
        let leaves = ZoneChangeGroup::leaves(&group)?;
        if leaves.len() > self.event_group_limit() {
            return Err(self.capacity_error(RuleFault::EventGroupCapacityExceeded {
                requested: leaves.len(),
                capacity: self.event_group_limit(),
            }));
        }
        let shields = self.regeneration_members(&group, &finish)?;
        if shields.is_empty() {
            let batch = self.commit_batch(cause, group)?;
            return finish.complete(self, Some(&batch));
        }
        self.rules_mut().frame = Frame::ZoneChangeGroup {
            tx: Box::new(ZoneChangeGroup {
                finish,
                cause,
                group,
                shields,
            }),
        };
        Ok(())
    }

    // A concession can interleave before the group commits (CR 104.3a,
    // 800.4a). Recheck the proposed members and their shields.
    pub(super) fn revalidate_zone_change_departure(&mut self) -> Result<(), String> {
        let Frame::ZoneChangeGroup { tx } = &self.state.rules.frame else {
            return Ok(());
        };
        let mut tx = tx.clone();
        let mut aura_sbas = vec![];
        let mut legend_moves = BTreeSet::new();
        if let GroupFinish::StateBased { kept, .. } = &tx.finish {
            self.attachment_sbas(&mut aura_sbas)?;
            for group in self.legend_groups()? {
                let kept_here = group.iter().filter(|o| kept.contains(o)).count();
                if kept_here == 1 {
                    legend_moves.extend(group.into_iter().filter(|o| !kept.contains(o)));
                }
            }
        }
        let mut leaves = vec![];
        for event in ZoneChangeGroup::leaves(&tx.group)? {
            let keep = match event {
                ProposedEvent::Sacrifice { object, .. }
                    if matches!(tx.finish, GroupFinish::StateBased { .. }) =>
                {
                    if let Ok(o) = self.current(*object) {
                        self.saga_sacrifice(o, None)?.as_ref() == Some(event)
                    } else {
                        false
                    }
                }
                ProposedEvent::Sacrifice { object, player } => {
                    self.current(*object).is_ok_and(|o| {
                        o.present_on_battlefield()
                            && o.controller == *player
                            && self.is_live(*player)
                    })
                }
                ProposedEvent::DiscardCard { object, player } => {
                    self.zone(*object) == Some(Zone::Hand { owner: *player })
                        && self.is_live(*player)
                }
                ProposedEvent::DestroyCreature { object } => {
                    self.is_battlefield_creature(*object)?
                }
                ProposedEvent::DestroyPermanent { object } => self
                    .current(*object)
                    .is_ok_and(|o| o.present_on_battlefield()),
                ProposedEvent::StateBasedGraveyard { object, reason } => {
                    self.creature_sba_reason(*object)? == Some(*reason)
                }
                ProposedEvent::Move { object, .. } => {
                    aura_sbas.contains(event) || legend_moves.contains(object)
                }
                ProposedEvent::Attach { .. } => aura_sbas.contains(event),
                ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseSpellCopy { object } => {
                    self.current(*object)
                        .is_ok_and(|o| self.cessation(o).as_ref() == Some(event))
                }
                ProposedEvent::Lose { player, .. } => self.is_live(*player),
                ProposedEvent::RemoveCounters { object, .. } => self
                    .current(*object)
                    .is_ok_and(|o| Self::annihilation(o).as_ref() == Some(event)),
                _ => return Err("unsupported retained zone change group leaf".into()),
            };
            if keep {
                leaves.push(event.clone());
            }
        }
        let next_group = if matches!(tx.group, EventGroup::Occurrence { .. }) && leaves.len() == 1 {
            EventGroup::Occurrence {
                proposed: leaves.remove(0),
            }
        } else {
            EventGroup::Simultaneous {
                occurrences: leaves,
            }
        };
        let shields = self.regeneration_members(&next_group, &tx.finish)?;
        if tx.group != next_group || tx.shields != shields {
            self.rules_mut().pending = None;
        }
        tx.group = next_group;
        tx.shields = shields;
        self.rules_mut().frame = Frame::ZoneChangeGroup { tx };
        Ok(())
    }

    // Only the matching complete group and cause obtain this ephemeral proof.
    pub(super) fn prepare_zone_change_batch(
        &self,
        cause: &BatchCause,
        group: &EventGroup,
    ) -> Result<Option<&[regeneration::ShieldMember]>, String> {
        let Frame::ZoneChangeGroup { tx } = &self.state.rules.frame else {
            return Ok(None);
        };
        if cause != &tx.cause {
            return Ok(None);
        }
        tx.authorize(self, group)?;
        Ok(Some(&tx.shields))
    }

    pub(super) fn zone_change_charge(&self) -> usize {
        let frame = frame::retained_effect_frame(&self.state.rules.frames, &self.state.rules.frame);
        if matches!(frame, Frame::ZoneChangeGroup { .. }) {
            stored_history::payload_charge(frame)
        } else {
            0
        }
    }

    pub(super) fn validate_zone_change_group(&self) -> Result<(), String> {
        if let Frame::ZoneChangeGroup { tx } =
            frame::retained_effect_frame(&self.state.rules.frames, &self.state.rules.frame)
        {
            tx.validate(self)?;
        }
        Ok(())
    }

    pub(super) fn zone_change_group_step(
        &mut self,
        tx: Box<ZoneChangeGroup>,
    ) -> Result<(), String> {
        let batch = if ZoneChangeGroup::leaves(&tx.group)?.is_empty() {
            None
        } else {
            Some(self.commit_batch(tx.cause.clone(), tx.group)?)
        };
        tx.finish.complete(self, batch.as_ref())
    }
}
