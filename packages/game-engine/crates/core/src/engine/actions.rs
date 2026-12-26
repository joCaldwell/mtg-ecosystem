use super::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entry", rename_all = "snake_case", deny_unknown_fields)]
pub enum StackKind {
    #[default]
    Spell,
    Triggered {
        /// CR 603.4: what the intervening condition read as the trigger
        /// matched.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        match_condition: Option<ConditionEvidence>,
        ability: EffectiveTriggerAbility,
        source_handles: Vec<publish::StoredObjectHandle>,
        trigger_id: TriggerId,
        event: TriggerOccurrenceId,
        deed: Deed,
        binding: triggers::EventBinding,
        /// CR 113.7a, 113.10a: a granted trigger's grantor as it
        /// triggered. Its face is the one `ability` names.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grantor: Option<Box<GrantorFacts>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enchanted_player: Option<PlayerId>,
        /// CR 603.2d: which additional time the ability triggered on its
        /// occurrence (0 for the first).
        #[serde(default, skip_serializing_if = "crate::engine::state::is_zero_count")]
        repeat: u32,
        /// CR 603.2h, 603.3a: the action allowance this trigger names, fixed
        /// as it triggered; resolution reads it, never the live source.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_use: Option<triggers::ActionUse>,
    },
    Activated {
        ability: ability_layers::ActivatedKey,
        /// CR 602.5c: which lender gave this instance, apart from the
        /// face and position that supply its program.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        borrowed: Vec<ability_layers::GrantKey>,
        /// CR 113.7a, 113.10a: a granted ability's grantor as the ability
        /// was activated.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grantor: Option<Box<GrantorRecord>>,
        source_handles: Vec<publish::StoredObjectHandle>,
        /// CR 602.5: what an "Activate only if" condition read as this
        /// activation began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<ConditionEvidence>,
    },
    /// Instructions that run at once and are never on the stack
    /// ([`replacement::body`]).
    Body {
        program: Box<SpellProgram>,
        /// The event a replacement effect changed; empty for a mana ability.
        binding: triggers::EventBinding,
        by: BodyCause,
    },
}

/// Whose instructions a body performs.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cause", rename_all = "snake_case", deny_unknown_fields)]
pub enum BodyCause {
    /// CR 614.6, 615.5: what a replacement or prevention effect does right
    /// after its event.
    Replacement {
        /// CR 614.5: the effects that changed that event, this one last.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        applied: Vec<ReplacementKey>,
    },
    /// CR 605.3b, 608.2c: what a mana ability does after adding its mana.
    /// `index` is its place on the face the entry's source key names.
    ManaAbility {
        index: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        borrowed: Vec<ability_layers::GrantKey>,
        source_handles: Vec<publish::StoredObjectHandle>,
    },
    /// CR 605.4a, 608.2c: what a triggered mana ability does after adding
    /// its mana.
    ManaTrigger {
        source_handles: Vec<publish::StoredObjectHandle>,
    },
}
impl StackKind {
    pub(super) fn frozen_cast(&self) -> Option<StackId> {
        match self {
            Self::Triggered { deed, .. } => RulesTxn::frozen_cast_id(deed),
            _ => None,
        }
    }

    pub(super) fn is_in(&self, holds: &mtg_contracts::kir::StackPlace) -> bool {
        match self {
            Self::Spell => holds.spells,
            Self::Activated { .. } => holds.activated,
            Self::Triggered { .. } => holds.triggered,
            Self::Body { .. } => false,
        }
    }

    /// The activated ability this stack item came from (CR 602.2).
    pub(super) fn activated(&self) -> Option<ability_layers::ActivatedKey> {
        match self {
            Self::Activated { ability, .. } => Some(*ability),
            _ => None,
        }
    }
    /// CR 602.5c: the grants that passed this ability to its source.
    pub(super) fn lenders(&self) -> &[ability_layers::GrantKey] {
        match self {
            Self::Activated { borrowed, .. }
            | Self::Body {
                by: BodyCause::ManaAbility { borrowed, .. },
                ..
            } => borrowed,
            _ => &[],
        }
    }

    /// CR 602.5c: the identity that counts uses of this activation.
    pub(super) fn used_activation(&self) -> Option<ability_layers::ActivatedKey> {
        match self.lenders().first() {
            Some(&grant) => Some(ActivatedAbilityIdentity::Granted { grant }),
            None => self.activated(),
        }
    }
    pub fn is_spell(&self) -> bool {
        matches!(self, Self::Spell)
    }
    /// CR 603.7, 603.12: a trigger that a resolving object created.
    pub(super) fn is_followup(&self) -> bool {
        matches!(self, Self::Triggered { ability, .. } if ability.followup().is_some())
    }

    /// CR 113.7a, 113.10a: the grant and grantor face of a granted
    /// ability, activated or triggered, whose program this entry runs.
    pub(super) fn granted_origin(&self) -> Option<effects::GrantedOrigin> {
        let grant = match self {
            Self::Activated {
                ability: ActivatedAbilityIdentity::Granted { grant },
                ..
            } => *grant,
            Self::Triggered {
                ability: EffectiveTriggerAbility::Granted { grant, .. },
                ..
            } => *grant,
            _ => return None,
        };
        Some(effects::GrantedOrigin {
            grant,
            key: self.grantor_key()?,
        })
    }

    /// The grantor of a granted ability (CR 113.10a): its facts as the
    /// ability was put on the stack.
    pub(super) fn grantor(&self) -> Option<GrantorSeen<'_>> {
        self.grantor_facts()?.seen()
    }

    /// What granted this granted ability, as recorded when it was put on
    /// the stack (CR 113.7a).
    pub(super) fn grantor_facts(&self) -> Option<&GrantorFacts> {
        match self {
            Self::Activated { grantor, .. } => grantor.as_deref().map(|record| &record.grantor),
            Self::Triggered { grantor, .. } => grantor.as_deref(),
            Self::Spell | Self::Body { .. } => None,
        }
    }

    /// CR 113.7a: the aliases of the source when its ability went on the stack.
    pub(super) fn ability_source_handles(&self) -> Option<&[publish::StoredObjectHandle]> {
        match self {
            Self::Activated { source_handles, .. } | Self::Triggered { source_handles, .. } => {
                Some(source_handles)
            }
            Self::Spell | Self::Body { .. } => None,
        }
    }

    /// CR 113.7: whether the object that has this granted ability
    /// (`source`, seen as the recorded source handles) granted it itself.
    pub(super) fn own_grant(&self, source: Option<ObjectId>) -> bool {
        let Some(handles) = self.ability_source_handles() else {
            return false;
        };
        self.grantor_facts()
            .is_some_and(|grantor| grantor.granted_by(source, handles))
    }

    /// CR 113.7a, 712.15: the grantor values a granted ability reads. An
    /// activation records them; a trigger's identity names them, so they
    /// have one authority.
    pub(crate) fn grantor_key(&self) -> Option<copiable_identity::ValuesKey> {
        match self {
            Self::Activated { grantor, .. } => grantor.as_deref().map(|record| record.key),
            Self::Triggered {
                ability: EffectiveTriggerAbility::Granted { key, .. },
                ..
            } => Some(*key),
            Self::Triggered { .. } | Self::Spell | Self::Body { .. } => None,
        }
    }
}

/// A borrowed view of a granted ability's recorded grantor.
#[derive(Clone, Copy, Debug)]
pub(super) struct GrantorSeen<'a> {
    pub facts: &'a ObjectBefore,
}

/// CR 113.7a, 113.10a: what granted an ability, as the ability triggered or
/// was activated. The face it granted from is the identity's
/// (`EffectiveTriggerAbility::Granted`) or the record's key.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum GrantorFacts {
    /// The object whose static granted it: its facts, last known once it
    /// leaves (CR 608.2h), and each viewer's handle for it.
    Object {
        facts: ObjectBefore,
        handles: Vec<publish::StoredObjectHandle>,
    },
    /// CR 611.2c: a resolved effect's grant, which has no grantor object
    /// once its spell or source is gone: each viewer's handle for the
    /// effect, and for the source of the instruction that created it, as
    /// the effect kept it when it began (CR 113.7a).
    Effect {
        handles: Vec<publish::HandleId<b'e'>>,
        installers: Vec<publish::StoredObjectHandle>,
    },
}
impl GrantorFacts {
    /// CR 608.2h: the grantor object's facts, which its last-known facts
    /// replace once it leaves.
    pub(super) fn facts_mut(&mut self) -> Option<&mut ObjectBefore> {
        match self {
            Self::Object { facts, .. } => Some(facts),
            Self::Effect { .. } => None,
        }
    }

    /// The grantor object's facts as announced; none for a resolved
    /// effect's grant.
    #[cfg(feature = "testkit")]
    pub fn facts(&self) -> Option<&ObjectBefore> {
        self.seen().map(|seen| seen.facts)
    }

    pub(super) fn seen(&self) -> Option<GrantorSeen<'_>> {
        match self {
            Self::Object { facts, .. } => Some(GrantorSeen { facts }),
            Self::Effect { .. } => None,
        }
    }

    /// CR 113.7: whether the object that has the ability (`source`, seen
    /// as `handles`) granted it itself: it is the static's grantor, or it
    /// installed the granting effect.
    pub(super) fn granted_by(
        &self,
        source: Option<ObjectId>,
        handles: &[publish::StoredObjectHandle],
    ) -> bool {
        match self {
            Self::Object { facts, .. } => source == Some(facts.object),
            Self::Effect { installers, .. } => !installers.is_empty() && installers == handles,
        }
    }
}

/// CR 113.7a, 113.10a: what granted an activated ability on the stack: the
/// values of the face that granted it, fixed at activation (CR 113.7a,
/// 712.15), and its grantor or effect as announced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantorRecord {
    pub key: copiable_identity::ValuesKey,
    pub grantor: GrantorFacts,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolutionChoice {
    CopyTargets {
        progress: spell_copy::CopyProgress,
    },
    Retarget {
        affected: StackId,
    },
    /// CR 702.140c: whether the resolving spell merges over or under its
    /// target.
    MergePlace,
}
impl RulesTxn {
    #[inline]
    pub(super) fn opponents(&self, player: PlayerId) -> Vec<PlayerId> {
        opponents(self, player)
    }

    #[cfg(feature = "testkit")]
    #[inline]
    pub(crate) fn controlled_creatures(&self, player: PlayerId) -> Result<Vec<ObjectId>, String> {
        controlled_creatures(self, player)
    }

    // CR 603.3a/608.2c/701.9a-b/701.21a: the damaged player is frozen by the
    // actual trigger occurrence. The invocation's controller remains "you";
    // neither source control changes nor departures rebind either player.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(crate) fn action_hand(&self, player: PlayerId) -> Vec<ObjectId> {
        action_hand(self, player)
    }

    #[inline]
    pub(crate) fn validate_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(), String> {
        validate_activation(self, player, object, ability)
    }

    // CR 602.2, 113.7a/113.8: a nonmana ability is its own stack object;
    // sacrificing its source pays the cost without moving a card to the stack.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    pub(super) fn activate_ability(
        &mut self,
        player: PlayerId,
        decision_id: u64,
        object: ObjectId,
        ability: ability_layers::ActivatedKey,
    ) -> Result<(), String> {
        activate_ability(self, player, decision_id, object, ability)
    }

    #[inline]
    pub(crate) fn actions_request(&self) -> Result<Option<Decision<Rules>>, String> {
        actions_request(self)
    }

    #[inline]
    pub(super) fn actions_step(&mut self, frame: Frame) -> Result<(), String> {
        actions_step(self, frame)
    }

    #[inline]
    pub(super) fn finish_instruction(
        &mut self,
        frame: Resolving,
        outcome: InstructionOutcome,
    ) -> Result<(), String> {
        finish_instruction(self, frame, outcome)
    }

    #[inline]
    pub(super) fn finish_ability(&mut self, id: StackId, resolved: bool) -> Result<(), String> {
        finish_ability(self, id, resolved)
    }

    #[inline]
    pub(super) fn finish_ability_with_children(
        &mut self,
        id: StackId,
        resolved: bool,
        children: &[StackId],
    ) -> Result<(), String> {
        finish_ability_with_children(self, id, resolved, children)
    }

    /// The stack position of the resolving invocation `id`, with exactly its
    /// completed children above it; `None` once a departure detached it.
    #[inline]
    pub(super) fn resolving_entry_index(&self, id: StackId) -> Result<Option<usize>, String> {
        resolving_entry_index(self, id)
    }

    #[inline]
    fn resolving_entry_index_with_children(
        &self,
        id: StackId,
        children: &[StackId],
    ) -> Result<Option<usize>, String> {
        resolving_entry_index_with_children(self, id, children)
    }

    #[inline]
    pub(super) fn invocation_lives(&self, entry: &StackInstance) -> bool {
        invocation_lives(self, entry)
    }

    #[inline]
    pub(crate) fn validate_resolving(&self, frame: &Resolving) -> Result<(), String> {
        validate_resolving(self, frame)
    }

    #[inline]
    pub(super) fn validate_resolving_children(
        &self,
        frame: &Resolving,
        children: &[StackId],
    ) -> Result<(), String> {
        validate_resolving_children(self, frame, children)
    }

    #[inline]
    pub(super) fn revalidate_actions_departure(&mut self) -> Result<(), String> {
        revalidate_actions_departure(self)
    }

    #[inline]
    pub(super) fn validate_activated_entries(&self) -> Result<(), String> {
        validate_activated_entries(self)
    }

    #[inline]
    pub(crate) fn validate_actions_state(&self) -> Result<(), String> {
        validate_actions_state(self)
    }
}

fn opponents(txn: &RulesTxn, player: PlayerId) -> Vec<PlayerId> {
    txn.live_players()
        .into_iter()
        .filter(|p| *p != player)
        .collect()
}

#[cfg(feature = "testkit")]
fn controlled_creatures(txn: &RulesTxn, player: PlayerId) -> Result<Vec<ObjectId>, String> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| o.controller == player)
        .filter_map(|o| match txn.is_battlefield_creature(o.id) {
            Ok(true) => Some(Ok(o.id)),
            Ok(false) => None,
            Err(error) => Some(Err(error)),
        })
        .collect()
}
fn action_hand(txn: &RulesTxn, player: PlayerId) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == (Zone::Hand { owner: player }))
        .map(|o| o.id)
        .collect()
}
fn validate_activation(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    identity: ability_layers::ActivatedKey,
) -> Result<(), String> {
    if txn.stack_restricts_actions()? {
        return Err("a spell on the stack prohibits nonmana activation".into());
    }
    let source = txn.current(object)?;
    let ability = txn.object_activated(object, identity)?;
    if !txn.is_live(player)
        || match ability.functioning_zone {
            // CR 113.10, 305.7: a permanent without its abilities has
            // none to activate. CR 602.2: only its controller activates
            // (the published `activation_bans` rely on it; an "any player
            // may activate" permission is rejected by the compiler).
            // A granted ability exists only while its grant applies.
            FunctioningZone::Battlefield => {
                !source.present_on_battlefield()
                    || source.controller != player
                    || (identity.granted().is_none() && txn.printed_abilities_lost(object)?)
            }
            FunctioningZone::Hand => !txn.hand_activation_source_payable(player, object),
            FunctioningZone::Graveyard => !txn.graveyard_activation_source_payable(player, object),
            FunctioningZone::Stack
            | FunctioningZone::Exile
            | FunctioningZone::Any
            | FunctioningZone::Command => true,
        }
    {
        return Err("invalid activated ability source/permission".into());
    }
    // CR 602.5, 101.2: a prohibition beats the permission to activate. The
    // object rule reaches only battlefield permanents; a player rule with no
    // source description also reaches hand and graveyard abilities.
    if txn.activation_forbidden(player, object, false)? {
        return Err("a rule prohibits activating this ability".into());
    }
    if ability.program.timing == SpellTiming::MainPhase && !txn.main_phase_action(player) {
        return Err("activation requires sorcery timing".into());
    }
    if ability
        .restriction
        .as_ref()
        .is_some_and(|r| !txn.activation_restriction_allows(player, object, identity, r))
    {
        return Err("activation restriction is not met".into());
    }
    activation_life::check_offered_terms(
        txn,
        player,
        object,
        payment::grantor_of(&identity),
        ability,
    )?;
    for cost in ability.cost().terms.all_things() {
        // CR 601.2f, 602.2b: use the same fixed quote as the announcement.
        // Let the payment window check a cost that still needs an answer,
        // or one a reduction lowers only once targets are chosen.
        let mana = txn.activation_quote(object, player, ability)?;
        if !txn.can_choose_cost(
            player,
            object,
            &ability.cost().terms,
            cost,
            ability.keyword,
            mana.as_ref(),
        )? {
            let taps = ability.cost().terms.taps_source();
            let now = txn.eligible_cost_objects(player, object, cost, taps)?;
            // Any other term may be paid with the source where it is.
            let keeps = ability
                .cost()
                .terms
                .iter()
                .any(|term| term.things().is_none());
            if mana.is_some_and(|mana| mana == zero_mana_cost())
                || !chosen_cost::count_in_reach(txn, player, cost, now, keeps.then_some(object))?
            {
                return Err("no payable chosen-object cost".into());
            }
        }
    }
    if !chosen_cost::apart(txn, player, object, &ability.cost().terms)? {
        return Err("no payable chosen-object costs".into());
    }
    let source = txn.color_layer(object)?;
    if !match &ability.modal {
        // CR 700.2a: a modal ability needs one selection with legal targets.
        Some(modal) => {
            let lenders = match identity.granted() {
                Some(&grant) if modal.unchosen.is_some() => {
                    txn.first_granted_use(object, grant)?.chain()
                }
                _ => vec![],
            };
            modal::modal_has_selection(
                txn,
                modal,
                player,
                &source,
                (Some(object), &lenders),
                &[],
                None,
            )?
        }
        None => txn.has_required_targets(
            &ability.program,
            &targets::Targeting::proposed(player, false, &source, Some(object), None),
        )?,
    } {
        return Err("no eligible ability targets".into());
    }
    let by = targets::Targeting::proposed(player, false, &source, Some(object), None);
    if !txn.chance_stays_free(&by, object, ability)? {
        return Err("a random target that may cost mana".into());
    }
    Ok(())
}
fn activate_ability(
    txn: &mut RulesTxn,
    player: PlayerId,
    decision_id: u64,
    object: ObjectId,
    ability: ability_layers::ActivatedKey,
) -> Result<(), String> {
    txn.check_stack_capacity(1)?;
    txn.validate_activation(player, object, ability)?;
    txn.announce_ability(player, decision_id, object, ability)
}
fn actions_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    match &txn.state.rules.frame {
        Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::CopyTargets { progress },
        } => txn.copy_target_request(frame, progress),
        Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::Retarget { affected },
        } => txn.retarget_request(frame, *affected),
        Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::MergePlace,
        } => txn.merge_place_request(frame),
        _ => Ok(None),
    }
}
fn actions_step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    match frame {
        Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::CopyTargets { progress },
        } => txn.copy_target_step(frame, progress),
        Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::Retarget { affected },
        } => txn.retarget_step(frame, affected),
        Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::MergePlace,
        } => txn.merge_place_step(frame),
        _ => Err("action frame invariant".into()),
    }
}
fn finish_instruction(
    txn: &mut RulesTxn,
    mut frame: Resolving,
    outcome: InstructionOutcome,
) -> Result<(), String> {
    if frame.procedure.is_some() {
        return txn.finish_evaluated_procedure(frame, outcome);
    }
    frame.entrant_draw = None;
    frame.outcomes.push(outcome);
    frame.cursor = frame
        .cursor
        .checked_add(1)
        .ok_or("instruction cursor resource limit")?;
    txn.rules_mut().frame = Frame::Resolve { frame };
    Ok(())
}
fn finish_ability(txn: &mut RulesTxn, id: StackId, resolved: bool) -> Result<(), String> {
    txn.finish_ability_with_children(id, resolved, &[])
}
fn finish_ability_with_children(
    txn: &mut RulesTxn,
    id: StackId,
    resolved: bool,
    children: &[StackId],
) -> Result<(), String> {
    let triggered = matches!(txn.entry(id)?.kind, StackKind::Triggered { .. });
    if let Some(index) = txn.resolving_entry_index_with_children(id, children)? {
        if let Some(events) = &mut txn.table_events {
            use publish::table_events::{Beat, Exit};
            // CR 608.2a precedes 608.2b. A failed intervening condition is not a fizzle.
            // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
            let outcome = if resolved {
                Exit::Resolved
            } else if matches!(&txn.state.rules.frame, Frame::Resolve { frame }
                if frame.condition_check.as_ref().is_some_and(|check| !check.passed))
            {
                Exit::Removed
            } else {
                Exit::Fizzled
            };
            events.push(Beat::Depart(id, outcome, None, None));
        }
        txn.unstack(index)?;
    }
    if triggered {
        txn.record_event(Event::TriggeredAbilityCompleted {
            stack_id: id,
            resolved,
        })?;
    } else {
        txn.record_event(Event::AbilityCompleted { stack_id: id })?;
    }
    txn.rules_mut().frame = Frame::Priority;
    txn.rules_mut().priority = txn
        .state
        .rules
        .active
        .or_else(|| txn.next_live(txn.state.rules.turn_owner))
        .ok_or("no live player after ability")?;
    Ok(txn.stabilize()?)
}
fn resolving_entry_index(txn: &RulesTxn, id: StackId) -> Result<Option<usize>, String> {
    txn.resolving_entry_index_with_children(id, &[])
}
fn resolving_entry_index_with_children(
    txn: &RulesTxn,
    id: StackId,
    children: &[StackId],
) -> Result<Option<usize>, String> {
    if let Some(index) = txn.state.rules.stack.iter().position(|s| s.id == id) {
        // CR 608.2g: spells cast during this resolution sit above it first.
        if !txn.state.rules.stack[index + 1..]
            .iter()
            .map(|entry| entry.id)
            .eq(txn.state.rules.stack[index]
                .cast_children
                .iter()
                .chain(children)
                .copied())
        {
            return Err("exact resolving owner completion invariant".into());
        }
        return Ok(Some(index));
    } else if txn.invocation_lives(txn.entry(id)?) {
        return Err("missing live resolving owner".into());
    }
    Ok(None)
}
fn invocation_lives(txn: &RulesTxn, entry: &StackInstance) -> bool {
    // CR 725.1b: ending the turn exiled the object that is still resolving.
    if txn.state.rules.turn.ending {
        return false;
    }
    if entry.kind.is_spell() {
        let Some(source) = entry.source else {
            return false;
        };
        txn.state
            .rules
            .cards
            .get(&source.card)
            .is_some_and(|card| txn.is_live(card.owner) && txn.is_live(entry.controller))
    } else {
        txn.is_live(entry.controller)
    }
}
fn validate_resolving(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    txn.validate_resolving_children(frame, &[])
}
fn validate_resolving_children(
    txn: &RulesTxn,
    frame: &Resolving,
    children: &[StackId],
) -> Result<(), String> {
    if frame.procedure.is_some() {
        txn.validate_procedure_owner(frame)?;
    }
    txn.validate_trigger_entry(txn.entry(frame.stack_id)?)?;
    txn.validate_cost_lock(txn.entry(frame.stack_id)?)?;
    txn.validate_additional_cost_entry(txn.entry(frame.stack_id)?)?;
    txn.validate_condition_cache(frame)?;
    txn.validate_target_facts(frame)?;
    // The step being performed proves its own resolution's entries.
    if !(txn.kernel_root()).is_ok_and(|root| root.stack_id == frame.stack_id) {
        txn.validate_kept(frame)?;
    }
    let entry = txn.entry(frame.stack_id)?;
    let program = txn.program_for(entry)?;
    if frame.entrant_draw.is_some() {
        return Err("unsupported resolving entrant choice".into());
    }
    txn.validate_damage_bindings(entry)?;
    txn.validate_targets(entry)?;
    if entry.id != frame.stack_id
        || entry.id.0 >= txn.state.rules.next_stack_id
        || !(frame.legal_targets.iter().map(Vec::len)).eq(entry
            .targets
            .groups()
            .iter()
            .map(Vec::len))
        || !txn.stack_entry_complete(entry)
        || frame.cursor as usize > program.instructions.len()
        || frame.outcomes.len() != frame.cursor as usize
    {
        return Err("snapshot resolving invocation invariant".into());
    }
    for (cursor, (instruction, outcome)) in
        program.instructions.iter().zip(&frame.outcomes).enumerate()
    {
        txn.validate_counter_outcome(frame, cursor as u32, instruction, outcome)?;
    }
    if txn.state.rules.stack.iter().any(|item| item.id == entry.id) {
        let position = txn
            .state
            .rules
            .stack
            .iter()
            .position(|s| s.id == entry.id)
            .ok_or("missing resolving entry")?;
        if txn.state.rules.detached.contains_key(&entry.id)
            || !txn.state.rules.stack[position + 1..]
                .iter()
                .map(|s| s.id)
                .eq(entry.cast_children.iter().chain(children).copied())
            || entry
                .cast_children
                .iter()
                .chain(children)
                .next()
                .is_some_and(|child| *child <= entry.id)
        {
            return Err("snapshot resolving owner/child binding".into());
        }
    } else if txn.invocation_lives(entry) && !matches!(entry.kind, StackKind::Body { .. }) {
        return Err("snapshot detached invocation invariant".into());
    }
    Ok(())
}
fn revalidate_actions_departure(txn: &mut RulesTxn) -> Result<(), String> {
    if (matches!(
        txn.state.rules.frame,
        Frame::ResolutionChoice { .. } | Frame::ChosenObjectCost { .. }
    ) || matches!(&txn.state.rules.frame, Frame::Kernel { task } if task.has_library_choice() || task.has_play_choice()))
        && txn
            .state
            .rules
            .pending
            .as_ref()
            .is_some_and(|input| txn.validate_pending(input).is_err())
    {
        txn.rules_mut().pending = None;
    }
    spell_copy::revalidate_departure(txn)?;
    txn.revalidate_transfer_departure()?;
    Ok(())
}
/// The activated abilities on the stack, checked from the work that owns it.
fn validate_activated_entries(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    // CR 608.2m: a resolving invocation held by its frame keeps its
    // source-exile payment evidence after leaving the stack.
    let detached = rules.detached.values().filter(|entry| {
        (txn.stack_cost_terms(entry)).is_some_and(|terms| terms.source_act(Act::Exile))
    });
    for entry in rules.stack.iter().chain(detached) {
        let StackKind::Activated {
            ability,
            source_handles,
            condition,
            ..
        } = &entry.kind
        else {
            continue;
        };
        txn.validate_activated_entry(entry, *ability, source_handles)?;
        txn.validate_activation_condition_check(
            entry.controller,
            entry.source_id()?,
            txn.activated_condition(entry.program_key()?, *ability)?
                .as_ref(),
            condition.as_ref(),
        )?;
    }
    Ok(())
}
fn validate_actions_state(txn: &RulesTxn) -> Result<(), String> {
    if let Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::CopyTargets { progress },
    } = &txn.state.rules.frame
    {
        txn.validate_copy_choice(frame, progress)?;
    }
    if let Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::Retarget { affected },
    } = &txn.state.rules.frame
    {
        txn.retarget_request(frame, *affected)?;
    }
    if let Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::MergePlace,
    } = &txn.state.rules.frame
    {
        txn.merge_place_request(frame)?;
    }
    Ok(())
}
