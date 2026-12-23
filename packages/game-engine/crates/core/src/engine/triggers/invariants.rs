use super::*;

impl TriggerInstance<'_> {
    /// CR 114.2, 603.3a: a noncard trigger has no card facts. Check
    /// the emblem owner and event against its original printed ability.
    fn validate_noncard_trigger(&self, txn: &RulesTxn) -> Result<bool, String> {
        match self.ability {
            EffectiveTriggerAbility::Rule { ability } => {
                txn.validate_rule_trigger(ability, self.controller, self.witness)?;
            }
            EffectiveTriggerAbility::Emblem { emblem, index } => {
                let definition = txn.emblem_trigger(emblem, index)?;
                if emblem.owner != self.controller {
                    return Err("snapshot emblem trigger invariant".into());
                }
                // CR 603.8: an emblem's state trigger is never admitted.
                let Some(pattern) = definition.condition.event() else {
                    return Err("snapshot emblem state trigger".into());
                };
                validate_trigger_pattern(
                    txn,
                    None,
                    self.controller.into(),
                    None,
                    definition,
                    pattern,
                    (self.witness, &self.binding.handle_roles()),
                )?;
            }
            EffectiveTriggerAbility::Followup { .. } if self.source.is_none() => {}
            _ => return Ok(false),
        }
        Ok(true)
    }
}

impl RulesTxn {
    /// CR 603.7e: authenticate the original gate and pair independently of
    /// the current bearer, grant visibility or blocker controller.
    #[inline]
    pub(in crate::engine) fn validate_emblem_registration(
        &self,
        origin: &StackKind,
        grant: emblems::Emblem,
        index: u32,
        controller: PlayerId,
    ) -> Result<(), String> {
        validate_emblem_registration(self, origin, grant, index, controller)
    }

    #[inline]
    pub(in crate::engine) fn revalidate_trigger_departure(&mut self) -> Result<(), String> {
        revalidate_trigger_departure(self)
    }

    #[inline]
    pub(super) fn validate_trigger_source(
        &self,
        source: ObjectId,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
        controller: PlayerId,
        fact: &ObjectBefore,
        handles: &[publish::StoredObjectHandle],
    ) -> Result<(), String> {
        validate_trigger_source(self, source, key, ability, controller, fact, handles)
    }

    #[inline]
    pub(super) fn valid_entry_subject(
        &self,
        entrant: &ObjectBefore,
        movement: Option<&MoveOutcome>,
    ) -> Result<bool, String> {
        valid_entry_subject(self, entrant, movement)
    }

    #[inline]
    pub(in crate::engine) fn valid_cast_facts(
        &self,
        cast: &CastOccurrence,
    ) -> Result<bool, String> {
        valid_cast_facts(self, cast)
    }

    #[inline]
    pub(super) fn validate_trigger_witness(
        &self,
        source: ObjectId,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
        controller: PlayerView,
        death_controller: Option<PlayerId>,
        evidence: (
            &TriggerEventWitness,
            &BTreeSet<EventObjectRole>,
            Option<&ObjectBefore>,
        ),
    ) -> Result<(), String> {
        validate_trigger_witness(
            self,
            source,
            key,
            ability,
            controller,
            death_controller,
            evidence,
        )
    }

    #[inline]
    pub(super) fn validate_trigger_branch(
        &self,
        source: Option<ObjectId>,
        controller: PlayerView,
        death_controller: Option<PlayerId>,
        arg3: (
            &TriggeredAbility,
            &EventPattern,
            (&TriggerEventWitness, &BTreeSet<EventObjectRole>),
        ),
    ) -> Result<(), String> {
        validate_trigger_branch(self, source, controller, death_controller, arg3)
    }

    #[inline]
    pub(super) fn history_member_matches(
        &self,
        id: &EventId,
        player: PlayerId,
        predicate: impl Fn(&history_query::HistoryFact) -> bool,
    ) -> bool {
        history_member_matches(self, id, player, predicate)
    }

    #[inline]
    pub(crate) fn validate_trigger_entry(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<TriggerId>, String> {
        validate_trigger_entry(self, entry)
    }

    #[inline]
    pub(crate) fn validate_trigger_state(&self) -> Result<(), String> {
        validate_trigger_state(self)
    }

    #[inline]
    pub(super) fn bind_trigger_entity_targets(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        bind_trigger_entity_targets(self, placement, stack_id)
    }

    #[inline]
    pub(super) fn place_entity_trigger(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        place_entity_trigger(self, placement, stack_id)
    }

    #[inline]
    pub(in crate::engine) fn reject_trigger_placement(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
        reason: TriggerPlacementFailure,
    ) -> Result<(), String> {
        reject_trigger_placement(self, placement, stack_id, reason)
    }

    #[inline]
    pub(in crate::engine) fn bind_trigger_object_targets(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        bind_trigger_object_targets(self, placement, stack_id)
    }

    #[inline]
    pub(in crate::engine) fn effective_trigger(
        &self,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
    ) -> Result<std::borrow::Cow<'_, mtg_contracts::TriggeredAbility>, String> {
        effective_trigger(self, key, ability)
    }

    #[inline]
    pub(crate) fn trigger_payload_charge(&self) -> usize {
        trigger_payload_charge(self)
    }
}

fn validate_emblem_registration(
    txn: &RulesTxn,
    origin: &StackKind,
    grant: emblems::Emblem,
    index: u32,
    controller: PlayerId,
) -> Result<(), String> {
    let StackKind::Triggered {
        ability,
        witness,
        binding,
        match_condition,
        event,
        source_handles,
        grantor,
        enchanted_player,
        trigger_id,
        ..
    } = origin
    else {
        return Err("missing emblem invocation".into());
    };
    let instance = TriggerInstance {
        ability: *ability,
        controller,
        witness,
        binding,
        source: None,
        key: None,
        source_facts: None,
    };
    if *ability
        != (EffectiveTriggerAbility::Emblem {
            emblem: grant,
            index,
        })
        || !source_handles.is_empty()
        || grantor.is_some()
        || trigger_id.0 >= txn.state.rules.next_trigger_id
        || check_trigger_occurrence(txn, event, witness, None, *ability).is_none()
        || !instance.validate_noncard_trigger(txn)?
    {
        return Err("invalid delayed emblem invocation".into());
    }
    instance.validate_binding(txn, *enchanted_player)?;
    txn.validate_match_condition(&instance, match_condition.as_ref())
}

fn revalidate_trigger_departure(txn: &mut RulesTxn) -> Result<(), String> {
    txn.remove_departed_pending_triggers();
    let revalidate = |mut placement: TriggerPlacement, game: &RulesTxn| {
        placement.remaining.retain(|p| game.is_live(*p));
        placement.order.retain(|id| {
            game.state
                .rules
                .pending_triggers
                .iter()
                .any(|t| t.id == *id)
        });
        placement
    };
    match &txn.state.rules.frame {
        Frame::TriggerOrder { placement } => {
            txn.rules_mut().frame = Frame::TriggerOrder {
                placement: revalidate(placement.clone(), txn),
            };
            if txn
                .state
                .rules
                .pending
                .as_ref()
                .is_some_and(|p| txn.validate_pending(p).is_err())
            {
                txn.rules_mut().pending = None;
            }
        }
        frame @ (Frame::TriggerTargets {
            placement,
            stack_id,
        }
        | Frame::TriggerDivide {
            placement,
            stack_id,
        }) => {
            let divide = matches!(frame, Frame::TriggerDivide { .. });
            let stack_id = *stack_id;
            let placement = revalidate(placement.clone(), txn);
            if !txn.state.rules.stack.iter().any(|s| s.id == stack_id) {
                txn.rules_mut().pending = None;
                txn.rules_mut().frame = Frame::TriggerOrder { placement };
            } else {
                txn.rules_mut().frame = if divide {
                    Frame::TriggerDivide {
                        placement,
                        stack_id,
                    }
                } else {
                    Frame::TriggerTargets {
                        placement,
                        stack_id,
                    }
                };
                if txn
                    .state
                    .rules
                    .pending
                    .as_ref()
                    .is_some_and(|p| txn.validate_pending(p).is_err())
                {
                    txn.rules_mut().pending = None;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_trigger_source(
    txn: &RulesTxn,
    source: ObjectId,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    controller: PlayerId,
    fact: &ObjectBefore,
    handles: &[publish::StoredObjectHandle],
) -> Result<(), String> {
    if let EffectiveTriggerAbility::Gained { gained: origin } = ability
        && key != Some(origin.key)
    {
        return Err("snapshot gained trigger origin invariant".into());
    }
    let intrinsic = match ability {
        EffectiveTriggerAbility::Gained { .. }
        | EffectiveTriggerAbility::FaceDown { .. }
        | EffectiveTriggerAbility::Intrinsic { .. }
        | EffectiveTriggerAbility::Granted { .. } => Some(txn.effective_trigger(key, ability)?),
        EffectiveTriggerAbility::Followup { .. } => None,
        EffectiveTriggerAbility::Rule { .. } | EffectiveTriggerAbility::Emblem { .. } => {
            return Err("object source on a rule or emblem trigger".into());
        }
    };
    // The source facts are refreshed as last known on departure (CR
    // 608.2h), so they can name a later controller; CR 603.3a fixes the
    // trigger's controller when it triggers (`enqueue_trigger`).
    if controller.0 >= 4
        || fact.object != source
        || fact.owner
            != txn
                .state
                .rules
                .cards
                .get(&source.card)
                .ok_or("snapshot unknown trigger source")?
                .owner
        || fact.controller.0 >= 4
        || fact.default_controller.0 >= 4
        || intrinsic.is_some_and(|definition| {
            // CR 113.6m, 702.29c: a discard of this card, or an effect
            // moving it out of its graveyard, triggers from that graveyard,
            // under its owner's control (CR 108.4a, 603.3a).
            let graveyard = definition
                .condition
                .event()
                .is_some_and(EventPattern::discards_source)
                || definition.moves_own_graveyard_card();
            // CR 702.62a: an exile ability triggers there, under its owner.
            let exile = definition.functioning_zone == FunctioningZone::Exile;
            // CR 603.11, 702.94a: a hand ability triggers there, under its owner.
            let hand = definition.functioning_zone == FunctioningZone::Hand;
            let (expected, actual) = if graveyard {
                (
                    FunctioningZone::Graveyard,
                    Zone::Graveyard { owner: fact.owner },
                )
            } else if exile {
                (FunctioningZone::Exile, Zone::Exile)
            } else if hand {
                (FunctioningZone::Hand, Zone::Hand { owner: fact.owner })
            } else if definition
                .condition
                .event()
                .is_some_and(EventPattern::casts_source)
            {
                (FunctioningZone::Stack, Zone::Stack)
            } else {
                (FunctioningZone::Battlefield, Zone::Battlefield)
            };
            definition.functioning_zone != expected
                    || fact.zone != actual
                    || ((graveyard || exile || hand) && controller != fact.owner)
                    // CR 603.3a: a spell's ability is controlled by the
                    // spell's controller, who may have cast another
                    // player's card (CR 608.2g).
                    || (expected == FunctioningZone::Stack && controller != fact.controller)
        })
        || handles.len() != 4
    {
        return Err("snapshot trigger source invariant".into());
    }
    txn.validate_fact_identity(fact)
}

/// CR 113.7a, 113.10a: exactly a granted trigger records its grantor: the
/// incarnation its grant names, from a face that incarnation can have
/// (CR 712.15), as it was on the battlefield when the trigger triggered,
/// with each viewer's handle. The face is the identity's alone. A trigger
/// a resolved effect grants records the effect's and its installer's
/// handles instead; the effect may have ended (CR 603.10a, 611.2b).
fn validate_trigger_grantor(
    txn: &RulesTxn,
    ability: EffectiveTriggerAbility,
    grantor: Option<&actions::GrantorFacts>,
) -> Result<(), String> {
    let valid = match (ability, grantor) {
        (EffectiveTriggerAbility::Granted { grant, key }, Some(record)) => {
            ability_layers::valid_grant_record(txn, Some(grant), Some(record))
                && record
                    .seen()
                    .is_none_or(|seen| seen.facts.zone == Zone::Battlefield)
                && txn.face_definition(key).is_ok()
        }
        (EffectiveTriggerAbility::Granted { .. }, None) | (_, Some(_)) => false,
        (_, None) => true,
    };
    if !valid {
        return Err("snapshot trigger grantor invariant".into());
    }
    grantor
        .and_then(actions::GrantorFacts::seen)
        .map_or(Ok(()), |seen| txn.validate_fact_identity(seen.facts))
}

fn valid_entry_subject(
    txn: &RulesTxn,
    entrant: &ObjectBefore,
    movement: Option<&MoveOutcome>,
) -> Result<bool, String> {
    txn.validate_fact_identity(entrant)?;
    let token = txn.state.rules.tokens.get(&entrant.object.card);
    let actual_entry = match movement {
        Some(m) => {
            token
                .is_none_or(|t| t.is_copy() && m.from == Zone::Stack && m.previous.incarnation == 0)
                && m.destination == Zone::Battlefield
                && match m.from {
                    Zone::Battlefield => false,
                    Zone::Stack | Zone::Exile => true,
                    Zone::Hand { owner }
                    | Zone::Library { owner }
                    | Zone::Command { owner }
                    | Zone::Graveyard { owner } => owner == entrant.owner,
                }
                && m.successor == entrant.object
                && m.previous.card == m.successor.card
                && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
        }
        None => {
            token.is_some_and(|t| t.form() == tokens::IdentityForm::Token)
                && entrant.object.incarnation == 0
                && entrant.default_controller == entrant.owner
        }
    };
    // The historical controller is a seat of this game, though that
    // player may since have left it (CR 800.4a).
    let seated = |p: PlayerId| txn.state.rules.original_seating.contains(&p);
    Ok(actual_entry
        && seated(entrant.controller)
        && seated(entrant.default_controller)
        && entrant.marked_damage == Quantity::zero()
        && !entrant.deathtouch_damage
        && !entrant.attack_ready
        && txn
            .state
            .rules
            .cards
            .get(&entrant.object.card)
            .is_some_and(|c| c.owner == entrant.owner))
}

/// CR 602.2: a completed activation by its player, from the zone its
/// history row records.
fn valid_activation_facts(
    txn: &RulesTxn,
    activation: &ActivationOccurrence,
) -> Result<bool, String> {
    txn.validate_fact_identity(&activation.source)?;
    let rules = &txn.state.rules;
    Ok(activation.stack_id.0 < rules.next_stack_id
        && rules.history.records.iter().any(|record| {
            record.id == history_query::HistoryId::Activation(activation.stack_id)
                && record.player == activation.player
                && matches!(record.fact, history_query::HistoryFact::Activated { from,.. } if from == activation.from)
        }))
}

/// CR 707.10: the copy was a spell copy on the stack under its copier,
/// made by this copy event; while it is still there, X is its copied X.
fn valid_copy_facts(txn: &RulesTxn, copy: &CopyOccurrence) -> Result<bool, String> {
    txn.validate_fact_identity(&copy.spell)?;
    let rules = &txn.state.rules;
    Ok(copy.stack_id.0 < rules.next_stack_id
        && copy.copier.0 < 4
        && copy.spell.controller == copy.copier
        && copy.spell.zone == Zone::Stack
        && rules
            .tokens
            .get(&copy.spell.object.card)
            .is_some_and(|token| {
                matches!(token.spec, tokens::TokenTemplate::SpellCopy { stack_id, .. }
                if stack_id == copy.stack_id)
            })
        && rules
            .stack
            .iter()
            .chain(rules.detached.values())
            .find(|entry| entry.id == copy.stack_id)
            .is_none_or(|entry| entry.x == copy.x && entry.paid.is_none()))
}

fn valid_cast_facts(txn: &RulesTxn, cast: &CastOccurrence) -> Result<bool, String> {
    txn.validate_fact_identity(&cast.spell)?;
    Ok(txn
        .state
        .rules
        .history
        .cast(cast.stack_id)
        .is_some_and(|row| {
            *row.spell == history_query::HistoryAppearance::from(&cast.spell)
                && row.from == cast.cast_from
        })
        && cast.stack_id.0 < txn.state.rules.next_stack_id
        && cast.caster.0 < 4
        && cast.spell.controller == cast.caster
        && cast.spell.default_controller.0 < 4
        && cast.spell.zone == Zone::Stack
        // CR 707.12: a copy of a card is cast as a card is.
        && txn
            .state
            .rules
            .tokens
            .get(&cast.spell.object.card)
            .is_none_or(|t| matches!(t.form(), tokens::IdentityForm::CardCopy | tokens::IdentityForm::PrepareCopy))
        && !cast.spell.characteristics.has_type(CardKind::Land)
        && txn
            .state
            .rules
            .cards
            .get(&cast.spell.object.card)
            .is_some_and(|c| c.owner == cast.spell.owner)
        && (matches!(cast.cast_from, Zone::Hand { owner } | Zone::Command { owner } | Zone::Graveyard { owner } | Zone::Library { owner } if owner == cast.spell.owner)
            || cast.cast_from == Zone::Exile)
        && (!cast.priority_paid_exile || cast.cast_from == Zone::Exile)
        && cast.x.as_ref().is_none_or(|x| !x.is_negative())
        && cast
            .targets
            .iter()
            .all(|t| txn.state.rules.cards.contains_key(&t.card)))
}

fn validate_trigger_witness(
    txn: &RulesTxn,
    source: ObjectId,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    (witness, handle_roles, source_facts): (
        &TriggerEventWitness,
        &BTreeSet<EventObjectRole>,
        Option<&ObjectBefore>,
    ),
) -> Result<(), String> {
    let evidence = (witness, handle_roles);
    let definition = txn.effective_trigger(key, ability)?;
    // CR 107.3m: a suspended entry trigger that may read the spell's X
    // keeps the exact entry row it reads; a token's entry has none.
    // A face-down source has no mana cost to announce X (CR 708.2).
    if key
        .map(|key| txn.face_definition(key))
        .transpose()?
        .is_some_and(|face| face.entry_trigger_reads_x(&definition))
    {
        match evidence.0 {
            TriggerEventWitness::ZoneChange { member, change, .. }
                if change.successor == source =>
            {
                txn.state.rules.history.entry_x(member, change)?;
            }
            TriggerEventWitness::TokenEntered { object } if *object == source => {}
            _ => return Err("snapshot entry X trigger without its entry".into()),
        }
    }
    // CR 603.8: a state trigger has no event to witness, and an event
    // trigger never carries a state witness.
    let Some(event) = definition.condition.event() else {
        return if matches!(witness, TriggerEventWitness::State)
            && handle_roles.is_empty()
            && death_controller.is_none()
        {
            Ok(())
        } else {
            Err("snapshot state trigger witness invariant".into())
        };
    };
    // CR 607.2d: the source's linked chosen type or color as it was when the event
    // triggered the ability.
    let linked = source_facts
        .and_then(|facts| facts.entry_selection.as_ref())
        .and_then(|selection| selection.event_choice())
        .map(|chosen| event.with_source_choice(Some(&chosen)));
    let pattern = linked.as_ref().unwrap_or(event);
    validate_trigger_pattern(
        txn,
        Some(source),
        players,
        death_controller,
        &definition,
        pattern,
        evidence,
    )
}

fn validate_trigger_pattern(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    definition: &TriggeredAbility,
    pattern: &EventPattern,
    evidence: (&TriggerEventWitness, &BTreeSet<EventObjectRole>),
) -> Result<(), String> {
    let mut alternatives = pattern.alternatives();
    let first = alternatives.next().ok_or("missing trigger event")?;
    let check = |pattern: &EventPattern| {
        if pattern.names_enchanted_player() != players.enchanted_player.is_some() {
            return Err("snapshot enchanted player does not match event".into());
        }
        txn.validate_trigger_branch(
            source,
            players,
            death_controller,
            (definition, pattern, evidence),
        )
    };
    let result = check(first);
    if result.is_ok() || alternatives.any(|branch| check(branch).is_ok()) {
        Ok(())
    } else {
        result
    }
}

fn validate_trigger_branch(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    (definition, pattern, (witness, handle_roles)): (
        &TriggeredAbility,
        &EventPattern,
        (&TriggerEventWitness, &BTreeSet<EventObjectRole>),
    ),
) -> Result<(), String> {
    let controller = players.you;
    // CR 500.1: no turn ends while the ability waits or is on the stack, so
    // its window still names the current turn. It reads the turn's owner,
    // not the active player, who may have left since (CR 800.4j).
    let owner = txn.state.rules.turn_owner;
    if let Some(window) = definition.condition.turn()
        && (window == mtg_contracts::TurnWindow::Controller) != (owner == controller)
    {
        return Err("snapshot turn-window trigger outside its window".into());
    }
    // The accepted-input journal authenticates the historical attachment;
    // an observer can move to another creature before its ability resolves,
    // so a host is any object other than the source itself.
    let identity = |subject: ObjectId| {
        move |r: &Ref| match r {
            Ref::Source => source,
            Ref::AttachedTo => source.filter(|&id| id != subject).map(|_| subject),
            _ => None,
        }
    };
    // CR 800.4a: the frozen facts are the object's at the event, when its
    // controller was in the game; a later departure does not undo them.
    let frozen = |facts| Frozen {
        live: true,
        ..txn.frozen_event_fact(facts)
    };
    // CR 603.2, 603.10a: a creature pattern reads the event object's type
    // as it last existed on the battlefield, which this event's history row
    // keeps (a transformed or face-down creature included, CR 708.2a).
    let creature_card = |pred: &Pred, member: &EventId, object: ObjectId| {
        !pred.0.contains(&Atom::Type {
            kind: CardKind::Creature,
        }) || txn
            .state
            .rules
            .history
            .departed_appearance(member)
            .is_some_and(|last| {
                last.object == Some(object) && last.characteristics.has_type(CardKind::Creature)
            })
    };
    // CR 603.10a: exactly the reviewed opponent-death row freezes the
    // dying creature's controller, pending or on the stack alike.
    if event_object_handle_roles(definition) != *handle_roles {
        return Err("snapshot event object handles invariant".into());
    }
    let binds_object = handle_roles.contains(&EventObjectRole::Entered);
    let binds = binds_death_controller(definition);
    if death_controller.is_some() != binds
        || death_controller.is_some_and(|p| p.0 >= 4 || p == controller)
    {
        return Err("snapshot X/death LKI binding invariant".into());
    }
    let valid = match witness {
        // CR 603.8: an event pattern is never matched by a state witness.
        TriggerEventWitness::State => false,
        TriggerEventWitness::Grouped { player, members } => {
            txn.valid_grouped_match(source, players, definition, pattern, *player, members)?
        }
        TriggerEventWitness::CounterChanged {
            member,
            change,
            holder,
            ordinal,
        } => {
            txn.validate_fact_identity(holder)?;
            matches!(holder.zone, Zone::Battlefield | Zone::Exile)
                && ordinal.is_some() == pattern.matches_each_counter_placed()
                && matches!(change.holder, CounterHolder::Object { object, controller }
                        if object == holder.object && controller.0 < 4
                            && (holder.zone != Zone::Exile || (controller == holder.owner && holder.controller == holder.owner && change.counter.admitted()))
                            && (change.current > change.previous || controller == holder.controller))
                && !change.previous.is_negative()
                && !change.current.is_negative()
                && (change.current > change.previous) != change.placed_by.is_empty()
                && change.placed_by.is_sorted_by(|left, right| left < right)
                && change.placed_by.iter().all(|player| player.0 < 4)
                // A counter stack's timestamp is an object timestamp,
                // issued by the timestamp clock, not a batch ID.
                && change
                    .timestamp
                    .is_none_or(|timestamp| txn.state.rules.timestamps.contains(timestamp))
                && change.with_entry.as_ref().is_none_or(|entry| {
                    change.previous == Quantity::zero()
                        && entry.occurrence == member.occurrence
                        && entry.member < member.member
                })
                && counter_pattern_holds(
                    pattern,
                    change,
                    &frozen(holder),
                    players,
                    &identity(holder.object),
                )
        }
        TriggerEventWitness::ResolutionPaid { .. }
        | TriggerEventWitness::ResolutionPerformed { .. } => false,
        TriggerEventWitness::PermanentLeftGame { object, owner } => {
            txn.state
                .rules
                .cards
                .get(&object.card)
                .is_some_and(|card| card.owner == *owner)
                && !txn.is_live(*owner)
                && matches!(pattern, EventPattern::LeavesBattlefield { object: pred, .. }
                        if identity_holds(pred, *object, &identity(*object)))
        }
        TriggerEventWitness::DamageDealt {
            kind,
            transaction,
            damage,
            match_source,
            match_recipient,
        } => {
            let fact = &damage.source;
            txn.validate_fact_identity(fact)?;
            if let Some(appearance) = match_source {
                txn.validate_fact_identity(appearance)?;
                if appearance.object != fact.object
                    || appearance.zone != Zone::Battlefield
                    || appearance.zone != fact.zone
                    || appearance.owner != fact.owner
                    || appearance.default_controller != fact.default_controller
                    || appearance.controller.0 >= 4
                    || appearance.default_controller.0 >= 4
                    || appearance.marked_damage.is_negative()
                {
                    return Err("snapshot damage match appearance invariant".into());
                }
            }
            if let Some(recipient) = match_recipient {
                txn.validate_fact_identity(recipient)?;
                if recipient.zone != Zone::Battlefield
                    || damage.recipient
                        != (DamageRecipient::Permanent {
                            object: recipient.object,
                        })
                {
                    return Err("snapshot damage recipient appearance invariant".into());
                }
            }
            transaction.0 < txn.state.rules.next_damage_transaction_id
                    && (damage.id.0 as usize) < txn.damage_limit()
                    && damage.amount > Quantity::zero()
                    // CR 120.2, 510.1: combat damage comes from battlefield
                    // creatures; noncombat damage may also come from a
                    // resolving instant or sorcery on the stack. A permanent
                    // spell deals no damage there (CR 608.3).
                    && (fact.zone == Zone::Battlefield
                        || (*kind != DamageKind::Combat
                            && fact.zone == Zone::Stack
                            && (fact.characteristics.has_type(CardKind::Instant)
                                || fact.characteristics.has_type(CardKind::Sorcery))))
                    // CR 510.1: only creatures deal combat damage.
                    && (*kind != DamageKind::Combat
                        || fact.characteristics.has_type(CardKind::Creature))
                    && (*kind != DamageKind::Combat || fact.controller == damage.controller)
                    && fact.controller.0 < 4
                    && damage.controller.0 < 4
                    && controller.0 < 4
                    && fact.default_controller.0 < 4
                    && txn
                        .state
                        .rules
                        .cards
                        .get(&fact.object.card)
                        .is_some_and(|c| c.owner == fact.owner)
                    && match damage.recipient {
                        DamageRecipient::Player { player } => txn.state.rules.original_seating.contains(&player),
                        DamageRecipient::Permanent { object } => {
                            txn.state.rules.cards.contains_key(&object.card)
                                && txn.state.rules.objects.get(&object.card)
                                    .is_none_or(|current| object.incarnation <= current.id.incarnation)
                        }
                    }
                    && matches!(pattern, EventPattern::DealsDamage { permanent_recipient: Some(_), .. }) == match_recipient.is_some()
                    && grouping::damage_holds(
                        pattern,
                        *kind,
                        damage,
                        (match_source.as_deref().map(frozen), match_recipient.as_deref().map(frozen)),
                        players,
                        &identity(fact.object),
                    )
                    && death_controller.is_none()
            // No live source/recipient or current combat requirement. CR
            // 113.7a/800.4 preserve a surviving controller's invocation.
            // Accepted-input replay proves actual member/kind/final amount
            // and the separately frozen match appearance, including coherent
            // rehashed lies that satisfy these guards.
        }
        TriggerEventWitness::AttackDeclared {
            player,
            attackers,
            per_defender,
        } => {
            let mut distinct = BTreeSet::new();
            let group = attackers.first().map(|row| row.defender);
            for DeclaredAttacker { attacker, defender } in attackers {
                txn.validate_fact_identity(attacker)?;
                // CR 508.1k: only the declaring player's actual creatures
                // are members. A per-destination group has one exact destination.
                if attacker.zone != Zone::Battlefield
                    || attacker.controller != *player
                    || !attacker.characteristics.has_type(CardKind::Creature)
                    || !distinct.insert(attacker.object)
                    || (*per_defender && Some(*defender) != group)
                    || !valid_attack_destination(txn, *defender, attacker)
                {
                    return Err("snapshot attack declaration member invariant".into());
                }
            }
            !attackers.is_empty()
                && txn.state.rules.original_seating.contains(player)
                && death_controller.is_none()
                && attack_declaration_holds(pattern, witness, players, |attacker, pred| {
                    holds(
                        pred,
                        Some(&frozen(attacker)),
                        players,
                        attacker.object,
                        &identity(attacker.object),
                    )
                })
        }
        TriggerEventWitness::CreatureAttacked {
            attacker,
            defender,
            alone,
            outpowered,
        } => {
            // CR 603.3a: the controller of the attacking source at the
            // event controls its own attack trigger.
            if Some(attacker.object) == source && attacker.controller != controller {
                return Err("snapshot invalid self-attack trigger controller".into());
            }
            txn.validate_fact_identity(attacker)?;
            // CR 508.1a, k: payment can change the original attack
            // eligibility and tap state. Replay proves the legal choice
            // and its actual destination, including a departed planeswalker.
            attacker.zone == Zone::Battlefield
                && txn
                    .state
                    .rules
                    .original_seating
                    .contains(&attacker.controller)
                && txn
                    .state
                    .rules
                    .original_seating
                    .contains(&attacker.default_controller)
                && txn
                    .state
                    .rules
                    .cards
                    .get(&attacker.object.card)
                    .is_some_and(|c| c.owner == attacker.owner)
                && attacker.characteristics.has_type(CardKind::Creature)
                && valid_attack_destination(txn, *defender, attacker)
                && match pattern {
                    EventPattern::Attacks {
                        attacker: pred,
                        defender: test,
                    } => {
                        attack_defender_holds(test.as_ref(), *defender, players)
                            && holds(
                                pred,
                                Some(&frozen(attacker)),
                                players,
                                attacker.object,
                                &identity(attacker.object),
                            )
                    }
                    EventPattern::AttacksAlone { attacker: pred }
                    | EventPattern::AttacksWithGreaterPower { attacker: pred } => {
                        (if matches!(pattern, EventPattern::AttacksAlone { .. }) {
                            *alone
                        } else {
                            *outpowered
                        }) && holds(
                            pred,
                            Some(&frozen(attacker)),
                            players,
                            attacker.object,
                            &identity(attacker.object),
                        )
                    }
                    _ => false,
                }
                && death_controller.is_none()
        }
        TriggerEventWitness::BecameTarget {
            target,
            target_controller_live,
            actor,
            is_spell,
            controller_at_match,
        } => {
            *controller_at_match == controller
                && txn.valid_target_match(
                    source.ok_or("missing target observer")?,
                    controller,
                    pattern,
                    Frozen {
                        live: *target_controller_live,
                        ..frozen(target)
                    },
                    *actor,
                    *is_spell,
                )?
        }
        TriggerEventWitness::AttackerUnblocked {
            attacker,
            defender,
            controller_at_match,
        } => {
            txn.validate_fact_identity(attacker)?;
            // CR 509.1h: an attacking creature with no blockers becomes unblocked.
            *controller_at_match == controller
                && attacker.zone == Zone::Battlefield
                && attacker.characteristics.has_type(CardKind::Creature)
                && txn.state.rules.original_seating.contains(defender)
                && txn
                    .state
                    .rules
                    .original_seating
                    .contains(&attacker.controller)
                && txn
                    .state
                    .rules
                    .original_seating
                    .contains(&attacker.default_controller)
                && *defender != attacker.controller
                && (Some(attacker.object) != source || attacker.controller == controller)
                && txn
                    .state
                    .rules
                    .cards
                    .get(&attacker.object.card)
                    .is_some_and(|card| card.owner == attacker.owner)
                && matches!(pattern, EventPattern::AttacksUnblocked { attacker: pred }
                        if holds(pred, Some(&frozen(attacker)), players, attacker.object, &identity(attacker.object)))
        }
        TriggerEventWitness::AbilityActivated { activation } => {
            valid_activation_facts(txn, activation)?
                && matches!(pattern, EventPattern::Activates { player, source, from }
                    if player_in(player, Some(activation.player), players)
                        && from.is_none_or(|from| history_query::zone_matches(from, Some(activation.from), controller))
                        && holds(source, Some(&frozen(&activation.source)), players, activation.source.object, &identity(activation.source.object)))
                && death_controller.is_none()
        }
        TriggerEventWitness::CardDrawn {
            player,
            controller_at_match,
            ..
        } => {
            *controller_at_match == controller
                && txn.state.rules.original_seating.contains(player)
                && matches!(pattern, EventPattern::Draws { player: expected, .. }
                        if player_in(expected, Some(*player), players))
        }
        TriggerEventWitness::StaticApplied {
            object,
            ability,
            controller_at_match,
            ..
        } => {
            *controller_at_match == controller
                && source == Some(*object)
                && matches!(pattern, EventPattern::LinkedStaticApplied { ability: linked } if linked == ability)
                && death_controller.is_none()
        }
        TriggerEventWitness::CoinFlip {
            player,
            won,
            controller_at_match,
        } => {
            *controller_at_match == controller
                && txn.state.rules.original_seating.contains(player)
                && matches!(pattern, EventPattern::CoinFlip { player: expected, won: printed }
                    if printed == won && player_in(expected, Some(*player), players))
                && death_controller.is_none()
        }
        TriggerEventWitness::KeywordAction {
            player,
            action,
            participant,
            controller_at_match,
            ..
        } => {
            if let Some(facts) = participant {
                txn.validate_fact_identity(facts)?;
            }
            *controller_at_match == controller
                && txn.state.rules.original_seating.contains(player)
                && matches!(pattern, EventPattern::KeywordAction { subject, action: printed }
                if printed == action && match (subject,participant.as_deref()) {
                    (kir::ActionSubject::Player(expected), None)=>player_in(expected,Some(*player),players),
                    (kir::ActionSubject::Object(pred), Some(object))=>object.zone==Zone::Battlefield
                        && holds(pred,Some(&frozen(object)),players,object.object,&identity(object.object)),
                    _=>false,
                })
                && death_controller.is_none()
        }
        // CR 119.9: replay proves the actual gain and its turn count.
        TriggerEventWitness::LifeGained {
            player,
            amount,
            controller_at_match,
            ..
        } => {
            *controller_at_match == controller
                && *amount > Quantity::zero()
                && txn.state.rules.original_seating.contains(player)
                && matches!(pattern, EventPattern::GainsLife { player: expected, .. }
                        if player_in(expected, Some(*player), players))
                && death_controller.is_none()
        }
        // CR 615.13: an effect that prevents nothing raises no event.
        TriggerEventWitness::DamagePrevented {
            player,
            amount,
            controller_at_match,
            ..
        } => {
            *controller_at_match == controller
                && *amount > Quantity::zero()
                && txn.state.rules.original_seating.contains(player)
                && matches!(pattern, EventPattern::DamagePrevented { recipient: Some(who), .. }
                    if player_in(who, Some(*player), players))
                && death_controller.is_none()
        }
        TriggerEventWitness::Discarded {
            player,
            movement,
            controller_at_match,
            cycled,
            card,
            ..
        } => {
            if let Some(facts) = card {
                txn.validate_fact_identity(facts)?;
            }
            *controller_at_match == controller
                && txn.state.rules.original_seating.contains(player)
                && movement.from == (Zone::Hand { owner: *player })
                && matches!(movement.destination, Zone::Graveyard { .. })
                && matches!(pattern, EventPattern::Discards { player: expected, card: pred, cycled: cycle, .. }
                if player_in(expected, Some(*player), players)
                    && (!*cycle || *cycled)
                    // Accepted-input replay proves the cost that
                    // discarded it and the frozen card facts.
                    && match card {
                        Some(facts) => pred.reads_characteristics()
                            && facts.object == movement.successor
                            && facts.owner == *player
                            && holds(pred, Some(&frozen(facts)), players,
                                facts.object, &identity(facts.object)),
                        None => !pred.reads_characteristics()
                            && identity_holds(pred, movement.successor,
                                &identity(movement.successor)),
                    })
                && death_controller.is_none()
        }
        // CR 701.17a: the player's own library cards, one matching when the
        // pattern reads characteristics (CR 701.17c).
        TriggerEventWitness::Milled {
            player,
            movements,
            controller_at_match,
            card,
            ..
        } => {
            if let Some(facts) = card {
                txn.validate_fact_identity(facts)?;
            }
            *controller_at_match == controller
                && txn.state.rules.original_seating.contains(player)
                && !movements.is_empty()
                && movements
                    .iter()
                    .all(|moved| moved.from == (Zone::Library { owner: *player }))
                && matches!(pattern, EventPattern::Mills { player: expected, card: pred }
                if player_in(expected, Some(*player), players)
                    && match card {
                        Some(facts) => pred.reads_characteristics()
                            && facts.owner == *player
                            && movements.iter().any(|moved| moved.successor == facts.object)
                            && holds(pred, Some(&frozen(facts)), players,
                                facts.object, &identity(facts.object)),
                        None => !pred.reads_characteristics(),
                    })
                && death_controller.is_none()
        }
        // CR 116.2a, 305.4: the owner played a nontoken card from a zone
        // other than the battlefield onto it.
        TriggerEventWitness::LandPlayed {
            player,
            movement,
            controller_at_match,
            land,
            ..
        } => {
            let entered = match land {
                Some(facts) => txn.valid_entry_subject(facts, Some(movement))?,
                None => {
                    movement.previous.card == movement.successor.card
                        && movement.previous.incarnation.checked_add(1)
                            == Some(movement.successor.incarnation)
                }
            };
            entered
                && *controller_at_match == controller
                && txn.state.rules.original_seating.contains(player)
                && !txn.state.rules.tokens.contains_key(&movement.previous.card)
                && txn
                    .state
                    .rules
                    .cards
                    .get(&movement.previous.card)
                    .is_some_and(|card| card.owner == *player)
                && movement.from != Zone::Battlefield
                && movement.destination == Zone::Battlefield
                && matches!(pattern, EventPattern::LandPlayed { player: expected, land: pred, from, not_from }
                if player_in(expected, Some(*player), players)
                    && cast_zone_holds(*from, *not_from, movement.from, controller)
                    && match land {
                        Some(facts) => pred.reads_characteristics()
                            && facts.owner == *player
                            && holds(pred, Some(&frozen(facts)), players,
                                facts.object, &identity(facts.object)),
                        None => !pred.reads_characteristics()
                            && identity_holds(pred, movement.successor,
                                &identity(movement.successor)),
                    })
                && death_controller.is_none()
        }
        TriggerEventWitness::BlockedCreature {
            blocker,
            attacker,
            controller_at_match,
        }
        | TriggerEventWitness::BlockedByCreature {
            blocker,
            attacker,
            controller_at_match,
            ..
        } => {
            txn.validate_fact_identity(blocker)?;
            txn.validate_fact_identity(attacker)?;
            let blocker_side = matches!(witness, TriggerEventWitness::BlockedCreature { .. });
            let (source_facts, other_facts, pred, other) = match pattern {
                EventPattern::BlockingPair {
                    subject: kir::BlockingSubject::Blocker,
                    blocker: pred,
                    attacker: other,
                } if blocker_side => (blocker, attacker, pred, other),
                EventPattern::BlockingPair {
                    subject: kir::BlockingSubject::Attacker,
                    attacker: pred,
                    blocker: other,
                } if !blocker_side => (attacker, blocker, pred, other),
                _ => return Err("snapshot blocking pair witness mismatch".into()),
            };
            // CR 509.1g-h: a blocker and the attacker it blocks are creatures.
            let seated = |facts: &ObjectBefore| {
                facts.zone == Zone::Battlefield
                    && facts.characteristics.has_type(CardKind::Creature)
                    && txn.state.rules.original_seating.contains(&facts.controller)
                    && txn
                        .state
                        .rules
                        .original_seating
                        .contains(&facts.default_controller)
                    && txn
                        .state
                        .rules
                        .cards
                        .get(&facts.object.card)
                        .is_some_and(|card| card.owner == facts.owner)
            };
            // Accepted-input replay proves the declaration itself.
            *controller_at_match == controller
                && seated(blocker)
                && seated(attacker)
                && blocker.object != attacker.object
                && blocker.controller != attacker.controller
                && holds(
                    pred,
                    Some(&frozen(source_facts)),
                    players,
                    source_facts.object,
                    &identity(source_facts.object),
                )
                && holds(
                    other,
                    Some(&frozen(other_facts)),
                    players,
                    other_facts.object,
                    &identity(other_facts.object),
                )
                && death_controller.is_none()
        }
        TriggerEventWitness::Blocked {
            blocker: facts,
            controller_at_match,
        }
        | TriggerEventWitness::BecameBlocked {
            attacker: facts,
            controller_at_match,
            ..
        }
        | TriggerEventWitness::PermanentDamaged {
            recipient: facts,
            controller_at_match,
            ..
        } => {
            txn.validate_fact_identity(facts)?;
            if let TriggerEventWitness::PermanentDamaged { amount, .. } = witness
                && *amount <= Quantity::zero()
            {
                return Err("snapshot damaged permanent amount invariant".into());
            }
            if let TriggerEventWitness::BecameBlocked { defender, .. } = witness
                && (!txn.state.rules.original_seating.contains(defender)
                    || *defender == facts.controller)
            {
                return Err("snapshot blocked attacker defender invariant".into());
            }
            let matched = match (witness, pattern) {
                (TriggerEventWitness::Blocked { .. }, EventPattern::Blocks { blocker: pred })
                | (
                    TriggerEventWitness::BecameBlocked { .. },
                    EventPattern::BecomesBlocked { attacker: pred },
                ) => {
                    // CR 509.3a, 509.3c: block triggers name creatures.
                    facts.characteristics.has_type(CardKind::Creature)
                        && holds(
                            pred,
                            Some(&frozen(facts)),
                            players,
                            facts.object,
                            &identity(facts.object),
                        )
                }
                (
                    TriggerEventWitness::PermanentDamaged { kind, .. },
                    EventPattern::IsDealtDamage {
                        object: pred,
                        combat,
                    },
                ) => {
                    (!*combat || *kind == DamageKind::Combat)
                        && holds(
                            pred,
                            Some(&frozen(facts)),
                            players,
                            facts.object,
                            &identity(facts.object),
                        )
                }
                _ => false,
            };
            matched
                && *controller_at_match == controller
                && facts.zone == Zone::Battlefield
                && txn.state.rules.original_seating.contains(&facts.controller)
                && txn
                    .state
                    .rules
                    .cards
                    .get(&facts.object.card)
                    .is_some_and(|c| c.owner == facts.owner)
                && death_controller.is_none()
        }
        TriggerEventWitness::Sacrificed {
            player,
            object,
            controller_at_match,
        } => {
            txn.validate_fact_identity(object)?;
            *controller_at_match == controller
                && object.zone == Zone::Battlefield
                && object.controller == *player
                && txn.state.rules.original_seating.contains(player)
                && txn
                    .state
                    .rules
                    .cards
                    .get(&object.object.card)
                    .is_some_and(|c| c.owner == object.owner)
                && matches!(pattern, EventPattern::Sacrifices { player: expected, object: pred }
                        if player_in(expected, Some(*player), players)
                            && holds(pred, Some(&frozen(object)), players, object.object,
                                &identity(object.object)))
                && death_controller.is_none()
        }
        TriggerEventWitness::SpellCast { cast } => {
            for facts in &cast.target_facts {
                txn.validate_fact_identity(facts)?;
            }
            // The recorded facts are the announced targets still on the
            // battlefield as the spell became cast, in order (CR 115.9b),
            // and only for an observer that read them.
            let reads_targets =
                matches!(pattern, EventPattern::Cast { target, .. } if !target.is_empty());
            let mut announced = cast.targets.iter();
            txn.valid_cast_facts(cast)?
                && txn.validate_frozen_announcement(
                    cast,
                    spell_copy::freezes_announcement(definition),
                )?
                && (reads_targets || cast.target_facts.is_empty())
                && cast
                    .target_facts
                    .iter()
                    .all(|f| f.zone == Zone::Battlefield && announced.any(|t| *t == f.object))
                && cast.comparison_types.iter().all(CreatureTypeSet::valid)
                && match pattern {
                    // CR 106.6, 603.7e: the unit's own caster controls the
                    // trigger; replay proves the unit was spent.
                    EventPattern::ManaSpent { spell } => {
                        controller == cast.caster
                            && cast.comparison_types.len() == type_comparison_sets(spell).count()
                            && spent_on(txn, spell, cast, controller)
                    }
                    _ => {
                        cast.comparison_types.is_empty()
                            && matches!(pattern, EventPattern::Cast { targets_source, target, .. }
                        if (!*targets_source || source.is_some_and(|id| cast.targets.contains(&id)))
                            && (target.is_empty() || cast.target_facts.iter().any(|f| {
                                f.zone == Zone::Battlefield
                                    && holds(target, Some(&frozen(f)), players, f.object,
                                        &identity(f.object))
                            }))
                            && cast_spell_holds(txn, pattern, cast, players, true, &identity(cast.spell.object)))
                    }
                }
                && death_controller.is_none()
        }
        TriggerEventWitness::SpellCopied { copy } => {
            valid_copy_facts(txn, copy)?
                && matches!(pattern, EventPattern::Copy { copier, spell }
                    if player_in(copier, Some(copy.copier), players)
                        && copy_spell_holds(spell, copy, players, true, &identity(copy.spell.object)))
                && death_controller.is_none()
        }

        TriggerEventWitness::StepBegan {
            turn,
            owner,
            active,
        } => {
            turn.number > 0
                && turn.number <= txn.state.rules.turn.number
                && owner.0 < 4
                && active.is_none_or(|p| p == *owner)
                && step_pattern_holds(pattern, witness, players)
                && death_controller.is_none()
        }
        TriggerEventWitness::DayNightChanged { to } => {
            txn.state.rules.day_night.is_some()
                && matches!(pattern, EventPattern::DayNightChanged { to: named } if named == to)
                && death_controller.is_none()
        }
        TriggerEventWitness::TokenEntered { object } => {
            txn.state
                .rules
                .tokens
                .get(&object.card)
                .is_some_and(|t| t.form() == tokens::IdentityForm::Token)
                && object.incarnation == 0
                && matches!(pattern, EventPattern::Enters { object: pred, from, created }
                        if witness.entry_from_holds(*from, *created, controller)
                            && !pred.reads_characteristics() && !binds_object
                            && identity_holds(pred, *object, &identity(*object)))
                && death_controller.is_none()
        }
        TriggerEventWitness::ManaProduced {
            member,
            recipient,
            production,
        } => {
            let Some(facts) = production.producer_at_tap.as_deref() else {
                return Err("missing mana producer facts".into());
            };
            txn.validate_fact_identity(facts)?;
            facts.zone == Zone::Battlefield
                && facts.tapped
                && facts.object == production.source
                && member.member == 0
                && member.occurrence.batch < txn.state.rules.next_batch_id
                && production.activation.as_ref().is_some_and(|evidence| {
                    evidence.activator == *recipient
                        && evidence.source == facts.object
                        && evidence.tap.as_ref().is_some_and(|tap| tap < member)
                        && matches!(pattern, EventPattern::BecomesTapped {
                            object: pred, activator: Some(who), untapped: false,payment:None,
                            produced,
                        } if player_in(who, Some(evidence.activator), players)
                            && produced_type_holds(*produced, production)
                            && mana_producer_holds(txn, source, pred, frozen(facts), players,
                                &identity(facts.object)))
                })
                && !production.buckets.is_empty()
                && production
                    .buckets
                    .iter()
                    .all(|bucket| bucket.amount > Quantity::zero())
        }
        TriggerEventWitness::Tapped {
            object,
            untapped,
            payment,
        } => {
            txn.validate_fact_identity(object)?;
            object.zone == Zone::Battlefield
                && object.tapped != *untapped
                && (Some(object.object) != source || object.controller == controller)
                && txn
                    .state
                    .rules
                    .original_seating
                    .contains(&object.controller)
                && matches!(pattern, EventPattern::BecomesTapped {
                        object: pred, activator: None, untapped: expected,payment:required, produced: None,
                    } if expected == untapped && tap_payment_holds(required.as_ref(),payment.as_deref(),|filter,facts|{
                            holds(filter,Some(&frozen(facts)),players,facts.object,&identity(facts.object))
                        })
                        && holds(pred, Some(&frozen(object)), players, object.object,
                            &identity(object.object)))
                && death_controller.is_none()
        }
        TriggerEventWitness::BecameStatus { status, object } => {
            txn.validate_fact_identity(object)?;
            object.zone == Zone::Battlefield
                && if Some(object.object) == source {
                    object.controller == controller
                } else {
                    status.watched_by_others()
                }
                && (*status != kir::ObjectStatus::FaceUp || object.face_down.is_none())
                && txn
                    .state
                    .rules
                    .original_seating
                    .contains(&object.controller)
                && matches!(pattern, EventPattern::BecomesStatus { object: pred, status: expected }
                    if expected == status
                        && holds(pred, Some(&frozen(object)), players, object.object,
                            &identity(object.object)))
                && death_controller.is_none()
        }
        TriggerEventWitness::Entered {
            entrant, movement, ..
        } => {
            death_controller.is_none()
                && txn.valid_entry_subject(entrant, movement.as_ref())?
                && entrant.zone == Zone::Battlefield
                && matches!(pattern, EventPattern::Enters { object: pred, from, created }
                        if witness.entry_from_holds(*from, *created, controller)
                            && (pred.reads_characteristics() || binds_object)
                            && (Some(entrant.object) != source || entrant.controller == controller)
                            && holds(pred, Some(&frozen(entrant)), players, entrant.object,
                                &identity(entrant.object)))
        }
        TriggerEventWitness::ZoneChange {
            member,
            change: m,
            card,
            part,
        } => {
            if let Some(facts) = card {
                txn.validate_fact_identity(facts)?;
            }
            let arrival = witness.arrival();
            if part.is_some() && arrival.is_none() {
                return Err("snapshot trigger names no part of its move".into());
            }
            let subject = if witness.enters() {
                m.successor
            } else {
                m.previous
            };
            txn.state.rules.cards.contains_key(&m.previous.card)
                && m.successor.card == m.previous.card
                && m.previous.incarnation.checked_add(1) == Some(m.successor.incarnation)
                && (match pattern {
                    EventPattern::Dies { object: pred } => {
                        witness.dies()
                            && txn
                                .state
                                .rules
                                .cards
                                .get(&subject.card)
                                .is_some_and(|card| {
                                    m.destination == (Zone::Graveyard { owner: card.owner })
                                })
                            && identity_holds(pred, subject, &identity(subject))
                            && creature_card(pred, member, subject)
                    }
                    // CR 603.6c: replay proves the departed facts.
                    EventPattern::LeavesBattlefield {
                        object: pred,
                        without_dying,
                        to,
                    } => {
                        witness.leaves_to(*to, controller)
                            && !(*without_dying && witness.dies())
                            && identity_holds(pred, subject, &identity(subject))
                    }
                    // CR 603.10a, 400.7e: replay proves the move; the
                    // card's facts are retained when the pattern read them.
                    EventPattern::Moves {
                        object: pred,
                        from,
                        not_from,
                        to,
                    } => {
                        let Some(arrival) = &arrival else {
                            return Err("snapshot trigger names no moved card".into());
                        };
                        let moved = if pattern.looks_back() {
                            arrival.previous
                        } else {
                            arrival.successor
                        };
                        witness.involves_graveyard()
                            && cast_zone_holds(*from, *not_from, m.from, controller)
                            && to.is_none_or(|to| {
                                let reached = Some(arrival.destination);
                                history_query::zone_matches(to, reached, controller)
                            })
                            && match card {
                                Some(facts) => {
                                    pred.reads_characteristics()
                                        && facts.object == moved
                                        && holds(
                                            pred,
                                            Some(&frozen(facts)),
                                            players,
                                            moved,
                                            &identity(moved),
                                        )
                                }
                                None => {
                                    !pred.reads_characteristics()
                                        && identity_holds(pred, moved, &identity(moved))
                                }
                            }
                    }
                    // An entry whose pattern read characteristics
                    // retains them as `Entered`.
                    EventPattern::Enters {
                        object: pred,
                        from,
                        created,
                    } => {
                        witness.enters()
                            && witness.entry_from_holds(*from, *created, controller)
                            && !pred.reads_characteristics()
                            && !binds_object
                            && identity_holds(pred, subject, &identity(subject))
                    }
                    _ => false,
                })
        }
    };
    if !valid {
        return Err("snapshot trigger event witness invariant".into());
    }
    Ok(())
}

/// CR 508.1b, 508.5: the frozen plane's controller and a directly
/// attacked player are both seats. Neither needs a present-day object or
/// player. Replay proves exactly which destination the input chose.
fn valid_attack_destination(
    txn: &RulesTxn,
    defender: AttackDestination,
    attacker: &ObjectBefore,
) -> bool {
    let player = defender.defending_player();
    player != attacker.controller
        && txn.state.rules.original_seating.contains(&player)
        && match defender {
            AttackDestination::Player { .. } => true,
            AttackDestination::Planeswalker { object, .. } => {
                object.card != attacker.object.card
                    && txn.state.rules.cards.contains_key(&object.card)
                    && txn
                        .state
                        .rules
                        .objects
                        .get(&object.card)
                        .is_none_or(|current| object.incarnation <= current.id.incarnation)
            }
        }
}

/// The precision with which the state check can identify the triggering event.
enum CheckedOccurrence {
    Occurrence,
    HistoryMember(u32),
}

fn check_trigger_occurrence(
    txn: &RulesTxn,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
    source: Option<ObjectId>,
    ability: EffectiveTriggerAbility,
) -> Option<CheckedOccurrence> {
    let valid = match (event, witness) {
        // CR 603.8: a state trigger names the incarnation it triggered from.
        (TriggerOccurrenceId::State(id), TriggerEventWitness::State) => {
            source == Some(id.state_source)
        }
        (TriggerOccurrenceId::Random(RandomOccurrenceId { outcome }), TriggerEventWitness::CoinFlip { player, won, .. }) =>
            random_outcomes::matches_flip(txn, *outcome, *player, *won),
        (TriggerOccurrenceId::Cast(id), TriggerEventWitness::SpellCast { cast }) => {
            id.cast == cast.stack_id && id.cast.0 < txn.state.rules.next_stack_id
        }
        (TriggerOccurrenceId::ManaSpent(id), TriggerEventWitness::SpellCast { cast }) => {
            id.cast == cast.stack_id
                && txn
                    .state
                    .rules
                    .history
                    .cast(id.cast)
                    .and_then(|row| row.spend_trigger(id.unit))
                    .is_some_and(|unit| {
                        Some(unit.source) == source
                            && ability
                                == (EffectiveTriggerAbility::Intrinsic {
                                    index: unit.ability,
                                })
                    })
        }
        (
            TriggerOccurrenceId::Activation(id),
            TriggerEventWitness::AbilityActivated { activation },
        ) => {
            id.activation == activation.stack_id
                && id.activation.0 < txn.state.rules.next_stack_id
        }
        (TriggerOccurrenceId::Copy(id), TriggerEventWitness::SpellCopied { copy }) => {
            id.copy == copy.stack_id && id.copy.0 < txn.state.rules.next_stack_id
        }
        (
            TriggerOccurrenceId::Target(id),
            TriggerEventWitness::BecameTarget {
                target,
                actor,
                is_spell,
                ..
            },
        ) => spell_copy::validate_target_occurrence(txn, id, target.object, *actor, *is_spell),
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::CardDrawn { player, member, .. }) => {
            return checked_history_occurrence(txn, id, member, *player, |fact| {
                matches!(fact, HistoryFact::Drew {})
            });
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::KeywordAction {
                player,
                action,
                participant,
                chosen,
                member,
                ..
            },
        ) => {
            return checked_history_occurrence(txn, id, member, *player, |fact| {
                matches!(fact, HistoryFact::KeywordAction { action: recorded,completion } if recorded == action && completion.as_deref().and_then(CompletedAction::chosen)==*chosen && completion.as_deref().and_then(CompletedAction::object).map(|p|p.object)==participant.as_ref().map(|p|p.object))
            });
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::LifeGained {
                player,
                member,
                amount,
                ..
            },
        ) => {
            return checked_history_occurrence(
                txn,
                id,
                member,
                *player,
                |fact| matches!(fact, HistoryFact::Life { gain: true, amount: recorded } if recorded == amount),
            );
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::Discarded {
                player,
                member,
                cycled,
                ..
            },
        ) => {
            return checked_history_occurrence(
                txn,
                id,
                member,
                *player,
                |fact| matches!(fact, HistoryFact::Discarded { cycled: recorded } if recorded == cycled),
            );
        }
        (
            TriggerOccurrenceId::Batch(id),
            TriggerEventWitness::CounterChanged {
                member,
                change,
                holder,
                ordinal,
            },
        ) => {
            member.occurrence == *id
                && id.batch < txn.state.rules.next_batch_id
                && (change.current <= change.previous
                    || change.placed_by.iter().copied().any(|player| {
                        txn.history_member_matches(member, player, |fact| {
                            matches!(fact, HistoryFact::CountersPlaced {
                                change: recorded, holder: Some(facts), ..
                            } if recorded == change && facts == holder
                                && ordinal.is_none_or(|unit| Quantity::from(i64::from(unit)) < recorded.delta()))
                        })
                    }))
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::ZoneChange { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        // CR 116.2a: the played land's entry move.
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::StaticApplied { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Milled { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::LandPlayed { member, .. }) => {
            member.occurrence == *id && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Grouped { members, .. }) => {
            members
                .first()
                .is_some_and(|member| member.id.occurrence == *id)
                && id.batch < txn.state.rules.next_batch_id
        }
        (TriggerOccurrenceId::Batch(id), TriggerEventWitness::Tapped{payment:Some(proof),object,untapped})=>{
            !untapped && proof.valid(txn,id,object)
        }
        (TriggerOccurrenceId::Batch(id), w) => {
            !matches!(
                w,
                TriggerEventWitness::CoinFlip { .. }
                    | TriggerEventWitness::SpellCast { .. }
                    | TriggerEventWitness::SpellCopied { .. }
                    | TriggerEventWitness::AbilityActivated { .. }
                    | TriggerEventWitness::BecameTarget { .. }
            ) && id.batch < txn.state.rules.next_batch_id
        }
        _ => false,
    };
    valid.then_some(CheckedOccurrence::Occurrence)
}

fn checked_history_occurrence(
    txn: &RulesTxn,
    occurrence: &OccurrenceId,
    member: &EventId,
    player: PlayerId,
    predicate: impl Fn(&HistoryFact) -> bool,
) -> Option<CheckedOccurrence> {
    (member.occurrence == *occurrence && txn.history_member_matches(member, player, predicate))
        .then_some(CheckedOccurrence::HistoryMember(member.member))
}

fn history_member_matches(
    txn: &RulesTxn,
    id: &EventId,
    player: PlayerId,
    predicate: impl Fn(&history_query::HistoryFact) -> bool,
) -> bool {
    id.occurrence.batch < txn.state.rules.next_batch_id
        && txn.state.rules.history.records.iter().any(|row| {
            matches!(&row.id, HistoryId::Actual(member) if member == id)
                && row.player == player
                && predicate(&row.fact)
        })
}

fn validate_trigger_occurrence<'a>(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    (event, witness, checked, repeat): (
        &'a TriggerOccurrenceId,
        &TriggerEventWitness,
        CheckedOccurrence,
        u32,
    ),
    seen: &mut TriggerOccurrences<'a>,
) -> Result<(), String> {
    // CR 603.2d, 106.6a: only a printed or granted ability of a permanent
    // triggers an additional time, and never on a target or mana-spent
    // occurrence; a state trigger has no event to repeat (CR 603.8).
    // `repeat` is otherwise bounded only by the statics.
    if repeat > 0
        && (!matches!(
            ability,
            EffectiveTriggerAbility::Gained { .. }
                | EffectiveTriggerAbility::FaceDown { .. }
                | EffectiveTriggerAbility::Intrinsic { .. }
                | EffectiveTriggerAbility::Granted { .. }
        ) || matches!(
            event,
            TriggerOccurrenceId::Target(_)
                | TriggerOccurrenceId::ManaSpent(_)
                | TriggerOccurrenceId::State(_)
        ))
    {
        return Err("snapshot additional trigger outside a permanent's event".into());
    }
    if matches!(ability, EffectiveTriggerAbility::Followup { .. }) {
        return Ok(());
    }
    if let TriggerEventWitness::ManaProduced { member, .. } = witness
        && !matches!(event, TriggerOccurrenceId::Batch(id) if *id == member.occurrence)
    {
        return Err("snapshot mana witness occurrence invariant".into());
    }
    let subject = witness.subject();
    let occurrence_subject = match witness {
        // CR 122.6–7: settlement reports one balance change per holder and kind.
        TriggerEventWitness::CounterChanged {
            change,
            holder,
            ordinal,
            ..
        } => Some(TriggerSubject::Counter(
            holder.object,
            change.counter.clone(),
            *ordinal,
        )),
        TriggerEventWitness::DamagePrevented { ordinal, .. } => {
            Some(TriggerSubject::Prevention(*ordinal))
        }
        _ => match witness.block_pair() {
            Some(pair) => Some(TriggerSubject::BlockPair(pair)),
            None => subject.map(TriggerSubject::Object),
        },
    };
    let damage_member = match witness {
        TriggerEventWitness::DamageDealt { damage, .. } => Some(damage.id),
        _ => None,
    };
    let group_player = match witness {
        TriggerEventWitness::Grouped { player, .. } => *player,
        _ => None,
    };
    let group_source = match (source, witness) {
        (Some(_), TriggerEventWitness::Grouped { members, .. })
            if matches!(
                txn.effective_trigger(key, ability)?.condition.event(),
                Some(EventPattern::Grouped {
                    by: kir::EventGroupBy::Source,
                    ..
                })
            ) =>
        {
            members
                .first()
                .and_then(|member| grouping::witnessed_damage_source(&member.witness))
        }
        _ => None,
    };
    if !seen.members.insert(TriggerMember {
        source,
        key,
        ability,
        event,
        history_member: match checked {
            CheckedOccurrence::Occurrence => None,
            CheckedOccurrence::HistoryMember(member) => Some(member),
        },
        subject: occurrence_subject,
        damage: damage_member,
        group_player,
        group_source,
        attack_defender: witness.attack_defender_key(),
        repeat,
    }) {
        return Err("snapshot duplicate trigger occurrence".into());
    }
    // CR 603.2c: collapse alternate views of a member. Counter units remain
    // distinct only by the ordinal proved against their placement receipt.
    let single = witness.committed_member(|| retained_movement_member(txn, event, witness));
    let group = match witness {
        TriggerEventWitness::Grouped { members, .. } => members.as_slice(),
        _ => &[],
    };
    if single
        .into_iter()
        .chain(
            group
                .iter()
                .map(|member| WitnessMember::Actual(member.id.clone())),
        )
        .any(|member| !seen.insert_committed(event, (source, key), ability, member, repeat))
    {
        return Err("snapshot duplicate committed trigger member".into());
    }
    // CR 400.7, 603.2c: a particular incarnation enters once and dies
    // once, even if a saved trigger gives it a second occurrence ID.
    let movement = if witness.enters() {
        Some(TriggerMovement::Entry)
    } else if witness.dies() {
        Some(TriggerMovement::Death)
    } else {
        None
    };
    if let Some(movement) = movement
        && let Some(subject) = subject
        && let Some(source) = source
        && !seen
            .movements
            .insert((source, key, ability, subject, movement, repeat))
    {
        return Err("snapshot duplicate trigger movement".into());
    }
    Ok(())
}

fn retained_movement_member(
    txn: &RulesTxn,
    event: &TriggerOccurrenceId,
    witness: &TriggerEventWitness,
) -> Option<EventId> {
    let TriggerOccurrenceId::Batch(occurrence) = event else {
        return None;
    };
    let (object, enters) = match witness {
        TriggerEventWitness::Entered { entrant, .. } => (entrant.object, true),
        TriggerEventWitness::TokenEntered { object } => (*object, true),
        TriggerEventWitness::Sacrificed { object, .. } => (object.object, false),
        // Standalone damage already keys on its hit ID. Grouped hits keep
        // their committed member IDs and are checked together above.
        _ => return None,
    };
    txn.state
        .rules
        .history
        .records
        .iter()
        .find_map(|row| match (&row.id, &row.fact) {
            (
                HistoryId::Actual(member),
                HistoryFact::Moved {
                    from,
                    to,
                    appearance,
                    ..
                },
            ) if member.occurrence == *occurrence
                && appearance.object == Some(object)
                && *(if enters { to } else { from }) == Some(Zone::Battlefield) =>
            {
                Some(member.clone())
            }
            _ => None,
        })
}

fn validate_trigger_entry(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<TriggerId>, String> {
    check_trigger_entry(txn, entry).map(|checked| checked.map(|(id, _)| id))
}

fn check_trigger_entry(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<(TriggerId, CheckedOccurrence)>, String> {
    let StackKind::Triggered {
        ability,
        grantor,
        enchanted_player,
        source_handles,
        trigger_id,
        event,
        witness,
        match_condition,
        binding,
        repeat: _,
        action_use,
    } = &entry.kind
    else {
        return Ok(None);
    };
    // CR 707.10: a copy's trigger facts were bound for the controller of
    // the ability it copies.
    let controller = entry.copy_of.unwrap_or(entry.controller);
    // CR 603.2h, 603.3a: the allowance named as the ability triggered.
    if *action_use != txn.action_allowance(entry.source, entry.source_key, *ability, controller)? {
        return Err("snapshot trigger action allowance invariant".into());
    }
    let mut instance = entry.trigger_instance().ok_or("missing trigger instance")?;
    instance.controller = controller;
    instance.validate_binding(txn, *enchanted_player)?;
    if is_immediate_trigger(txn, entry.source_key, *ability, witness)? {
        return Err("snapshot immediate mana trigger on stack".into());
    }
    validate_trigger_grantor(txn, *ability, grantor.as_deref())?;
    if let EffectiveTriggerAbility::Followup { creator, cursor } = *ability {
        txn.validate_resolution_trigger_invocation(
            ResolutionTriggerKey { creator, cursor },
            entry.source,
            controller,
            *trigger_id,
            event,
            witness,
        )?;
        if entry.death_controller.is_some() || !binding.handle_roles().is_empty() {
            return Err("resolution trigger has intrinsic event facts".into());
        }
    }
    if instance.validate_noncard_trigger(txn)? {
        let occurrence = check_trigger_occurrence(txn, event, witness, entry.source, *ability);
        if entry.source.is_some()
            || entry.source_facts.is_some()
            || !source_handles.is_empty()
            || txn
                .validate_match_condition(&instance, match_condition.as_ref())
                .is_err()
            || entry.death_controller.is_some()
            || entry.cast_from != Zone::Stack
            || entry.source_transforms != 0
            || entry.source_key.is_some()
            || (matches!(ability, EffectiveTriggerAbility::Rule { .. })
                && txn.bound_target_count(entry) != 0)
            || entry.total_cost.generic != Quantity::zero()
            || !entry.total_cost.colored.is_empty()
            || (entry.paid.as_ref() != Some(&entry.total_cost)
                && (entry.paid.is_some() || txn.program_for(entry)?.targets.is_empty()))
            || trigger_id.0 >= txn.state.rules.next_trigger_id
        {
            return Err("snapshot source-independent trigger invariant".into());
        }
        return occurrence
            .map(|checked| Some((*trigger_id, checked)))
            .ok_or_else(|| "snapshot source-independent trigger invariant".into());
    }
    txn.validate_trigger_source(
        entry.source_id()?,
        entry.source_key,
        *ability,
        controller,
        entry
            .source_facts
            .as_ref()
            .ok_or("snapshot missing triggered source facts")?,
        source_handles,
    )?;
    if !matches!(*ability, EffectiveTriggerAbility::Followup { .. }) {
        txn.validate_trigger_witness(
            entry.source_id()?,
            entry.source_key,
            *ability,
            PlayerView {
                you: controller,
                enchanted_player: *enchanted_player,
            },
            entry.death_controller,
            (
                witness,
                &binding.handle_roles(),
                entry.source_facts.as_ref(),
            ),
        )?;
    }
    let checked = check_trigger_occurrence(txn, event, witness, entry.source, *ability)
        .ok_or("snapshot triggered invocation invariant")?;
    if trigger_id.0 >= txn.state.rules.next_trigger_id
        || entry.cast_from
            != entry
                .source_facts
                .as_ref()
                .ok_or("missing trigger facts")?
                .zone
        || (!entry.targets.is_empty()
            && txn.program_for(entry)?.targets.first().is_none_or(|t| {
                !matches!(
                    t.domain,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::StackOrBattlefield
                        | TargetDomain::ControlledBattlefieldPermanent
                        | TargetDomain::OwnGraveyardCreatureCard
                        | TargetDomain::GraveyardCard { .. }
                        | TargetDomain::OwnGraveyardCard
                )
            }))
        || entry.total_cost
            != (ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            })
    {
        return Err("snapshot triggered invocation invariant".into());
    }
    txn.validate_match_condition(&instance, match_condition.as_ref())?;
    Ok(Some((*trigger_id, checked)))
}

fn is_immediate_trigger(
    txn: &RulesTxn,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    witness: &TriggerEventWitness,
) -> Result<bool, String> {
    if !matches!(witness, TriggerEventWitness::ManaProduced { .. }) {
        return Ok(false);
    }
    Ok(txn
        .effective_trigger(key, ability)?
        .immediate_mana_output()
        .is_some())
}

fn validate_trigger_state(txn: &RulesTxn) -> Result<(), String> {
    let frames = txn.state.rules.all_frames().collect::<Vec<_>>();
    let immediate = frames.iter().copied().flat_map(|frame| match frame {
        Frame::ManaTrigger { mana } => mana.ordered.as_slice(),
        Frame::SettleBatch { batch } => match &batch.completion {
            BatchCompletion::Mana { activation } => activation.children.as_slice(),
            _ => &[],
        },
        _ => &[],
    });
    if txn.state.rules.pending_triggers.len()
        + txn.state.rules.stack.len()
        + immediate.clone().count()
        > txn.stack_limit()
    {
        return Err("snapshot trigger/stack resource bound".into());
    }
    let mut ids = BTreeSet::new();
    let mut occurrences = TriggerOccurrences::default();
    let pending = txn
        .state
        .rules
        .pending_triggers
        .iter()
        .map(|trigger| (trigger, false));
    for (trigger, immediate) in pending.chain(immediate.map(|trigger| (trigger, true))) {
        let instance = trigger.instance();
        instance.validate_binding(txn, trigger.enchanted_player)?;
        validate_trigger_grantor(txn, trigger.ability, trigger.grantor.as_deref())?;
        let checked = check_trigger_occurrence(
            txn,
            &trigger.event,
            &trigger.witness,
            trigger.source,
            trigger.ability,
        )
        .ok_or("snapshot pending trigger identity invariant")?;
        if (!immediate && !txn.is_live(trigger.controller))
            || immediate
                != is_immediate_trigger(txn, trigger.source_key, trigger.ability, &trigger.witness)?
            || trigger.id.0 >= txn.state.rules.next_trigger_id
            || !ids.insert(trigger.id)
        {
            return Err("snapshot pending trigger identity invariant".into());
        }
        if let EffectiveTriggerAbility::Followup { creator, cursor } = trigger.ability {
            txn.validate_resolution_trigger_invocation(
                ResolutionTriggerKey { creator, cursor },
                trigger.source,
                trigger.controller,
                trigger.id,
                &trigger.event,
                &trigger.witness,
            )?;
            if trigger.death_controller.is_some() || !trigger.binding.handle_roles().is_empty() {
                return Err("resolution trigger has intrinsic event facts".into());
            }
        }
        if instance.validate_noncard_trigger(txn)? {
            if trigger.source.is_some()
                || trigger.source_facts.is_some()
                || !trigger.source_handles.is_empty()
                || trigger.source_key.is_some()
                || trigger.death_controller.is_some()
                || txn
                    .validate_match_condition(&instance, trigger.match_condition.as_ref())
                    .is_err()
            {
                return Err("snapshot source-independent pending trigger invariant".into());
            }
        } else {
            txn.validate_trigger_source(
                trigger.source_id()?,
                trigger.source_key,
                trigger.ability,
                trigger.controller,
                trigger
                    .source_facts
                    .as_ref()
                    .ok_or("missing pending trigger source facts")?,
                &trigger.source_handles,
            )?;
            if !matches!(trigger.ability, EffectiveTriggerAbility::Followup { .. }) {
                txn.validate_trigger_witness(
                    trigger.source_id()?,
                    trigger.source_key,
                    trigger.ability,
                    PlayerView {
                        you: trigger.controller,
                        enchanted_player: trigger.enchanted_player,
                    },
                    trigger.death_controller,
                    (
                        &trigger.witness,
                        &trigger.binding.handle_roles(),
                        trigger.source_facts.as_ref(),
                    ),
                )?;
            }
            txn.validate_match_condition(&instance, trigger.match_condition.as_ref())?;
        }
        order_reads::OrderReads::validate(txn, trigger)?;
        validate_trigger_occurrence(
            txn,
            trigger.source,
            trigger.source_key,
            trigger.ability,
            (&trigger.event, &trigger.witness, checked, trigger.repeat),
            &mut occurrences,
        )?;
    }
    let pending_ids = ids.clone();
    for entry in txn
        .state
        .rules
        .stack
        .iter()
        .chain(txn.state.rules.detached.values())
    {
        let Some((id, checked)) = check_trigger_entry(txn, entry)? else {
            if entry.copy_of.is_some() && entry.kind.is_spell() {
                return Err("snapshot copy of a spell records an ability's controller".into());
            }
            continue;
        };
        // CR 707.10: a copy shares the identity and event of the ability it
        // copies, which may still be on the stack; never a pending trigger's.
        if entry.copy_of.is_some() {
            if pending_ids.contains(&id) {
                return Err("snapshot duplicate trigger identity".into());
            }
            continue;
        }
        if !ids.insert(id) {
            return Err("snapshot duplicate trigger identity".into());
        }
        if let StackKind::Triggered {
            ability,
            event,
            witness,
            repeat,
            ..
        } = &entry.kind
        {
            validate_trigger_occurrence(
                txn,
                entry.source,
                entry.source_key,
                *ability,
                (event, witness, checked, *repeat),
                &mut occurrences,
            )?;
        }
    }
    // After each entry's event checks, so a forged event fails on its facts.
    for entry in (txn.state.rules.stack.iter()).chain(txn.state.rules.detached.values()) {
        let expected = match &entry.kind {
            StackKind::Triggered {
                ability,
                event,
                witness,
                binding,
                ..
            } => order_reads::OrderReads::capture(
                txn,
                (*ability, entry.source, entry.source_key),
                (event, witness, binding),
            )?
            .into_event(),
            _ => chosen_cost::payment_reads(txn, entry)?
                .map(|reads| publish::StackBound::Payment(*reads)),
        };
        publish::StackBound::validate(txn, entry.bound.as_deref(), expected)?;
    }
    if let Frame::TriggerOrder { placement }
    | Frame::TriggerTargets { placement, .. }
    | Frame::TriggerDivide { placement, .. } = &txn.state.rules.frame
    {
        if placement.before > txn.state.rules.next_trigger_id
            || placement.remaining.iter().any(|p| !txn.is_live(*p))
            || placement.remaining.iter().collect::<BTreeSet<_>>().len()
                != placement.remaining.len()
            || placement.order.iter().collect::<BTreeSet<_>>().len() != placement.order.len()
            || placement.order.iter().any(|id| {
                !txn.state.rules.pending_triggers.iter().any(|t| {
                    t.id == *id
                        && t.id.0 < placement.before
                        && Some(&t.controller) == placement.remaining.first()
                })
            })
        {
            return Err("snapshot APNAP placement invariant".into());
        }
        if let Frame::TriggerTargets { stack_id, .. } | Frame::TriggerDivide { stack_id, .. } =
            &txn.state.rules.frame
        {
            let top = txn.top()?;
            let divide = matches!(txn.state.rules.frame, Frame::TriggerDivide { .. });
            if top.id != *stack_id
                || !matches!(top.kind, StackKind::Triggered { .. })
                || top.paid.is_some()
                || (txn.bound_target_count(top) != 0) != divide
                || Some(&top.controller) != placement.remaining.first()
            {
                return Err("snapshot triggered target frame invariant".into());
            }
        }
    }
    Ok(())
}

fn bind_trigger_entity_targets(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
) -> Result<(), String> {
    spell_copy::store_entity_tuple(txn, stack_id)?;
    // CR 603.3d, 601.2d: the division follows the targets.
    if txn.begin_division(stack_id)? {
        txn.rules_mut().frame = Frame::TriggerDivide {
            placement,
            stack_id,
        };
        return Ok(());
    }
    place_entity_trigger(txn, placement, stack_id)
}

/// CR 603.3d: the trigger with its targets and division is on the stack.
fn place_entity_trigger(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
) -> Result<(), String> {
    let top = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing triggered invocation")?;
    if top.id != stack_id {
        return Err("trigger identity".into());
    }
    let StackKind::Triggered { trigger_id, .. } = top.kind else {
        return Err("trigger kind".into());
    };
    top.paid = Some(top.total_cost.clone());
    let player = top.controller;
    txn.record_event(Event::TriggerPlaced {
        trigger_id,
        stack_id,
        player,
    })?;
    txn.stage_target_triggers()?;
    txn.finish_target_triggers(stack_id)?;
    txn.rules_mut().frame = Frame::TriggerOrder { placement };
    Ok(())
}

fn reject_trigger_placement(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
    reason: TriggerPlacementFailure,
) -> Result<(), String> {
    let top = txn.top()?;
    let StackKind::Triggered { trigger_id, .. } = top.kind else {
        return Err("rejected placement is not a trigger".into());
    };
    if top.id != stack_id {
        return Err("rejected placement is not the top trigger".into());
    }
    let frozen_cast = top.kind.frozen_cast();
    if let Some(events) = &mut txn.table_events {
        use publish::table_events::{Beat, Exit};
        events.push(Beat::Depart(stack_id, Exit::Withdrawn, None, None));
    }
    txn.rules_mut().stack.pop();
    if let Some(cast) = frozen_cast {
        txn.retire_frozen_cast(cast);
    }
    txn.record_event(Event::TriggeredAbilityNotPlaced {
        trigger_id,
        stack_id,
        reason,
    })?;
    txn.rules_mut().frame = Frame::TriggerOrder { placement };
    Ok(())
}

fn bind_trigger_object_targets(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
) -> Result<(), String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing creature-trigger targets")?;

    let objects = input.objects()?;
    let pick_players = input.pick_players()?;
    let announced = (0..4)
        .map(|v| {
            objects
                .iter()
                .map(|o| txn.object_handle_id(PlayerId(v), *o).cloned())
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let top = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing targeted creature trigger")?;
    if top.id != stack_id {
        return Err("wrong targeted creature trigger".into());
    }
    top.targets = objects;
    top.target_players = pick_players;
    top.announced_targets = announced;
    // CR 603.3d, 601.2d: the division follows the targets.
    if txn.begin_division(stack_id)? {
        txn.rules_mut().frame = Frame::TriggerDivide {
            placement,
            stack_id,
        };
        return Ok(());
    }
    place_entity_trigger(txn, placement, stack_id)
}

/// CR 113.7a: a trigger's ability, read from the values it triggered
/// from. `key` is the saved key of the trigger that names it (a pending
/// trigger, a stack entry or a trigger use).
fn effective_trigger(
    txn: &RulesTxn,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
) -> Result<std::borrow::Cow<'_, mtg_contracts::TriggeredAbility>, String> {
    match ability {
        EffectiveTriggerAbility::Gained { gained: origin } => {
            origin.triggered(txn).map(std::borrow::Cow::Borrowed)
        }
        EffectiveTriggerAbility::FaceDown { origin, index } => {
            if key.is_some() {
                return Err("face-down trigger with a printed key".into());
            }
            origin.trigger(txn, index).map(std::borrow::Cow::Borrowed)
        }
        EffectiveTriggerAbility::Intrinsic { index } => txn
            .face_definition(key.ok_or("intrinsic trigger without its values key")?)?
            .triggered
            .get(index as usize)
            .map(std::borrow::Cow::Borrowed)
            .ok_or_else(|| "missing intrinsic triggered definition".into()),
        EffectiveTriggerAbility::Granted { grant, .. } => ability_layers::granted_triggered(
            txn.face_definition(
                ability
                    .grantor_key()
                    .ok_or("granted trigger without its grantor")?,
            )?,
            grant,
        )
        .map(std::borrow::Cow::Borrowed),
        EffectiveTriggerAbility::Emblem { emblem, index } => txn
            .emblem_trigger(emblem, index)
            .map(std::borrow::Cow::Borrowed),
        EffectiveTriggerAbility::Followup { .. } | EffectiveTriggerAbility::Rule { .. } => {
            Err("trigger has no intrinsic definition".into())
        }
    }
}

fn trigger_payload_charge(txn: &RulesTxn) -> usize {
    let mut charge = txn.resolution_trigger_history_charge();
    // Cascade/owned-child frames already charge their complete payload.
    for t in &txn.state.rules.pending_triggers {
        charge = charge
            .saturating_add(stored_history::payload_charge(&t.binding))
            .saturating_add(t.witness.frozen_bound_charge());
        if !t.order_reads.is_empty() {
            charge = charge.saturating_add(stored_history::payload_charge(&t.order_reads));
        }
    }
    let rules = &txn.state.rules;
    for s in rules.stack.iter().chain(rules.detached.values()) {
        charge = charge.saturating_add(entry_history_charge(s));
    }

    charge
}
