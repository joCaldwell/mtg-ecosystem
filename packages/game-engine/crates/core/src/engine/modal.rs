//! CR 601.2b–c, 602.2b, 603.3c, 700.2a–d: a stack occurrence owns its
//! selected modes before targets or costs. Decisions contain only
//! selections with legal targets. A spell or activated ability chooses in
//! `Frame::ChooseModes`; a triggered ability chooses while it is placed, in
//! its `Frame::TriggerTargets`, and with no offerable selection it is
//! removed from the stack (CR 603.3c, 700.2b).
//! Distinct selections use bitmasks as internal program keys. A declaration
//! that chooses three modes and permits repeats uses keys from the sorted
//! lists of printed mode indices. Each occurrence has its own targets and
//! antecedent scope, and resolves in printed order (CR 700.2d, 608.2c).
//! The public stack exposes the full index list and its union mask.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::ModalSpell;

impl RulesTxn {
    #[inline]
    pub(super) fn modal_has_selection(
        &self,
        modal: &ModalSpell,
        player: PlayerId,
        source: &Characteristics,
        source_object: Option<ObjectId>,
    ) -> Result<bool, String> {
        modal_has_selection(self, modal, player, source, source_object)
    }

    /// The printed mode declaration of this stack occurrence's spell or
    /// ability, if it is modal.
    #[inline]
    pub(super) fn modal_declaration(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<&ModalSpell>, String> {
        modal_declaration(self, entry)
    }

    /// A modal occurrence whose modes are not yet chosen.
    #[inline]
    pub(super) fn unbound_modes(&self, entry: &StackInstance) -> Result<bool, String> {
        unbound_modes(self, entry)
    }

    #[inline]
    pub(super) fn mode_decision(&self) -> Result<Option<Decision<Rules>>, String> {
        mode_decision(self)
    }

    #[inline]
    pub(super) fn announced_mode_indices(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<Vec<u8>>, String> {
        announced_mode_indices(self, entry)
    }

    /// Binds the answered selection to the top occurrence and returns the
    /// answer's decision ID.
    #[inline]
    fn bind_mode_answer(&mut self, stack_id: StackId) -> Result<u64, String> {
        bind_mode_answer(self, stack_id)
    }

    #[inline]
    pub(super) fn bind_modes(&mut self, cast: Casting) -> Result<(), String> {
        bind_modes(self, cast)
    }

    /// CR 603.3c: the trigger keeps its placement frame; a selection with a
    /// target asks for it next. With no chosen mode, remove the trigger (CR 700.2b).
    #[inline]
    pub(super) fn bind_trigger_modes(
        &mut self,
        placement: TriggerPlacement,
        stack_id: StackId,
    ) -> Result<(), String> {
        bind_trigger_modes(self, placement, stack_id)
    }

    /// Saved state: a mask exists only for a modal occurrence, names one of
    /// its admitted selections, and is absent exactly while its modes are
    /// being chosen (or the game stopped during that announcement).
    #[inline]
    pub(super) fn validate_modes(&self, entry: &StackInstance) -> Result<(), String> {
        validate_modes(self, entry)
    }
}

fn modal_has_selection(
    txn: &RulesTxn,
    modal: &ModalSpell,
    player: PlayerId,
    source: &Characteristics,
    source_object: Option<ObjectId>,
) -> Result<bool, String> {
    for program in modal.selections.values() {
        if txn.has_target_domain(program, player, source, source_object)? {
            return Ok(true);
        }
    }
    Ok(false)
}
fn modal_declaration<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Result<Option<&'txn ModalSpell>, String> {
    if matches!(
        entry.kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Rule { .. },
            ..
        }
    ) {
        return Ok(None);
    }
    // CR 113.7a: an ability keeps the face it came from.
    let definition = txn.stack_definition(entry)?;
    Ok(match &entry.kind {
        StackKind::Spell => definition.modal_spell.as_ref(),
        StackKind::Activated { .. } => txn.entry_activated(entry)?.modal.as_ref(),
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { index },
            ..
        } => definition
            .triggered
            .get(*index as usize)
            .ok_or("missing triggered ability")?
            .modal
            .as_ref(),
        // CR 113.7a: read from the grantor face the identity names.
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Granted { grant, face },
            ..
        } => ability_layers::granted_triggered(
            txn.face_definition(grant.grantor.card, *face)?,
            *grant,
        )?
        .modal
        .as_ref(),
        // A follow-up trigger's program comes from its creator and is
        // never modal.
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Followup { .. } | EffectiveTriggerAbility::Rule { .. },
            ..
        } => None,
    })
}
fn unbound_modes(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    Ok(entry.mode_mask.is_none() && txn.modal_declaration(entry)?.is_some())
}
fn mode_decision(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let entry = txn.top()?;
    let definition = txn.stack_definition(entry)?;
    let modal = txn
        .modal_declaration(entry)?
        .ok_or("missing modal declaration")?;
    let source = txn.targeting_characteristics(entry)?;
    let choices = modal.announced_choices();
    let mut legal = BTreeMap::new();
    for (mask, program) in &modal.selections {
        legal.insert(
            *mask,
            txn.has_target_domain(program, entry.controller, &source, Some(entry.source_id()?))?,
        );
    }
    let candidates: Vec<_> = modal
        .selections
        .iter()
        .filter(|(mask, _)| legal[*mask])
        .map(|(&mask, _)| Candidate::Modes {
            mask,
            chosen_modes: choices[&mask].iter().map(|&index| index as u8).collect(),
            labels: if mask == 0 {
                vec!["No modes".into()]
            } else {
                choices[&mask]
                    .iter()
                    .map(|&index| modal.labels[index].replace('~', &definition.name))
                    .collect()
            },
        })
        .collect();
    // Proposal and placement admit a modal occurrence only with an
    // offerable selection, so an empty decision is an invariant fault.
    if candidates.is_empty() {
        return Err("no offerable mode selection at the mode decision".into());
    }
    Ok(Some(txn.pick(
        entry.controller,
        Reason::ChooseModes,
        candidates,
        1,
        1,
    )))
}
fn announced_mode_indices(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Vec<u8>>, String> {
    let Some(key) = entry.mode_mask else {
        return Ok(None);
    };
    let modal = txn
        .modal_declaration(entry)?
        .ok_or("missing modal declaration")?;
    let mut choices = modal.announced_choices();
    let indices = choices
        .remove(&key)
        .ok_or("missing announced mode selection")?;
    Ok(Some(indices.into_iter().map(|index| index as u8).collect()))
}
fn bind_mode_answer(txn: &mut RulesTxn, stack_id: StackId) -> Result<u64, String> {
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing mode answer")?;
    let Candidate::Modes { mask, .. } = input.one()? else {
        return Err("expected a mode selection".into());
    };
    let mask = *mask;
    let entry = txn.top()?;
    if entry.id != stack_id
        || !txn
            .modal_declaration(entry)?
            .is_some_and(|modal| modal.selections.contains_key(&mask))
    {
        return Err("modal announcement binding invariant".into());
    }
    let entry = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing modal occurrence")?;
    if entry.mode_mask.replace(mask).is_some() {
        return Err("modal announcement binding invariant".into());
    }
    Ok(input.decision_id)
}
fn bind_modes(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    txn.bind_mode_answer(cast.stack_id)?;
    if cast.origin.is_spell() {
        txn.rules_mut().frame = txn.spell_announcement_frame(cast)?;
        return Ok(());
    }
    // CR 602.2b, 601.2c: the selection's target, then its costs.
    let domain = txn.program()?.targets.first().map(|t| &t.domain);
    match domain {
        None => txn.continue_activation_after_targets(cast),
        Some(domain) => {
            txn.rules_mut().frame = RulesTxn::activation_target_frame(domain, cast)?;
            Ok(())
        }
    }
}
fn bind_trigger_modes(
    txn: &mut RulesTxn,
    placement: TriggerPlacement,
    stack_id: StackId,
) -> Result<(), String> {
    txn.bind_mode_answer(stack_id)?;
    if txn.top()?.mode_mask == Some(0) {
        return txn.reject_trigger_placement(
            placement,
            stack_id,
            TriggerPlacementFailure::NoModesChosen,
        );
    }
    if !txn.program()?.targets.is_empty() {
        txn.rules_mut().frame = Frame::TriggerTargets {
            placement,
            stack_id,
        };
        return Ok(());
    }
    let top = txn
        .rules_mut()
        .stack
        .last_mut()
        .ok_or("missing modal trigger")?;
    let StackKind::Triggered { trigger_id, .. } = top.kind else {
        return Err("modal trigger kind invariant".into());
    };
    top.paid = Some(top.total_cost.clone());
    let player = top.controller;
    txn.record_event(Event::TriggerPlaced {
        trigger_id,
        stack_id,
        player,
    })?;
    txn.rules_mut().frame = Frame::TriggerOrder { placement };
    Ok(())
}
fn validate_modes(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if matches!(entry.kind, StackKind::Triggered { .. }) && entry.mode_mask == Some(0) {
        return Err("zero-mode trigger remained on the stack".into());
    }
    let modal = txn.modal_declaration(entry)?;
    let frame = txn.underlying_mana_frame(&txn.state.rules.frame)?;
    let top = txn
        .state
        .rules
        .stack
        .last()
        .is_some_and(|t| t.id == entry.id);
    let choosing = top
        && match frame {
            Frame::ChooseModes { cast } => cast.stack_id == entry.id,
            Frame::TriggerTargets { stack_id, .. } => *stack_id == entry.id,
            _ => false,
        };
    let stopped = matches!(frame, Frame::Finished { .. } | Frame::Fault { .. })
        && entry.paid.is_none()
        && entry.cost_lock.is_none();
    let announcing = matches!(frame, Frame::ChooseModes { cast } if cast.stack_id == entry.id);
    // A placed trigger's bound selection is still in its placement frame
    // only while that selection's target is chosen.
    let placing = matches!(frame, Frame::TriggerTargets { stack_id, .. } if *stack_id == entry.id);
    if placing
        && let (Some(modal), Some(mask)) = (modal, entry.mode_mask)
        && modal
            .selections
            .get(&mask)
            .is_none_or(|program| program.targets.is_empty())
    {
        return Err("modal trigger placement binding invariant".into());
    }
    match (modal, entry.mode_mask) {
        (None, None) if !announcing => Ok(()),
        (Some(_), None) if choosing || stopped => Ok(()),
        (Some(modal), Some(mask)) if modal.selections.contains_key(&mask) && !announcing => Ok(()),
        _ => Err("modal announcement binding invariant".into()),
    }
}
