//! Trigger restore invariants, placement target binding, and effective-ability lookup.
//!
//! Modules:
//! - `occurrences`: occurrence provenance, history-member matching, and deduplication.
//! - `state`: pending-trigger, stack-entry, and placement-frame validation.
use super::*;
use crate::engine::kir::Taken;
use mtg_contracts::kir::Past;

mod occurrences;
mod state;

use occurrences::{check_trigger_occurrence, history_member_matches};
use state::{validate_trigger_entry, validate_trigger_state};

/// What the event of an ability can name.
#[derive(Clone, Copy)]
pub(in crate::engine) struct Referents<'a> {
    pub(in crate::engine) this: Option<ObjectId>,
    /// CR 603.7c: what a created trigger took; none for any other ability.
    pub(in crate::engine) taken: Option<&'a [Taken]>,
}

impl Referents<'_> {
    /// CR 603.3a, 603.7d-e: whether `controller` can control the ability as
    /// `object` was then: a source's own controller, unless a resolution
    /// created the ability.
    pub(in crate::engine) fn controlled(self, object: &ObjectBefore, controller: PlayerId) -> bool {
        self.taken.is_some() || self.this != Some(object.object) || object.controller == controller
    }

    pub(in crate::engine) fn object(self, reference: &Ref) -> Option<ObjectId> {
        match *reference {
            Ref::Source => self.this,
            Ref::Past {
                of: Past::Step { id },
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
                txn.validate_rule_trigger(ability, self.controller, self.deed)?;
            }
            EffectiveTriggerAbility::Emblem { emblem, index } => {
                if emblem.owner != self.controller {
                    return Err("snapshot emblem trigger invariant".into());
                }
                txn.emblem_trigger(emblem, index)?;
                self.validate_sourceless(txn)?;
            }
            EffectiveTriggerAbility::Followup { .. } if self.source.is_none() => {
                if txn.has_definition(self.ability)? {
                    self.validate_sourceless(txn)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn validate_sourceless(&self, txn: &RulesTxn) -> Result<(), String> {
        let evidence = (self.deed, &self.binding.handle_roles(), None);
        txn.validate_trigger_witness(None, None, self.ability, self.controller.into(), evidence)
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
    pub(super) fn validate_trigger_witness(
        &self,
        source: Option<ObjectId>,
        key: Option<copiable_identity::ValuesKey>,
        ability: EffectiveTriggerAbility,
        players: PlayerView,
        evidence: (&Deed, &BTreeSet<EventObjectRole>, Option<&ObjectBefore>),
    ) -> Result<(), String> {
        validate_trigger_witness(self, source, key, ability, players, evidence)
    }

    /// CR 601.2i: whether `deed` is a cast this game committed.
    pub(in crate::engine) fn valid_cast_facts(
        &self,
        deed: &Deed,
        cast: &CastOccurrence,
    ) -> Result<bool, String> {
        valid_cast_facts(self, deed, cast)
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
        deed,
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
        deed,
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
        || !check_trigger_occurrence(txn, event, deed, None, *ability)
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
    if !txn.seating().has(controller)
        || fact.object != source
        || fact.owner
            != txn
                .state
                .rules
                .cards
                .get(&source.card)
                .ok_or("snapshot unknown trigger source")?
                .owner
        || !txn.seating().has(fact.controller)
        || !txn.seating().has(fact.default_controller)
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
        || !txn.handles_fit(handles, 1)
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
    (deed, handle_roles, source_facts): (
        &Deed,
        &BTreeSet<EventObjectRole>,
        Option<&ObjectBefore>,
    ),
) -> Result<(), String> {
    let definition = txn.effective_trigger(key, ability)?;
    // CR 107.3m: a suspended entry trigger that may read the spell's X
    // keeps the exact entry row it reads; a token's entry has none.
    // A face-down source has no mana cost to announce X (CR 708.2).
    if key
        .map(|key| txn.face_definition(key))
        .transpose()?
        .is_some_and(|face| face.entry_trigger_reads_x(&definition))
    {
        if source.is_none() || !deed.enters() || deed.subject() != source {
            return Err("snapshot entry X trigger without its entry".into());
        }
        if let (Some(member), Some(change)) = (&deed.member, deed.change()) {
            txn.state.rules.history.entry_x(member, change)?;
        }
    }
    // CR 603.8: a state trigger has no event to witness, and an event
    // trigger always has one.
    let Some(event) = definition.condition.event() else {
        return if *deed == Deed::default() && handle_roles.is_empty() {
            Ok(())
        } else {
            Err("snapshot state trigger witness invariant".into())
        };
    };
    if event_object_handle_roles(&definition) != *handle_roles {
        return Err("snapshot event object handles invariant".into());
    }
    // CR 607.2d: what the source kept when the event triggered the ability.
    let linked = (source_facts.filter(|facts| !facts.choices.is_empty()))
        .map(|facts| event.with_kept(&|link| facts.kept().value(link).cloned()));
    let event = linked.as_ref().unwrap_or(event);
    let referents = Referents {
        this: source,
        taken: txn.trigger_taken(ability),
    };
    if !txn.valid_deed(referents, players, &definition, event, deed)? {
        return Err("snapshot trigger event witness invariant".into());
    }
    Ok(())
}

fn valid_cast_facts(txn: &RulesTxn, deed: &Deed, cast: &CastOccurrence) -> Result<bool, String> {
    let Some(spell) = deed.facts() else {
        return Ok(false);
    };
    for facts in &cast.target_facts {
        txn.validate_fact_identity(facts)?;
    }
    let rules = &txn.state.rules;
    // The recorded facts are the announced targets still on the battlefield
    // as the spell became cast, in order (CR 115.9b).
    let mut announced = cast.targets.iter();
    Ok((rules.history.cast(cast.stack_id)).is_some_and(|row| {
        *row.spell == history_query::HistoryAppearance::from(spell) && row.from == cast.cast_from
    })
        && cast.stack_id.0 < rules.next_stack_id
        && Some(spell.controller) == deed.who
        && spell.zone == Zone::Stack
        // CR 707.12: a copy of a card is cast as a card is.
        && (rules.tokens.get(&spell.object.card)).is_none_or(|token| {
            matches!(
                token.form(),
                tokens::IdentityForm::CardCopy | tokens::IdentityForm::PrepareCopy
            )
        })
        && !spell.characteristics.has_type(CardKind::Land)
        && match cast.cast_from {
            Zone::Hand { owner }
            | Zone::Command { owner }
            | Zone::Graveyard { owner }
            | Zone::Library { owner } => owner == spell.owner,
            Zone::Exile => true,
            _ => false,
        }
        && (!cast.priority_paid_exile || cast.cast_from == Zone::Exile)
        && cast.targets.iter().all(|target| match target {
            Candidate::Object { object } => rules.cards.contains_key(&object.card),
            _ => true,
        })
        && cast.target_facts.iter().all(|facts| {
            facts.zone == Zone::Battlefield
                && announced.any(|target| {
                    *target
                        == Candidate::Object {
                            object: facts.object,
                        }
                })
        })
        && cast.comparison_types.iter().all(CreatureTypeSet::valid))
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
            .saturating_add(t.deed.frozen_charge());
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
