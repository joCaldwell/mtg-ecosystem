use super::*;

impl RulesTxn {
    #[inline]
    pub(crate) fn control_before(&self) -> Result<Option<Box<ControlBefore>>, String> {
        control_before(self)
    }

    /// CR 800.4a/c exile is an immediate rule consequence, not an SBA or a
    /// nested general commit. The enclosing rule step/batch owns rollback.
    #[inline]
    pub(in crate::engine) fn exile_without_controller(
        &mut self,
        object: ObjectId,
        authority: Option<Box<ControlBefore>>,
    ) -> Result<(), String> {
        exile_without_controller(self, object, authority)
    }

    #[inline]
    pub(super) fn facts(
        &self,
        events: &[&ProposedEvent],
        authority: BatchAuthority<'_>,
    ) -> Result<PreEventFacts, String> {
        facts(self, events, authority)
    }

    // CR 700.1: grouping is explicit. Ordinary trigger matching consumes the
    // actual outcomes and group observer views. General replacement/prevention
    // consumers remain outside these closed profiles.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn commit_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
    ) -> Result<CommittedBatch, String> {
        commit_batch(self, cause, group)
    }

    /// A performing step's batch: its checks read the step's bindings.
    #[inline]
    pub(in crate::engine) fn commit_step_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        task: &kir::Task,
    ) -> Result<CommittedBatch, String> {
        commit_step_batch(self, cause, group, task)
    }

    #[inline]
    pub(in crate::engine) fn commit_activated_mana(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        paid: Option<&ManaActivationReceipt>,
    ) -> Result<CommittedBatch, String> {
        commit_activated_mana(self, cause, group, paid)
    }

    /// Only a checked retained batch can authorize a transformed occurrence.
    #[inline]
    pub(in crate::engine) fn commit_settled_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        settlement: Option<batch_settlement::SettlementAuthority>,
    ) -> Result<CommittedBatch, String> {
        commit_settled_batch(self, cause, group, settlement)
    }

    #[inline]
    pub(in crate::engine) fn commit_entry_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        entries: &[(ObjectId, EntryOverride)],
    ) -> Result<CommittedBatch, String> {
        commit_entry_batch(self, cause, group, entries)
    }

    #[inline]
    pub(in crate::engine) fn commit_ordered_payment_batch(
        &mut self,
        cause: BatchCause,
        children: Vec<EventGroup>,
        payment: &[Option<activation_payment::BoundCostTerm>],
    ) -> Result<CommittedBatch, String> {
        commit_ordered_payment_batch(self, cause, children, payment)
    }

    #[inline]
    fn commit_batch_inner(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        entry_override: &[(ObjectId, EntryOverride)],
        settlement: Option<batch_settlement::SettlementAuthority>,
        bound: BoundBatch<'_>,
    ) -> Result<CommittedBatch, String> {
        commit_batch_inner(self, cause, group, entry_override, settlement, bound)
    }

    #[inline]
    pub(super) fn apply_batch(
        &mut self,
        cause: BatchCause,
        group: EventGroup,
        before: PreEventFacts,
        batch_id: u64,
        next_batch: u64,
        authority: BatchAuthority<'_>,
    ) -> Result<CommittedBatch, String> {
        apply_batch(self, cause, group, before, batch_id, next_batch, authority)
    }

    #[inline]
    pub(super) fn apply_group(
        &mut self,
        group: &EventGroup,
        arg1: (u64, &BatchCause),
        path: &mut Vec<u32>,
        out: &mut Vec<OccurrenceResult>,
        prepared: Option<&PreEventFacts>,
        authority: BatchAuthority<'_>,
    ) -> Result<(), String> {
        apply_group(self, group, arg1, path, out, prepared, authority)
    }

    #[inline]
    pub(super) fn apply_leaf(
        &mut self,
        proposed: &ProposedEvent,
        arg1: (u64, &[u32], &BatchCause),
        before: PreEventFacts,
        out: &mut Vec<OccurrenceResult>,
        authority: BatchAuthority<'_>,
        arg5: (&Self, Option<&Self>),
    ) -> Result<(), String> {
        apply_leaf(self, proposed, arg1, before, out, authority, arg5)
    }

    #[inline]
    pub(crate) fn commit(
        &mut self,
        proposed: ProposedEvent,
        cause: BatchCause,
    ) -> Result<EventFacts, String> {
        commit(self, proposed, cause)
    }

    #[inline]
    pub(in crate::engine) fn settle_draw_instruction(
        &mut self,
        cause: BatchCause,
        player: PlayerId,
        amount: Quantity,
    ) -> Result<DrawProgress, String> {
        settle_draw_instruction(self, cause, player, amount)
    }

    #[inline]
    pub(crate) fn move_object_for(
        &mut self,
        object: ObjectId,
        destination: Zone,
        cause: BatchCause,
    ) -> Result<MoveOutcome, String> {
        move_object_for(self, object, destination, cause)
    }

    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn move_object(
        &mut self,
        object: ObjectId,
        destination: Zone,
    ) -> Result<MoveOutcome, String> {
        move_object(self, object, destination)
    }
}

#[inline]
fn commit_activated_mana(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    paid: Option<&ManaActivationReceipt>,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::Mana(paid))
}

fn control_before(txn: &RulesTxn) -> Result<Option<Box<ControlBefore>>, String> {
    let resolved_grants = txn
        .state
        .rules
        .effects
        .iter()
        .filter(|effect| effect.kind.control_change().is_some())
        .cloned()
        .collect::<Vec<_>>();
    let objects = txn
        .state
        .rules
        .objects
        .values()
        .filter(|object| object.zone == Zone::Battlefield)
        .collect::<Vec<_>>();
    if !txn.any_static_change(None, |c| {
        matches!(c, mtg_contracts::kir::Change::Controller { .. })
    }) && resolved_grants.is_empty()
        && objects
            .iter()
            .all(|object| txn.is_live(object.default_controller))
    {
        return Ok(None);
    }
    Ok(Some(Box::new(ControlBefore {
        objects: objects
            .iter()
            .map(|object| txn.object_before(object.id))
            .collect::<Result<_, _>>()?,
        attachments: objects
            .iter()
            .filter(|object| object.attached_to.is_some())
            .map(|object| AttachmentBefore {
                object: object.id,
                target: object.attached_to,
                timestamp: object.attachment_timestamp,
            })
            .collect(),
        resolved_grants,
        live_players: txn.live_players(),
        next_timestamp: txn.state.rules.timestamps.next(),
    })))
}

fn exile_without_controller(
    txn: &mut RulesTxn,
    object: ObjectId,
    authority: Option<Box<ControlBefore>>,
) -> Result<(), String> {
    let proposed = ProposedEvent::Move {
        object,
        destination: Zone::Exile,
    };
    let before_event = txn.pre_event();
    let mut before = txn.facts(&[&proposed], BatchAuthority::Ordinary)?;
    before.control = authority;
    let batch_id = txn.state.rules.next_batch_id;
    txn.rules_mut().next_batch_id = batch_id.checked_add(1).ok_or("batch ID resource limit")?;
    let cause = BatchCause::ControlReconciliation;
    let mut occurrences = vec![];
    txn.apply_leaf(
        &proposed,
        (batch_id, &[], &cause),
        before.clone(),
        &mut occurrences,
        BatchAuthority::Ordinary,
        (&before_event, None),
    )?;
    // CR 603.6c, 800.4a/c: collect the actual exile inside the same
    // rule transaction as controller reconciliation.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    txn.publish_actuals(&before_event, &cause, None, &occurrences, false)?;
    txn.record_evidence(EvidenceRecord::Batch {
        batch: Box::new(CommittedBatch {
            batch_id,
            rules: cause.rules(),
            cause,
            group: EventGroup::Occurrence { proposed },
            before,
            occurrences,
        }),
    })?;
    Ok(())
}

fn facts(
    txn: &RulesTxn,
    events: &[&ProposedEvent],
    authority: BatchAuthority<'_>,
) -> Result<PreEventFacts, String> {
    let entries = authority.entry_overrides();
    let entry_effect = events.iter().any(|event| {
        matches!(event, ProposedEvent::Move { object, .. }
        if authority.entry_effects(*object).characteristic_block.is_some())
    });
    let mut damage_sources = vec![];
    let effects_event = entry_effect
        || events.iter().any(|e| {
            matches!(
                e,
                ProposedEvent::CreateEffect { .. }
                    | ProposedEvent::Damage { .. }
                    | ProposedEvent::CleanupEffects
            )
        });
    let effects = if effects_event {
        txn.state.rules.effects.to_vec()
    } else {
        txn.state
                .rules
                .effects
                .iter()
                .filter(|effect| {
                    events.iter().any(|event| {
                            matches!(effect.kind, ResolvedEffectKind::RegenerationShield { target }
                                if regeneration::destruction_object(event) == Some(target)) ||
                            matches!(event, ProposedEvent::LandPlayed { player }
                                if effect.additional_land_plays(*player, txn.state.rules.turn.number).is_some())
                        })
                })
                .cloned()
                .collect()
    };
    let mut objects = BTreeSet::new();
    let mut players = BTreeSet::new();
    let mut turn = (effects_event
        || events
            .iter()
            .any(|e| matches!(e, ProposedEvent::Setup { .. })))
    .then(|| TurnBefore {
        turn: txn.state.rules.turn.clone(),
        owner: txn.state.rules.turn_owner,
        active: txn.state.rules.active,
        priority: matches!(txn.state.rules.frame, Frame::Priority)
            .then_some(txn.state.rules.priority),
        live_turn_order: txn.live_players(),
        stack_empty: txn.state.rules.stack.is_empty(),
    });
    let mut commander_damage = BTreeSet::new();
    let mut libraries = BTreeSet::new();
    let mut stack = BTreeSet::new();
    // A Move creating a continuous effect has the same origin footprint
    // as CreateEffect. Its pre-event object is the predecessor. The
    // successor first exists in the actual effect's footprint_objects.
    if entry_effect {
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        let source = entry.source_id()?;
        if txn.current(source).is_ok() {
            objects.insert(source);
        }
        players.insert(entry.controller);
        stack.insert(entry.id);
    }
    let mut explicit_attachments = BTreeSet::new();
    for event in events {
        if let Some((object, target)) = attachment_event(event, entries) {
            explicit_attachments.insert(object);
            objects.insert(object);
            objects.extend(target.and_then(AttachmentHost::object));
        }
        match event {
            ProposedEvent::CompleteAction { completion } => {
                players.insert(completion.player());
            }
            ProposedEvent::Mill {
                player,
                cards: looked,
                ..
            } => {
                libraries.insert(*player);
                players.insert(*player);
                objects.extend(looked.iter().copied());
            }
            ProposedEvent::CreateTokens {
                controller, spec, ..
            } => {
                players.insert(*controller);
                // CR 608.2m, 707.2: a copy reads a present original's
                // incarnation. A departed source is read from its kept facts
                // (CR 608.2h) and is no longer an object this event affects.
                // A recipe belongs to the invocation even after its source leaves.
                if let TokenCreationSpec::Copy { original, .. } = spec
                    && txn.is_battlefield_object(*original)
                {
                    objects.insert(*original);
                }
            }
            ProposedEvent::GivePlayerCounters { player, .. }
            | ProposedEvent::RemovePlayerCounters { player, .. } => {
                players.insert(*player);
            }
            ProposedEvent::PutCounters { object, .. }
            | ProposedEvent::PayCounterCost { object, .. }
            | ProposedEvent::RemoveCounters { object, .. } => {
                objects.insert(*object);
            }
            ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseCopy { object } => {
                objects.insert(*object);
                if let Zone::Library { owner } = txn.current(*object)?.zone {
                    libraries.insert(owner);
                }
            }
            ProposedEvent::PlaceInLibrary {
                owner: player,
                cards: looked,
                ..
            }
            | ProposedEvent::PartitionLibraryTop { player, looked, .. } => {
                libraries.insert(*player);
                players.insert(*player);
                objects.extend(looked.iter().copied());
            }
            ProposedEvent::RevealFound {
                player,
                objects: found,
            } => {
                players.insert(*player);
                objects.extend(found.iter().copied());
            }
            ProposedEvent::ShuffleLibraryToTop { player, found } => {
                libraries.insert(*player);
                objects.extend(found.iter().copied());
            }
            ProposedEvent::ShuffleLibrary { player } => {
                libraries.insert(*player);
            }
            ProposedEvent::DestroyPermanent { object } => {
                objects.insert(*object);
                if let Zone::Library { owner } = txn.current(*object)?.zone {
                    libraries.insert(owner);
                }
            }
            ProposedEvent::Setup { action } => {
                players.extend(txn.live_players());
                match action {
                    SetupAction::ShuffleWord { player, .. } => {
                        libraries.insert(*player);
                    }
                    SetupAction::Draw { player } => {
                        libraries.insert(*player);
                        if let Some(card) = txn
                            .state
                            .rules
                            .libraries
                            .get(player)
                            .and_then(|l| l.first())
                        {
                            objects
                                .insert(txn.object_id(*card).ok_or("missing opening draw object")?);
                        }
                    }
                    SetupAction::Return { player } => {
                        libraries.insert(*player);
                        objects.extend(
                            txn.state
                                .rules
                                .objects
                                .values()
                                .filter(|o| o.zone == (Zone::Hand { owner: *player }))
                                .map(|o| o.id),
                        );
                    }
                    SetupAction::Bottom {
                        player,
                        objects: bottom,
                    } => {
                        libraries.insert(*player);
                        objects.extend(bottom);
                    }
                    SetupAction::OpeningAction { object, .. } => {
                        objects.extend(object);
                    }
                    // CR 103.6a, 302.6: finishing readies the starting
                    // player's permanents.
                    SetupAction::Finish => objects.extend(
                        txn.state
                            .rules
                            .objects
                            .values()
                            .filter(|o| o.zone == Zone::Battlefield)
                            .map(|o| o.id),
                    ),
                    SetupAction::Declare { .. } => {}
                }
            }
            ProposedEvent::CreateEffect { effect } => {
                if txn.current(effect.origin.source).is_ok() {
                    objects.insert(effect.origin.source);
                }
                players.insert(effect.origin.controller);
                if txn
                    .state
                    .rules
                    .stack
                    .iter()
                    .any(|s| s.id == effect.origin.stack_id)
                {
                    stack.insert(effect.origin.stack_id);
                }
                match effect.kind.footprint_objects() {
                    EffectObjects::Each(targets) => objects.extend(targets),
                    EffectObjects::One(target) => {
                        objects.insert(target);
                    }
                    EffectObjects::None => {}
                }
            }
            ProposedEvent::Damage { .. } | ProposedEvent::CleanupEffects => {
                if let ProposedEvent::Damage { group } = event {
                    for d in &group.entries {
                        let appearance = txn.damage_source_appearance(d)?;
                        if txn.is_live(appearance.controller) {
                            players.insert(appearance.controller);
                        }
                        // Consumed damage-time properties remain distinct
                        // from the prepared assignment facts.
                        damage_sources.push(appearance);
                        match d.recipient {
                            DamageRecipient::Player { player } => {
                                players.insert(player);
                                if txn
                                    .state
                                    .rules
                                    .commanders
                                    .history(d.source.object.card)
                                    .is_some()
                                {
                                    commander_damage.insert((d.source.object.card, player));
                                }
                            }
                            DamageRecipient::Permanent { object } => {
                                if txn.current(object).is_ok() {
                                    objects.insert(object);
                                }
                            }
                        }
                    }
                }
                objects.extend(
                    txn.state
                        .rules
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == Zone::Battlefield
                                || (matches!(event, ProposedEvent::CleanupEffects)
                                    && (o.marked_damage > Quantity::zero() || o.deathtouch_damage))
                        })
                        .map(|o| o.id),
                );
            }
            ProposedEvent::GainLife { player, .. } | ProposedEvent::LoseLife { player, .. } => {
                players.insert(*player);
            }
            ProposedEvent::CounterStackObject { target, .. } => {
                let entry = txn
                    .state
                    .rules
                    .stack
                    .iter()
                    .find(|entry| entry.id == *target)
                    .ok_or("missing counter stack facts")?;
                stack.insert(*target);
                players.insert(entry.controller);
                if entry.kind.is_spell() {
                    objects.insert(entry.source_id()?);
                }
            }
            ProposedEvent::Lose { player, reason } => {
                players.insert(*player);
                if *reason == PlayerLossReason::CommanderDamage {
                    commander_damage.extend(
                        txn.state
                            .rules
                            .commanders
                            .records
                            .keys()
                            .map(|card| (*card, *player)),
                    );
                }
            }
            ProposedEvent::Sacrifice { object, player }
            | ProposedEvent::DiscardCard { object, player } => {
                objects.insert(*object);
                players.insert(*player);
            }

            ProposedEvent::PutOnTopOwnerLibrary { object } => {
                objects.insert(*object);
                libraries.insert(
                    txn.state
                        .rules
                        .cards
                        .get(&object.card)
                        .ok_or("missing library movement card")?
                        .owner,
                );
            }
            ProposedEvent::DeclareAttackers { attacks } => {
                for (o, p, planeswalker) in attacks {
                    objects.insert(*o);
                    // CR 508.1b, 508.1h and 506.4c: payment can remove the
                    // chosen planeswalker. The declaration still records
                    // its announced identity and seat, with no current facts.
                    objects.extend(planeswalker.filter(|id| txn.current(*id).is_ok()));
                    players.insert(*p);
                }
            }
            ProposedEvent::DeclareBlockers { player, blocks } => {
                players.insert(*player);
                for (b, a) in blocks {
                    objects.insert(*b);
                    objects.insert(*a);
                }
            }
            ProposedEvent::DrawInstruction { player, .. } => {
                players.insert(*player);
            }
            ProposedEvent::DrawAttempt { player, .. } => {
                players.insert(*player);
                libraries.insert(*player);
                if let Some(object) = txn.top_library_card(*player).and_then(|c| txn.object_id(c)) {
                    objects.insert(object);
                }
            }
            ProposedEvent::ClearDamage {
                objects: checked, ..
            } => {
                objects.extend(checked);
            }
            ProposedEvent::Attach { .. } => {}
            ProposedEvent::StateBasedGraveyard { object, .. } => {
                objects.insert(*object);
            }
            ProposedEvent::Untap { object }
            | ProposedEvent::DesignateObject { object, .. }
            | ProposedEvent::ChangeFace { object, .. }
            | ProposedEvent::Tap { object }
            | ProposedEvent::Move { object, .. } => {
                objects.insert(*object);
            }
            // CR 702.26g: the attachments the closure adds change too.
            ProposedEvent::PhaseOut { objects: selected } => {
                objects.extend(
                    txn.phase_out_members(selected)?
                        .into_iter()
                        .map(|(id, _)| id),
                );
            }
            ProposedEvent::LeaveGame {
                object,
                departing_owner,
            } => {
                objects.insert(*object);
                players.insert(*departing_owner);
            }
            ProposedEvent::AddMana { player, source, .. } => {
                if txn.current(*source).is_ok() {
                    objects.insert(*source);
                }
                players.insert(*player);
            }
            ProposedEvent::ClearMana { player } => {
                players.insert(*player);
            }
            ProposedEvent::PayManaSelected { player, .. } => {
                players.insert(*player);
            }
            ProposedEvent::LandPlayed { .. } | ProposedEvent::TurnTransition { .. } => {
                if let ProposedEvent::TurnTransition { next, owner } = event
                    && next.number != txn.state.rules.turn.number
                {
                    objects.extend(
                        txn.installed_phasing()
                            .phase_in_at_untap(txn, txn.state.rules.turn_owner)?,
                    );
                    objects.extend(
                        txn.state
                            .rules
                            .objects
                            .values()
                            .filter(|o| o.zone == Zone::Battlefield && o.controller == *owner)
                            .map(|o| o.id),
                    );
                }
                turn = Some(TurnBefore {
                    turn: txn.state.rules.turn.clone(),
                    owner: txn.state.rules.turn_owner,
                    active: txn.state.rules.active,
                    priority: matches!(txn.state.rules.frame, Frame::Priority)
                        .then_some(txn.state.rules.priority),
                    live_turn_order: txn.live_players(),
                    stack_empty: txn.state.rules.stack.is_empty(),
                });
            }
            ProposedEvent::ReverseManaActivation { receipt } => {
                players.insert(receipt.player);
                players.extend(receipt.credits.iter().map(|credit| credit.player));
                if let Some(o) = txn.state.rules.objects.get(&receipt.source.object.card) {
                    objects.insert(o.id);
                }
                if let Some(paid) = &receipt.chosen_sacrifice
                    && let Some(o) = txn.state.rules.objects.get(&paid.object.card)
                {
                    objects.insert(o.id);
                }
                objects.extend(
                    receipt
                        .written_taps
                        .iter()
                        .map(|tap| tap.object)
                        .filter(|&object| txn.current(object).is_ok()),
                );
            }
        }
    }
    let mut attachments = vec![];
    for object in &objects {
        let o = txn.current(*object)?;
        if explicit_attachments.contains(object)
            || o.attached_to.is_some()
            || o.attachment_timestamp.is_some()
        {
            attachments.push(AttachmentBefore {
                object: *object,
                target: o.attached_to,
                timestamp: o.attachment_timestamp,
            });
        }
    }
    let mut face_down_exile = Vec::new();
    let mut object_facts = Vec::new();
    for id in objects {
        if txn.current(id)?.exiled_face_down.is_some() {
            face_down_exile.push((id, txn.state.rules.cards[&id.card].owner));
        } else {
            object_facts.push(txn.object_before(id)?);
        }
    }
    let players = players
        .into_iter()
        .map(|player| {
            let p = txn
                .state
                .rules
                .players
                .get(player.0 as usize)
                .ok_or("invalid event player")?;
            Ok(PlayerBefore {
                failed_draw: p.failed_draw,
                player,
                life: p.life.clone(),
                mana: p.mana.clone(),
                restricted_mana: p.restricted_mana.clone(),
                status: p.status,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let commander_damage = commander_damage
        .into_iter()
        .map(|(commander, recipient)| CommanderDamageBefore {
            commander,
            recipient,
            previous: txn
                .state
                .rules
                .commanders
                .history(commander)
                .and_then(|history| history.combat_damage.get(&recipient))
                .cloned()
                .unwrap_or_default(),
        })
        .collect();
    let libraries = libraries
        .into_iter()
        .map(|owner| LibraryBefore {
            owner,
            cards: txn
                .state
                .rules
                .libraries
                .get(&owner)
                .cloned()
                .unwrap_or_default(),
        })
        .collect();
    let stack = stack
        .into_iter()
        .map(|id| {
            let entry = txn
                .state
                .rules
                .stack
                .iter()
                .find(|entry| entry.id == id)
                .ok_or("missing consumed stack entry")?;
            Ok(StackBefore {
                id,
                source: entry.source,
                controller: entry.controller,
                spell: entry.kind.is_spell(),
                paid: entry.paid.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(PreEventFacts {
        face_down_exile,
        control: if events.iter().any(|event| changes_control_inputs(event)) {
            txn.control_before()?
        } else {
            None
        },
        next_timestamp: (!explicit_attachments.is_empty())
            .then_some(txn.state.rules.timestamps.next()),
        attachments,
        match_state: if events
            .iter()
            .any(|e| matches!(e, ProposedEvent::Setup { .. }))
        {
            txn.state.rules.match_state.clone()
        } else {
            None
        },
        effects,
        damage_sources,
        stack,
        commander_damage,
        libraries,
        turn,
        objects: object_facts,
        players,
    })
}

fn commit_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::None)
}

fn commit_step_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    task: &kir::Task,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::Step(task))
}

fn commit_settled_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    settlement: Option<batch_settlement::SettlementAuthority>,
) -> Result<CommittedBatch, String> {
    txn.commit_batch_inner(cause, group, &[], settlement, BoundBatch::None)
}

fn commit_entry_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    entries: &[(ObjectId, EntryOverride)],
) -> Result<CommittedBatch, String> {
    if entries.is_empty() {
        return Err("an entry batch names its entrants".into());
    }
    txn.commit_batch_inner(cause, group, entries, None, BoundBatch::None)
}

fn commit_ordered_payment_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    children: Vec<EventGroup>,
    payment: &[Option<activation_payment::BoundCostTerm>],
) -> Result<CommittedBatch, String> {
    let group = EventGroup::Ordered { children };
    txn.commit_batch_inner(cause, group, &[], None, BoundBatch::Payment(payment))
}

/// CR 400.7, 608.2b, 611.2e: only the Move for this exact card can
/// affect its successor. An immediate step still has its Resolve frame.
/// A saved entry choice resumes at the same instruction via Kernel.
fn entry_effects(
    txn: &RulesTxn,
    cause: &BatchCause,
    events: &[&ProposedEvent],
) -> Result<Option<(ObjectId, battlefield_entry::EntryEffects)>, String> {
    use mtg_contracts::kir::{Destination, Ref, SetExpr};
    let Some(ProposedEvent::Move {
        object,
        destination: Zone::Battlefield,
    }) = events.last()
    else {
        return Ok(None);
    };
    let frame = match &txn.state.rules.frame {
        Frame::Resolve { frame } => frame,
        Frame::Kernel { task } if task.path().is_empty() => txn.kernel_root()?,
        _ => return Ok(None),
    };
    let entry = txn.entry(frame.stack_id)?;
    let Some(
        kernel!(Move {
        what: SetExpr::One { object: subject },
        to: Destination::BattlefieldWithEffects { haste, exile_on_leave, changes },
    } @ block),
    ) = txn
        .program_for(entry)?
        .instructions
        .get(frame.cursor as usize)
    else {
        return Ok(None);
    };
    if *cause != txn.instruction_cause(frame, *block)? {
        return Err("unbound entry effects".into());
    }
    let from = txn.current(*object)?.zone;
    match subject {
        Ref::Source
            if events.len() == 1
                && entry.source_id()? == *object
                && from
                    == (Zone::Graveyard {
                        owner: entry.controller,
                    }) => {}
        Ref::Target { slot }
            if txn.bound_object_target(entry, *slot as usize) == Some(object)
                && frame.legal_targets.get(*slot as usize) == Some(&true)
                && matches!(from, Zone::Graveyard { .. }) => {}
        _ => return Err("entry effects require the resolving move's card".into()),
    }
    Ok(Some((
        *object,
        battlefield_entry::EntryEffects {
            haste: *haste,
            exile_on_leave: *exile_on_leave,
            characteristic_block: (!changes.is_empty()).then_some(*block),
        },
    )))
}

fn commit_batch_inner(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    entry_override: &[(ObjectId, EntryOverride)],
    settlement: Option<batch_settlement::SettlementAuthority>,
    bound: BoundBatch<'_>,
) -> Result<CommittedBatch, String> {
    let payment = match bound {
        BoundBatch::Payment(payment) => payment,
        _ => &[],
    };
    let performing = match bound {
        BoundBatch::Step(task) => Some(task),
        _ => None,
    };
    let mut events = vec![];
    {
        fn members(g: &EventGroup, depth: u32) -> Result<usize, u32> {
            if depth > capacities::EVENT_GROUP_DEPTH {
                return Err(depth);
            }
            Ok(match g {
                EventGroup::Occurrence { .. } => 1,
                EventGroup::Simultaneous { occurrences } => occurrences.len(),
                EventGroup::Ordered { children } => {
                    let mut total = 0usize;
                    for child in children {
                        total = total.saturating_add(members(child, depth + 1)?);
                    }
                    total
                }
            })
        }
        let requested = match members(&group, 0) {
            Ok(n) => n,
            Err(requested) => {
                return Err(
                    txn.capacity_error(RuleFault::EventGroupDepthCapacityExceeded {
                        capacity: capacities::EVENT_GROUP_DEPTH,
                        requested,
                    }),
                );
            }
        };
        if requested > txn.event_group_limit() {
            return Err(txn.capacity_error(RuleFault::EventGroupCapacityExceeded {
                capacity: txn.event_group_limit(),
                requested,
            }));
        }
    }
    collect(
        &group,
        txn,
        0,
        txn.event_group_limit(),
        &mut events,
        false,
        (&cause, entry_override),
    )?;
    if cause == BatchCause::StateBased {
        for event in &events {
            if let ProposedEvent::Sacrifice { object, .. } = event
                && txn.saga_sacrifice(txn.current(*object)?, None)?.as_ref() != Some(*event)
            {
                return Err("state-based sacrifice requires a finished Saga".into());
            }
        }
    }
    if events.iter().any(|e| {
        matches!(
            e,
            ProposedEvent::CreateTokens {
                spec: TokenCreationSpec::Copy { .. },
                ..
            }
        )
    }) {
        // CR 111.1, 707.2, 707.9: a copy is created only by a resolving
        // instruction whose node holds a `Copy` recipe with this event's
        // count, entry and exceptions, for its controller. CR 119.4,
        // 614.12a: only the life its controller pays as it enters precedes
        // it.
        use mtg_contracts::kir::{Ref, TokenSpec, Verb};
        let frame = txn.kernel_root()?;
        let entry = txn.entry(frame.stack_id)?;
        let (node, block) = txn.resolving_node(frame)?;
        let source_id = entry.source_id()?;
        let payments = events
            .iter()
            .take_while(|event| {
                matches!(event,
            ProposedEvent::LoseLife { player, .. } if *player == entry.controller)
            })
            .count();
        let copies = &events[payments..];
        let Some(ProposedEvent::CreateTokens {
            count,
            spec:
                spec @ TokenCreationSpec::Copy {
                    original,
                    exceptions,
                },
            tapped,
            ..
        }) = copies.first()
        else {
            return Err("expected a copy creation".into());
        };
        let mut entrants = Vec::new();
        for event in copies {
            let ProposedEvent::CreateTokens {
                controller,
                source,
                count: n,
                spec: copy,
                tapped: tap,
                attacking,
            } = event
            else {
                return Err("mixed token copy batch".into());
            };
            if *controller != entry.controller
                || *source != source_id
                || n != count
                || copy != spec
                || tap != tapped
            {
                return Err("unbound token copy event".into());
            }
            entrants.push((*controller, *attacking));
        }
        let proposed = Quantity::from(i64::from(*count));
        if cause != txn.instruction_cause(frame, block)?
            || !node.any_verb(&mut |verb| {
                let Verb::CreateTokens {
                    controller,
                    count: amount,
                    tapped: recipe_tapped,
                    token:
                        TokenSpec::Copy {
                            original: reference,
                            exceptions: recipe_exceptions,
                        },
                    attacking,
                    ..
                } = verb
                else {
                    return false;
                };
                txn.step_token_count(performing, amount)
                    .is_ok_and(|value| value == proposed)
                    && recipe_tapped == tapped
                    && recipe_exceptions == exceptions
                    && (*reference != Ref::Source
                        || txn.source_facts(entry).is_ok_and(|f| f.object == *original))
                    && match txn
                        .member_entry_attacks(performing, (controller, amount, attacking.as_ref()))
                    {
                        Ok(Some(expected)) => expected == entrants,
                        Ok(None) => {
                            entrants.len() == 1
                                && txn
                                    .step_entry_attack(performing, attacking.as_ref())
                                    .is_ok_and(|a| a == entrants[0].1)
                        }
                        Err(_) => false,
                    }
            })
        {
            return Err("copy creation requires a token copy recipe".into());
        }
    }

    // CR 508.4, 506.3: recipe entrants attack exactly as the step creating
    // them determines; a player action's members each give their own
    // creations, compared as an exact multiset (CR 608.2c). A specified
    // defender that is gone is the entry gate's to refuse, the same on
    // every path.
    let entrants: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ProposedEvent::CreateTokens {
                controller,
                spec: TokenCreationSpec::Recipe { .. },
                attacking,
                ..
            } => Some((*controller, *attacking)),
            _ => None,
        })
        .collect();
    if !entrants.is_empty() {
        let matches = match cause {
            BatchCause::Instruction { .. } => {
                let (node, _) = txn.resolving_node(txn.kernel_root()?)?;
                let mut specified = false;
                node.any_verb(&mut |verb| match verb {
                    mtg_contracts::kir::Verb::CreateTokens {
                        controller,
                        count,
                        token: mtg_contracts::kir::TokenSpec::Recipe(_),
                        attacking: step,
                        ..
                    } => {
                        specified |= step.is_some();
                        match txn
                            .member_entry_attacks(performing, (controller, count, step.as_ref()))
                        {
                            Ok(Some(mut expected)) => {
                                entrants.len() == expected.len()
                                    && entrants.iter().all(|entrant| {
                                        expected
                                            .iter()
                                            .position(|made| made == entrant)
                                            .map(|at| expected.swap_remove(at))
                                            .is_some()
                                    })
                            }
                            Ok(None) => txn
                                .step_entry_attack(performing, step.as_ref())
                                .is_ok_and(|a| entrants.iter().all(|(_, attack)| *attack == a)),
                            Err(_) => false,
                        }
                    }
                    _ => false,
                }) || (!specified && entrants.iter().all(|(_, attack)| attack.is_none()))
            }
            _ => entrants.iter().all(|(_, attack)| attack.is_none()),
        };
        if !matches {
            return Err("token entry attack differs from its step".into());
        }
    }

    let placing = matches!(&txn.state.rules.frame, Frame::CounterPlacement { transaction } if transaction.cause == cause);
    let land = match &cause {
        BatchCause::LandPlay {
            player,
            source,
            face,
            ..
        } => Some((*source, *player, *face)),
        _ => None,
    };
    // CR 107.3m: the source of a completing permanent spell carries
    // its announced X even when an entry replacement also chose modifiers.
    let resolving_spell = match &cause {
        BatchCause::SpellCompletion {
            stack_id, source, ..
        } if matches!(events.as_slice(),
                    [ProposedEvent::Move { object, destination: Zone::Battlefield }] if object == source) =>
        {
            let spell = txn.entry(*stack_id)?;
            if spell.source != Some(*source) || !spell.kind.is_spell() {
                return Err("permanent spell completion source mismatch".into());
            }
            Some((*source, *stack_id))
        }
        _ => None,
    };
    let entry_effects = entry_effects(txn, &cause, &events)?;
    if payment
        .iter()
        .flatten()
        .any(|term| term.pays_source_counters())
    {
        let (BatchCause::AbilityActivation { source, .. }
        | BatchCause::ManaActivation { source, .. }) = cause
        else {
            return Err("counter cost requires activation payment authority".into());
        };
        if events
            .iter()
            .filter_map(|event| match event {
                ProposedEvent::PayCounterCost { object, .. } => Some(*object),
                _ => None,
            })
            .ne(std::iter::once(source))
        {
            return Err("counter cost must pay once from the activating source".into());
        }
    }
    // CR 601.2h, 605.3. Each debit must be the bound member of this
    // activation. Ordered settlement also checks its position and balance.
    let mut debits = events.iter().filter_map(|event| match event {
        ProposedEvent::RemovePlayerCounters {
            player,
            counter,
            amount,
        } => Some((*player, *counter, amount)),
        _ => None,
    });
    let debit = debits.next();
    let mut terms = payment
        .iter()
        .flatten()
        .filter_map(|term| term.player_debit());
    let authority = if let Some((payer,object,kind,amount)) = terms.next() {
        if terms.next().is_some() || debits.next().is_some() || debit != Some((payer,kind,amount))
            || !matches!(cause, BatchCause::AbilityActivation {player,source,..} | BatchCause::ManaActivation {player,source,..} if player == payer && source == object) {
            return Err("unbound player counter payment".into());
        }
        BatchAuthority::BoundPayment(payment)
    } else if debit.is_some() {
        if !matches!(bound, BoundBatch::None) || txn.accepted_counter_payment()? != (cause.clone(),group.clone()) {
            return Err("unbound resolution counter payment".into());
        }
        BatchAuthority::ScalarPayment
    } else if let BoundBatch::Mana(paid) = bound {
        BatchAuthority::ActivateMana(paid)
    } else if !payment.is_empty() {
            BatchAuthority::BoundPayment(payment)
        } else if !entry_override.is_empty()
            || land.is_some()
            || resolving_spell.is_some()
            || entry_effects.is_some()
        {
            BatchAuthority::BattlefieldEntry {
                entries: entry_override,
                land,
                resolving_spell,
                entry_effects,
            }
        } else if events.iter().any(|e|matches!(e,ProposedEvent::DesignateObject{..})){
            if !txn.designation_batch()?.is_some_and(|(bound,expected)|bound==cause && expected==group){
                return Err("unbound designation batch".into());
            }
            BatchAuthority::DesignateObjects
        } else if cause == BatchCause::PrecombatMainLore {
            if txn.main_phase_lore_group()?.as_ref() != Some(&group) {
                return Err("unauthorized precombat main lore placement".into());
            }
            BatchAuthority::PlaceMainPhaseLore
        } else if matches!(&txn.state.rules.frame,Frame::CounterPlacement{transaction} if transaction.transfer.is_some()) {
            txn.authorize_counter_batch(&cause,&group)?;
            BatchAuthority::TransferCounters
        } else if placing
            || events.iter().any(|e| {
                matches!(
                    e,
                    ProposedEvent::PutCounters { .. } | ProposedEvent::GivePlayerCounters { .. }
                )
            })
        {
            txn.authorize_counter_batch(&cause, &group)?;
            BatchAuthority::PlaceCounters
        } else if cause != BatchCause::StateBased
            && events
                .iter()
                .any(|event| matches!(event, ProposedEvent::RemoveCounters { .. }))
        {
            txn.authorize_counter_removal(&cause, &group)?;
            BatchAuthority::RemoveCounters
        } else if events
            .iter()
            .any(|event| regeneration::creates_shield(event))
        {
            let Frame::Resolve { frame } = &txn.state.rules.frame else {
                return Err("regeneration shield requires a resolving instruction".into());
            };
            let EventGroup::Occurrence {
                proposed: ProposedEvent::CreateEffect { effect },
            } = &group
            else {
                return Err("regeneration shield requires a single occurrence".into());
            };
            txn.validate_resolving(frame)?;
            if cause != txn.instruction_cause(frame, effect.origin.source_block)? {
                return Err("regeneration shield creation cause mismatch".into());
            }
            BatchAuthority::CreateRegenerationShield
        } else if events
            .iter()
            .any(|event| matches!(event, ProposedEvent::CounterStackObject { .. }))
        {
            txn.authorize_counter(&cause, &group)?;
            BatchAuthority::CounterStackObject
        } else if events.iter().any(|event| {
            matches!(event, ProposedEvent::AddMana { source, .. } if txn.current(*source).is_err()
                && txn.state.rules.cards.get(&source.card).is_some_and(|card| txn.is_live(card.owner)))
        }) {
            // CR 113.7a, 608.2h: a departed producer is still the exact
            // source of this resolving instruction.
            let (frame, node, block) = match &txn.state.rules.frame {
                Frame::Resolve { frame } => {
                    let (node, block) = txn.resolving_node(frame)?;
                    (frame, node, block)
                }
                _ => txn.active_kernel_node()?,
            };
            let BatchCause::Instruction { player, source: Some(source), .. } = cause else {
                return Err("departed mana producer requires an instruction cause".into());
            };
            if !matches!(node, mtg_contracts::kir::Node::Do(mtg_contracts::kir::Verb::AddMana { .. }))
                || cause != txn.instruction_cause(frame, block)?
                || events.iter().any(|event| {
                    !matches!(event, ProposedEvent::AddMana { player: recipient, source: producer, .. }
                        if *recipient == player && *producer == source)
                })
            {
                return Err("mana occurrence does not match its resolving instruction".into());
            }
            BatchAuthority::ResolveManaProduction
        } else if let Some(authority) = settlement {
            BatchAuthority::Settlement(authority)
        } else if let (
            BatchCause::Casting {
                player,
                source,
                face,
                face_down,
                ..
            },
            EventGroup::Occurrence {
                proposed:
                    ProposedEvent::Move {
                        object,
                        destination: Zone::Stack,
                    },
            },
        ) = (&cause, &group)
            && source == object
        {
            BatchAuthority::SpellToStack {
                player: *player,
                face: *face,
                face_down: *face_down,
            }
        } else {
            BatchAuthority::Ordinary
        };
    let before = txn.facts(&events, authority)?;
    let batch_id = txn.state.rules.next_batch_id;
    let next_batch = batch_id.checked_add(1).ok_or("batch ID resource limit")?;
    if txn.in_rule_step {
        // The enclosing rule-step staging owns rollback. No intermediate
        // state is observable, and every failed batch aborts that step.
        return txn.apply_batch(cause, group, before, batch_id, next_batch, authority);
    }
    let mut staged = txn.fork();
    match staged.apply_batch(cause, group, before, batch_id, next_batch, authority) {
        Ok(result) => {
            txn.commit_staged_state(staged);
            txn.state_token = Arc::new(());
            Ok(result)
        }
        Err(error) => {
            txn.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
            txn.replacement_request = staged.replacement_request.take();
            Err(error)
        }
    }
}

fn apply_batch(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
    before: PreEventFacts,
    batch_id: u64,
    next_batch: u64,
    authority: BatchAuthority<'_>,
) -> Result<CommittedBatch, String> {
    txn.rules_mut().next_batch_id = next_batch;
    let event_start = txn.table_events.as_ref().map(|events| events.pending.len());
    let mut occurrences = vec![];
    txn.apply_group(
        &group,
        (batch_id, &cause),
        &mut vec![],
        &mut occurrences,
        Some(&before),
        authority,
    )?;
    if let (Some(events), Some(start)) = (&mut txn.table_events, event_start) {
        events.finish_batch(start, &group);
    }
    let result = CommittedBatch {
        batch_id,
        rules: cause.rules(),
        cause,
        group,
        before,
        occurrences,
    };
    txn.record_evidence(EvidenceRecord::Batch {
        batch: Box::new(result.clone()),
    })?;
    txn.state_token = Arc::new(());
    Ok(result)
}

fn apply_group(
    txn: &mut RulesTxn,
    group: &EventGroup,
    (batch, cause): (u64, &BatchCause),
    path: &mut Vec<u32>,
    out: &mut Vec<OccurrenceResult>,
    prepared: Option<&PreEventFacts>,
    authority: BatchAuthority<'_>,
) -> Result<(), String> {
    match group {
        EventGroup::Occurrence { proposed } => {
            let before_event: PreEvent = txn.pre_event();
            let offset = out.len();
            let before = match prepared {
                Some(before) => before.clone(),
                None => txn.facts(&[proposed], authority)?,
            };
            txn.apply_leaf(
                proposed,
                (batch, path, cause),
                before,
                out,
                authority,
                (&before_event, None),
            )?;
            txn.publish_actuals(
                &before_event,
                cause,
                None,
                &out[offset..],
                changes_control_inputs(proposed),
            )?;
        }
        EventGroup::Ordered { children } => {
            for (i, child) in children.iter().enumerate() {
                if path.is_empty()
                    && let BatchAuthority::BoundPayment(terms) = authority
                    && let Some(term) = &terms[i]
                {
                    term.check(txn, child)?;
                }
                path.push(u32::try_from(i).map_err(|_| "event path resource limit")?);
                txn.apply_group(child, (batch, cause), path, out, None, authority)?;
                path.pop();
            }
        }
        EventGroup::Simultaneous { occurrences } => {
            // Validate every leaf against the same pre-state. Collection
            // checks independence and any explicit append authority.
            let common = txn.fork();
            let offset = out.len();
            let mut facts = vec![];
            let mut orders = BTreeMap::new();
            for (index, event) in occurrences.iter().enumerate() {
                let before = common.facts(&[event], authority)?;
                // CR 111.1, 608.2f: a copy wave has one chooser. Validate it
                // in the staged leaf pass below against the common pre-state.
                // Independent trial forks would reuse the first entrant's ID
                // for every member's choice, before replacement counts settle.
                if matches!(
                    event,
                    ProposedEvent::CreateTokens {
                        spec: TokenCreationSpec::Copy { .. },
                        ..
                    }
                ) {
                    facts.push(before);
                    continue;
                }
                let mut validation = common.fork();
                path.push(u32::try_from(index).map_err(|_| "event path resource limit")?);
                let movement = MoveContext::for_leaf(batch, path, cause, Some(&common));
                let result = validation.apply_occurrence_with_entry_state(
                    event,
                    Some(&before),
                    authority,
                    movement,
                );
                path.pop();
                if let Err(error) = result {
                    if let Some(request) = validation.replacement_request.take() {
                        // CR 616.1, 101.4: pick the next chooser in APNAP
                        // order, keeping the first member for each player.
                        orders.entry(request.chooser).or_insert(request);
                        continue;
                    }
                    // The validation branch is discarded, but its typed
                    // resource failure must reach the enclosing atomic
                    // transaction just as an application failure does.
                    txn.rules_mut().typed_fault = validation.state.rules.typed_fault.clone();
                    return Err(error);
                }
                facts.push(before);
            }
            if !orders.is_empty() {
                let request = common
                    .apnap_seats()
                    .find_map(|player| orders.remove(&player))
                    .ok_or("replacement order chooser outside turn order")?;
                return txn.defer_replacement(Err(RuleError::ReplacementOrder(request)));
            }
            for (i, (event, before)) in occurrences.iter().zip(facts).enumerate() {
                path.push(u32::try_from(i).map_err(|_| "event path resource limit")?);
                txn.apply_leaf(
                    event,
                    (batch, path, cause),
                    before,
                    out,
                    authority,
                    (&common, Some(&common)),
                )?;
                path.pop();
            }
            if txn.state.rules.timestamps != common.state.rules.timestamps {
                txn.reject_simultaneous_timestamp_order()?;
            }
            if let (BatchAuthority::BoundPayment(terms), [term]) = (authority, path.as_slice())
                && let Some(Some(proof)) = terms.get(*term as usize)
            {
                proof.bind_contributions(&common, cause, &mut out[offset..])?;
            }
            let group = GroupId {
                batch,
                path: path.clone(),
            };
            txn.publish_actuals(
                &common,
                cause,
                Some(group),
                &out[offset..],
                occurrences.iter().any(changes_control_inputs),
            )?;
        }
    }
    Ok(())
}

fn apply_leaf(
    txn: &mut RulesTxn,
    proposed: &ProposedEvent,
    (batch, path, cause): (u64, &[u32], &BatchCause),
    before: PreEventFacts,
    out: &mut Vec<OccurrenceResult>,
    authority: BatchAuthority<'_>,
    (prior, common): (&RulesTxn, Option<&RulesTxn>),
) -> Result<(), String> {
    // A procedure outside a batch (setup) records no lineage.
    txn.quantity_log.clear();
    // CR 702.26: only a resolving instruction (or a test board) phases
    // permanents out.
    if matches!(proposed, ProposedEvent::PhaseOut { .. })
        && !matches!(cause, BatchCause::Instruction { .. } | BatchCause::Fixture)
    {
        return Err("phase-out requires an instruction batch".into());
    }
    // CR 104.3e: only a resolving instruction makes a player lose by effect.
    if matches!(
        proposed,
        ProposedEvent::Lose {
            reason: PlayerLossReason::Effect,
            ..
        }
    ) && !matches!(cause, BatchCause::Instruction { .. })
    {
        return Err("an effect loss requires an instruction batch".into());
    }
    let producer = if let ProposedEvent::AddMana {
        player,
        source,
        activation: Some(evidence),
        ..
    } = proposed
    {
        let BatchCause::ManaActivation {
            player: actor,
            source: activated,
            ..
        } = cause
        else {
            return Err("mana activation evidence requires its activation".into());
        };
        if source != activated
            || *actor != evidence.activator
            || *player != *actor
            || *source != evidence.source
        {
            return Err("mana production activation changed".into());
        }
        // CR 106.12a–b: the permanent's own mana ability has a {T} cost on
        // this activation. An intrinsic tap is the preceding committed member.
        match (authority, evidence.ability) {
            (BatchAuthority::ActivateMana(None), ManaAbilityIdentity::Intrinsic { .. })
                if evidence.tap.as_ref().is_some_and(|tap| {
                    tap.member == 0
                        && tap.occurrence.batch == batch
                        && tap.occurrence.path == [0]
                        && path == [1]
                        && out.last().is_some_and(|row| {
                            row.id == tap.occurrence
                                && row.proposed == (ProposedEvent::Tap { object: *source })
                                && row
                                    .before
                                    .objects
                                    .iter()
                                    .any(|object| object.object == *source && !object.tapped)
                                && row.actual.object == Some(*source)
                                && row.actual.tapped == Some(true)
                        })
                }) =>
            {
                Some(Box::new(txn.object_before(*source)?))
            }
            (BatchAuthority::ActivateMana(Some(paid)), ability)
                if paid.ability == ability
                    && paid.player == *actor
                    && paid.source.object == *source
                    && paid.own_tap.as_ref() == evidence.tap.as_ref()
                    && evidence.tap.as_ref().is_none_or(|tap| {
                        tap.occurrence.batch < batch && paid.cost_events.contains(tap)
                    }) =>
            {
                paid.own_tap_facts.clone()
            }
            _ => return Err("unproved mana activation".into()),
        }
    } else {
        None
    };
    let replaced = if producer.is_some()
        && let ProposedEvent::AddMana {
            player,
            source,
            buckets,
            activation: Some(evidence),
        } = proposed
    {
        // CR 614.15, 616.1f: printed self-replacement has already selected
        // the base bundle. Every external multiplier applies once per bucket.
        let mut buckets = buckets.clone();
        let member = replacement::QuantityMember::Mana {
            source: *source,
            activator: evidence.activator,
            recipient: *player,
        };
        for bucket in &mut buckets {
            let application = txn.replace_quantity(member, &bucket.amount, false);
            let application = txn.defer_replacement(application)?;
            bucket.amount = application.amount.clone();
            txn.record_quantity(application);
        }
        Some(ProposedEvent::AddMana {
            player: *player,
            source: *source,
            buckets,
            activation: Some(evidence.clone()),
        })
    } else {
        None
    };
    let mut actual = txn.apply_occurrence_with_entry_state(
        replaced.as_ref().unwrap_or(proposed),
        Some(&before),
        authority,
        MoveContext::for_leaf(batch, path, cause, common),
    )?;
    if let Some(production) = actual
        .mana
        .as_mut()
        .and_then(|change| change.production.as_mut())
    {
        production.producer_at_tap = producer;
    }
    // CR 702.29a, d, f: cycling (including typecycling) is a discard
    // paying the discarded card's own cycling cost.
    if let (
        EventFacts {
            movements,
            action: Some(ZoneAction::Discard { cycled, .. }),
            ..
        },
        BatchCause::AbilityActivation {
            source, ability, ..
        },
    ) = (&mut actual, cause)
        && movements
            .first()
            .is_some_and(|movement| movement.previous == *source)
    {
        *cycled = match *ability {
            ActivatedAbilityIdentity::Printed { index } => prior
                .copiable_definition(*source)?
                .activated
                .get(index as usize)
                .is_some_and(hand_discard_activation),
            // Grants and copy exceptions reach only battlefield
            // permanents, so such an ability never discards its source
            // from hand.
            ActivatedAbilityIdentity::Granted { .. } | ActivatedAbilityIdentity::Gained { .. } => {
                false
            }
        };
    }
    let quantities = std::mem::take(&mut txn.quantity_log);
    let id = OccurrenceId {
        batch,
        path: path.to_vec(),
    };
    let mut occurrence = OccurrenceResult {
        id,
        before,
        proposed: proposed.clone(),
        actual,
        counter_changes: vec![],
        quantities,
    };
    occurrence.counter_changes = txn.committed_counter_changes(prior, cause, &occurrence)?;
    let damage = occurrence.actual.damage.is_some();
    occurrence
        .quantities
        .retain(|row| !row.applied.is_empty() || (damage && row.counter.is_some()));
    out.push(occurrence);
    Ok(())
}

fn commit(
    txn: &mut RulesTxn,
    proposed: ProposedEvent,
    cause: BatchCause,
) -> Result<EventFacts, String> {
    let result = txn.commit_batch(cause, EventGroup::Occurrence { proposed })?;
    result
        .result(&[])
        .cloned()
        .ok_or_else(|| "missing singleton actual outcome".into())
}

fn settle_draw_instruction(
    txn: &mut RulesTxn,
    cause: BatchCause,
    player: PlayerId,
    amount: Quantity,
) -> Result<DrawProgress, String> {
    let (_, journal) = txn.with_actual_journal(|this| {
        this.commit(ProposedEvent::DrawInstruction { player, amount }, cause)
    })?;
    let [actual] = journal.actuals.as_slice() else {
        return Err("unexpected draw instruction actual count".into());
    };
    let Some(Facet::DrawInstruction { count, .. }) = actual.facet(FacetKind::DrawInstruction)
    else {
        return Err("missing settled draw instruction".into());
    };
    Ok(DrawProgress {
        originals: count.clone(),
        children: vec![],
    })
}

impl DrawProgress {
    pub(in crate::engine) fn valid(&self) -> bool {
        let mut keys = BTreeSet::new();
        self.originals > Quantity::zero()
            && self
                .children
                .iter()
                .all(|(key, count)| *count > Quantity::zero() && keys.insert(*key))
    }

    /// Commit one attempt. A positive replacement opens a child sequence,
    /// otherwise the leaf completes one draw at each exhausted depth.
    pub(in crate::engine) fn attempt(
        &mut self,
        txn: &mut RulesTxn,
        player: PlayerId,
        cause: BatchCause,
    ) -> Result<Actual, String> {
        let proposed = ProposedEvent::DrawAttempt {
            player,
            inherited: self.children.iter().map(|(key, _)| *key).collect(),
        };
        let (batch, mut journal) = txn.with_actual_journal(|this| {
            this.commit_batch(cause, EventGroup::Occurrence { proposed })
        })?;
        let [row] = batch.occurrences.as_slice() else {
            return Err("unexpected draw occurrence count".into());
        };
        let actual = journal
            .actuals
            .pop()
            .filter(|_| journal.actuals.is_empty())
            .ok_or("unexpected draw actual count")?;
        if let [application] = row.quantities.as_slice()
            && application.amount > Quantity::zero()
        {
            let [key] = application.applied.as_slice() else {
                return Err("draw expansion requires one replacement".into());
            };
            self.children.push((*key, application.amount.clone()));
        } else {
            while let Some((_, count)) = self.children.last_mut() {
                count.subtract(&Quantity::from(1));
                if *count > Quantity::zero() {
                    break;
                }
                self.children.pop();
            }
        }
        Ok(actual)
    }
}

fn move_object_for(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
    cause: BatchCause,
) -> Result<MoveOutcome, String> {
    match txn.commit(
        ProposedEvent::Move {
            object,
            destination,
        },
        cause,
    )? {
        EventFacts {
            movement: Some(movement),
            ..
        } => Ok(movement),
        _ => Err("movement outcome invariant".into()),
    }
}

#[cfg(any(test, feature = "testkit"))]
fn move_object(
    txn: &mut RulesTxn,
    object: ObjectId,
    destination: Zone,
) -> Result<MoveOutcome, String> {
    txn.move_object_for(object, destination, BatchCause::Fixture)
}
