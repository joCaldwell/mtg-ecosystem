use super::*;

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
        witness: TriggerEventWitness,
        binding: triggers::EventBinding,
    },
    Activated {
        ability: u32,
        source_handles: Vec<publish::StoredObjectHandle>,
        /// CR 602.5: what an "Activate only if" condition read as this
        /// activation began.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        condition: Option<ConditionEvidence>,
    },
}
impl StackKind {
    pub(super) fn frozen_cast(&self) -> Option<StackId> {
        match self {
            Self::Triggered { witness, .. } => RulesTxn::frozen_cast_id(witness),
            _ => None,
        }
    }

    pub(super) fn target_class(&self) -> mtg_contracts::StackTargetClass {
        use mtg_contracts::StackTargetClass;
        match self {
            Self::Spell => StackTargetClass::Spell,
            Self::Activated { .. } => StackTargetClass::ActivatedAbility,
            Self::Triggered { .. } => StackTargetClass::TriggeredAbility,
        }
    }

    pub(super) fn activated_index(&self) -> Option<u32> {
        match self {
            Self::Activated { ability, .. } => Some(*ability),
            _ => None,
        }
    }
    pub fn event_player(&self) -> Result<Option<PlayerId>, String> {
        match self {
            Self::Triggered {
                witness:
                    witness @ (TriggerEventWitness::StepBegan { .. }
                    | TriggerEventWitness::SpellCast { .. }
                    | TriggerEventWitness::CardDrawn { .. }
                    | TriggerEventWitness::CreatureAttacked { .. }
                    | TriggerEventWitness::AttackerUnblocked { .. }
                    | TriggerEventWitness::BecameBlocked { .. }),
                ..
            } => Ok(witness.event_player()),
            _ => Err("unbound event-player recipient".into()),
        }
    }
    pub fn is_spell(&self) -> bool {
        matches!(self, Self::Spell)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolutionChoice {
    Subjects {},
    CopyTargets { progress: spell_copy::CopyProgress },
}
impl RulesTxn {
    pub(super) fn opponents(&self, player: PlayerId) -> Vec<PlayerId> {
        self.live_players()
            .into_iter()
            .filter(|p| *p != player)
            .collect()
    }
    pub(super) fn bound_target_count(&self, entry: &StackInstance) -> usize {
        entry.targets.len()
            + entry.player_targets.len()
            + entry.stack_targets.len()
            + entry.entity_targets.len()
    }
    pub(super) fn top_has_target_domain(&self) -> Result<bool, String> {
        let top = self.top()?;
        if top.mode_mask.is_none()
            && let Some(modal) = self.modal_declaration(top)?
        {
            let source = self.targeting_characteristics(top)?;
            return self.modal_has_selection(
                modal,
                top.controller,
                &source,
                Some(top.source_id()?),
            );
        }
        let program = self.program_for(top)?;
        let source = self.targeting_source(
            top,
            program
                .targets
                .iter()
                .any(mtg_contracts::TargetSpec::requires_source_power),
        )?;
        self.has_target_domain(program, top.controller, &source, Some(top.source_id()?))
    }

    pub(crate) fn has_target_domain(
        &self,
        program: &SpellProgram,
        player: PlayerId,
        source: &Characteristics,
        source_object: Option<ObjectId>,
    ) -> Result<bool, String> {
        if program.minimum_target_count() == 0 || program.variable_target_count().is_some() {
            return Ok(true);
        }
        let legal_object = |spec| -> Result<bool, String> {
            for o in self.state.rules.objects.values() {
                if self.object_target_legal_by(
                    o.id,
                    player,
                    source,
                    source_object,
                    spec,
                    XBound::Unannounced,
                )? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        // CR 115.3, 601.2c: a counted occurrence needs that many distinct
        // legal objects. Group domains are object domains only.
        if let (Some(count), Some(spec)) = (program.target_group(), program.targets.first()) {
            // The shared legality test the announcement and resolution use.
            let mut eligible = 0usize;
            for o in self.state.rules.objects.values() {
                eligible += usize::from(self.object_target_legal_by(
                    o.id,
                    player,
                    source,
                    source_object,
                    spec,
                    XBound::Unannounced,
                )?);
            }
            return Ok(eligible >= count);
        }
        let required = &program.targets[..program.minimum_target_count()];
        if required
            .iter()
            .any(|spec| !spec.announcement.distinct_from.is_empty())
        {
            return self.has_distinct_targets(required, player, source, source_object, &mut vec![]);
        }
        for spec in required {
            let present = match &spec.domain {
                TargetDomain::PlayerGraveyardCards { .. } => false,
                TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => {
                    !self.live_players().is_empty() || legal_object(spec)?
                }
                domain @ (TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer) => {
                    !self.eligible_players(domain, player).is_empty()
                }
                TargetDomain::Stack { .. } => !self
                    .eligible_stack_targets_for(spec, player, None)
                    .is_empty(),
                _ => legal_object(spec)?,
            };
            if !present {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// CR 115.3, 601.2c: each required slot needs a compatible choice.
    /// Check the combination where individual availability is insufficient.
    fn has_distinct_targets(
        &self,
        specs: &[TargetSpec],
        player: PlayerId,
        source: &Characteristics,
        source_object: Option<ObjectId>,
        selected: &mut Vec<ObjectId>,
    ) -> Result<bool, String> {
        let Some(spec) = specs.get(selected.len()) else {
            return Ok(true);
        };
        for object in self.state.rules.objects.values() {
            if spec
                .announcement
                .distinct_from
                .iter()
                .any(|&prior| selected[prior as usize] == object.id)
                || !self.object_target_legal_by(
                    object.id,
                    player,
                    source,
                    source_object,
                    spec,
                    XBound::Unannounced,
                )?
            {
                continue;
            }
            selected.push(object.id);
            let possible =
                self.has_distinct_targets(specs, player, source, source_object, selected)?;
            selected.pop();
            if possible {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub(crate) fn announced_target_legality(
        &self,
        entry: &StackInstance,
    ) -> Result<Vec<bool>, String> {
        if !entry.entity_targets.is_empty() {
            entry
                .entity_targets
                .iter()
                .map(|t| self.entity_target_legal(*t, entry))
                .collect()
        } else if !entry.stack_targets.is_empty() {
            let program = self.program_for(entry)?;
            Ok(entry
                .stack_targets
                .iter()
                .enumerate()
                .map(|(slot, target)| {
                    *target != entry.id
                        && program.targets.get(slot).is_some_and(|spec| {
                            self.entry(*target).is_ok_and(|target| {
                                self.stack_target_legal(target, entry.controller, &spec.domain)
                            })
                        })
                })
                .collect())
        } else if !entry.player_targets.is_empty() {
            Ok(entry
                .player_targets
                .iter()
                .enumerate()
                .map(|(slot, p)| self.player_target_legal(entry, slot, *p))
                .collect())
        } else {
            entry
                .targets
                .iter()
                .enumerate()
                .map(|(slot, target)| self.object_target_legal(entry, slot, *target))
                .collect()
        }
    }
    pub(crate) fn controlled_creatures(&self, player: PlayerId) -> Result<Vec<ObjectId>, String> {
        self.state
            .rules
            .objects
            .values()
            .filter(|o| o.controller == player)
            .filter_map(|o| match self.is_battlefield_creature(o.id) {
                Ok(true) => Some(Ok(o.id)),
                Ok(false) => None,
                Err(error) => Some(Err(error)),
            })
            .collect()
    }
    // CR 603.3a/608.2c/701.9a-b/701.21a: the damaged player is frozen by the
    // actual trigger occurrence. The invocation's controller remains "you";
    // neither source control changes nor departures rebind either player.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    pub(crate) fn action_hand(&self, player: PlayerId) -> Vec<ObjectId> {
        self.state
            .rules
            .objects
            .values()
            .filter(|o| o.zone == (Zone::Hand { owner: player }))
            .map(|o| o.id)
            .collect()
    }
    pub(crate) fn validate_activation(
        &self,
        player: PlayerId,
        object: ObjectId,
        ability: u32,
    ) -> Result<(), String> {
        if self.stack_restricts_actions() {
            return Err("a spell on the stack prohibits nonmana activation".into());
        }
        let source = self.current(object)?;
        let definition = self.copiable_definition(object)?;
        let index = ability;
        let ability = definition
            .activated
            .get(ability as usize)
            .ok_or("unknown activated ability")?;
        if !self.is_live(player)
            || match ability.functioning_zone {
                // CR 113.10, 305.7: a permanent without its abilities has
                // none to activate.
                FunctioningZone::Battlefield => {
                    !source.present_on_battlefield()
                        || source.controller != player
                        || self.printed_abilities_lost(object)?
                }
                FunctioningZone::Hand => !self.hand_activation_source_payable(player, object),
                FunctioningZone::Graveyard => {
                    !self.graveyard_activation_source_payable(player, object)
                }
                FunctioningZone::Stack | FunctioningZone::Any => true,
            }
        {
            return Err("invalid activated ability source/permission".into());
        }
        if ability.program.timing == SpellTiming::MainPhase && !self.main_phase_action(player) {
            return Err("activation requires sorcery timing".into());
        }
        if ability
            .restriction
            .as_ref()
            .is_some_and(|r| !self.activation_restriction_allows(player, object, index, r))
        {
            return Err("activation restriction is not met".into());
        }
        if let ActivationCost::Loyalty { change } = &ability.cost {
            self.loyalty_after_cost(player, object, change)?;
        }
        if let ActivationCost::TapPayLifeSacrificeSource { life } = &ability.cost {
            self.validate_tap_life_sacrifice_source(player, object, life)?;
        }
        // CR 119.4, 122.1, 602.2b: life can be paid only from a life total at
        // least that large, and only counters the source has can be removed.
        if let ActivationCost::Composite { costs } = &ability.cost
            && (costs.pay_life.is_some() || costs.remove_source_counters.is_some())
            && !self.permanent_source_costs_payable(object, player, costs)
        {
            return Err("unpayable life or counter activation cost".into());
        }
        let tap = ability.cost == ActivationCost::TapSource
            || matches!(
                ability.cost,
                ActivationCost::TapPayLifeSacrificeSource { .. }
            )
            || matches!(&ability.cost, ActivationCost::Composite { costs } if costs.tap)
            || matches!(
                &ability.cost,
                ActivationCost::SacrificePermanent { tap: true, .. }
            );
        if tap
            && (source.tapped
                || (self.characteristics(object)?.has_type(CardKind::Creature)
                    && !source.attack_ready
                    && !self.has_keyword(source.id, KeywordAbility::Haste)?))
        {
            return Err("tap ability requires an untapped continuously controlled creature".into());
        }
        if let ActivationCost::SacrificePermanent {
            filter,
            count,
            another,
            ..
        } = &ability.cost
            && usize::try_from(*count).map_or(true, |n| {
                self.sacrifice_cost_candidates(player, filter, another.then_some(object))
                    .len()
                    < n
            })
        {
            return Err("no payable sacrifice permanent".into());
        }
        if let ActivationCost::ChooseObjects(cost) = &ability.cost
            && !self.can_choose_cost(player, object, cost)?
        {
            return Err("no payable chosen-object cost".into());
        }
        let source = self.color_layer(object)?;
        if !match &ability.modal {
            // CR 700.2a: a modal ability needs one selection with legal targets.
            Some(modal) => self.modal_has_selection(modal, player, &source, Some(object))?,
            None => {
                self.has_target_domain(&ability.program, player, source.as_ref(), Some(object))?
            }
        } {
            return Err("no eligible ability targets".into());
        }
        Ok(())
    }
    // CR 602.2, 113.7a/113.8: a nonmana ability is its own stack object;
    // sacrificing its source pays the cost without moving a card to the stack.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    pub(super) fn activate_ability(
        &mut self,
        player: PlayerId,
        decision_id: u64,
        object: ObjectId,
        ability: u32,
    ) -> Result<(), String> {
        self.check_stack_capacity(1)?;
        self.validate_activation(player, object, ability)?;
        self.announce_ability(player, decision_id, object, ability)
    }

    pub(crate) fn actions_request(&self) -> Result<Option<Decision<Rules>>, String> {
        match &self.state.rules.frame {
            Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::Subjects {},
            } => self.subject_choice_request(frame),
            Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::CopyTargets { progress },
            } => self.copy_target_request(frame, progress),
            _ => Ok(None),
        }
    }

    pub(super) fn actions_step(&mut self, frame: Frame) -> Result<(), String> {
        match frame {
            Frame::EntityTargets { cast } => self.bind_entity_targets(cast)?,
            Frame::StackTargets { cast } => self.bind_stack_targets(cast)?,
            Frame::PlayerTargets { cast } => {
                let input = self
                    .rules_mut()
                    .pending
                    .take()
                    .ok_or("missing player targets")?;
                let players = input.players()?;
                self.rules_mut()
                    .stack
                    .last_mut()
                    .ok_or("missing player-target stack entry")?
                    .player_targets
                    .extend(players);
                if cast.origin == AnnouncementOrigin::Activated {
                    self.continue_activation_after_targets(cast, input.decision_id)?;
                } else {
                    self.rules_mut().frame = self.announcement_mana_frame(cast)?;
                }
            }
            Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::Subjects {},
            } => {
                return self.subject_choice_step(frame);
            }
            Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::CopyTargets { progress },
            } => {
                return self.copy_target_step(frame, progress);
            }
            _ => return Err("action frame invariant".into()),
        }
        Ok(())
    }
    pub(super) fn finish_instruction(
        &mut self,
        mut frame: Resolving,
        outcome: InstructionOutcome,
    ) -> Result<(), String> {
        if frame.procedure.is_some() {
            return self.finish_evaluated_procedure(frame, outcome);
        }
        frame.entrant_draw = None;
        frame.fight = None;
        frame.outcomes.push(outcome);
        frame.cursor = frame
            .cursor
            .checked_add(1)
            .ok_or("instruction cursor resource limit")?;
        self.rules_mut().frame = Frame::Resolve { frame };
        Ok(())
    }

    pub(super) fn finish_ability(&mut self, id: StackId, resolved: bool) -> Result<(), String> {
        self.finish_ability_with_children(id, resolved, &[])
    }

    pub(super) fn finish_ability_with_children(
        &mut self,
        id: StackId,
        resolved: bool,
        children: &[StackId],
    ) -> Result<(), String> {
        let triggered = matches!(self.entry(id)?.kind, StackKind::Triggered { .. });
        if let Some(index) = self.resolving_entry_index_with_children(id, children)? {
            self.unstack(index)?;
        }
        if triggered {
            self.record_event(Event::TriggeredAbilityCompleted {
                stack_id: id,
                resolved,
            })?;
        } else {
            self.record_event(Event::AbilityCompleted { stack_id: id })?;
        }
        self.rules_mut().frame = Frame::Priority;
        self.rules_mut().priority = self
            .state
            .rules
            .active
            .or_else(|| self.next_live(self.state.rules.turn_owner))
            .ok_or("no live player after ability")?;
        Ok(self.stabilize()?)
    }
    /// The stack position of the resolving invocation `id`, with exactly its
    /// completed children above it; `None` once a departure detached it.
    pub(super) fn resolving_entry_index(&self, id: StackId) -> Result<Option<usize>, String> {
        self.resolving_entry_index_with_children(id, &[])
    }

    fn resolving_entry_index_with_children(
        &self,
        id: StackId,
        children: &[StackId],
    ) -> Result<Option<usize>, String> {
        if let Some(index) = self.state.rules.stack.iter().position(|s| s.id == id) {
            // CR 608.2g: spells cast during this resolution sit above it first.
            if !self.state.rules.stack[index + 1..]
                .iter()
                .map(|entry| entry.id)
                .eq(self.state.rules.stack[index]
                    .cast_children
                    .iter()
                    .chain(children)
                    .copied())
            {
                return Err("exact resolving owner completion invariant".into());
            }
            return Ok(Some(index));
        } else if self.invocation_lives(self.entry(id)?) {
            return Err("missing live resolving owner".into());
        }
        Ok(None)
    }
    pub(super) fn invocation_lives(&self, entry: &StackInstance) -> bool {
        if entry.kind.is_spell() {
            let Some(source) = entry.source else {
                return false;
            };
            self.state
                .rules
                .cards
                .get(&source.card)
                .is_some_and(|card| self.is_live(card.owner) && self.is_live(entry.controller))
        } else {
            self.is_live(entry.controller)
        }
    }
    pub(crate) fn validate_resolving(&self, frame: &Resolving) -> Result<(), String> {
        self.validate_resolving_children(frame, &[])
    }

    pub(super) fn validate_resolving_children(
        &self,
        frame: &Resolving,
        children: &[StackId],
    ) -> Result<(), String> {
        if frame.procedure.is_some() {
            self.validate_procedure_owner(frame)?;
        }
        self.validate_trigger_entry(self.entry(frame.stack_id)?)?;
        self.validate_cost_lock(self.entry(frame.stack_id)?)?;
        self.validate_additional_cost_entry(self.entry(frame.stack_id)?)?;
        self.validate_condition_cache(frame)?;
        self.validate_target_facts(frame)?;
        let entry = self.entry(frame.stack_id)?;
        let program = self.program_for(entry)?;
        if frame.entrant_draw.is_some() {
            return Err("unsupported resolving entrant choice".into());
        }
        if frame.fight.is_some()
            && !self.state.rules.frames.iter()
                .chain(std::iter::once(&self.state.rules.frame))
                .any(|retained| matches!(
                    retained, Frame::SettleBatch { batch } if matches!(
                        &batch.completion, BatchCompletion::Fight { frame: saved } if saved.as_ref() == frame
                    )
                ))
        {
            return Err("snapshot fight facts outside their damage frame".into());
        }
        self.validate_damage_bindings(entry)?;
        if entry.id != frame.stack_id
            || entry.id.0 >= self.state.rules.next_stack_id
            || !self.announced_target_count_valid(program, entry)
            || !self.stack_entry_complete(entry)
            || frame.cursor as usize > program.instructions.len()
            || frame.outcomes.len() != frame.cursor as usize
            || frame.legal_targets.len() != self.bound_target_count(entry)
        {
            return Err("snapshot resolving invocation invariant".into());
        }
        for (instruction, outcome) in program.instructions.iter().zip(&frame.outcomes) {
            self.validate_library_reorder_outcome(frame, Some(instruction), outcome)?;
            self.validate_look_selection_outcome(frame, instruction, outcome)?;
            self.validate_counter_outcome(frame, instruction, outcome)?;
            if matches!(
                instruction.verb(),
                Some(mtg_contracts::kir::Verb::Move {
                    to: mtg_contracts::kir::Destination::BattlefieldWithEffects { .. },
                    ..
                })
            ) {
                Self::entry_move_outcome(entry, outcome)?;
            }
        }
        if self
            .state
            .rules
            .stack
            .iter()
            .any(|item| item.id == entry.id)
        {
            let position = self
                .state
                .rules
                .stack
                .iter()
                .position(|s| s.id == entry.id)
                .ok_or("missing resolving entry")?;
            if self.state.rules.detached.contains_key(&entry.id)
                || !self.state.rules.stack[position + 1..]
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
        } else if self.invocation_lives(entry) {
            return Err("snapshot detached invocation invariant".into());
        }
        Ok(())
    }
    pub(super) fn revalidate_actions_departure(&mut self) -> Result<(), String> {
        if (matches!(
            self.state.rules.frame,
            Frame::ResolutionChoice { .. } | Frame::SacrificeCost { .. }
        ) || matches!(&self.state.rules.frame, Frame::Kernel { task } if task.has_library_choice() || task.has_play_choice()))
            && self
                .state
                .rules
                .pending
                .as_ref()
                .is_some_and(|input| self.validate_pending(input).is_err())
        {
            self.rules_mut().pending = None;
        }
        self.revalidate_search_departure()
    }
    pub(crate) fn validate_actions_state(&self) -> Result<(), String> {
        for entry in &self.state.rules.stack {
            let StackKind::Activated {
                ability,
                source_handles,
                condition,
            } = &entry.kind
            else {
                continue;
            };
            self.validate_activated_entry(entry, *ability, source_handles)?;
            self.validate_activation_condition_check(
                entry.controller,
                entry.source_id()?,
                self.activated_condition(entry.source_id()?, entry.source_face, *ability)?
                    .as_ref(),
                condition.as_ref(),
            )?;
        }
        if let Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::Subjects {},
        } = &self.state.rules.frame
            && self.subject_choice_spec(frame).is_err()
        {
            return Err("snapshot resolution choice continuation invariant".into());
        }
        if let Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::CopyTargets { progress },
        } = &self.state.rules.frame
        {
            self.validate_copy_choice(frame, progress)?;
        }
        Ok(())
    }
}
