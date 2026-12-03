//! Read access shared by every rules routine: definitions, current objects,
//! the stack top and its program, and the retained-history charge.
use crate::engine::*;

pub(in crate::engine) fn spell_program<'a>(
    definition: &'a Definition,
    mode_mask: Option<u8>,
    costs: Option<&[String]>,
) -> Result<&'a SpellProgram, String> {
    if let Some(mask) = mode_mask {
        return definition
            .modal_spell
            .as_ref()
            .and_then(|modal| modal.selections.get(&mask))
            .ok_or_else(|| "missing selected spell program".into());
    }
    if let Some(alternate) = &definition.alternative_spell
        && let Some(cost) = &definition.alternative_cost
        && costs.is_some_and(|selected| selected.contains(&cost.identity))
    {
        return Ok(alternate);
    }
    definition
        .spell
        .as_ref()
        .ok_or_else(|| "missing spell program".into())
}

impl RulesTxn {
    pub(crate) fn history_charge(&self) -> Result<usize, String> {
        // Charge actual retained allocations, independently of trace mode.
        Ok(self.state.knowledge.visibility.iter().fold(
            self.state
                .rules
                .retained_auxiliary_charge
                .saturating_add(self.kernel_charge())
                .saturating_add(self.cost_lock_charge())
                .saturating_add(self.mana_continuation_charge()?)
                .saturating_add(self.pending_batch_charge())
                .saturating_add(self.counter_placement_charge())
                .saturating_add(self.trigger_payload_charge())
                .saturating_add(self.state.rules.history.charge()),
            |n, k| n.saturating_add(k.history.retention_charge()),
        ))
    }
    pub(crate) fn check_history_capacity(&mut self) -> Result<(), RuleError> {
        let requested = self.history_charge()?;
        if requested > capacities::HISTORY_LIMIT {
            let fault = RuleFault::HistoryCapacityExceeded {
                capacity: capacities::HISTORY_LIMIT,
                requested,
            };
            return Err(RuleError::Resource {
                reason: self.capacity_error(fault.clone()),
                fault: Some(fault),
            });
        }
        Ok(())
    }
    // Dense by CardId. The row is whatever the catalog lookup itself returns, so
    // a hit below is that same lookup's answer while the Oracle IDs still agree.
    // Generated token IDs and untrusted oversized IDs stay on the lookup path.
    pub(in crate::engine) fn definition_index(
        catalog: &Catalog,
        cards: &BTreeMap<CardId, Card>,
    ) -> Arc<[u32]> {
        pub(in crate::engine) const LIMIT: usize = 1 << 16;
        let len = cards
            .keys()
            .rev()
            .map(|card| card.0 as usize)
            .find(|card| *card < LIMIT)
            .map_or(0, |card| card + 1);
        let mut index = vec![u32::MAX; len];
        let mut rows = BTreeMap::<&str, u32>::new();
        for (card, physical) in cards {
            let Some(slot) = index.get_mut(card.0 as usize) else {
                continue;
            };
            *slot = *rows.entry(&physical.oracle_id).or_insert_with(|| {
                catalog
                    .definition_by_oracle_id(&physical.oracle_id)
                    .and_then(|found| {
                        catalog
                            .definitions
                            .iter()
                            .position(|definition| std::ptr::eq(definition, found))
                    })
                    .and_then(|row| u32::try_from(row).ok())
                    .unwrap_or(u32::MAX)
            });
        }
        index.into()
    }
    /// Immutable physical card or generated token definition, independent of zone copies.
    pub(crate) fn definition(&self, card: CardId) -> Result<&Definition, RuleError> {
        if let Some(token) = self.state.rules.tokens.get(&card) {
            return Ok(&token.definition);
        }
        let physical = self
            .state
            .rules
            .cards
            .get(&card)
            .ok_or("unknown physical card")?;
        if let Some(definition) = self
            .definition_index
            .get(card.0 as usize)
            .and_then(|row| self.prepared.catalog.definitions.get(*row as usize))
            && definition.oracle_id == physical.oracle_id
        {
            return Ok(definition);
        }
        self.prepared
            .catalog
            .definition_by_oracle_id(&physical.oracle_id)
            .ok_or_else(|| "missing admitted definition".into())
    }
    pub(crate) fn current(&self, id: ObjectId) -> Result<&Object, RuleError> {
        self.state
            .rules
            .objects
            .get(&id.card)
            .filter(|o| o.id == id)
            .ok_or_else(|| "stale or absent object incarnation".into())
    }
    /// This incarnation is present on the battlefield now (CR 400.7).
    pub(crate) fn is_battlefield_object(&self, id: ObjectId) -> bool {
        self.current(id).is_ok_and(|o| o.present_on_battlefield())
    }
    /// A present battlefield creature now. A missing or departed object is
    /// not one; a failed layer calculation is an error, never a "no".
    pub(crate) fn is_battlefield_creature(&self, id: ObjectId) -> Result<bool, String> {
        if !self.is_battlefield_object(id) {
            return Ok(false);
        }
        Ok(self
            .structural_characteristics(id)?
            .has_type(CardKind::Creature))
    }
    pub(crate) fn top(&self) -> Result<&StackInstance, RuleError> {
        self.state
            .rules
            .stack
            .last()
            .ok_or_else(|| "missing stack frame".into())
    }
    pub(crate) fn program(&self) -> Result<&SpellProgram, RuleError> {
        self.program_for(self.top()?)
    }
    pub(crate) fn program_for<'a>(
        &'a self,
        stack: &'a StackInstance,
    ) -> Result<&'a SpellProgram, RuleError> {
        if let StackKind::Triggered {
            ability: EffectiveTriggerAbility::Rule { ability },
            ..
        } = &stack.kind
        {
            return Ok(ability.program());
        }
        let definition = self.stack_definition(stack)?;
        match &stack.kind {
            StackKind::Spell => Ok(spell_program(
                definition,
                stack.mode_mask,
                stack.selected_additional_costs.as_deref(),
            )?),
            StackKind::Triggered { ability, .. } => match *ability {
                EffectiveTriggerAbility::Followup { creator } => {
                    Ok(self.resolution_trigger_program(creator)?)
                }
                EffectiveTriggerAbility::Intrinsic { index } => {
                    let ability = definition
                        .triggered
                        .get(index as usize)
                        .ok_or_else(|| "missing triggered program".to_string())?;
                    selected(&ability.program, ability.modal.as_ref(), stack.mode_mask)
                }
                EffectiveTriggerAbility::Rule { ability } => Ok(ability.program()),
            },
            StackKind::Activated { ability, .. } => {
                let ability = definition
                    .activated
                    .get(*ability as usize)
                    .ok_or_else(|| "missing activated program".to_string())?;
                selected(&ability.program, ability.modal.as_ref(), stack.mode_mask)
            }
        }
    }
}

/// CR 700.2: a modal ability resolves its selected program; before modes
/// are chosen it has only its timing-bearing base.
fn selected<'a>(
    base: &'a SpellProgram,
    modal: Option<&'a mtg_contracts::ModalSpell>,
    mask: Option<u8>,
) -> Result<&'a SpellProgram, RuleError> {
    match (modal, mask) {
        (_, None) => Ok(base),
        (Some(modal), Some(mask)) => modal
            .selections
            .get(&mask)
            .ok_or_else(|| "missing selected ability program".into()),
        (None, Some(_)) => Err("mode mask on a nonmodal ability".into()),
    }
}
