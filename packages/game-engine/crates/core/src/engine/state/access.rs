//! Read access shared by every rules routine: definitions, current objects,
//! the stack top and its program, and the retained-history charge.
use crate::engine::*;

pub(in crate::engine) fn spell_program<'a>(
    definition: &'a Definition,
    mode_mask: Option<u8>,
    chosen: &'a [ChosenOption],
) -> Result<&'a SpellProgram, String> {
    if let Some(mask) = mode_mask {
        return definition
            .modal_spell
            .as_ref()
            .and_then(|modal| modal.selections.get(&mask))
            .ok_or_else(|| "missing selected spell program".into());
    }
    if let Some(alternate) = chosen
        .iter()
        .find_map(|row| (row.option.resolve(definition)).and_then(CastOption::program))
    {
        return Ok(alternate);
    }
    definition
        .spell
        .as_ref()
        .ok_or_else(|| "missing spell program".into())
}

pub(in crate::engine) const CARD_INDEX_LIMIT: usize = 1 << 16;

/// Dense derived index over physical deck cards (`card.0 < CARD_INDEX_LIMIT`).
/// Valid whenever `Arc::ptr_eq(&state.rules.cards, &card_index.cards)`.
#[derive(Clone)]
pub struct CardIndex {
    pub(in crate::engine) cards: Arc<BTreeMap<CardId, Card>>,
    pub(in crate::engine) data: Arc<CardIndexData>,
}

pub(in crate::engine) struct CardIndexData {
    pub(in crate::engine) definitions: Box<[u32]>,
    pub(in crate::engine) owners: Box<[Option<PlayerId>]>,
    /// CR 603.8: some card of the game, or one a board's token copies, prints
    /// a state trigger on a face (its definition's capabilities, which
    /// admission proves equal to its requirements). Only a printed ability is
    /// one, and every copy takes the values of one of those cards, so without
    /// one no object ever has a state trigger.
    pub(in crate::engine) state_triggers: bool,
    pub(in crate::engine) has_automatic_marks: bool,
    /// CR 702.145: some such card prints daybound or nightbound.
    pub(in crate::engine) has_day_night: bool,
    /// [`RulesTxn::source_marks_asked`].
    source_marks: std::sync::OnceLock<BTreeMap<String, SourceMarks>>,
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
    // a hit is exact whenever `state.rules.cards` shares identity with `cards`.
    // Generated token IDs and untrusted oversized IDs stay on the lookup path.
    #[inline]
    pub(in crate::engine) fn card_index(
        prepared: &Prepared,
        cards: &Arc<BTreeMap<CardId, Card>>,
    ) -> CardIndex {
        card_index(prepared, cards)
    }

    /// CR 106.3: the source marks asked about by any card `player` may look at:
    /// face up in a public zone, in their hand, or theirs and face down.
    pub(in crate::engine) fn source_marks_asked(
        &self,
        player: PlayerId,
    ) -> Result<SourceMarks, String> {
        source_marks_asked(self, player)
    }

    #[inline]
    pub(in crate::engine) fn card_owner(&self, card: CardId) -> Option<PlayerId> {
        card_owner(self, card)
    }

    #[inline]
    pub(crate) fn current(&self, id: ObjectId) -> Result<&Object, RuleError> {
        current(self, id)
    }

    #[inline]
    pub(crate) fn current_opt(&self, id: ObjectId) -> Option<&Object> {
        current_opt(self, id)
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
    pub fn program_for<'a>(
        &'a self,
        stack: &'a StackInstance,
    ) -> Result<&'a SpellProgram, RuleError> {
        program_for(self, stack)
    }

    #[inline]
    pub(crate) fn program_face(
        &self,
        stack: &StackInstance,
    ) -> Option<copiable_identity::ValuesKey> {
        program_face(self, stack)
    }

    /// CR 113.7a: the values that print the program `stack` runs, though its
    /// source may have others by now; a spell's or an emblem's own key.
    pub(crate) fn printed_key(
        &self,
        stack: &StackInstance,
    ) -> Result<copiable_identity::ValuesKey, String> {
        program_face(self, stack).map_or_else(|| stack.program_key(), Ok)
    }

    #[inline]
    pub(crate) fn program_labels<'a>(
        &'a self,
        stack: &'a StackInstance,
    ) -> Option<&'a mtg_contracts::SourceLabels> {
        program_labels(self, stack)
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
            entry: None,
        });
    }
    Ok(())
}
fn card_index(prepared: &Prepared, cards: &Arc<BTreeMap<CardId, Card>>) -> CardIndex {
    let catalog = &prepared.catalog;
    let len = cards
        .keys()
        .rev()
        .map(|card| card.0 as usize)
        .find(|card| *card < CARD_INDEX_LIMIT)
        .map_or(0, |card| card + 1);
    let mut definitions = vec![u32::MAX; len];
    let mut owners = vec![None; len];
    let row = |id| {
        let found = catalog.definition_by_oracle_id(id)?;
        let mut rows = catalog.definitions.iter();
        let row = rows.position(|definition| std::ptr::eq(definition, found))?;
        u32::try_from(row).ok()
    };
    let with_text = prepared.cards_with_text().into_iter();
    let rows: BTreeMap<_, _> = with_text.filter_map(|id| Some((id, row(id)?))).collect();
    for (card, physical) in cards.iter() {
        if let Some(slot) = definitions.get_mut(card.0 as usize) {
            owners[card.0 as usize] = Some(physical.owner);
            let row = rows.get(physical.oracle_id.as_str());
            *slot = row.copied().unwrap_or(u32::MAX);
        }
    }
    let mut state_triggers = false;
    let mut has_automatic_marks = false;
    let mut has_day_night = false;
    for &row in rows.values() {
        if let Some(def) = catalog.definitions.get(row as usize) {
            if def
                .capabilities
                .contains(&mtg_contracts::Capability::StateTriggerV1)
            {
                state_triggers = true;
            }
            if marks::automatic(&def.keywords)
                || def
                    .back_face
                    .as_ref()
                    .is_some_and(|b| marks::automatic(&b.keywords))
                || def
                    .fused
                    .as_ref()
                    .is_some_and(|f| marks::automatic(&f.keywords))
            {
                has_automatic_marks = true;
            }
            // Each is printed with the other on the card's other face.
            has_day_night |= def.keywords.has(KeywordAbility::Daybound)
                || def.keywords.has(KeywordAbility::Nightbound);
            if state_triggers && has_automatic_marks && has_day_night {
                break;
            }
        }
    }
    CardIndex {
        cards: cards.clone(),
        data: Arc::new(CardIndexData {
            definitions: definitions.into_boxed_slice(),
            owners: owners.into_boxed_slice(),
            state_triggers,
            has_automatic_marks,
            has_day_night,
            source_marks: Default::default(),
        }),
    }
}
fn source_marks_asked(txn: &RulesTxn, player: PlayerId) -> Result<SourceMarks, String> {
    let texts = txn.card_index.data.source_marks.get_or_init(|| {
        (txn.prepared.cards_with_text().into_iter())
            .filter_map(|id| {
                let text = txn.prepared.catalog.definition_by_oracle_id(id)?;
                let marks = mtg_contracts::spent_mana_read(text).1;
                (!marks.is_empty()).then(|| (id.to_owned(), marks))
            })
            .collect()
    });
    let mut asked = SourceMarks::NONE;
    if texts.is_empty() {
        return Ok(asked);
    }
    for object in txn.state.rules.objects.values() {
        let seen = match object.zone {
            Zone::Library { .. } => false,
            Zone::Hand { owner } => owner == player,
            Zone::Exile => (object.exiled_face_down.as_ref()).is_none_or(|e| e.may_look(player)),
            _ => object.face_down.is_none() || object.controller == player,
        };
        if !seen {
            continue;
        }
        let text = if object.present_on_battlefield() && object.face_down.is_none() {
            txn.copiable_definition(object.id)?
        } else {
            txn.physical_definition(object.id.card)?
        };
        asked = asked.union(texts.get(&text.oracle_id).copied().unwrap_or_default());
    }
    Ok(asked)
}
fn card_owner(txn: &RulesTxn, card: CardId) -> Option<PlayerId> {
    if Arc::ptr_eq(&txn.state.rules.cards, &txn.card_index.cards)
        && let Some(&owner) = txn.card_index.data.owners.get(card.0 as usize)
    {
        return owner;
    }
    txn.state.rules.cards.get(&card).map(|c| c.owner)
}
#[inline]
fn current(txn: &RulesTxn, id: ObjectId) -> Result<&Object, RuleError> {
    current_opt(txn, id).ok_or_else(|| "stale or absent object incarnation".into())
}
#[inline]
fn current_opt(txn: &RulesTxn, id: ObjectId) -> Option<&Object> {
    txn.state.rules.objects.get(&id.card).filter(|o| o.id == id)
}
#[inline]
fn is_battlefield_object(txn: &RulesTxn, id: ObjectId) -> bool {
    txn.current_opt(id)
        .is_some_and(|o| o.present_on_battlefield())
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
        ability: EffectiveTriggerAbility::FaceDown { origin, index },
        ..
    } = stack.kind
    {
        if stack.source_key.is_some() {
            return Err("face-down program with a printed key".into());
        }
        let ability = origin.trigger(txn, index)?;
        return selected(
            &ability.program,
            ability.modal.as_ref(),
            stack.declaration.modes,
        );
    }
    if let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Rule { ability },
        ..
    } = &stack.kind
    {
        return Ok(ability.program());
    }
    if let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Emblem { emblem, index },
        ..
    } = &stack.kind
    {
        let ability = txn.emblem_trigger(*emblem, *index)?;
        return selected(
            &ability.program,
            ability.modal.as_ref(),
            stack.declaration.modes,
        );
    }
    if let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Followup { creator, cursor },
        ..
    } = stack.kind
    {
        let (program, modal) =
            txn.resolution_trigger_text(ResolutionTriggerKey { creator, cursor })?;
        return selected(program, modal, stack.declaration.modes);
    }
    if let StackKind::Body { program, .. } = &stack.kind {
        return Ok(program);
    }
    if stack.kind.is_spell() {
        return Ok(spell_program(
            txn.stack_definition(stack)?,
            stack.declaration.modes,
            stack.declaration.chosen(),
        )?);
    }
    ability_program(
        txn,
        &stack.kind,
        stack.program_key()?,
        stack.declaration.modes,
    )
}
/// CR 113.7a: the face whose program `program_for` reads for an ability;
/// none for a spell (`stack_definition`), a rule or an emblem ability.
fn program_face(txn: &RulesTxn, stack: &StackInstance) -> Option<copiable_identity::ValuesKey> {
    match stack.kind {
        StackKind::Spell => None,
        StackKind::Triggered { ability, .. } if ability.emblem_origin(txn).is_some() => None,
        StackKind::Triggered { ability, .. } => match ability {
            EffectiveTriggerAbility::FaceDown { .. }
            | EffectiveTriggerAbility::Rule { .. }
            | EffectiveTriggerAbility::Emblem { .. } => None,
            EffectiveTriggerAbility::Granted { key, .. } => Some(key),
            EffectiveTriggerAbility::Followup { creator, cursor } => txn
                .resolution_trigger_key(ResolutionTriggerKey { creator, cursor })
                .ok(),
            EffectiveTriggerAbility::Gained { .. } | EffectiveTriggerAbility::Intrinsic { .. } => {
                stack.program_key().ok()
            }
        },
        StackKind::Activated { .. } => stack.program_key().ok(),
        StackKind::Body { .. } => stack.source_key,
    }
}
/// CR 113.7a: the labels of the face `program_for` reads, which an
/// instruction's `source_block` indexes; none for a rule or emblem ability.
fn program_labels<'a>(
    txn: &'a RulesTxn,
    stack: &'a StackInstance,
) -> Option<&'a mtg_contracts::SourceLabels> {
    let definition = match stack.kind {
        StackKind::Spell => txn.stack_definition(stack).ok()?,
        _ => txn.face_definition(program_face(txn, stack)?).ok()?,
    };
    definition.source_labels.as_ref()
}

/// CR 113.7a: an ability on the stack is read from the face it was
/// activated or triggered from, which `source` keys. A target-update receipt names the same
/// kind and face, so restore reads the program the live entry read.
pub(in crate::engine) fn ability_program<'a>(
    txn: &'a RulesTxn,
    kind: &'a StackKind,
    source: copiable_identity::ValuesKey,
    mask: Option<u8>,
) -> Result<&'a SpellProgram, RuleError> {
    match kind {
        StackKind::Spell => Err("a spell is not an ability".to_string().into()),
        StackKind::Triggered { ability, .. } => match ability {
            EffectiveTriggerAbility::Followup { creator, cursor } => {
                let (program, modal) = txn.resolution_trigger_text(ResolutionTriggerKey {
                    creator: *creator,
                    cursor: *cursor,
                })?;
                selected(program, modal, mask)
            }
            EffectiveTriggerAbility::Gained { gained: origin } => {
                if origin.key != source {
                    return Err("gained trigger program key mismatch".to_string().into());
                }
                let a = origin.triggered(txn)?;
                selected(&a.program, a.modal.as_ref(), mask)
            }
            EffectiveTriggerAbility::FaceDown { .. } => {
                Err("face-down ability cannot have a printed program key".into())
            }
            EffectiveTriggerAbility::Intrinsic { index } => {
                let ability = txn
                    .face_definition(source)?
                    .triggered
                    .get(*index as usize)
                    .ok_or_else(|| "missing triggered program".to_string())?;
                selected(&ability.program, ability.modal.as_ref(), mask)
            }
            // CR 113.7a: read from the grantor face the identity names.
            EffectiveTriggerAbility::Granted { grant, .. } => {
                let grantor = ability
                    .grantor_key()
                    .ok_or("granted trigger without its grantor")?;
                let ability =
                    ability_layers::granted_triggered(txn.face_definition(grantor)?, *grant)?;
                selected(&ability.program, ability.modal.as_ref(), mask)
            }
            EffectiveTriggerAbility::Rule { ability } => Ok(ability.program()),
            EffectiveTriggerAbility::Emblem { emblem, index } => {
                let ability = txn.emblem_trigger(*emblem, *index)?;
                selected(&ability.program, ability.modal.as_ref(), mask)
            }
        },
        StackKind::Body { program, .. } => Ok(program),
        StackKind::Activated { .. } => {
            let ability = txn.kind_activated(kind, source)?;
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
