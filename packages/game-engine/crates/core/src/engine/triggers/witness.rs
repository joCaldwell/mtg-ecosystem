use super::*;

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

    #[inline]
    pub(super) fn collect_trigger_witness_staged(
        &mut self,
        before: Option<ActualTriggerContext<'_>>,
        event: TriggerOccurrenceId,
        witness: TriggerEventWitness,
    ) -> Result<(), String> {
        collect_trigger_witness_staged(self, before, event, witness)
    }
}

fn collect_trigger_witness(
    txn: &mut RulesTxn,
    before: Option<ActualTriggerContext<'_>>,
    event: TriggerOccurrenceId,
    witness: TriggerEventWitness,
) -> Result<(), String> {
    // Prepare the complete payload/history transaction off-state as well.
    // Even a direct collector failure publishes no sibling, handle or trace.
    let mut staged = txn.fork();
    staged.in_rule_step = txn.in_rule_step;
    match staged.collect_trigger_witness_staged(before, event, witness) {
        Ok(()) => {
            txn.commit_staged_state(staged);
            Ok(())
        }
        Err(reason) => {
            txn.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
            Err(reason)
        }
    }
}

fn collect_trigger_witness_staged(
    txn: &mut RulesTxn,
    mut before: Option<ActualTriggerContext<'_>>,
    event: TriggerOccurrenceId,
    witness: TriggerEventWitness,
) -> Result<(), String> {
    let dies = witness.dies();
    let enters = witness.enters();

    let subject = witness.subject();
    let after = txn.fork();
    let observers = if witness.looks_back() {
        before
            .as_ref()
            .ok_or("leave trigger requires actual pre-event lookback")?
            .prior
    } else {
        &after
    };
    // Capture from the actual event's resulting game, including genuine
    // legacy leaves. Prepared damage retains assignment-time facts, while
    // a damage source's predicate reads this exact incarnation still on
    // the battlefield under the continuous effects that exist now (603.10).
    let damage_match_source = match &witness {
        TriggerEventWitness::DamageDealt { damage, .. } => {
            observers.settled_damage_source(damage)?
        }
        _ => None,
    };
    // CR 700.4, 603.10a: a dying object is read on the battlefield
    // immediately before the event.
    let dying = if dies || witness.leaves() {
        let subject = subject.ok_or("missing object trigger subject")?;
        observers
            .current(subject)
            .ok()
            .filter(|o| o.present_on_battlefield())
    } else {
        None
    };
    let mut event_binding = None;
    // Filled once per actual entry, only for observers that need its characteristics.
    let mut entry_facts = None;
    // CR 702.29c: the discarded card observes its own discard from the
    // graveyard it was put into.
    let discarded = match &witness {
        TriggerEventWitness::Discarded { movement, .. }
            if matches!(movement.destination, Zone::Graveyard { .. }) =>
        {
            Some(movement.successor)
        }
        _ => None,
    };
    let cast_source = match &witness {
        TriggerEventWitness::SpellCast { cast } => Some(cast.spell.object),
        _ => None,
    };
    for object in observers
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.present_on_battlefield() || Some(o.id) == discarded || Some(o.id) == cast_source
        })
        .filter(|o| {
            !matches!(
                &witness,
                TriggerEventWitness::Tapped { .. } | TriggerEventWitness::TurnedFaceUp { .. }
            ) || Some(o.id) == subject
        })
    {
        let you = object.controller;
        let attached_player = match object.attached_to {
            Some(AttachmentHost::Player { player }) => Some(player),
            _ => None,
        };
        let identity = |r: &Ref| match r {
            Ref::Source => Some(object.id),
            Ref::AttachedTo => object.attached_to.and_then(AttachmentHost::object),
            _ => None,
        };
        // CR 113.10, 603.10: the abilities the object has when the
        // observers read it, printed and granted.
        for (ability, definition) in observers.object_triggered_abilities(object.id)? {
            for pattern in definition.condition.pattern().alternatives() {
                let mut entry_witness = None;
                if pattern.casts_source() != (object.zone == Zone::Stack) {
                    continue;
                }
                let matches = match pattern {
                    // CR 106.6, 603.7a: only spending the unit raises it.
                    EventPattern::ManaSpent { .. } => false,
                    EventPattern::CounterThreshold {
                        object: pred,
                        counter,
                        threshold,
                        increasing,
                    } => {
                        matches!(&witness, TriggerEventWitness::CounterChanged { change, holder, .. }
                                if change.counter == *counter
                                    && change.crosses(*threshold, *increasing)
                                    && holds(pred, Some(&observers.frozen_event_fact(holder)), you, holder.object, &identity))
                    }
                    EventPattern::Enters { object: pred } => {
                        enters && {
                            let subject = subject.ok_or("missing entrant identity")?;
                            if pred.reads_characteristics()
                                || captures_event_object_handles(definition)
                            {
                                if entry_facts.is_none() {
                                    entry_facts = Some(observers.object_before(subject)?);
                                }
                                let entrant =
                                    entry_facts.as_ref().ok_or("missing entrant facts")?;
                                let facts = observers.frozen_event_fact(entrant);
                                let found = entrant.zone == Zone::Battlefield
                                    && holds(pred, Some(&facts), you, subject, &identity);
                                if found {
                                    entry_witness = Some(self::entry_witness(entrant, &witness)?);
                                }
                                found
                            } else {
                                holds(pred, None::<&Frozen>, you, subject, &identity)
                            }
                        }
                    }
                    EventPattern::Dies { object: pred } => {
                        dies && dying.is_some_and(|dying| {
                            holds(
                                pred,
                                Some(&observers.object_facts(dying)),
                                you,
                                dying.id,
                                &identity,
                            )
                        })
                    }
                    EventPattern::BecomesTapped {
                        object: pred,
                        activator: Some(activator),
                    } => {
                        matches!(witness, TriggerEventWitness::ManaProduced { .. })
                            && player_in(
                                activator,
                                witness
                                    .player_for_role(kir::EventPlayerRole::ActivatingPlayer, None),
                                you,
                            )
                            && witness.bound_facts().is_some_and(|producer| {
                                holds(
                                    pred,
                                    Some(&observers.frozen_event_fact(producer)),
                                    you,
                                    producer.object,
                                    &identity,
                                )
                            })
                    }
                    EventPattern::BecomesTapped {
                        object: pred,
                        activator: None,
                    } => {
                        matches!(&witness, TriggerEventWitness::Tapped { object: tapped, .. }
                        if observers.current(*tapped).is_ok_and(|t| {
                            holds(pred, Some(&observers.object_facts(t)), you, *tapped, &identity)
                        }))
                    }
                    EventPattern::TurnedFaceUp { object: pred } => {
                        matches!(&witness, TriggerEventWitness::TurnedFaceUp { object: turned, .. }
                        if observers.current(*turned).is_ok_and(|t| {
                            holds(pred, Some(&observers.object_facts(t)), you, *turned, &identity)
                        }))
                    }
                    EventPattern::Attacks {
                        attacker: pred,
                        defender,
                    } => {
                        matches!(&witness, TriggerEventWitness::CreatureAttacked { attacker, defender: destination, .. }
                            if attack_defender_holds(defender.as_ref(), *destination, you, attached_player)
                            && holds(pred, Some(&observers.frozen_event_fact(attacker)),
                                you, attacker.object, &identity))
                    }
                    EventPattern::AttackDeclaration { .. } => attack_declaration_holds(
                        pattern,
                        &witness,
                        you,
                        attached_player,
                        |attacker, pred| {
                            holds(
                                pred,
                                Some(&observers.frozen_event_fact(attacker)),
                                you,
                                attacker.object,
                                &identity,
                            )
                        },
                    ),
                    // CR 506.5, 702.83a: "attacks alone"; CR 702.149a: with a
                    // greater-power attacker.
                    EventPattern::AttacksAlone { attacker: pred }
                    | EventPattern::AttacksWithGreaterPower { attacker: pred } => {
                        matches!(&witness, TriggerEventWitness::CreatureAttacked { attacker, alone, outpowered, .. }
                            if match pattern {
                                EventPattern::AttacksAlone { .. } => *alone,
                                _ => *outpowered,
                            } && holds(pred, Some(&observers.frozen_event_fact(attacker)), you, attacker.object, &identity))
                    }
                    EventPattern::Cast {
                        caster,
                        spell,
                        targets_source,
                        target,
                        ..
                    } => {
                        matches!(&witness, TriggerEventWitness::SpellCast { cast }
                            if player_in(caster, Some(cast.caster), you)
                                && (!*targets_source || cast.targets.contains(&object.id))
                                // CR 601.2c, 115.9b: a targeted permanent as
                                // cast; a card in another zone, or a target
                                // that left while costs were paid, is none.
                                && (target.is_empty() || observers.present_targets(cast).any(|o| {
                                    holds(target, Some(&observers.object_facts(o)), you, o.id, &identity)
                                }))
                                && holds(spell, Some(&Frozen {
                                    facts: &cast.spell,
                                    token: false,
                                    commander: None, live: observers.is_live(cast.caster),
                                }), you, cast.spell.object, &identity))
                    }
                    EventPattern::AttacksUnblocked { attacker: pred } => {
                        matches!(&witness, TriggerEventWitness::AttackerUnblocked { attacker, .. }
                            if holds(pred, Some(&observers.frozen_event_fact(attacker)), you, attacker.object, &identity))
                    }
                    EventPattern::Draws { player, .. } => {
                        matches!(&witness, TriggerEventWitness::CardDrawn { player: drawing, .. }
                            if player_in(player, Some(*drawing), you))
                    }
                    EventPattern::StepBegins { .. } => step_pattern_holds(pattern, &witness, you),
                    EventPattern::DealsDamage { .. } => {
                        matches!(&witness, TriggerEventWitness::DamageDealt { kind, damage, .. }
                        if grouping::damage_holds(
                            pattern,
                            *kind,
                            damage,
                            damage_match_source.as_deref().map(|facts| observers.frozen_event_fact(facts)),
                            you,
                            &identity,
                        ))
                    }
                    EventPattern::Grouped { pattern, by }
                        if (enters
                            || matches!(witness, TriggerEventWitness::DamageDealt { .. }))
                            && before.is_some() =>
                    {
                        entry_witness = observers.grouped_match(
                            before.as_ref().expect("committed event scope"),
                            pattern,
                            *by,
                            you,
                            &identity,
                        )?;
                        entry_witness.is_some()
                    }
                    EventPattern::Grouped { .. } => false,
                    EventPattern::GainsLife { player, .. } => {
                        matches!(&witness, TriggerEventWitness::LifeGained { player: gaining, .. }
                            if player_in(player, Some(*gaining), you))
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
                        if player_in(player, Some(*discarding), you)
                            && (!*cycled || *was_cycled)
                            && if card.reads_characteristics() {
                                observers.current(movement.successor).is_ok_and(|c| {
                                    holds(card, Some(&observers.object_facts(c)), you,
                                        movement.successor, &identity)
                                })
                            } else {
                                identity_holds(card, movement.successor, &identity)
                            })
                    }
                    // CR 603.10a: the sacrificed permanent as it last
                    // existed on the battlefield.
                    EventPattern::Sacrifices {
                        player,
                        object: pred,
                    } => {
                        matches!(&witness, TriggerEventWitness::Sacrificed { player: actor, object: sacrificed, .. }
                            if player_in(player, Some(*actor), you)
                                && sacrificed.zone == Zone::Battlefield
                                && holds(pred, Some(&observers.frozen_event_fact(sacrificed)), you, sacrificed.object, &identity))
                    }
                    EventPattern::LeavesBattlefield {
                        object: pred,
                        without_dying,
                    } => {
                        witness.leaves()
                            && !(*without_dying && witness.dies())
                            && dying.is_some_and(|leaving| {
                                holds(
                                    pred,
                                    Some(&observers.object_facts(leaving)),
                                    you,
                                    leaving.id,
                                    &identity,
                                )
                            })
                    }
                    EventPattern::Blocks { blocker: pred } => {
                        matches!(&witness, TriggerEventWitness::Blocked { blocker: facts, .. }
                            if holds(pred, Some(&observers.frozen_event_fact(facts)), you, facts.object, &identity))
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
                                        you,
                                        facts.object,
                                        &identity,
                                    )
                                })
                        })
                    }
                    EventPattern::BecomesBlocked { attacker: pred } => {
                        matches!(&witness, TriggerEventWitness::BecameBlocked { attacker: facts, .. }
                            if holds(pred, Some(&observers.frozen_event_fact(facts)), you, facts.object, &identity))
                    }
                    EventPattern::IsDealtDamage {
                        object: pred,
                        combat,
                    } => {
                        matches!(&witness, TriggerEventWitness::PermanentDamaged { kind, recipient: facts, .. }
                            if (!*combat || *kind == DamageKind::Combat)
                                && holds(pred, Some(&observers.frozen_event_fact(facts)), you, facts.object, &identity))
                    }
                    EventPattern::BecomesTarget { .. } | EventPattern::AnyOf { .. } => false,
                };
                // "Triggers only once each turn": this incarnation's use, read
                // from the live ledger so simultaneous occurrences see it.
                // Use rows are keyed by printed index; a granted trigger
                // with a limit is rejected before it is granted.
                let use_key = definition
                    .condition
                    .once_each_turn()
                    .then(|| match ability {
                        EffectiveTriggerAbility::Intrinsic { index } => Ok(TriggerUse {
                            source: object.id,
                            face: object.face(),
                            ability: index,
                        }),
                        _ => Err("trigger limit outside a printed ability"),
                    })
                    .transpose()?;
                if matches
                    && use_key.is_none_or(|key| !txn.state.rules.trigger_uses.contains(&key))
                    // CR 102.1, 500.1: "during your turn".
                    && (!definition.condition.your_turn() || txn.state.rules.active == Some(you))
                    && matches!(
                        (definition.functioning_zone, object.zone),
                        (FunctioningZone::Battlefield, Zone::Battlefield)
                            | (FunctioningZone::Stack, Zone::Stack)
                            | (FunctioningZone::Graveyard, Zone::Graveyard { .. })
                    )
                    && observers.is_live(object.controller)
                {
                    let mut matched_witness = entry_witness.unwrap_or_else(|| witness.clone());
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
                    | TriggerEventWitness::Discarded {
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
                        && definition.programs().any(spell_copy::copies_event_spell)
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
                    if let TriggerEventWitness::DamageDealt { match_source, .. } =
                        &mut matched_witness
                    {
                        // The appearance is evidence only when the pattern
                        // read the source's characteristics.
                        *match_source = if pattern.object().is_some_and(Pred::reads_characteristics)
                        {
                            damage_match_source.clone()
                        } else {
                            None
                        };
                    }
                    if pattern.attack_defender().is_some_and(|test| {
                        test.player == Some(kir::AttackPlayerTest::AttachedPlayer)
                    }) {
                        match &mut matched_witness {
                            TriggerEventWitness::CreatureAttacked {
                                attached_player: host,
                                ..
                            }
                            | TriggerEventWitness::AttackDeclared {
                                attached_player: host,
                                ..
                            } => {
                                *host = attached_player;
                            }
                            _ => {}
                        }
                    }
                    if event_binding.is_none() {
                        let object = damage_match_source
                            .as_deref()
                            .or_else(|| witness.bound_facts())
                            .cloned()
                            .map(Ok)
                            .or_else(|| {
                                witness
                                    .binding_subject()
                                    .map(|id| observers.object_before(id))
                            })
                            .transpose()?
                            .map(Box::new);
                        event_binding = Some(EventBinding::from_witness(&witness, object));
                    }
                    let source_facts = observers.object_before(object.id)?;
                    let member_key = before.as_ref().and_then(|context| {
                        context
                            .member
                            .as_ref()
                            .map(|member| (member.clone(), source_facts.object, ability))
                    });
                    if let (Some(context), Some(key)) = (&before, &member_key)
                        && context.seen.contains(key)
                    {
                        break;
                    }
                    // CR 603.2, 603.4: the condition read as the event occurs:
                    // the occurrence's own condition, read only now, or the
                    // first of an intervening "if"'s two reads.
                    let condition = choices::match_condition(definition)?;
                    let match_condition = condition
                        .as_ref()
                        .map(|condition| {
                            observers.check_trigger_condition(
                                condition,
                                &TriggerInstance {
                                    ability,
                                    source: Some(object.id),
                                    face: face_after(
                                        source_facts.object.face,
                                        source_facts.transforms,
                                    ),
                                    controller: you,
                                    source_facts: Some(&source_facts),
                                    witness: &matched_witness,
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
                        txn.record_event(Event::TriggerConditionChecked {
                            source: source_facts.object,
                            controller: source_facts.controller,
                            ability,
                            stage: InterveningStage::Match {
                                occurrence: event.clone(),
                            },
                            check: check.clone(),
                        })?;
                        if !check.passed {
                            continue;
                        }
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
                    let mut binding =
                        if matches!(matched_witness, TriggerEventWitness::Grouped { .. }) {
                            txn.followup_event_binding(&matched_witness)?
                        } else {
                            event_binding
                                .clone()
                                .ok_or("missing collected event binding")?
                        };
                    if captures_event_object_handles(definition) {
                        let facts = binding
                            .object
                            .as_ref()
                            .filter(|facts| facts.zone == Zone::Battlefield)
                            .ok_or("missing public event object binding")?;
                        if !matches!(
                            matched_witness,
                            TriggerEventWitness::Entered { .. }
                                | TriggerEventWitness::CreatureAttacked { .. }
                                | TriggerEventWitness::BlockedByCreature { .. }
                        ) || Some(facts.object) != matched_witness.subject()
                        {
                            return Err("bound event object has no typed witness".into());
                        }
                        binding.object_handles =
                            txn.capture_trigger_source_handles(facts.object)?;
                    }
                    // CR 113.7a: the grantor as the observers read it.
                    let grantor = ability
                        .granted()
                        .map(|grant| observers.object_before(grant.grantor))
                        .transpose()?;
                    txn.enqueue_trigger(
                        ability,
                        source_facts.controller,
                        Some(source_facts),
                        grantor,
                        death_controller,
                        match_condition,
                        (event.clone(), matched_witness, binding),
                    )?;

                    // A single witness can satisfy multiple alternatives (CR 603.2c).
                    break;
                }
            }
        }
    }
    txn.check_history_capacity()?;
    Ok(())
}
