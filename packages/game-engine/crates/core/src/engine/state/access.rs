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
    #[inline]
    pub(crate) fn history_charge(&self) -> Result<usize, String> {
        history_charge(self)
    }

    #[inline]
    pub(crate) fn check_history_capacity(&mut self) -> Result<(), RuleError> {
        check_history_capacity(self)
    }

    // Dense by CardId. The row is whatever the catalog lookup itself returns, so
    // a hit below is that same lookup's answer while the Oracle IDs still agree.
    // Generated token IDs and untrusted oversized IDs stay on the lookup path.
    #[inline]
    pub(in crate::engine) fn definition_index(
        catalog: &Catalog,
        cards: &BTreeMap<CardId, Card>,
    ) -> Arc<[u32]> {
        definition_index(catalog, cards)
    }

    /// Immutable physical card or generated token definition, independent of zone copies.
    #[inline]
    pub(crate) fn definition(&self, card: CardId) -> Result<&Definition, RuleError> {
        definition(self, card)
    }

    #[inline]
    pub(crate) fn current(&self, id: ObjectId) -> Result<&Object, RuleError> {
        current(self, id)
    }

    #[inline]
    pub(in crate::engine) fn graveyard(&self, owner: PlayerId) -> &[ObjectId] {
        graveyard(self, owner)
    }

    /// CR 400.7, 404.1: a departure removes only the current incarnation.
    #[inline]
    pub(in crate::engine) fn remove_graveyard_member(
        &mut self,
        object: ObjectId,
        from: Zone,
    ) -> Result<(), String> {
        remove_graveyard_member(self, object, from)
    }

    /// This incarnation is present on the battlefield now (CR 400.7).
    #[inline]
    pub(crate) fn is_battlefield_object(&self, id: ObjectId) -> bool {
        is_battlefield_object(self, id)
    }

    /// A present battlefield creature now. A missing or departed object is
    /// not one; a failed layer calculation is an error, never a "no".
    #[inline]
    pub(crate) fn is_battlefield_creature(&self, id: ObjectId) -> Result<bool, String> {
        is_battlefield_creature(self, id)
    }

    #[inline]
    pub(crate) fn top(&self) -> Result<&StackInstance, RuleError> {
        top(self)
    }

    #[inline]
    pub(crate) fn program(&self) -> Result<&SpellProgram, RuleError> {
        program(self)
    }

    #[inline]
    pub(crate) fn program_for<'a>(
        &'a self,
        stack: &'a StackInstance,
    ) -> Result<&'a SpellProgram, RuleError> {
        program_for(self, stack)
    }
}

fn graveyard(txn: &RulesTxn, owner: PlayerId) -> &[ObjectId] {
    &txn.state.rules.graveyards[usize::from(owner.0)]
}

fn remove_graveyard_member(txn: &mut RulesTxn, object: ObjectId, from: Zone) -> Result<(), String> {
    if let Zone::Graveyard { owner } = from {
        let slot = txn
            .graveyard(owner)
            .iter()
            .position(|id| *id == object)
            .ok_or("missing departing graveyard member")?;
        txn.rules_mut().graveyards[usize::from(owner.0)].remove(slot);
    }
    Ok(())
}

fn history_charge(txn: &RulesTxn) -> Result<usize, String> {
    // Charge actual retained allocations, independently of trace mode.
    Ok(txn.state.knowledge.visibility.iter().fold(
        txn.state
            .rules
            .retained_auxiliary_charge
            .saturating_add(txn.kernel_charge())
            .saturating_add(txn.cost_lock_charge())
            .saturating_add(txn.mana_continuation_charge()?)
            .saturating_add(txn.pending_batch_charge())
            .saturating_add(txn.counter_placement_charge())
            .saturating_add(txn.trigger_payload_charge())
            .saturating_add(txn.state.rules.history.charge()),
        |n, k| {
            n.saturating_add(
                k.last_view
                    .as_ref()
                    .map_or(0, |view| view.standalone_retention_charge()),
            )
        },
    ))
}
fn check_history_capacity(txn: &mut RulesTxn) -> Result<(), RuleError> {
    let requested = txn.history_charge()?;
    if requested > capacities::HISTORY_LIMIT {
        let fault = RuleFault::HistoryCapacityExceeded {
            capacity: capacities::HISTORY_LIMIT,
            requested,
        };
        return Err(RuleError::Resource {
            reason: txn.capacity_error(fault.clone()),
            fault: Some(fault),
        });
    }
    Ok(())
}
fn definition_index(catalog: &Catalog, cards: &BTreeMap<CardId, Card>) -> Arc<[u32]> {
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
fn definition(txn: &RulesTxn, card: CardId) -> Result<&Definition, RuleError> {
    if let Some(token) = txn.state.rules.tokens.get(&card) {
        return Ok(&token.definition);
    }
    let physical = txn
        .state
        .rules
        .cards
        .get(&card)
        .ok_or("unknown physical card")?;
    if let Some(definition) = txn
        .definition_index
        .get(card.0 as usize)
        .and_then(|row| txn.prepared.catalog.definitions.get(*row as usize))
        && definition.oracle_id == physical.oracle_id
    {
        return Ok(definition);
    }
    txn.prepared
        .catalog
        .definition_by_oracle_id(&physical.oracle_id)
        .ok_or_else(|| "missing admitted definition".into())
}
fn current(txn: &RulesTxn, id: ObjectId) -> Result<&Object, RuleError> {
    txn.state
        .rules
        .objects
        .get(&id.card)
        .filter(|o| o.id == id)
        .ok_or_else(|| "stale or absent object incarnation".into())
}
fn is_battlefield_object(txn: &RulesTxn, id: ObjectId) -> bool {
    txn.current(id).is_ok_and(|o| o.present_on_battlefield())
}
fn is_battlefield_creature(txn: &RulesTxn, id: ObjectId) -> Result<bool, String> {
    if !txn.is_battlefield_object(id) {
        return Ok(false);
    }
    Ok(txn
        .structural_characteristics(id)?
        .has_type(CardKind::Creature))
}
fn top(txn: &RulesTxn) -> Result<&StackInstance, RuleError> {
    txn.state
        .rules
        .stack
        .last()
        .ok_or_else(|| "missing stack frame".into())
}
fn program(txn: &RulesTxn) -> Result<&SpellProgram, RuleError> {
    txn.program_for(txn.top()?)
}
fn program_for<'a>(
    txn: &'a RulesTxn,
    stack: &'a StackInstance,
) -> Result<&'a SpellProgram, RuleError> {
    if let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Rule { ability },
        ..
    } = &stack.kind
    {
        return Ok(ability.program());
    }
    if stack.kind.is_spell() {
        return Ok(spell_program(
            txn.stack_definition(stack)?,
            stack.mode_mask,
            stack.selected_additional_costs.as_deref(),
        )?);
    }
    ability_program(
        txn,
        &stack.kind,
        stack.source_id()?.card,
        stack.program_face(),
        stack.mode_mask,
    )
}

/// CR 113.7a: an ability on the stack is read from the face of `source` it
/// was activated or triggered from. A target-update receipt names the same
/// kind and face, so restore reads the program the live entry read.
pub(in crate::engine) fn ability_program<'a>(
    txn: &'a RulesTxn,
    kind: &'a StackKind,
    source: CardId,
    face: CardFace,
    mask: Option<u8>,
) -> Result<&'a SpellProgram, RuleError> {
    match kind {
        StackKind::Spell => Err("a spell is not an ability".to_string().into()),
        StackKind::Triggered { ability, .. } => match ability {
            EffectiveTriggerAbility::Followup { creator } => {
                Ok(txn.resolution_trigger_program(*creator)?)
            }
            EffectiveTriggerAbility::Intrinsic { index } => {
                let ability = txn
                    .face_definition(source, face)?
                    .triggered
                    .get(*index as usize)
                    .ok_or_else(|| "missing triggered program".to_string())?;
                selected(&ability.program, ability.modal.as_ref(), mask)
            }
            // CR 113.7a: read from the grantor face the identity names.
            EffectiveTriggerAbility::Granted { grant, face } => {
                let ability = ability_layers::granted_triggered(
                    txn.face_definition(grant.grantor.card, *face)?,
                    *grant,
                )?;
                selected(&ability.program, ability.modal.as_ref(), mask)
            }
            // CR 611.2a: the ability the live spell-grant effect saved.
            EffectiveTriggerAbility::Effect { effect } => {
                let ability = ability_layers::effect_granted_triggered(txn, *effect)?;
                selected(&ability.program, ability.modal.as_ref(), mask)
            }
            EffectiveTriggerAbility::Rule { ability } => Ok(ability.program()),
        },
        StackKind::Activated { .. } => {
            let ability = txn.kind_activated(kind, source, face)?;
            selected(&ability.program, ability.modal.as_ref(), mask)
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
