//! Trigger restore invariants, placement target binding, and effective-ability lookup.
//!
//! Modules:
//! - `actions`: spell, ability, counter, mana, tap, status, turn, and keyword-action branches.
//! - `combat`: attack declaration, attacker, and blocking trigger branches.
//! - `damage_life`: damage dealt, prevention, and life-gain trigger branches.
//! - `occurrences`: occurrence provenance, history-member matching, and deduplication.
//! - `state`: pending-trigger, stack-entry, and placement-frame validation.
//! - `zones`: zone-change, entry, discard, mill, land-play, and sacrifice trigger branches.
use super::*;
use crate::engine::kir::Taken;

mod actions;
mod combat;
mod damage_life;
mod occurrences;
mod state;
mod zones;

use actions::valid_cast_facts;
use occurrences::{check_trigger_occurrence, history_member_matches};
use state::{validate_trigger_entry, validate_trigger_state};
use zones::valid_entry_subject;

/// CR 800.4a: the frozen facts are the object's at the event, when its
/// controller was in the game; a later departure does not undo them.
fn branch_frozen<'a>(txn: &'a RulesTxn, facts: &'a ObjectBefore) -> Frozen<'a> {
    Frozen {
        live: true,
        ..txn.frozen_event_fact(facts)
    }
}

/// The accepted-input journal authenticates the historical attachment;
/// an observer can move to another creature before its ability resolves,
/// so a host is any object other than the source itself.
fn branch_identity(
    referents: Referents<'_>,
    subject: ObjectId,
) -> impl Fn(&Ref) -> Option<ObjectId> {
    move |r: &Ref| match r {
        Ref::AttachedTo => (referents.this)
            .filter(|&id| id != subject)
            .map(|_| subject),
        r => referents.object(r),
    }
}

/// What the event of an ability can name.
#[derive(Clone, Copy)]
pub(super) struct Referents<'a> {
    pub(super) this: Option<ObjectId>,
    /// CR 603.7c: what a created trigger took; none for any other ability.
    pub(super) taken: Option<&'a [Taken]>,
}

impl Referents<'_> {
    /// CR 603.3a, 603.7d-e: whether `controller` can control the ability as
    /// `object` was then: a source's own controller, unless a resolution
    /// created the ability.
    fn controlled(self, object: &ObjectBefore, controller: PlayerId) -> bool {
        self.taken.is_some() || self.this != Some(object.object) || object.controller == controller
    }

    pub(super) fn object(self, reference: &Ref) -> Option<ObjectId> {
        match *reference {
            Ref::Source => self.this,
            Ref::Past {
                of: kir::Past::Kept { id },
                role: kir::StepRole::Objects,
                side: None,
            } => {
                let entry = self.taken?.iter().find(|taken| taken.id() == id)?;
                entry.members().next()
            }
            _ => None,
        }
    }
}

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
                let referents = Referents {
                    this: None,
                    taken: None,
                };
                validate_trigger_pattern(
                    txn,
                    referents,
                    self.controller.into(),
                    None,
                    definition,
                    pattern,
                    (self.witness, &self.binding.handle_roles()),
                )?;
            }
            EffectiveTriggerAbility::Followup { .. } if self.source.is_none() => {
                if txn.has_definition(self.ability)? {
                    let evidence = (self.witness, &self.binding.handle_roles(), None);
                    let controller = self.controller.into();
                    validate_trigger_witness(
                        txn,
                        None,
                        None,
                        self.ability,
                        controller,
                        None,
                        evidence,
                    )?;
                }
            }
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
        source: Option<ObjectId>,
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
        source: Referents<'_>,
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

    /// Whether `ability` is a [`TriggeredAbility`] ([`Self::effective_trigger`]).
    /// A rule's own trigger is not, nor is "when you do" (CR 603.12), whose
    /// event is what its creator did.
    pub(in crate::engine) fn has_definition(
        &self,
        ability: EffectiveTriggerAbility,
    ) -> Result<bool, String> {
        Ok(match ability {
            EffectiveTriggerAbility::Rule { .. } => false,
            EffectiveTriggerAbility::Followup { creator, cursor } => self
                .waiting_trigger(ResolutionTriggerKey { creator, cursor })?
                .is_some(),
            EffectiveTriggerAbility::Gained { .. }
            | EffectiveTriggerAbility::FaceDown { .. }
            | EffectiveTriggerAbility::Intrinsic { .. }
            | EffectiveTriggerAbility::Granted { .. }
            | EffectiveTriggerAbility::Emblem { .. } => true,
        })
    }

    /// CR 603.7c: what the created trigger `ability` took.
    fn trigger_taken(&self, ability: EffectiveTriggerAbility) -> Option<&[Taken]> {
        let row = self.resolution_trigger_row(ability.followup()?)?;
        Some(row.taken())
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
            // CR 113.6k: a discard of this card, or its move from anywhere,
            // triggers where it went, under its owner's control (CR 108.4a,
            // 603.3a).
            let discarded = super::puts_source_card(&definition);
            // CR 113.6m: an effect moving this card out of its graveyard
            // triggers from there, likewise.
            let graveyard = definition.moves_own_graveyard_card();
            // CR 702.62a: an exile ability triggers there, under its owner.
            let exile = definition.functioning_zone == FunctioningZone::Exile;
            // CR 603.11, 702.94a: a hand ability triggers there, under its owner.
            let hand = definition.functioning_zone == FunctioningZone::Hand;
            let (expected, actual) = if discarded && super::functions_in(&definition, &fact.zone) {
                (FunctioningZone::Graveyard, fact.zone)
            } else if discarded || graveyard {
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
                    || ((discarded || graveyard || exile || hand) && controller != fact.owner)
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
    grantor: Option<&crate::engine::actions::GrantorFacts>,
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
        .and_then(crate::engine::actions::GrantorFacts::seen)
        .map_or(Ok(()), |seen| txn.validate_fact_identity(seen.facts))
}

fn validate_trigger_witness(
    txn: &RulesTxn,
    source: Option<ObjectId>,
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
                if Some(change.successor) == source =>
            {
                txn.state.rules.history.entry_x(member, change)?;
            }
            TriggerEventWitness::TokenEntered { object } if Some(*object) == source => {}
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
    let referents = Referents {
        this: source,
        taken: txn.trigger_taken(ability),
    };
    validate_trigger_pattern(
        txn,
        referents,
        players,
        death_controller,
        &definition,
        pattern,
        evidence,
    )
}

fn validate_trigger_pattern(
    txn: &RulesTxn,
    source: Referents<'_>,
    players: PlayerView,
    death_controller: Option<PlayerId>,
    definition: &TriggeredAbility,
    pattern: &EventPattern,
    evidence: (&TriggerEventWitness, &BTreeSet<EventObjectRole>),
) -> Result<(), String> {
    let mut alternatives = pattern.alternatives();
    let first = alternatives.next().ok_or("missing trigger event")?;
    let check = |pattern: &EventPattern| {
        if (pattern.names_enchanted_player() || pattern.names_host_controller())
            != players.enchanted_player.is_some()
        {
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
    source: Referents<'_>,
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
        TriggerEventWitness::ResolutionPaid { .. }
        | TriggerEventWitness::ResolutionPerformed { .. } => false,
        TriggerEventWitness::Grouped { player, members } => {
            txn.valid_grouped_match(source, players, definition, pattern, *player, members)?
        }
        TriggerEventWitness::CounterChanged {
            member,
            change,
            holder,
            ordinal,
        } => actions::validate_counter_changed(
            txn, source, players, pattern, member, change, holder, *ordinal,
        )?,
        TriggerEventWitness::PermanentLeftGame { object, owner } => {
            zones::validate_permanent_left_game(txn, source, pattern, *object, *owner)
        }
        TriggerEventWitness::DamageDealt {
            kind,
            transaction,
            damage,
            match_source,
            match_recipient,
        } => damage_life::validate_damage_dealt(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *kind,
            *transaction,
            damage,
            match_source.as_deref(),
            match_recipient.as_deref(),
        )?,
        TriggerEventWitness::AttackDeclared {
            player,
            attackers,
            per_defender,
        } => combat::validate_attack_declared(
            txn,
            source,
            players,
            death_controller,
            pattern,
            witness,
            *player,
            attackers,
            *per_defender,
        )?,
        TriggerEventWitness::CreatureAttacked {
            attacker, defender, ..
        } => combat::validate_creature_attacked(
            txn,
            source,
            players,
            death_controller,
            pattern,
            witness,
            attacker,
            *defender,
        )?,
        TriggerEventWitness::AttachmentChanged {
            attachment,
            host,
            detached,
        } => actions::validate_attachment_changed(
            txn,
            source,
            players,
            pattern,
            (attachment, host, *detached),
        )?,
        TriggerEventWitness::BecameTarget { .. }
        | TriggerEventWitness::PlayerBecameTarget { .. } => {
            let source = source.this.ok_or("missing target observer")?;
            txn.valid_target_match(source, players.you, pattern, witness)?
        }
        TriggerEventWitness::AttackerUnblocked {
            attacker,
            defender,
            controller_at_match,
        } => combat::validate_attacker_unblocked(
            txn,
            source,
            players,
            pattern,
            attacker,
            *defender,
            *controller_at_match,
        )?,
        TriggerEventWitness::AbilityActivated { activation } => {
            actions::validate_ability_activated(
                txn,
                source,
                players,
                death_controller,
                pattern,
                activation,
            )?
        }
        TriggerEventWitness::CardDrawn {
            player,
            controller_at_match,
            ..
        } => actions::validate_card_drawn(txn, players, pattern, *player, *controller_at_match),
        TriggerEventWitness::StaticApplied {
            object,
            ability,
            controller_at_match,
            ..
        } => actions::validate_static_applied(
            source,
            players,
            death_controller,
            pattern,
            *object,
            *ability,
            *controller_at_match,
        ),
        TriggerEventWitness::CoinFlip {
            player,
            won,
            controller_at_match,
        } => actions::validate_coin_flip(
            txn,
            players,
            death_controller,
            pattern,
            *player,
            *won,
            *controller_at_match,
        ),
        TriggerEventWitness::KeywordAction {
            player,
            action,
            participant,
            looked,
            controller_at_match,
            ..
        } => actions::validate_keyword_action(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *player,
            *action,
            *looked,
            participant.as_deref(),
            *controller_at_match,
        )?,
        TriggerEventWitness::LifeChanged {
            player,
            gain,
            amount,
            controller_at_match,
            ..
        } => damage_life::validate_life_changed(
            txn,
            players,
            death_controller,
            pattern,
            (*player, *gain),
            amount,
            *controller_at_match,
        ),
        TriggerEventWitness::DamagePrevented {
            player,
            amount,
            controller_at_match,
            ..
        } => damage_life::validate_damage_prevented(
            txn,
            players,
            death_controller,
            pattern,
            *player,
            amount,
            *controller_at_match,
        ),
        TriggerEventWitness::Discarded {
            player,
            movement,
            controller_at_match,
            cycled,
            card,
            cause,
            ..
        } => zones::validate_discarded(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *player,
            movement,
            *controller_at_match,
            (*cycled, *cause),
            card.as_deref(),
        )?,
        TriggerEventWitness::Milled {
            player,
            movements,
            controller_at_match,
            card,
            ..
        } => zones::validate_milled(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *player,
            movements,
            *controller_at_match,
            card.as_deref(),
        )?,
        TriggerEventWitness::LandPlayed {
            player,
            movement,
            controller_at_match,
            land,
            ..
        } => zones::validate_land_played(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *player,
            movement,
            *controller_at_match,
            land.as_deref(),
        )?,
        TriggerEventWitness::BlockedCreature {
            blocker,
            attacker,
            controller_at_match,
        } => combat::validate_blocking_pair(
            txn,
            source,
            players,
            death_controller,
            pattern,
            blocker,
            attacker,
            *controller_at_match,
            true,
        )?,
        TriggerEventWitness::BlockedByCreature {
            blocker,
            attacker,
            controller_at_match,
        } => combat::validate_blocking_pair(
            txn,
            source,
            players,
            death_controller,
            pattern,
            blocker,
            attacker,
            *controller_at_match,
            false,
        )?,
        TriggerEventWitness::Blocked {
            blocker,
            attackers,
            controller_at_match,
        } => combat::validate_blocked(
            txn,
            source,
            players,
            death_controller,
            pattern,
            witness,
            blocker,
            attackers,
            *controller_at_match,
        )?,
        TriggerEventWitness::BecameBlocked {
            attacker,
            blockers,
            controller_at_match,
            defender,
        } => {
            combat::validate_blocked_defender(txn, attacker, *defender)?;
            combat::validate_blocked(
                txn,
                source,
                players,
                death_controller,
                pattern,
                witness,
                attacker,
                blockers,
                *controller_at_match,
            )?
        }
        TriggerEventWitness::PermanentDamaged {
            kind,
            recipient,
            controller_at_match,
            amount,
        } => damage_life::validate_permanent_damaged(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *kind,
            recipient,
            *controller_at_match,
            amount,
        )?,
        TriggerEventWitness::Sacrificed {
            player,
            object,
            controller_at_match,
        } => zones::validate_sacrificed(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *player,
            object,
            *controller_at_match,
        )?,
        TriggerEventWitness::SpellCast { cast } => actions::validate_spell_cast(
            txn,
            source,
            players,
            death_controller,
            definition,
            pattern,
            cast,
        )?,
        TriggerEventWitness::SpellCopied { copy } => {
            actions::validate_spell_copied(txn, source, players, death_controller, pattern, copy)?
        }
        TriggerEventWitness::StepBegan {
            turn,
            owner,
            active,
        } => actions::validate_step_began(
            txn,
            players,
            death_controller,
            pattern,
            witness,
            turn,
            *owner,
            *active,
        ),
        TriggerEventWitness::DayNightChanged { to } => {
            actions::validate_day_night_changed(txn, death_controller, pattern, *to)
        }
        TriggerEventWitness::TokenEntered { object } => zones::validate_token_entered(
            txn,
            source,
            players,
            death_controller,
            binds_object,
            pattern,
            witness,
            *object,
        ),
        TriggerEventWitness::ManaProduced {
            member,
            recipient,
            production,
        } => actions::validate_mana_produced(
            txn, source, players, pattern, member, *recipient, production,
        )?,
        TriggerEventWitness::Tapped {
            object,
            untapped,
            payment,
        } => actions::validate_tapped(
            txn,
            source,
            players,
            death_controller,
            pattern,
            object,
            *untapped,
            payment.as_deref(),
        )?,
        TriggerEventWitness::BecameStatus { status, object } => actions::validate_became_status(
            txn,
            source,
            players,
            death_controller,
            pattern,
            *status,
            object,
        )?,
        TriggerEventWitness::Entered { entrant, movement } => zones::validate_entered(
            txn,
            source,
            players,
            death_controller,
            binds_object,
            pattern,
            witness,
            entrant,
            movement.as_ref(),
        )?,
        TriggerEventWitness::ZoneChange {
            member,
            change,
            card,
            part,
        } => zones::validate_zone_change(
            txn,
            source,
            players,
            binds_object,
            pattern,
            witness,
            member,
            change,
            card.as_deref(),
            *part,
        )?,
    };
    if !valid {
        return Err("snapshot trigger event witness invariant".into());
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
    top.payment.paid = Some(top.payment.total.clone());
    let player = top.controller;
    txn.record_event(Event::TriggerPlaced {
        trigger_id,
        stack_id,
        player,
    })?;
    txn.stage_target_triggers()?;
    targeting::finish_targeting(txn, stack_id)?;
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
    top.declaration.target_players = pick_players;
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
        EffectiveTriggerAbility::Followup { creator, cursor } => txn
            .waiting_trigger(ResolutionTriggerKey { creator, cursor })?
            .map(std::borrow::Cow::Borrowed)
            .ok_or_else(|| "a \"when you do\" trigger has no event definition".into()),
        EffectiveTriggerAbility::Rule { .. } => Err("trigger has no intrinsic definition".into()),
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
