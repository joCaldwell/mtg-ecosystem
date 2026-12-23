//! Pending-trigger, stack-entry, and placement-frame restore invariants.
use super::occurrences::{
    CheckedOccurrence, check_trigger_occurrence, validate_trigger_occurrence,
};
use super::validate_trigger_grantor;
use crate::engine::triggers::{
    EffectiveTriggerAbility, PendingTrigger, TriggerEventWitness, TriggerId, TriggerOccurrences,
    order_reads,
};
use crate::engine::{
    BatchCompletion, Frame, ManaCost, Quantity, ResolutionTriggerKey, RulesTxn, StackInstance,
    StackKind, TargetDomain, chosen_cost, copiable_identity, publish,
};
use crate::query::PlayerView;
use std::collections::BTreeSet;

pub(super) fn validate_trigger_entry(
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
        if !txn.has_definition(*ability)?
            && (entry.death_controller.is_some() || !binding.handle_roles().is_empty())
        {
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
            || entry.source_transforms != 0
            || entry.source_key.is_some()
            || (matches!(ability, EffectiveTriggerAbility::Rule { .. })
                && txn.bound_target_count(entry) != 0)
            || entry.payment.total.generic != Quantity::zero()
            || !entry.payment.total.colored.is_empty()
            || (entry.payment.paid.as_ref() != Some(&entry.payment.total)
                && (entry.payment.paid.is_some() || txn.program_for(entry)?.targets.is_empty()))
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
    if txn.has_definition(*ability)? {
        txn.validate_trigger_witness(
            entry.source,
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
        || entry.source_facts.is_none()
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
        || entry.payment.total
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

pub(super) fn validate_trigger_state(txn: &RulesTxn) -> Result<(), String> {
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
        validate_pending_trigger(txn, trigger, immediate, &mut ids, &mut occurrences)?;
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
        publish::StackBound::validate(txn, entry.declaration.bound.as_deref(), expected)?;
    }
    validate_trigger_placement_frame(txn)?;
    Ok(())
}

fn validate_pending_trigger<'a>(
    txn: &RulesTxn,
    trigger: &'a PendingTrigger,
    immediate: bool,
    ids: &mut BTreeSet<TriggerId>,
    occurrences: &mut TriggerOccurrences<'a>,
) -> Result<(), String> {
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
        if !txn.has_definition(trigger.ability)?
            && (trigger.death_controller.is_some() || !trigger.binding.handle_roles().is_empty())
        {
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
        if txn.has_definition(trigger.ability)? {
            txn.validate_trigger_witness(
                trigger.source,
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
        occurrences,
    )
}

fn validate_trigger_placement_frame(txn: &RulesTxn) -> Result<(), String> {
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
                || top.payment.paid.is_some()
                || (txn.bound_target_count(top) != 0) != divide
                || Some(&top.controller) != placement.remaining.first()
            {
                return Err("snapshot triggered target frame invariant".into());
            }
        }
    }
    Ok(())
}
