//! Settle a simultaneous proposal on one common prior (CR 616.1, 700.1).
//! Retained proposals include state-based waves, instruction destruction and
//! damage groups from combat, fights, mana riders and evaluated instructions.
//! A retained batch holds the proposal, checked producer and any selected
//! replacements until the shared atomic commit (CR 120.4, 615.7, 701.19).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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

#[derive(Clone, Copy)]
pub(super) enum SettlementAuthority {
    Regeneration(RegenerationPermission),
    Damage(DamagePermission),
}

#[derive(Clone, Copy)]
pub(super) struct DamagePermission(());

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "completion", rename_all = "snake_case", deny_unknown_fields)]
pub enum BatchCompletion {
    /// CR 701.8: resume destruction with the movements that actually settled.
    Instruction {
        frame: Resolving,
    },
    StateBased {
        resume: FrameLink,
        checked: Vec<ObjectId>,
        kept: Vec<ObjectId>,
    },
    Combat {
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        toughness_sources: BTreeSet<ObjectId>,
    },
    Fight {
        frame: Box<Resolving>,
    },
    Mana {
        activation: Box<ManaActivation>,
    },
    Evaluated {
        resume: FrameLink,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingBatch {
    pub(super) completion: BatchCompletion,
    pub(super) cause: BatchCause,
    pub(super) occurrences: Vec<ProposedEvent>,
}

impl BatchCompletion {
    pub(super) fn frame_mut(&mut self) -> Option<&mut Resolving> {
        match self {
            Self::Instruction { frame, .. } => Some(frame),
            Self::Fight { frame } => Some(frame),
            _ => None,
        }
    }

    fn complete(
        self,
        game: &mut RulesTxn,
        batch: Option<&CommittedBatch>,
        journal: Option<&ActualJournal>,
    ) -> Result<(), String> {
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
            Self::Instruction { frame } => return game.finish_destruction(frame, batch),
            Self::Combat { .. } => game.grant_turn_priority()?,
            Self::Fight { frame } => {
                let [receipt] = occurrences else {
                    return Err("fight requires one damage receipt".into());
                };
                game.finish_instruction(
                    *frame,
                    InstructionOutcome::Damage {
                        actual: Some(receipt.actual.clone()),
                    },
                )?;
            }
            Self::Mana { activation } => game.resume_mana_riders(*activation)?,
            Self::Evaluated { resume } => game.complete_evaluated_damage(
                resume,
                batch.ok_or("missing evaluated damage batch")?,
                journal.ok_or("missing evaluated damage actuals")?,
            )?,
        }
        Ok(())
    }
}

impl PendingBatch {
    pub fn damage(&self) -> Option<&DamageGroup> {
        match self.occurrences.as_slice() {
            [ProposedEvent::Damage { group }] => Some(group),
            _ => None,
        }
    }

    pub fn damage_mut(&mut self) -> Option<&mut DamageGroup> {
        match self.occurrences.as_mut_slice() {
            [ProposedEvent::Damage { group }] => Some(group),
            _ => None,
        }
    }

    fn object(event: &ProposedEvent) -> Option<ObjectId> {
        match event {
            ProposedEvent::Sacrifice { object, .. }
            | ProposedEvent::Move { object, .. }
            | ProposedEvent::DestroyPermanent { object }
            | ProposedEvent::StateBasedGraveyard { object, .. }
            | ProposedEvent::CeaseToken { object }
            | ProposedEvent::CeaseCopy { object }
            | ProposedEvent::Attach { object, .. } => Some(*object),
            _ => None,
        }
    }
    fn authorize(&self, game: &RulesTxn) -> Result<SettlementAuthority, String> {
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
                // A union admits the members its parts name (CR 608.2c);
                // any filter part leaves membership to the filter.
                let mut targets = Some(Vec::new());
                for part in what.parts() {
                    let named = match part {
                        SetExpr::One {
                            object: Ref::Source,
                        } => Some(vec![game.entry(frame.stack_id)?.source_id()?]),
                        SetExpr::One {
                            object: Ref::Target { slot, member },
                        } => Some(
                            (frame.legal_object(
                                game.entry(frame.stack_id)?,
                                TargetUse::of(slot, member),
                            ))
                            .into_iter()
                            .collect(),
                        ),
                        SetExpr::Targets { slots } => {
                            Some(game.legal_kernel_object_targets(frame, slots)?)
                        }
                        SetExpr::Matching { .. } => None,
                        // CR 608.2h: the host, the event's object or an
                        // earlier choice, read as the instruction reads it.
                        part => Some(game.instruction_objects(frame, part)?),
                    };
                    targets = targets.zip(named).map(|(mut ids, named)| {
                        ids.extend(named);
                        ids
                    });
                }
                if self.cause != game.instruction_cause(frame, block)?
                    || !self.occurrences.iter().all(|event| {
                        matches!(event, ProposedEvent::DestroyPermanent { object }
                            if targets.as_ref().is_none_or(|ids| ids.contains(object)))
                    })
                {
                    return Err("event batch producer mismatch".into());
                }
                Ok(SettlementAuthority::Regeneration(RegenerationPermission {
                    allowed: !regeneration_forbidden,
                }))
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
                        | ProposedEvent::CeaseCopy { .. }
                        | ProposedEvent::Attach { target: None, .. }
                        | ProposedEvent::Lose { .. }
                        | ProposedEvent::RemoveCounters { .. } => {}
                        ProposedEvent::Sacrifice { object, .. }
                            if game.saga_sacrifice(game.current(*object)?, None)?.as_ref()
                                == Some(event) => {}
                        _ => return Err("event batch producer mismatch".into()),
                    }
                }
                Ok(SettlementAuthority::Regeneration(RegenerationPermission {
                    allowed: true,
                }))
            }
            completion => {
                let damage = self
                    .damage()
                    .ok_or("missing simultaneous damage proposal")?;
                game.validate_damage_group(damage)?;
                match (damage.kind, completion) {
                    (DamageKind::Combat, BatchCompletion::Combat { toughness_sources })
                        if self.cause == BatchCause::Combat =>
                    {
                        let mut assigned = BTreeMap::<_, (Quantity, _)>::new();
                        for hit in &damage.entries {
                            let entry = assigned
                                .entry(hit.source.object)
                                .or_insert_with(|| (Quantity::zero(), &hit.source));
                            entry.0.add(&hit.original_amount);
                        }
                        if toughness_sources
                            .iter()
                            .any(|source| !assigned.contains_key(source))
                            || assigned.into_iter().any(|(source, (total, facts))| {
                                let stats = &facts.characteristics;
                                let characteristic = if toughness_sources.contains(&source) {
                                    &stats.toughness
                                } else {
                                    &stats.power
                                };
                                characteristic.as_ref() != Some(&total)
                            })
                        {
                            return Err("invalid frozen combat assignment total".into());
                        }
                    }
                    (DamageKind::Noncombat, BatchCompletion::Fight { frame }) => {
                        game.validate_resolving(frame)?;
                        let instruction = game
                            .program_for(game.entry(frame.stack_id)?)?
                            .instructions
                            .get(frame.cursor as usize)
                            .ok_or("missing fight instruction")?;
                        let kernel!(Fight { first, second }) = instruction.verb() else {
                            return Err("fight batch requires a fight instruction".into());
                        };
                        game.validate_fight_damage(
                            damage,
                            &self.cause,
                            frame,
                            first,
                            second,
                            instruction.source_block(),
                        )?;
                    }
                    (DamageKind::Noncombat, BatchCompletion::Mana { activation }) => {
                        game.validate_mana_rider_damage(damage, &self.cause, activation)?;
                    }
                    (DamageKind::Noncombat, BatchCompletion::Evaluated { resume }) => {
                        game.validate_evaluated_damage(damage, &self.cause, *resume)?;
                    }
                    _ => return Err("wrong damage batch completion".into()),
                }
                Ok(SettlementAuthority::Damage(DamagePermission(())))
            }
        }
    }

    fn commit(
        self,
        game: &mut RulesTxn,
        authority: Option<SettlementAuthority>,
    ) -> Result<(), String> {
        // CR 615.5: read before the event consumes the shields that apply.
        let bodies = match self.damage() {
            Some(damage) => replacement::body::damage_bodies(game, damage)?,
            None => vec![],
        };
        let group = if self.damage().is_some() {
            EventGroup::Occurrence {
                proposed: self
                    .occurrences
                    .into_iter()
                    .next()
                    .ok_or("missing damage proposal")?,
            }
        } else if self.occurrences.is_empty() {
            return self.completion.complete(game, None, None);
        } else {
            EventGroup::Simultaneous {
                occurrences: self.occurrences,
            }
        };
        if matches!(self.completion, BatchCompletion::Evaluated { .. }) {
            let (batch, journal) = game.with_actual_journal(|game| {
                game.commit_settled_batch(self.cause, group, authority)
            })?;
            replacement::body::queue(game, bodies)?;
            self.completion.complete(game, Some(&batch), Some(&journal))
        } else {
            let batch = game.commit_settled_batch(self.cause, group, authority)?;
            replacement::body::queue(game, bodies)?;
            self.completion.complete(game, Some(&batch), None)
        }
    }

    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn commit_damage_fixture(
        &self,
        game: &mut RulesTxn,
    ) -> Result<CommittedBatch, String> {
        let damage = self.damage().ok_or("missing damage proposal")?;
        let authority = self.authorize(game)?;
        if game.damage_offer(damage)?.is_some() {
            return Err("incomplete damage transformation".into());
        }
        game.commit_settled_batch(
            self.cause.clone(),
            EventGroup::Occurrence {
                proposed: self.occurrences[0].clone(),
            },
            Some(authority),
        )
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn propose_damage(
        &mut self,
        kind: DamageKind,
        entries: Vec<PreparedDamage>,
        cause: BatchCause,
        completion: BatchCompletion,
    ) -> Result<(), String> {
        propose_damage(self, kind, entries, cause, completion)
    }

    #[inline]
    pub(crate) fn pending_damage(&self) -> Result<&DamageGroup, String> {
        pending_damage(self)
    }

    #[inline]
    pub(super) fn settlement_decision(
        &self,
        batch: &PendingBatch,
    ) -> Result<Option<Decision<Rules>>, String> {
        settlement_decision(self, batch)
    }

    #[inline]
    pub(super) fn settle_event_batch(
        &mut self,
        cause: BatchCause,
        occurrences: Vec<ProposedEvent>,
        completion: BatchCompletion,
    ) -> Result<(), String> {
        settle_event_batch(self, cause, occurrences, completion)
    }

    // A concession can interleave before the group commits (CR 104.3a,
    // 800.4a). Recheck the proposed members. The eventual batch will use the
    // effects that still apply on its revalidated prior.
    #[inline]
    pub(super) fn revalidate_pending_batch(&mut self) -> Result<(), String> {
        revalidate_pending_batch(self)
    }

    #[inline]
    pub(super) fn pending_batch_charge(&self) -> usize {
        pending_batch_charge(self)
    }

    #[inline]
    pub(super) fn validate_pending_batch(&self) -> Result<(), String> {
        validate_pending_batch(self)
    }

    #[inline]
    pub(super) fn settle_pending_batch(&mut self, batch: PendingBatch) -> Result<(), String> {
        settle_pending_batch(self, batch)
    }
}

fn propose_damage(
    txn: &mut RulesTxn,
    kind: DamageKind,
    entries: Vec<PreparedDamage>,
    cause: BatchCause,
    completion: BatchCompletion,
) -> Result<(), String> {
    if entries.len() > txn.damage_limit() {
        return Err(txn.capacity_error(RuleFault::DamageCapacityExceeded {
            capacity: txn.damage_limit(),
            requested: entries.len(),
        }));
    }
    if entries.is_empty() || entries.iter().any(|hit| hit.amount <= Quantity::zero()) {
        return Err("invalid prepared damage group".into());
    }
    let id = txn.state.rules.next_damage_transaction_id;
    txn.rules_mut().next_damage_transaction_id =
        id.checked_add(1).ok_or("damage identity limit")?;
    txn.settle_event_batch(
        cause,
        vec![ProposedEvent::Damage {
            group: Box::new(DamageGroup {
                id: DamageTransactionId(id),
                kind,
                entries,
                applications: vec![],
            }),
        }],
        completion,
    )
}
fn pending_damage(txn: &RulesTxn) -> Result<&DamageGroup, String> {
    if let Frame::SettleBatch { batch } = &txn.state.rules.frame
        && let Some(damage) = batch.damage()
    {
        return Ok(damage);
    }
    Err("missing retained damage proposal".into())
}
fn settlement_decision(
    txn: &RulesTxn,
    batch: &PendingBatch,
) -> Result<Option<Decision<Rules>>, String> {
    let Some(group) = batch.damage() else {
        return Ok(None);
    };
    let Some((player, recipient, pairs)) = txn.damage_offer(group)? else {
        return Ok(None);
    };
    if txn.automatic_damage_pair(&pairs) {
        return Ok(None);
    }
    Ok(Some(
        txn.pick(
            player,
            Reason::Replacement {
                affected: Some(recipient),
            },
            pairs
                .into_iter()
                .map(|pair| Candidate::Replacement {
                    choice: ReplacementOption::Damage {
                        effect: pair.effect,
                        damage: pair.damage,
                    },
                })
                .collect(),
            1,
            1,
        ),
    ))
}
fn settle_event_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    occurrences: Vec<ProposedEvent>,
    completion: BatchCompletion,
) -> Result<(), String> {
    if occurrences.len() > txn.event_group_limit() {
        return Err(txn.capacity_error(RuleFault::EventGroupCapacityExceeded {
            requested: occurrences.len(),
            capacity: txn.event_group_limit(),
        }));
    }
    let batch = PendingBatch {
        completion,
        cause,
        occurrences,
    };
    if batch.damage().is_none() && !txn.destruction_wave_is_replaceable(&batch.occurrences)? {
        return batch.commit(txn, None);
    }
    txn.rules_mut().frame = Frame::SettleBatch {
        batch: Box::new(batch),
    };
    Ok(())
}
fn revalidate_pending_batch(txn: &mut RulesTxn) -> Result<(), String> {
    // A wave waiting under its own replacement choice loses the same
    // members; the choice itself is revalidated by its own frame.
    let waiting = match &txn.state.rules.frame {
        Frame::ReplacementOrder { order } => Some(order.resume),
        _ => None,
    };
    let frame = match waiting {
        Some(resume) => txn.saved_frame(resume)?,
        None => &txn.state.rules.frame,
    };
    let Frame::SettleBatch { batch } = frame else {
        return Ok(());
    };
    if batch.damage().is_some() {
        if waiting.is_some() {
            return Ok(());
        }
        if txn
            .state
            .rules
            .pending
            .as_ref()
            .is_some_and(|input| txn.validate_pending(input).is_err())
        {
            txn.rules_mut().pending = None;
        }
        return Ok(());
    }
    let mut batch = batch.clone();
    let mut aura_sbas = vec![];
    let mut legend_moves = BTreeSet::new();
    if let BatchCompletion::StateBased { kept, .. } = &batch.completion {
        txn.attachment_sbas(&mut aura_sbas)?;
        for group in txn.legend_groups()? {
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
                if let Ok(o) = txn.current(*object) {
                    txn.saga_sacrifice(o, None)?.as_ref() == Some(&event)
                } else {
                    false
                }
            }
            ProposedEvent::DestroyPermanent { object } => txn
                .current(*object)
                .is_ok_and(|o| o.present_on_battlefield()),
            ProposedEvent::StateBasedGraveyard { object, reason } => {
                txn.creature_sba_reason(*object)? == Some(*reason)
            }
            ProposedEvent::Move { object, .. } => {
                aura_sbas.contains(&event) || legend_moves.contains(object)
            }
            ProposedEvent::Attach { .. } => aura_sbas.contains(&event),
            ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseCopy { object } => txn
                .current(*object)
                .is_ok_and(|o| txn.cessation(o).as_ref() == Some(&event)),
            ProposedEvent::Lose { player, .. } => txn.is_live(*player),
            ProposedEvent::RemoveCounters { object, .. } => txn
                .current(*object)
                .is_ok_and(|o| RulesTxn::annihilation(o).as_ref() == Some(&event)),
            _ => return Err("unsupported retained event batch leaf".into()),
        };
        if keep {
            batch.occurrences.push(event);
        }
    }
    let changed = batch.occurrences.len() != count;
    let frame = Frame::SettleBatch { batch };
    if let Some(resume) = waiting {
        *txn.saved_frame_mut(resume)? = frame;
        return Ok(());
    }
    if changed {
        txn.rules_mut().pending = None;
    }
    txn.rules_mut().frame = frame;
    Ok(())
}
fn pending_batch_charge(txn: &RulesTxn) -> usize {
    txn.state
        .rules
        .all_frames()
        .filter(|frame| matches!(frame, Frame::SettleBatch { .. }))
        .map(stored_history::payload_charge)
        .fold(0, usize::saturating_add)
}
fn validate_pending_batch(txn: &RulesTxn) -> Result<(), String> {
    for frame in txn
        .state
        .rules
        .frames
        .iter()
        .chain(std::iter::once(&txn.state.rules.frame))
    {
        if let Frame::SettleBatch { batch } = frame {
            batch.authorize(txn)?;
        }
    }
    Ok(())
}
fn settle_pending_batch(txn: &mut RulesTxn, mut batch: PendingBatch) -> Result<(), String> {
    let authority = batch.authorize(txn)?;
    if let Some(damage) = batch.damage_mut()
        && let Some((_, _, pairs)) = txn.damage_offer(damage)?
    {
        let automatic = txn.automatic_damage_pair(&pairs);
        let input = txn.rules_mut().pending.take();
        let mut pairs = pairs;
        if automatic
            && txn
                .damage_application(damage, &pairs[0])?
                .is_some_and(|application| application.recipient_after.is_some())
        {
            // CR 615.7: settle simultaneous redirects together before an
            // ordinary shield at the new destination can select a member.
            pairs.sort_unstable_by_key(|pair| pair.damage);
        } else {
            let pair = replacement::next_replacement(
                pairs,
                &[],
                |pair| pair.clone(),
                |pairs| {
                    if automatic {
                        return Ok(0);
                    }
                    let Some(Candidate::Replacement {
                        choice: ReplacementOption::Damage { effect, damage },
                    }) = input.as_ref().map(|input| input.one()).transpose()?
                    else {
                        return Err("missing damage replacement choice".into());
                    };
                    pairs
                        .iter()
                        .position(|pair| pair.effect == *effect && pair.damage == *damage)
                        .ok_or_else(|| "invalid damage replacement choice".into())
                },
            )?
            .ok_or("empty damage replacement offer")?;
            pairs = vec![pair];
        }
        for pair in pairs {
            let application = txn
                .damage_application(damage, &pair)?
                .ok_or("offered damage effect no longer applies")?;
            let hit = damage
                .entries
                .get_mut(pair.damage.0 as usize)
                .ok_or("missing damage occurrence")?;
            hit.amount = application.after.clone();
            if let Some(recipient) = application.recipient_after {
                hit.recipient = recipient;
            }
            hit.applied.push(pair.effect);
            damage.applications.push(application);
        }
        txn.rules_mut().frame = Frame::SettleBatch {
            batch: Box::new(batch),
        };
        return Ok(());
    }
    batch.commit(txn, Some(authority))
}
