//! Pre-event fact capture, controller-reconciliation facts, and immediate controllerless exile.

use std::collections::BTreeSet;

use mtg_view::{PlayerId, PlayerLossReason, TurnStep, Zone};

use super::super::{
    AttachmentBefore, BatchAuthority, BatchCause, CommanderDamageBefore, CommittedBatch,
    ControlBefore, EventGroup, LibraryBefore, PreEventFacts, StackBefore, TurnBefore,
    attachment_event, changes_control_inputs,
};
use crate::engine::{
    AttachmentHost, DamageRecipient, EvidenceRecord, Frame, ObjectId, PlayerBefore, ProposedEvent,
    RulesTxn, SetupAction, Shared, TokenCreationSpec, destruction,
};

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
    pub(in crate::engine::events) fn facts(
        &self,
        events: &[&ProposedEvent],
        authority: BatchAuthority<'_>,
    ) -> Result<PreEventFacts, String> {
        facts(self, events, authority)
    }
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
    let before = Shared::new(before);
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
        (&before_event, None, None),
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

struct CollectedFacts {
    damage_sources: Vec<crate::engine::events::ObjectBefore>,
    objects: BTreeSet<ObjectId>,
    players: BTreeSet<PlayerId>,
    turn: Option<TurnBefore>,
    commander_damage: BTreeSet<(crate::engine::CardId, PlayerId)>,
    libraries: BTreeSet<PlayerId>,
    stack: BTreeSet<crate::engine::StackId>,
    explicit_attachments: BTreeSet<ObjectId>,
}

fn collect_setup_facts(
    txn: &RulesTxn,
    action: &SetupAction,
    collected: &mut CollectedFacts,
) -> Result<(), String> {
    collected.players.extend(txn.live_players());
    match action {
        SetupAction::ShuffleWord { player, .. } => {
            collected.libraries.insert(*player);
        }
        SetupAction::Draw { player } => {
            collected.libraries.insert(*player);
            if let Some(card) = txn
                .state
                .rules
                .libraries
                .get(player)
                .and_then(|l| l.first())
            {
                collected
                    .objects
                    .insert(txn.object_id(*card).ok_or("missing opening draw object")?);
            }
        }
        SetupAction::Return { player } => {
            collected.libraries.insert(*player);
            collected.objects.extend(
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
            collected.libraries.insert(*player);
            collected.objects.extend(bottom);
        }
        SetupAction::OpeningAction { object, .. } => {
            collected.objects.extend(object);
        }
        // CR 103.6a, 302.6: finishing readies the starting
        // player's permanents.
        SetupAction::Finish => collected.objects.extend(
            txn.state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == Zone::Battlefield)
                .map(|o| o.id),
        ),
        SetupAction::Declare { .. } => {}
    }
    Ok(())
}

fn collect_damage_or_cleanup_facts(
    txn: &RulesTxn,
    event: &ProposedEvent,
    collected: &mut CollectedFacts,
) -> Result<(), String> {
    if let ProposedEvent::Damage { group } = event {
        for d in &group.entries {
            let appearance = txn.damage_source_appearance(d)?;
            if txn.is_live(appearance.controller) {
                collected.players.insert(appearance.controller);
            }
            // Consumed damage-time properties remain distinct
            // from the prepared assignment facts.
            collected.damage_sources.push(appearance);
            match d.recipient {
                DamageRecipient::Player { player } => {
                    collected.players.insert(player);
                    let cards = txn.commander_cards(d.source.components());
                    collected
                        .commander_damage
                        .extend(cards.into_iter().map(|c| (c, player)));
                }
                DamageRecipient::Permanent { object } => {
                    if txn.current(object).is_ok() {
                        collected.objects.insert(object);
                    }
                }
            }
        }
    }
    collected.objects.extend(
        txn.state
            .rules
            .objects
            .values()
            .filter(|o| {
                o.zone == Zone::Battlefield
                    || (matches!(event, ProposedEvent::CleanupEffects)
                        && (o.marked_damage.is_positive() || o.deathtouch_damage))
            })
            .map(|o| o.id),
    );
    Ok(())
}

fn collect_turn_transition_facts(
    txn: &RulesTxn,
    event: &ProposedEvent,
    collected: &mut CollectedFacts,
) {
    if let ProposedEvent::TurnTransition { advance } = event
        && advance.next.step == TurnStep::Untap
    {
        let active = Some(advance.owner).filter(|owner| txn.is_live(*owner));
        collected
            .objects
            .extend(
                txn.installed_phasing()
                    .phase_in_at_untap(txn, active, &advance.began),
            );
    }
    if let ProposedEvent::TurnTransition { advance } = event
        && !advance.began.is_empty()
    {
        collected.objects.extend(
            txn.state
                .rules
                .battlefield_cards()
                .iter()
                .filter_map(|c| txn.state.rules.objects.get(c))
                .filter(|o| o.controller == advance.owner)
                .map(|o| o.id),
        );
    }
    collected.turn = Some(TurnBefore {
        turn: (*txn.state.rules.turn).clone(),
        owner: txn.state.rules.turn_owner,
        active: txn.state.rules.active,
        priority: matches!(txn.state.rules.frame, Frame::Priority)
            .then_some(txn.state.rules.priority),
        live_turn_order: txn.live_players(),
        stack_empty: txn.state.rules.stack.is_empty(),
    });
}

fn collect_reverse_mana_facts(
    txn: &RulesTxn,
    receipt: &crate::engine::ManaActivationReceipt,
    collected: &mut CollectedFacts,
) {
    collected.players.insert(receipt.player);
    collected
        .players
        .extend(receipt.credits.iter().map(|credit| credit.player));
    if let Some(o) = txn.state.rules.objects.get(&receipt.source.object.card) {
        collected.objects.insert(o.id);
    }
    if let Some(paid) = &receipt.chosen_sacrifice
        && let Some(o) = txn.state.rules.objects.get(&paid.object.card)
    {
        collected.objects.insert(o.id);
    }
    collected.objects.extend(
        receipt
            .written_taps
            .iter()
            .map(|tap| tap.object)
            .filter(|&object| txn.current(object).is_ok()),
    );
}

fn collect_event_facts(
    txn: &RulesTxn,
    event: &ProposedEvent,
    entries: &[(ObjectId, super::super::EntryOverride<'_>)],
    collected: &mut CollectedFacts,
) -> Result<(), String> {
    if let Some((object, target)) = attachment_event(event, entries) {
        collected.explicit_attachments.insert(object);
        collected.objects.insert(object);
        // A host given up for another entrant is gone.
        let host = target.and_then(AttachmentHost::object);
        collected
            .objects
            .extend(host.filter(|id| txn.current(*id).is_ok()));
    }
    match event {
        ProposedEvent::CompleteAction { completion } => {
            collected.players.insert(completion.player());
        }
        ProposedEvent::Venture { player, .. }
        | ProposedEvent::CompleteDungeon { player, .. }
        | ProposedEvent::PlayerActed { player, .. } => {
            collected.players.insert(*player);
        }
        ProposedEvent::Mill {
            player,
            cards: looked,
            ..
        } => {
            collected.libraries.insert(*player);
            collected.players.insert(*player);
            collected.objects.extend(looked.iter().copied());
        }
        ProposedEvent::CreateTokens {
            controller,
            spec,
            attached,
            ..
        } => {
            collected.players.insert(*controller);
            collected.objects.extend(attached);
            // CR 608.2m, 707.2: a copy reads a present original's
            // incarnation. A departed source is read from its kept facts
            // (CR 608.2h) and is no longer an object this event affects.
            // A recipe belongs to the invocation even after its source leaves.
            if let TokenCreationSpec::Copy { original, .. } = spec
                && txn.current(*original).is_ok()
            {
                collected.objects.insert(*original);
            }
        }
        ProposedEvent::GivePlayerCounters { player, .. }
        | ProposedEvent::RemovePlayerCounters { player, .. } => {
            collected.players.insert(*player);
        }
        ProposedEvent::PutCounters { object, .. }
        | ProposedEvent::PayCounterCost { object, .. }
        | ProposedEvent::RemoveCounters { object, .. } => {
            collected.objects.insert(*object);
        }
        ProposedEvent::CeaseToken { object } | ProposedEvent::CeaseCopy { object } => {
            collected.objects.insert(*object);
            if let Zone::Library { owner } = txn.current(*object)?.zone {
                collected.libraries.insert(owner);
            }
        }
        ProposedEvent::PlaceInLibrary {
            owner: player,
            cards: looked,
            ..
        }
        | ProposedEvent::PartitionLibraryTop { player, looked, .. } => {
            collected.libraries.insert(*player);
            collected.players.insert(*player);
            collected.objects.extend(looked.iter().copied());
        }
        ProposedEvent::RevealFromHand {
            player,
            objects: found,
            ..
        } => {
            collected.players.insert(*player);
            collected.objects.extend(found.iter().copied());
        }
        ProposedEvent::ShuffleLibrary { player, except } => {
            collected.libraries.insert(*player);
            collected.objects.extend(except.iter().copied());
        }
        ProposedEvent::DestroyPermanent { object } => {
            collected.objects.insert(*object);
            if let Zone::Library { owner } = txn.current(*object)?.zone {
                collected.libraries.insert(owner);
            }
        }
        ProposedEvent::Setup { action } => {
            collect_setup_facts(txn, action, collected)?;
        }
        ProposedEvent::CreateEffect { effect } => {
            if let Some(source) = effect.origin.source
                && txn.current(source).is_ok()
            {
                collected.objects.insert(source);
            }
            collected.players.insert(effect.origin.controller);
            if txn
                .state
                .rules
                .stack
                .iter()
                .any(|s| s.id == effect.origin.stack_id)
            {
                collected.stack.insert(effect.origin.stack_id);
            }
            collected
                .objects
                .extend(effect.kind.footprint_objects().iter());
        }
        ProposedEvent::Damage { .. } | ProposedEvent::CleanupEffects => {
            collect_damage_or_cleanup_facts(txn, event, collected)?;
        }
        ProposedEvent::GainLife { player, .. } | ProposedEvent::LoseLife { player, .. } => {
            collected.players.insert(*player);
        }
        ProposedEvent::CounterStackObject { target, to, .. } => {
            let entry = txn
                .state
                .rules
                .stack
                .iter()
                .find(|entry| entry.id == *target)
                .ok_or("missing counter stack facts")?;
            collected.stack.insert(*target);
            collected.players.insert(entry.controller);
            if entry.kind.is_spell() {
                let spell = entry.source_id()?;
                collected.objects.insert(spell);
                if matches!(to, Some(mtg_contracts::kir::Destination::Library { .. })) {
                    collected
                        .libraries
                        .insert(txn.state.rules.cards[&spell.card].owner);
                }
            }
        }
        ProposedEvent::Lose { player, reason } => {
            collected.players.insert(*player);
            if *reason == PlayerLossReason::CommanderDamage {
                collected.commander_damage.extend(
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
            collected.objects.insert(*object);
            collected.players.insert(*player);
        }
        ProposedEvent::PutInOwnerLibrary { object, .. } => {
            collected.objects.insert(*object);
            collected.libraries.insert(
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
                collected.objects.insert(*o);
                // CR 508.1b, 508.1h and 506.4c: payment can remove the
                // chosen planeswalker. The declaration still records
                // its announced identity and seat, with no current facts.
                collected
                    .objects
                    .extend(planeswalker.filter(|id| txn.current(*id).is_ok()));
                collected.players.insert(*p);
            }
        }
        ProposedEvent::DeclareBlockers { player, blocks } => {
            collected.players.insert(*player);
            for (b, a) in blocks {
                collected.objects.insert(*b);
                collected.objects.insert(*a);
            }
        }
        ProposedEvent::DrawInstruction { player, .. } => {
            collected.players.insert(*player);
        }
        ProposedEvent::DrawAttempt { player, .. } => {
            collected.players.insert(*player);
            collected.libraries.insert(*player);
            if let Some(object) = txn.top_library_card(*player).and_then(|c| txn.object_id(c)) {
                collected.objects.insert(object);
            }
        }
        ProposedEvent::ClearDamage {
            objects: checked, ..
        }
        | ProposedEvent::RemoveFromCombat { objects: checked } => {
            collected.objects.extend(checked);
        }
        ProposedEvent::Attach { .. } => {}
        ProposedEvent::StateBasedGraveyard { object, .. } => {
            collected.objects.insert(*object);
        }
        ProposedEvent::Untap { object }
        | ProposedEvent::MarkExiled { object, .. }
        | ProposedEvent::ChangeFace { object, .. }
        | ProposedEvent::Tap { object }
        | ProposedEvent::RevealChoice { object, .. }
        | ProposedEvent::Move { object, .. } => {
            collected.objects.insert(*object);
        }
        ProposedEvent::Mutate { object, spell, .. } => {
            collected.objects.extend([*object, *spell]);
        }
        // CR 702.26g: the attachments the closure adds change too.
        ProposedEvent::PhaseOut { objects: selected } => {
            collected.objects.extend(
                txn.phase_out_members(selected)?
                    .into_iter()
                    .map(|(id, _)| id),
            );
        }
        ProposedEvent::LeaveGame {
            object,
            departing_owner,
        } => {
            collected.objects.insert(*object);
            collected.players.insert(*departing_owner);
        }
        ProposedEvent::AddMana { player, source, .. } => {
            if txn.current(*source).is_ok() {
                collected.objects.insert(*source);
            }
            collected.players.insert(*player);
        }
        ProposedEvent::SetDayNight { .. } => {}
        ProposedEvent::Mark { holder, .. } | ProposedEvent::Unmark { holder, .. } => match holder {
            AttachmentHost::Object(object) => {
                collected.objects.insert(*object);
            }
            AttachmentHost::Player { player } => {
                collected.players.insert(*player);
            }
        },
        ProposedEvent::ClearMana { player, .. } => {
            collected.players.insert(*player);
        }
        ProposedEvent::PayManaSelected { player, .. } => {
            collected.players.insert(*player);
        }
        ProposedEvent::LandPlayed { .. } | ProposedEvent::TurnTransition { .. } => {
            collect_turn_transition_facts(txn, event, collected);
        }
        ProposedEvent::ReverseManaActivation { receipt } => {
            collect_reverse_mana_facts(txn, receipt, collected);
        }
    }
    Ok(())
}

fn materialize_facts(
    txn: &RulesTxn,
    events: &[&ProposedEvent],
    effects: Vec<crate::engine::ResolvedEffect>,
    collected: CollectedFacts,
) -> Result<PreEventFacts, String> {
    let CollectedFacts {
        damage_sources,
        objects,
        players,
        turn,
        commander_damage,
        libraries,
        stack,
        explicit_attachments,
    } = collected;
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
                paid: entry.payment.paid.clone(),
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

fn facts(
    txn: &RulesTxn,
    events: &[&ProposedEvent],
    authority: BatchAuthority<'_>,
) -> Result<PreEventFacts, String> {
    let entries = authority.entry_overrides();
    let entry_effect = entries.iter().any(|(_, entry)| entry.changed);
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
                    destruction::destruction_object(event)
                        .is_some_and(|object| effect.kind.shields() == Some(object))
                        || matches!(event, ProposedEvent::LandPlayed { player }
                                if matches!(effect.rule(), Some((
                                    mtg_contracts::kir::Rule::AdditionalLandPlays { .. },
                                    bound,
                                )) if bound.players.contains(player)))
                })
            })
            .cloned()
            .collect()
    };
    let turn = (effects_event
        || events
            .iter()
            .any(|e| matches!(e, ProposedEvent::Setup { .. })))
    .then(|| TurnBefore {
        turn: (*txn.state.rules.turn).clone(),
        owner: txn.state.rules.turn_owner,
        active: txn.state.rules.active,
        priority: matches!(txn.state.rules.frame, Frame::Priority)
            .then_some(txn.state.rules.priority),
        live_turn_order: txn.live_players(),
        stack_empty: txn.state.rules.stack.is_empty(),
    });
    let mut collected = CollectedFacts {
        damage_sources: vec![],
        objects: BTreeSet::new(),
        players: BTreeSet::new(),
        turn,
        commander_damage: BTreeSet::new(),
        libraries: BTreeSet::new(),
        stack: BTreeSet::new(),
        explicit_attachments: BTreeSet::new(),
    };
    // A Move creating a continuous effect has the same origin footprint
    // as CreateEffect. Its pre-event object is the predecessor. The
    // successor first exists in the actual effect's footprint_objects.
    if entry_effect {
        let entry = txn.entry(txn.kernel_root()?.stack_id)?;
        let source = entry.source_id()?;
        if txn.current(source).is_ok() {
            collected.objects.insert(source);
        }
        collected.players.insert(entry.controller);
        collected.stack.insert(entry.id);
    }
    for event in events {
        collect_event_facts(txn, event, entries, &mut collected)?;
    }
    materialize_facts(txn, events, effects, collected)
}
