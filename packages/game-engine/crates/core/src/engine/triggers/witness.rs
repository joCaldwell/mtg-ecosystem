use super::*;
use mtg_contracts::kir::{Scope, StaticRule};

impl PendingTrigger {
    /// Visits every committed occurrence id this trigger was captured with.
    pub(in crate::engine) fn visit_occurrences(&mut self, visit: &impl Fn(&mut OccurrenceId)) {
        match &mut self.event {
            TriggerOccurrenceId::Batch(id) => visit(id),
            TriggerOccurrenceId::Cast(_)
            | TriggerOccurrenceId::Target(_)
            | TriggerOccurrenceId::Copy(_)
            | TriggerOccurrenceId::ManaSpent(_)
            | TriggerOccurrenceId::Activation(_)
            | TriggerOccurrenceId::Random(_)
            | TriggerOccurrenceId::State(_) => {}
        }
        self.witness.visit_occurrences(visit);
    }
}

impl TriggerEventWitness {
    /// The witness's share of [`PendingTrigger::visit_occurrences`].
    fn visit_occurrences(&mut self, visit: &impl Fn(&mut OccurrenceId)) {
        match self {
            Self::Grouped { members, .. } => {
                for member in members {
                    visit(&mut member.id.occurrence);
                    member.witness.visit_occurrences(visit);
                }
            }
            Self::CounterChanged { member, change, .. } => {
                visit(&mut member.occurrence);
                if let Some(entry) = &mut change.with_entry {
                    visit(&mut entry.occurrence);
                }
            }
            Self::ManaProduced {
                member, production, ..
            } => {
                visit(&mut member.occurrence);
                if let Some(tap) = production.activation.as_mut().and_then(|a| a.tap.as_mut()) {
                    visit(&mut tap.occurrence);
                }
            }
            Self::Tapped { payment, .. } => {
                if let Some(proof) = payment {
                    visit(&mut proof.member.occurrence);
                }
            }
            Self::CardDrawn { member, .. }
            | Self::LifeGained { member, .. }
            | Self::Discarded { member, .. }
            | Self::Milled { member, .. }
            | Self::StaticApplied { member, .. }
            | Self::KeywordAction { member, .. }
            | Self::LandPlayed { member, .. }
            | Self::ZoneChange { member, .. } => visit(&mut member.occurrence),
            Self::Entered { .. }
            | Self::State
            | Self::DamageDealt { .. }
            | Self::DamagePrevented { .. }
            | Self::CreatureAttacked { .. }
            | Self::AttackDeclared { .. }
            | Self::AttackerUnblocked { .. }
            | Self::BecameTarget { .. }
            | Self::CoinFlip { .. }
            | Self::Blocked { .. }
            | Self::BecameBlocked { .. }
            | Self::BlockedCreature { .. }
            | Self::BlockedByCreature { .. }
            | Self::PermanentDamaged { .. }
            | Self::Sacrificed { .. }
            | Self::SpellCast { .. }
            | Self::SpellCopied { .. }
            | Self::AbilityActivated { .. }
            | Self::TokenEntered { .. }
            | Self::BecameStatus { .. }
            | Self::PermanentLeftGame { .. }
            | Self::ResolutionPaid { .. }
            | Self::ResolutionPerformed { .. }
            | Self::DayNightChanged { .. }
            | Self::StepBegan { .. } => {}
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn collect_trigger_witness(
        &mut self,
        before: Option<ActualTriggerContext<'_>>,
        event: TriggerOccurrenceId,
        witness: TriggerEventWitness,
    ) -> Result<(), String> {
        collect_trigger_witness(self, before, event, witness)
    }
}

/// Whom the damage of a `tap_hit` is dealt to.
#[derive(Clone, Copy)]
enum TapStruck {
    Activator,
    You,
    /// The tapped permanent's controller.
    Controller,
}

/// Whom a trigger on a tap hits, when it has no condition, limit or choice
/// and only deals one fixed amount. No static makes it trigger again
/// (`kir::check_additional_trigger_cause`).
fn tap_hit(ability: &mtg_contracts::TriggeredAbility) -> Option<(TapStruck, &Quantity)> {
    let condition = &ability.condition;
    let plain = condition.intervening_if().is_none()
        && condition.match_if().is_none()
        && condition.turn().is_none()
        && !condition.once_each_turn()
        && !condition.action_once_each_turn()
        && ability.functioning_zone == FunctioningZone::Battlefield
        && ability.program.targets.is_empty()
        && (condition.event_alternatives())
            .all(|e| matches!(e, EventPattern::BecomesTapped { .. }));
    let [
        Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::Damage { source, hits }),
            ..
        },
    ] = ability.program.instructions.as_slice()
    else {
        return None;
    };
    let ([kir::DamageHit { to, amount }], Ref::Source) = (hits.as_slice(), source) else {
        return None;
    };
    let struck = match to.as_slice() {
        [
            kir::DamageTo::Ref {
                who:
                    Ref::EventPlayer {
                        role: kir::EventPlayerRole::ActivatingPlayer,
                    },
            },
        ] => TapStruck::Activator,
        [
            kir::DamageTo::Ref {
                who:
                    Ref::Controller {
                        role: kir::ControllerRole::AbilityController,
                    },
            },
        ] => TapStruck::You,
        [
            kir::DamageTo::Players {
                players:
                    kir::PlayerExpr::ControllerOf {
                        object:
                            Ref::EventObject {
                                role: EventObjectRole::Subject,
                            },
                    },
            },
        ] => TapStruck::Controller,
        _ => return None,
    };
    plain.then_some((struck, amount.as_fixed()?))
}

/// CR 603.2, 106.12a: the damage battlefield triggers surely deal `player`,
/// who taps `source` for one of `outputs` (unknown when empty).
pub(in crate::engine) fn tap_damage(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    outputs: &[Vec<Color>],
) -> Result<Vec<(ObjectId, Option<Quantity>)>, String> {
    let rules = &txn.state.rules;
    let holders = rules.tap_damage_cache().get_or_init(|| {
        let hurts = |object: &&Object| {
            object.present_on_battlefield()
                && (txn.object_triggered_abilities(object.id))
                    .is_ok_and(|held| held.iter().any(|held| tap_hit(held.definition).is_some()))
        };
        let holders = rules.objects.values().filter(hurts);
        holders.map(|object| object.id).collect()
    });
    let mut found = vec![];
    if holders.is_empty() {
        return Ok(found);
    }
    let mut facts = txn.object_before(source)?;
    facts.tapped = true;
    for &holder in holders.iter() {
        let object = txn.current(holder)?;
        let players = PlayerView {
            you: object.controller,
            enchanted_player: object.attached_to.and_then(AttachmentHost::player),
        };
        let identity = |r: &Ref| match r {
            Ref::Source => Some(holder),
            Ref::AttachedTo => object.attached_to.and_then(AttachmentHost::object),
            _ => None,
        };
        let chosen = (object.entry_selection.as_ref()).and_then(|entry| entry.event_choice());
        let fires = |event: &EventPattern| match event.with_source_choice(chosen.as_ref()) {
            EventPattern::BecomesTapped {
                object: pred,
                activator,
                produced,
                payment: None,
                untapped: false,
            } => {
                let facts = txn.frozen_event_fact(&facts);
                (activator.as_ref()).is_none_or(|who| player_in(who, Some(player), players))
                    && (outputs.is_empty()
                        || produced
                            .is_none_or(|kind| kind.among(outputs.iter().flatten().copied())))
                    && mana_producer_holds(txn, Some(holder), &pred, facts, players, &identity)
            }
            _ => false,
        };
        for held in txn.object_triggered_abilities(holder)? {
            let Some((who, amount)) = tap_hit(held.definition) else {
                continue;
            };
            let hurts = match who {
                TapStruck::Activator => true,
                TapStruck::You => object.controller == player,
                TapStruck::Controller => facts.controller == player,
            };
            if hurts && held.definition.condition.event_alternatives().any(fires) {
                found.push((holder, Some(amount.clone())));
            }
        }
    }
    Ok(found)
}

/// CR 603.3: the damage that taps already made will deal `player`, by
/// triggers with a `tap_hit` that wait or are on the stack.
pub(in crate::engine) fn tap_damage_due(
    txn: &RulesTxn,
    player: PlayerId,
) -> Result<Option<ManaEffect>, String> {
    let rules = &txn.state.rules;
    let waiting = (rules.pending_triggers.iter())
        .map(|t| (t.source, t.source_key, t.ability, t.controller, &t.witness));
    let stacked = rules.stack.iter().filter_map(|entry| match &entry.kind {
        StackKind::Triggered {
            ability, witness, ..
        } => Some((
            entry.source,
            entry.source_key,
            *ability,
            entry.controller,
            witness,
        )),
        _ => None,
    });
    let mut hits = vec![];
    for (source, key, ability, controller, witness) in waiting.chain(stacked) {
        // Delayed and rule triggers have no definition to read, and never
        // carry these witnesses.
        let (
            Some(source),
            TriggerEventWitness::ManaProduced { .. }
            | TriggerEventWitness::Tapped {
                untapped: false, ..
            },
        ) = (source, witness)
        else {
            continue;
        };
        let ability = txn.effective_trigger(key, ability)?;
        let Some((who, amount)) = tap_hit(&ability) else {
            continue;
        };
        let hurt = match who {
            TapStruck::Activator => {
                witness.player_for_role(kir::EventPlayerRole::ActivatingPlayer, None)
            }
            TapStruck::You => Some(controller),
            // CR 608.2h: as it is now, or as it was tapped.
            TapStruck::Controller => {
                let (id, was) = match witness {
                    TriggerEventWitness::Tapped { object, .. } => (object.object, Some(object)),
                    TriggerEventWitness::ManaProduced { production, .. } => {
                        (production.source, production.producer_at_tap.as_ref())
                    }
                    _ => continue,
                };
                let now = txn.current_opt(id).map(|object| object.controller);
                now.or(was.map(|was| was.controller))
            }
        };
        if hurt == Some(player) {
            // CR 113.7a: the damage rules can't be read for a departed source.
            let known = txn.current_opt(source).is_some() || txn.static_damage_keys()?.is_empty();
            hits.push((source, known.then(|| amount.clone())));
        }
    }
    mana_permanents::damage_effect(txn, player, hits)
}

fn collect_trigger_witness(
    txn: &mut RulesTxn,
    mut before: Option<ActualTriggerContext<'_>>,
    event: TriggerOccurrenceId,
    witness: TriggerEventWitness,
) -> Result<(), String> {
    // Prepare the complete payload/history transaction off-state, lazily
    // forking only if a delayed trigger or normal trigger actually mutates
    // state. Even a direct collector failure publishes nothing.
    let mut staged: Option<RulesTxn> = None;
    let outcome = (|| -> Result<(), String> {
        // CR 601.2i: the paid cast has its own occurrence id. Mana spent
        // shares the cast witness but must not fire the watch again.
        if matches!(event, TriggerOccurrenceId::Cast(_))
            && !txn.state.rules.resolution_triggers.is_empty()
        {
            let out = staged.get_or_insert_with(|| {
                let mut s = txn.fork();
                s.in_rule_step = txn.in_rule_step;
                s
            });
            out.collect_delayed_triggers(txn, &event, &witness)?;
        }
        // CR 603.6c, 603.10a: "from anywhere" never looks back, even
        // when a permanent dies. The same move can also have look-back
        // observers, as can a card leaving a graveyard and entering play.
        let passes: &[Option<bool>] = if witness.leaves_graveyard() || witness.dies() {
            &[Some(false), Some(true)]
        } else {
            &[None]
        };
        for &split in passes {
            collect_pass(txn, &mut staged, before.as_mut(), &event, &witness, split)?;
        }
        if let Some(out) = staged.as_mut() {
            out.check_history_capacity()?;
        } else {
            txn.check_history_capacity()?;
        }
        Ok(())
    })();
    match outcome {
        Ok(()) => {
            if let Some(out) = staged {
                txn.commit_staged_state(out);
            }
            Ok(())
        }
        Err(reason) => {
            if let Some(out) = staged {
                txn.rules_mut().typed_fault = out.state.rules.typed_fault.clone();
            }
            Err(reason)
        }
    }
}

/// Cards in battlefield/graveyard/exile that carry at least one intrinsic or
/// copy-gained triggered ability, in ascending `CardId` order. Cached in
/// `LayerCache` so common trigger scans skip lands and triggerless permanents.
fn intrinsic_trigger_cards(observers: &RulesTxn) -> &[CardId] {
    observers
        .state
        .rules
        .intrinsic_trigger_cards_cache()
        .get_or_init(|| {
            let mut cards = Vec::new();
            for &card in observers.state.rules.objects.outside_libraries() {
                let Some(object) = observers.state.rules.objects.get(&card) else {
                    continue;
                };
                let interesting = match object.zone {
                    Zone::Graveyard { .. } => {
                        observers
                            .copiable_definition(object.id)
                            .map_or(true, |def| {
                                def.triggered
                                    .iter()
                                    .any(|a| a.functioning_zone == FunctioningZone::Graveyard)
                            })
                    }
                    Zone::Exile if object.exiled_face_down.is_none() => {
                        observers
                            .copiable_definition(object.id)
                            .map_or(true, |def| !def.triggered.is_empty())
                            || !observers.gained_abilities(object).is_empty()
                    }
                    Zone::Battlefield if object.present_on_battlefield() => {
                        observers
                            .copiable_definition(object.id)
                            .map_or(true, |def| !def.triggered.is_empty())
                            || !observers.gained_abilities(object).is_empty()
                    }
                    _ => false,
                };
                if interesting {
                    cards.push(card);
                }
            }
            cards.into()
        })
        .as_ref()
}

/// One collection pass: with `split`, only the patterns that do (`true`) or
/// don't look back.
fn collect_pass(
    after: &RulesTxn,
    staged: &mut Option<RulesTxn>,
    mut before: Option<&mut ActualTriggerContext<'_>>,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
    split: Option<bool>,
) -> Result<(), String> {
    let dies = witness.dies();
    let enters = witness.enters();

    let subject = witness.subject();
    // CR 603.2d: the additional-triggers statics, read once per event from
    // the game just after it (CR 603.10).
    let mut additional = None;
    let look_back = split.unwrap_or_else(|| witness.looks_back());
    // CR 400.7e, 603.6c: even a post-event observer of a death
    // binds the departed permanent from before and the successor from after.
    let event_objects = if look_back || dies {
        before
            .as_deref()
            .ok_or("leave trigger requires actual pre-event lookback")?
            .prior
    } else {
        after
    };
    let observers = if look_back { event_objects } else { after };
    // CR 700.4, 603.10a: a dying object is read on the battlefield
    // immediately before the event.
    let dying = if dies || witness.leaves() {
        let subject = subject.ok_or("missing object trigger subject")?;
        event_objects
            .current(subject)
            .ok()
            .filter(|o| o.present_on_battlefield())
    } else {
        None
    };
    // Filled once per actual entry, only for observers that need it.
    let mut reads = EventReads::default();
    let cast_source = match &witness {
        TriggerEventWitness::SpellCast { cast } => Some(cast.spell.object),
        _ => None,
    };
    let public_order = before
        .as_deref()
        .map_or(&[][..], |context| context.public_order);
    let wave = public_order
        .iter()
        .filter_map(|&id| observers.current(id).ok());
    let seen = EventSeen {
        observers,
        witness,
        look_back,
        enters,
        dies,
        subject,
        dying,
    };
    // Visit the newly disclosed group as a block. Substituting its members
    // into the object table's slots would expose their former private IDs
    // through the positions of already public observers.
    let status_change = matches!(&witness, TriggerEventWitness::BecameStatus { .. });
    let source_status = matches!(&witness, TriggerEventWitness::BecameStatus { status, .. }
        if !status.watched_by_others());
    enum Holder<'a> {
        Card(&'a Object),
        Emblem(&'a emblems::Emblem),
    }
    let summary = observers.static_summary();
    let may_have_granted_triggers =
        summary.unresolved || summary.grant_ability || !observers.state.rules.effects.is_empty();
    let use_intrinsic_cache = !may_have_granted_triggers
        && !status_change
        && cast_source.is_none()
        && !matches!(&witness, TriggerEventWitness::StaticApplied { .. });
    let candidate_cards: &[CardId] = if use_intrinsic_cache {
        intrinsic_trigger_cards(observers)
    } else {
        observers.state.rules.objects.outside_libraries()
    };
    let objects = candidate_cards
        .iter()
        .filter_map(|card| observers.state.rules.objects.get(card))
        .filter(|object| {
            !matches!(object.zone, Zone::Library { .. } | Zone::Command { .. })
                && (!source_status || Some(object.id) == subject)
                && !public_order.contains(&object.id)
        })
        .chain(wave.filter(|o| !source_status || Some(o.id) == subject))
        .map(Holder::Card);
    // CR 114.4: each emblem observes from the command zone.
    let emblems = observers
        .state
        .rules
        .emblems
        .iter()
        .filter(|_| !status_change)
        .map(Holder::Emblem);
    // CR 707.9a: a copy can trigger even when its base face cannot.
    let no_triggers = |object: &Object| -> Result<bool, String> {
        Ok(!may_have_granted_triggers
            && observers
                .copiable_definition(object.id)?
                .triggered
                .is_empty()
            && observers.gained_abilities(object).is_empty())
    };
    for holder in objects.chain(emblems) {
        let (object, you, abilities) = match holder {
            // CR 113.6m, 702.29c: a card in a graveyard observes through its
            // graveyard abilities (a discarded card's among them), under its
            // owner's control (CR 108.4a, 603.3a).
            Holder::Card(object) => {
                let you = match object.zone {
                    Zone::Graveyard { owner }
                        if observers
                            .copiable_definition(object.id)?
                            .triggered
                            .iter()
                            .any(|ability| {
                                ability.functioning_zone == FunctioningZone::Graveyard
                            }) =>
                    {
                        owner
                    }
                    // CR 702.62a, 108.4a: a face-up exiled card observes
                    // through its exile abilities under its owner.
                    Zone::Exile if object.exiled_face_down.is_none() => {
                        if no_triggers(object)? {
                            continue;
                        }
                        observers
                            .card_owner(object.id.card)
                            .ok_or("missing exiled card")?
                    }
                    // CR 603.11, 607.2a: a hand card observes only the
                    // event naming it, under its owner.
                    Zone::Hand { owner }
                        if matches!(&witness, TriggerEventWitness::StaticApplied { object: applied, .. }
                            if *applied == object.id) =>
                    {
                        owner
                    }
                    _ if object.present_on_battlefield() || Some(object.id) == cast_source => {
                        if object.zone != Zone::Stack && no_triggers(object)? {
                            continue;
                        }
                        object.controller
                    }
                    _ => continue,
                };
                // CR 113.10, 603.10: the abilities the object has when the
                // observers read it, printed and granted.
                (
                    Some(object),
                    you,
                    observers.object_triggered_abilities(object.id)?,
                )
            }
            // CR 109.4c: an emblem's owner controls its abilities.
            Holder::Emblem(emblem) => (
                None,
                emblem.owner,
                observers.emblem_triggered_abilities(emblem)?,
            ),
        };
        let attached_player = match object.and_then(|object| object.attached_to) {
            Some(AttachmentHost::Player { player }) => Some(player),
            _ => None,
        };
        let identity = |r: &Ref| match r {
            Ref::Source => object.map(|object| object.id),
            Ref::AttachedTo => object
                .and_then(|object| object.attached_to)
                .and_then(AttachmentHost::object),
            _ => None,
        };
        // CR 607.2d: the observer's linked chosen type or color. With none, the
        // unsubstituted term reads Unknown and matches nothing.
        let chosen = object
            .and_then(|object| object.entry_selection.as_ref())
            .and_then(|selection| selection.event_choice());
        for held in abilities {
            let (ability, definition) = (held.ability, held.definition);
            let printed = || held.key.ok_or("printed trigger without its values key");
            for pattern in definition.condition.event_alternatives() {
                if pattern.casts_source() != object.is_some_and(|object| object.zone == Zone::Stack)
                    || split.is_some_and(|back| pattern.looks_back() != back)
                {
                    continue;
                }
                let linked = chosen
                    .as_ref()
                    .map(|value| pattern.with_source_choice(Some(value)));
                let players = PlayerView {
                    you,
                    enchanted_player: if pattern.names_enchanted_player() {
                        let Some(player) = attached_player else {
                            continue;
                        };
                        Some(player)
                    } else if pattern.names_host_controller() {
                        let Some(host) = identity(&Ref::AttachedTo) else {
                            continue;
                        };
                        Some(observers.current(host)?.controller)
                    } else {
                        None
                    },
                };
                let (matches, matched_member) = pattern_holds(
                    &seen,
                    &mut reads,
                    before.as_deref(),
                    linked.as_ref().unwrap_or(pattern),
                    &Observer {
                        object,
                        players,
                        entered_role: event_object_handle_roles(definition)
                            .contains(&EventObjectRole::Entered),
                    },
                    &identity,
                )?;
                // "Triggers only once each turn": this incarnation's use, read
                // from the live ledger so simultaneous occurrences see it. Its
                // values are read where it was observed: a look-back observer
                // may have left with the event (CR 603.10a).
                let use_key = definition
                    .condition
                    .once_each_turn()
                    .then(|| {
                        TriggerUse::of(object.map(|object| object.id), held.key, ability)
                            .ok_or("trigger limit outside a printed or granted ability")
                    })
                    .transpose()?;
                // CR 603.2h: "Do this only once each turn" triggers only if
                // the source's controller has not yet taken the action this
                // turn through this incarnation's ability. Accepting the
                // action at resolution records it.
                let live_txn = staged.as_ref().unwrap_or(after);
                let action_taken = definition.condition.action_once_each_turn()
                    && match (ability, object) {
                        (EffectiveTriggerAbility::Intrinsic { index }, Some(object)) => {
                            live_txn.state.rules.action_uses.contains(&ActionUse {
                                source: object.id,
                                key: printed()?,
                                ability: index,
                                player: you,
                            })
                        }
                        _ => return Err("action limit outside a printed ability".into()),
                    };
                if matches
                    && !action_taken
                    && use_key.is_none_or(|key| !live_txn.state.rules.trigger_uses.contains(&key))
                    // CR 102.1, 500.1: "during your turn" or an opponent's.
                    && super::in_turn_window(live_txn, definition.condition.turn(), you)
                    && match object {
                        Some(object) => matches!(
                            (definition.functioning_zone, object.zone),
                            (FunctioningZone::Battlefield, Zone::Battlefield)
                                | (FunctioningZone::Stack, Zone::Stack)
                                | (FunctioningZone::Exile, Zone::Exile)
                                | (FunctioningZone::Hand, Zone::Hand { .. })
                                | (FunctioningZone::Graveyard, Zone::Graveyard { .. })
                        ),
                        None => definition.functioning_zone == FunctioningZone::Command,
                    }
                    && observers.is_live(you)
                {
                    let mut matched_witness = matched_member.unwrap_or_else(|| witness.clone());
                    if pattern.matches_each_counter_placed()
                        && let TriggerEventWitness::CounterChanged { ordinal, .. } =
                            &mut matched_witness
                    {
                        *ordinal = Some(0);
                    }
                    if let TriggerEventWitness::CardDrawn {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::AttackerUnblocked {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::LifeGained {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::DamagePrevented {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Discarded {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Milled {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::CoinFlip {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::StaticApplied {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::KeywordAction {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::LandPlayed {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Sacrificed {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::Blocked {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::BlockedCreature {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::BlockedByCreature {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::BecameBlocked {
                        controller_at_match,
                        ..
                    }
                    | TriggerEventWitness::PermanentDamaged {
                        controller_at_match,
                        ..
                    } = &mut matched_witness
                    {
                        *controller_at_match = you;
                    }
                    if let TriggerEventWitness::SpellCast { cast } = &mut matched_witness
                        && spell_copy::freezes_announcement(definition)
                    {
                        cast.announcement =
                            Some(observers.freeze_spell_announcement(observers.top()?)?);
                    }
                    if let TriggerEventWitness::SpellCast { cast } = &mut matched_witness
                        && matches!(pattern, EventPattern::Cast { target, .. } if !target.is_empty())
                    {
                        let facts = observers
                            .present_targets(cast)
                            .map(|o| observers.object_before(o.id))
                            .collect::<Result<_, _>>()?;
                        cast.target_facts = facts;
                    }
                    // The discarded card is evidence only when the pattern
                    // read its characteristics.
                    if let TriggerEventWitness::Discarded { movement, card, .. } =
                        &mut matched_witness
                        && pattern.object().is_some_and(Pred::reads_characteristics)
                    {
                        *card = Some(Box::new(observers.object_before(movement.successor)?));
                    }
                    if let TriggerEventWitness::Milled {
                        movements, card, ..
                    } = &mut matched_witness
                        && let EventPattern::Mills { card: pred, .. } = pattern
                        && pred.reads_characteristics()
                    {
                        let milled = first_milled(observers, pred, movements, players, &identity)
                            .ok_or("missing matched milled card")?;
                        *card = Some(Box::new(observers.object_before(milled)?));
                    }
                    if let TriggerEventWitness::LandPlayed { movement, land, .. } =
                        &mut matched_witness
                        && pattern.object().is_some_and(Pred::reads_characteristics)
                    {
                        *land = Some(Box::new(observers.object_before(movement.successor)?));
                    }
                    if let TriggerEventWitness::DamageDealt {
                        match_recipient, ..
                    } = &mut matched_witness
                        && matches!(
                            pattern,
                            EventPattern::DealsDamage {
                                permanent_recipient: Some(_),
                                ..
                            }
                        )
                    {
                        *match_recipient = reads.damage_match_recipient.clone();
                    }
                    let source_facts = object
                        .map(|object| observers.object_before(object.id))
                        .transpose()?;
                    let member_key = before.as_deref().and_then(|context| {
                        context.member.as_ref().map(|member| {
                            (
                                member.clone(),
                                source_facts.as_ref().map(|facts| facts.object),
                                ability,
                            )
                        })
                    });
                    if let (Some(context), Some(key)) = (&before, &member_key)
                        && context.seen.contains(key)
                    {
                        break;
                    }
                    // CR 603.2, 603.4: the condition read as the event occurs:
                    // the occurrence's own condition, read only now, or the
                    // first of an intervening "if"'s two reads.
                    let mut binding = EventBinding::from_witness(
                        &matched_witness,
                        definition.condition.event(),
                        event_objects,
                        after,
                        &[],
                    )?;
                    if let EventPattern::CountersPlaced {
                        placer: Some(placer),
                        ..
                    } = pattern
                        && let Some(change) = matched_witness.shared_counter_change()
                        && let CounterHolder::Object { object: holder, .. } = change.holder
                    {
                        let occurrence = before
                            .as_deref()
                            .ok_or("missing counter occurrence")?
                            .occurrence;
                        let damage = occurrence
                            .actual
                            .damage
                            .as_ref()
                            .ok_or("missing shared damage placement")?;
                        // CR 603.2, 608.2h: "that many" on a qualified
                        // placement is the amount put by the matching players.
                        // The commit authenticated this join and its whole delta.
                        let mut amount = Quantity::zero();
                        for (placement, application) in damage
                            .placements
                            .iter()
                            .zip(occurrence.counter_applications())
                        {
                            if application.holder == Some(holder)
                                && application.counter.as_ref() == Some(&change.counter)
                                && player_in(placer, Some(placement.placer), players)
                            {
                                amount.add(&application.amount);
                            }
                        }
                        if amount <= Quantity::zero() {
                            return Err("matching counter placement has no amount".into());
                        }
                        binding.amounts.insert(EventAmountRole::Occurrence, amount);
                    }
                    // CR 603.2c, 608.2h: "that many" attackers are those the
                    // matching declaration counts.
                    if pattern.supplies_amount(EventAmountRole::Occurrence)
                        && let Some(count) =
                            attack_count(pattern, &matched_witness, players, |attacker, pred| {
                                holds(
                                    pred,
                                    Some(&observers.frozen_event_fact(attacker)),
                                    players,
                                    attacker.object,
                                    &identity,
                                )
                            })
                    {
                        binding
                            .amounts
                            .insert(EventAmountRole::Occurrence, Quantity::from(count as i64));
                    }
                    let condition = choices::match_condition(definition)?;
                    let match_condition = condition
                        .as_ref()
                        .map(|condition| {
                            observers.check_trigger_condition(
                                condition,
                                &TriggerInstance {
                                    ability,
                                    source: object.map(|object| object.id),
                                    key: held.key,
                                    controller: you,
                                    source_facts: source_facts.as_ref(),
                                    witness: &matched_witness,
                                    binding: &binding,
                                },
                                TriggerStage::Match,
                            )
                        })
                        .transpose()?;
                    let death_controller = if binds_death_controller(definition) {
                        Some(
                            observers
                                .current(subject.ok_or("missing object trigger subject")?)?
                                .controller,
                        )
                    } else {
                        None
                    };
                    if let Some(check) = &match_condition {
                        // CR 114.5: a command-zone gate keeps its evidence on the
                        // trigger, without inventing a card for the card trace.
                        if let Some(facts) = &source_facts {
                            let txn = staged.get_or_insert_with(|| {
                                let mut s = after.fork();
                                s.in_rule_step = after.in_rule_step;
                                s
                            });
                            txn.record_event(Event::TriggerConditionChecked {
                                source: facts.object,
                                controller: you,
                                ability,
                                stage: InterveningStage::Match {
                                    occurrence: event.clone(),
                                },
                                check: check.clone(),
                            })?;
                        }
                        if !check.passed {
                            continue;
                        }
                    }
                    let txn = staged.get_or_insert_with(|| {
                        let mut s = after.fork();
                        s.in_rule_step = after.in_rule_step;
                        s
                    });
                    // CR 603.2c: the placement has one occurrence per
                    // settled counter. A once-per-turn ability uses only one.
                    let mut units = 1;
                    if let TriggerEventWitness::CounterChanged {
                        ordinal: Some(_),
                        change,
                        ..
                    } = &matched_witness
                        && use_key.is_none()
                    {
                        let requested = change.delta().to_usize().unwrap_or(usize::MAX);
                        txn.preflight_trigger_emission(requested)?;
                        units = u32::try_from(requested)
                            .map_err(|_| "counter trigger count outside stack capacity")?;
                    }
                    // CR 603.2d: each unit triggers once more per matching
                    // additional-triggers static. "Triggers only once each
                    // turn" caps that count at one (CR 101.2: the "can't"
                    // beats the extra triggers).
                    // CR 603.2d: an emblem is no permanent, so no
                    // additional-triggers static reaches it.
                    let times = match (use_key, object) {
                        (Some(_), _) | (None, None) => 1,
                        (None, Some(object)) => {
                            1 + additional_triggers(
                                after,
                                &mut additional,
                                (&seen, &matched_witness),
                                (object, ability, event),
                            )?
                        }
                    };
                    let copies = units
                        .checked_mul(times)
                        .ok_or("additional trigger count outside stack capacity")?;
                    if times > 1 {
                        txn.preflight_trigger_emission(copies as usize)?;
                    }
                    if let (Some(context), Some(key)) = (&mut before, member_key) {
                        context.seen.insert(key);
                    }
                    // CR 603.4: only an ability that actually triggered uses its limit.
                    if let Some(key) = use_key
                        && !txn.rules_mut().trigger_uses.insert(key)
                    {
                        return Err("trigger limit already used".into());
                    }
                    for role in event_object_handle_roles(definition) {
                        let row = binding
                            .objects
                            .get_mut(&role)
                            .filter(|row| row.facts.zone == Zone::Battlefield)
                            .ok_or("missing public event object binding")?;
                        row.handles = txn.capture_trigger_source_handles(row.facts.object)?;
                    }
                    // CR 113.7a: what granted it, as the observers read it.
                    let granted_by = ability
                        .granted()
                        .map(|grant| ability_layers::GrantedBy::read(observers, grant))
                        .transpose()?;
                    let rows = std::iter::repeat_n(
                        (
                            source_facts,
                            granted_by,
                            match_condition,
                            matched_witness,
                            binding,
                        ),
                        copies as usize,
                    );
                    for (
                        index,
                        (source_facts, granted_by, match_condition, mut witness, binding),
                    ) in (0..copies).zip(rows)
                    {
                        if let TriggerEventWitness::CounterChanged {
                            ordinal: Some(ordinal),
                            ..
                        } = &mut witness
                        {
                            *ordinal = index / times;
                        }
                        txn.enqueue_trigger(
                            (ability, held.key),
                            players,
                            source_facts,
                            granted_by,
                            death_controller,
                            match_condition,
                            (event.clone(), witness, binding, index % times),
                        )?;
                    }

                    // A single witness can satisfy multiple alternatives (CR 603.2c).
                    break;
                }
            }
        }
    }
    Ok(())
}

/// What one event shows every observer: the facts its patterns read.
#[derive(Clone, Copy)]
struct EventSeen<'a> {
    observers: &'a RulesTxn,
    witness: &'a TriggerEventWitness,
    /// CR 603.10a: the observers are the game before the event.
    look_back: bool,
    enters: bool,
    dies: bool,
    subject: Option<ObjectId>,
    dying: Option<&'a Object>,
}

/// Facts read at most once per event, for the observers that need them.
#[derive(Default)]
struct EventReads {
    entry_facts: Option<ObjectBefore>,
    damage_match_recipient: Option<Box<ObjectBefore>>,
}

/// The permanent or card a pattern is tested for, and its controller.
struct Observer<'a> {
    /// `None` for an emblem (CR 114.5).
    object: Option<&'a Object>,
    players: PlayerView,
    /// The pattern's ability binds the entering object (CR 603.6a).
    entered_role: bool,
}

/// CR 603.2: whether `pattern` sees the event as `observer` reads it, and
/// the evidence it matched. Trigger matching and an additional
/// trigger's cause (CR 603.2d) both read events through this one matcher.
fn pattern_holds(
    seen: &EventSeen<'_>,
    reads: &mut EventReads,
    before: Option<&ActualTriggerContext<'_>>,
    pattern: &EventPattern,
    observer: &Observer<'_>,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Result<(bool, Option<TriggerEventWitness>), String> {
    let EventSeen {
        observers,
        witness,
        enters,
        dies,
        subject,
        dying,
        ..
    } = *seen;
    let &Observer {
        object,
        players,
        entered_role,
    } = observer;
    let mut matched_member = None;
    let matches = match pattern {
        // CR 106.6, 603.7a: only spending the unit raises it.
        EventPattern::ManaSpent { .. } => false,
        // CR 614.6: only a replacement's own body reads it.
        EventPattern::Spared { .. } => false,
        EventPattern::CounterThreshold { .. } | EventPattern::CountersPlaced { .. } => {
            // CR 603.2c: "one or more counters" of any kind is one
            // occurrence per recipient. Only an earlier matching placement
            // in this same occurrence can have satisfied the pattern.
            matches!(&witness, TriggerEventWitness::CounterChanged { member, change, holder, .. }
                if counter_pattern_holds(pattern, change, &observers.frozen_event_fact(holder),
                    players, &identity)
                    && !(matches!(pattern, EventPattern::CountersPlaced { counter: None, .. })
                        && before.is_some_and(|context| context.members.iter()
                            .take_while(|other| other.id != *member)
                            .filter_map(Actual::counters)
                            .any(|earlier| earlier.holder == change.holder
                                && counter_pattern_holds(pattern, earlier,
                                    &observers.frozen_event_fact(holder), players, &identity)))))
        }
        EventPattern::Enters {
            object: pred,
            from,
            created,
        } => {
            enters && witness.entry_from_holds(*from, *created, players.you) && {
                let subject = subject.ok_or("missing entrant identity")?;
                if pred.reads_characteristics() || entered_role {
                    if reads.entry_facts.is_none() {
                        reads.entry_facts = Some(observers.object_before(subject)?);
                    }
                    let entrant = reads.entry_facts.as_ref().ok_or("missing entrant facts")?;
                    let facts = observers.frozen_event_fact(entrant);
                    let found = entrant.zone == Zone::Battlefield
                        && holds(pred, Some(&facts), players, subject, &identity);
                    if found {
                        matched_member = Some(self::entry_witness(entrant, witness)?);
                    }
                    found
                } else {
                    holds(pred, None::<&Frozen>, players, subject, &identity)
                }
            }
        }
        EventPattern::Dies { object: pred } => {
            dies && dying.is_some_and(|dying| {
                holds(
                    pred,
                    Some(&observers.object_facts(dying)),
                    players,
                    dying.id,
                    &identity,
                )
            })
        }
        EventPattern::BecomesTapped {
            object: pred,
            activator: Some(activator),
            produced,
            ..
        } => {
            matches!(witness, TriggerEventWitness::ManaProduced { production, .. }
                if produced_type_holds(*produced, production))
                && player_in(
                    activator,
                    witness.player_for_role(kir::EventPlayerRole::ActivatingPlayer, None),
                    players,
                )
                && witness.bound_facts().is_some_and(|producer| {
                    mana_producer_holds(
                        observers,
                        object.map(|o| o.id),
                        pred,
                        observers.frozen_event_fact(producer),
                        players,
                        &identity,
                    )
                })
        }
        EventPattern::BecomesTapped {
            object: pred,
            activator: None,
            untapped,
            payment,
            produced: _,
        } => {
            matches!(&witness, TriggerEventWitness::Tapped { object: tapped, untapped: changed,payment:paid }
            if changed == untapped && tap_payment_holds(payment.as_ref(),paid.as_deref(),|filter,source|{
                holds(filter,Some(&observers.frozen_event_fact(source)),players,source.object,&identity)
            }) && holds(
                pred,
                Some(&observers.frozen_event_fact(tapped)),
                players,
                tapped.object,
                &identity,
            ))
        }
        EventPattern::BecomesStatus {
            object: pred,
            status: expected,
        } => {
            matches!(&witness, TriggerEventWitness::BecameStatus { object: turned, status }
                if expected == status
                    && holds(pred, Some(&observers.frozen_event_fact(turned)), players,
                        turned.object, &identity))
        }
        EventPattern::Attacks {
            attacker: pred,
            defender,
        } => {
            matches!(&witness, TriggerEventWitness::CreatureAttacked { attacker, defender: destination, .. }
                if attack_defender_holds(defender.as_ref(), *destination, players)
                && holds(pred, Some(&observers.frozen_event_fact(attacker)),
                    players, attacker.object, &identity))
        }
        EventPattern::AttackDeclaration { .. } => {
            attack_declaration_holds(pattern, witness, players, |attacker, pred| {
                holds(
                    pred,
                    Some(&observers.frozen_event_fact(attacker)),
                    players,
                    attacker.object,
                    &identity,
                )
            })
        }
        // CR 506.5, 702.83a: "attacks alone"; CR 702.149a: with a
        // greater-power attacker.
        EventPattern::AttacksAlone { attacker: pred }
        | EventPattern::AttacksWithGreaterPower { attacker: pred } => {
            matches!(&witness, TriggerEventWitness::CreatureAttacked { attacker, alone, outpowered, .. }
                if match pattern {
                    EventPattern::AttacksAlone { .. } => *alone,
                    _ => *outpowered,
                } && holds(pred, Some(&observers.frozen_event_fact(attacker)), players, attacker.object, &identity))
        }
        EventPattern::Cast {
            targets_source,
            target,
            ..
        } => {
            matches!(&witness, TriggerEventWitness::SpellCast { cast }
                if (!*targets_source || object.is_some_and(|object| cast.targets.contains(&object.id)))
                    // CR 601.2c, 115.9b: a targeted permanent as
                    // cast; a card in another zone, or a target
                    // that left while costs were paid, is none.
                    && (target.is_empty() || observers.present_targets(cast).any(|o| {
                        holds(target, Some(&observers.object_facts(o)), players, o.id, &identity)
                    }))
                    && cast_spell_holds(observers, pattern, cast, players, observers.is_live(cast.caster), &identity))
        }
        // CR 707.10: a copy isn't cast; only a copy pattern sees it.
        EventPattern::Copy { copier, spell } => {
            matches!(&witness, TriggerEventWitness::SpellCopied { copy }
                if player_in(copier, Some(copy.copier), players)
                    && copy_spell_holds(spell, copy, players, observers.is_live(copy.copier), &identity))
        }
        // CR 602.2: the source as announced, or last known.
        EventPattern::Activates {
            player,
            source,
            from,
        } => {
            matches!(&witness, TriggerEventWitness::AbilityActivated { activation }
                if player_in(player, Some(activation.player), players)
                    && from.is_none_or(|from| history_query::zone_matches(from, Some(activation.from), players.you))
                    && holds(source, Some(&observers.frozen_event_fact(&activation.source)), players, activation.source.object, &identity))
        }
        EventPattern::AttacksUnblocked { attacker: pred } => {
            matches!(&witness, TriggerEventWitness::AttackerUnblocked { attacker, .. }
                if holds(pred, Some(&observers.frozen_event_fact(attacker)), players, attacker.object, &identity))
        }
        EventPattern::Draws { player, .. } => {
            matches!(&witness, TriggerEventWitness::CardDrawn { player: drawing, .. }
                if player_in(player, Some(*drawing), players))
        }
        // CR 603.11, 607.2a: only the object the static applied to.
        EventPattern::LinkedStaticApplied { ability } => {
            matches!(&witness, TriggerEventWitness::StaticApplied { object: applied, ability: actual, .. }
                if ability == actual && object.is_some_and(|object| object.id == *applied))
        }
        EventPattern::CoinFlip { player, won } => {
            matches!(&witness, TriggerEventWitness::CoinFlip { player: flipper, won: actual, .. }
                if won == actual && player_in(player, Some(*flipper), players))
        }
        EventPattern::KeywordAction { subject, action } => {
            matches!(&witness, TriggerEventWitness::KeywordAction { player: actor, action: actual,participant, .. }
            if action == actual && match (subject,participant.as_deref()) {
                (kir::ActionSubject::Player(player),None)=>player_in(player,Some(*actor),players),
                (kir::ActionSubject::Object(pred),Some(object)) =>
                    holds(pred,Some(&observers.frozen_event_fact(object)),players,object.object,&identity),
                _=>false,
            })
        }
        EventPattern::StepBegins { .. } => step_pattern_holds(pattern, witness, players),
        EventPattern::DayNightChanged { to } => {
            matches!(witness, TriggerEventWitness::DayNightChanged { to: became } if became == to)
        }
        EventPattern::DealsDamage {
            permanent_recipient,
            ..
        } => {
            if let TriggerEventWitness::DamageDealt {
                kind,
                damage,
                match_source,
                ..
            } = &witness
            {
                if permanent_recipient.is_some()
                    && reads.damage_match_recipient.is_none()
                    && let DamageRecipient::Permanent { object } = damage.recipient
                {
                    reads.damage_match_recipient = Some(Box::new(observers.object_before(object)?));
                }
                grouping::damage_holds(
                    pattern,
                    *kind,
                    damage,
                    (
                        match_source
                            .as_deref()
                            .map(|facts| observers.frozen_event_fact(facts)),
                        reads
                            .damage_match_recipient
                            .as_deref()
                            .map(|facts| observers.frozen_event_fact(facts)),
                    ),
                    players,
                    &identity,
                )
            } else {
                false
            }
        }
        EventPattern::Grouped { pattern, by }
            if (enters
                || witness.involves_graveyard()
                || matches!(
                    witness,
                    TriggerEventWitness::DamageDealt { .. } | TriggerEventWitness::Discarded { .. }
                ))
                && before.is_some() =>
        {
            matched_member = observers.grouped_match(
                before.expect("committed event scope"),
                pattern,
                *by,
                players,
                &identity,
            )?;
            matched_member.is_some()
        }
        EventPattern::Grouped { .. } => false,
        EventPattern::GainsLife { player, .. } => {
            matches!(&witness, TriggerEventWitness::LifeGained { player: gaining, .. }
                if player_in(player, Some(*gaining), players))
        }
        EventPattern::DamagePrevented { recipient, .. } => {
            matches!(&witness, TriggerEventWitness::DamagePrevented { player, .. }
                if recipient.as_ref().is_some_and(|who| player_in(who, Some(*player), players)))
        }
        // CR 603.10, 702.29d: the discarded card as it is now;
        // a cycle is a discard.
        EventPattern::Discards {
            player,
            card,
            cycled,
            ..
        } => {
            matches!(&witness, TriggerEventWitness::Discarded {
                player: discarding, movement, cycled: was_cycled, ..
            }
            if player_in(player, Some(*discarding), players)
                && (!*cycled || *was_cycled)
                && if card.reads_characteristics() {
                    observers.current(movement.successor).is_ok_and(|c| {
                        holds(card, Some(&observers.object_facts(c)), players,
                            movement.successor, &identity)
                    })
                } else {
                    identity_holds(card, movement.successor, &identity)
                })
        }
        // CR 701.17c: any milled card, read where it was put.
        EventPattern::Mills { player, card } => {
            matches!(&witness, TriggerEventWitness::Milled { player: milling, movements, .. }
            if player_in(player, Some(*milling), players)
                && first_milled(observers, card, movements, players, &identity).is_some())
        }
        // CR 116.2a, 305.4: the played land as the permanent it became.
        EventPattern::LandPlayed {
            player,
            land,
            from,
            not_from,
        } => {
            matches!(&witness, TriggerEventWitness::LandPlayed { player: playing, movement, .. }
            if player_in(player, Some(*playing), players)
                && cast_zone_holds(*from, *not_from, movement.from, players.you)
                && if land.reads_characteristics() {
                    observers.current(movement.successor).is_ok_and(|c| {
                        holds(land, Some(&observers.object_facts(c)), players,
                            movement.successor, &identity)
                    })
                } else {
                    identity_holds(land, movement.successor, &identity)
                })
        }
        EventPattern::Moves { .. } => {
            matched_member =
                grouping::move_witness(observers, pattern, witness, players, identity)?;
            matched_member.is_some()
        }
        // CR 603.10a: the sacrificed permanent as it last
        // existed on the battlefield.
        EventPattern::Sacrifices {
            player,
            object: pred,
        } => {
            matches!(&witness, TriggerEventWitness::Sacrificed { player: actor, object: sacrificed, .. }
                if player_in(player, Some(*actor), players)
                    && sacrificed.zone == Zone::Battlefield
                    && holds(pred, Some(&observers.frozen_event_fact(sacrificed)), players, sacrificed.object, &identity))
        }
        EventPattern::LeavesBattlefield {
            object: pred,
            without_dying,
            to,
        } => {
            witness.leaves_to(*to, players.you)
                && !(*without_dying && witness.dies())
                && dying.is_some_and(|leaving| {
                    holds(
                        pred,
                        Some(&observers.object_facts(leaving)),
                        players,
                        leaving.id,
                        &identity,
                    )
                })
        }
        EventPattern::Blocks { blocker: pred } => {
            matches!(&witness, TriggerEventWitness::Blocked { blocker: facts, .. }
                if holds(pred, Some(&observers.frozen_event_fact(facts)), players, facts.object, &identity))
        }
        // CR 509.3b, 509.3d, 509.3f: one pair, both creatures as
        // they were declared.
        EventPattern::BlockingPair {
            subject,
            attacker: attacker_pred,
            blocker: blocker_pred,
        } => {
            let pair = match (subject, &witness) {
                (
                    kir::BlockingSubject::Blocker,
                    TriggerEventWitness::BlockedCreature {
                        blocker, attacker, ..
                    },
                )
                | (
                    kir::BlockingSubject::Attacker,
                    TriggerEventWitness::BlockedByCreature {
                        blocker, attacker, ..
                    },
                ) => Some((attacker, blocker)),
                _ => None,
            };
            pair.is_some_and(|(attacker, blocker)| {
                [(attacker_pred, attacker), (blocker_pred, blocker)]
                    .into_iter()
                    .all(|(pred, facts)| {
                        holds(
                            pred,
                            Some(&observers.frozen_event_fact(facts)),
                            players,
                            facts.object,
                            &identity,
                        )
                    })
            })
        }
        EventPattern::BecomesBlocked { attacker: pred } => {
            matches!(&witness, TriggerEventWitness::BecameBlocked { attacker: facts, .. }
                if holds(pred, Some(&observers.frozen_event_fact(facts)), players, facts.object, &identity))
        }
        EventPattern::IsDealtDamage {
            object: pred,
            combat,
        } => {
            matches!(&witness, TriggerEventWitness::PermanentDamaged { kind, recipient: facts, .. }
                if (!*combat || *kind == DamageKind::Combat)
                    && holds(pred, Some(&observers.frozen_event_fact(facts)), players, facts.object, &identity))
        }
        EventPattern::BecomesTarget { .. } | EventPattern::AnyOf { .. } => false,
    };
    Ok((matches, matched_member))
}

/// One printed additional-triggers static (CR 603.2d): its source, the
/// sources whose abilities it reaches, its cause and its count.
type Additional<'a> = (&'a Object, &'a Scope, &'a EventPattern, u32);

/// CR 603.2d: how many additional times `ability` of `object` triggers on
/// this event. Each static counts when its scope holds `object` and one
/// alternative of its cause holds for the witness the ability matched (any
/// member of a grouped one), read by the one matcher with the static's
/// controller as "you". The checker admits only causes
/// that don't look back and name no source (CR 603.10a), so a look-back
/// event, a target occurrence and a delayed, rule or effect trigger never
/// count.
fn additional_triggers<'a>(
    after: &'a RulesTxn,
    statics: &mut Option<Vec<Additional<'a>>>,
    (seen, matched): (&EventSeen<'_>, &TriggerEventWitness),
    (object, ability, event): (&Object, EffectiveTriggerAbility, &TriggerOccurrenceId),
) -> Result<u32, String> {
    // CR 603.2d, 110.1: only a permanent's ability; a spell's own (storm,
    // cascade) is not one.
    if seen.look_back
        || !object.present_on_battlefield()
        || !matches!(
            ability,
            EffectiveTriggerAbility::Gained { .. }
                | EffectiveTriggerAbility::FaceDown { .. }
                | EffectiveTriggerAbility::Intrinsic { .. }
                | EffectiveTriggerAbility::Granted { .. }
        )
        || matches!(
            event,
            TriggerOccurrenceId::Target(_) | TriggerOccurrenceId::ManaSpent(_)
        )
    {
        return Ok(0);
    }
    let statics = match statics {
        Some(statics) => statics,
        None => {
            let mut found = vec![];
            for (source, effect) in after.battlefield_statics(None)? {
                if let Some(StaticRule::AdditionalTriggers {
                    affects,
                    cause,
                    count,
                }) = after.unpack_static_rule(source, effect, |rule| {
                    matches!(rule, StaticRule::AdditionalTriggers { .. })
                })? {
                    found.push((source, affects, cause, *count));
                }
            }
            statics.insert(found)
        }
    };
    if statics.is_empty() {
        return Ok(0);
    }
    let witnesses: Vec<&TriggerEventWitness> = match matched {
        TriggerEventWitness::Grouped { members, .. } => {
            members.iter().map(|member| &member.witness).collect()
        }
        single => vec![single],
    };
    let facts = after.color_layer(object.id)?;
    let mut extra = 0u32;
    for &(source, affects, cause, count) in statics.iter() {
        if !after.static_matches(affects, source, object, &facts, object.controller)? {
            continue;
        }
        let observer = Observer {
            object: Some(source),
            players: source.controller.into(),
            entered_role: false,
        };
        let mut caused = false;
        for witness in &witnesses {
            let seen = EventSeen {
                observers: seen.observers,
                witness,
                look_back: false,
                enters: witness.enters(),
                dies: false,
                subject: witness.subject(),
                dying: None,
            };
            let mut reads = EventReads::default();
            for alternative in cause.alternatives() {
                caused |=
                    pattern_holds(&seen, &mut reads, None, alternative, &observer, &|_| None)?.0;
            }
        }
        if caused {
            extra = extra
                .checked_add(count)
                .ok_or("additional trigger count outside stack capacity")?;
        }
    }
    Ok(extra)
}

/// CR 701.17c: the first milled card `card` matches, found in the public
/// zone it was put into.
fn first_milled(
    observers: &RulesTxn,
    card: &Pred,
    movements: &[MoveOutcome],
    players: PlayerView,
    identity: &impl Fn(&Ref) -> Option<ObjectId>,
) -> Option<ObjectId> {
    movements
        .iter()
        .filter(|moved| matches!(moved.destination, Zone::Graveyard { .. } | Zone::Exile))
        .map(|moved| moved.successor)
        .find(|&milled| {
            if card.reads_characteristics() {
                observers.current(milled).is_ok_and(|c| {
                    holds(
                        card,
                        Some(&observers.object_facts(c)),
                        players,
                        milled,
                        identity,
                    )
                })
            } else {
                identity_holds(card, milled, identity)
            }
        })
}
