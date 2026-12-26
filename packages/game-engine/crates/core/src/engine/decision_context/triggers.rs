//! Trigger source labels, trigger ordering labels, and trigger candidate labels.

use super::{
    block_line, identified_candidate_object, object_candidate_text, reminders, source_text, sources,
};
use crate::engine::{
    CandidateLabel, DecisionSource, DecisionSourceKind, EffectHandle, EffectiveTriggerAbility,
    Frame, ObjectBefore, PendingTrigger, PlayerId, ResolutionTriggerKey, RulesTxn, StackInstance,
    StackKind, TriggerHandle, VisibleTriggerAbility, Zone, copiable_identity, face_down,
};
use mtg_contracts::ClauseAt;

pub(super) fn trigger_order_source_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    trigger: &PendingTrigger,
) -> CandidateLabel {
    let source = trigger_candidate_source(txn, viewer, trigger);
    let unnamed = std::borrow::Cow::Borrowed("Triggered ability");
    let fallback = match trigger.ability {
        EffectiveTriggerAbility::Rule { ability } => ability.label().into(),
        EffectiveTriggerAbility::Emblem { emblem, index } => {
            txn.emblem_line(&emblem, index).unwrap_or("Emblem").into()
        }
        // CR 113.7a: another object's grant names its grantor, never the
        // source this seat can't identify. Its own lines would name it.
        ability @ EffectiveTriggerAbility::Granted { .. } if !trigger.own_grant() => {
            trigger_source_label(txn, trigger.source_key, ability, false).unwrap_or(unnamed)
        }
        _ => unnamed,
    };
    CandidateLabel {
        text: source_text(&source, &fallback),
        source,
        ..CandidateLabel::default()
    }
}

pub(super) fn trigger_source_label(
    txn: &RulesTxn,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    own: bool,
) -> Option<std::borrow::Cow<'_, str>> {
    printed_label(txn, key, ability, own).map(reminders::with_reminder)
}

fn printed_label(
    txn: &RulesTxn,
    key: Option<copiable_identity::ValuesKey>,
    ability: EffectiveTriggerAbility,
    own: bool,
) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    if let Some((grant, index)) = ability.emblem_origin(txn) {
        return txn.emblem_line(&grant, index).ok().map(Cow::Borrowed);
    }
    let (key, index, is_static) = match ability {
        EffectiveTriggerAbility::FaceDown { .. } => {
            return Some(Cow::Borrowed(face_down::WARD_LABEL));
        }
        EffectiveTriggerAbility::Rule { ability } => return Some(Cow::Borrowed(ability.label())),
        EffectiveTriggerAbility::Emblem { .. } => return None,
        EffectiveTriggerAbility::Gained { gained: origin } => {
            return origin.text(txn).map(Cow::Borrowed);
        }
        EffectiveTriggerAbility::Intrinsic { index } => (key?, index, false),
        // CR 113.7a: a granted trigger is labelled by its granting line,
        // read from the grantor values its identity names.
        EffectiveTriggerAbility::Granted { grant, key } => {
            return txn.granted_line(grant, Some(key), own).map(Cow::Owned);
        }
        EffectiveTriggerAbility::Followup { creator, cursor } => {
            let (program, modal) = txn
                .resolution_trigger_text(ResolutionTriggerKey { creator, cursor })
                .ok()?;
            let block = match modal {
                Some(modal) => modal.source_block,
                None => program.instructions.first()?.source_block(),
            };
            let labels = txn
                .face_definition(
                    txn.resolution_trigger_key(ResolutionTriggerKey { creator, cursor })
                        .ok()?,
                )
                .ok()?
                .source_labels
                .as_ref()?;
            return block_line(labels, Some(ClauseAt::Followup { block }), block)
                .map(Cow::Borrowed);
        }
    };
    let labels = txn.face_definition(key).ok()?.source_labels.as_ref()?;
    let blocks = if is_static {
        &labels.statics
    } else {
        &labels.triggered
    };
    labels
        .blocks
        .get(*blocks.get(index as usize)? as usize)
        .map(|line| Cow::Borrowed(line.as_str()))
}

fn trigger_candidate_source(
    txn: &RulesTxn,
    viewer: PlayerId,
    trigger: &PendingTrigger,
) -> Option<DecisionSource> {
    // CR 113.7a, 603.10a: a departed permanent's trigger can still name
    // the public occurrence that produced it.
    let public_permanent = |facts: &ObjectBefore| {
        facts.zone == Zone::Battlefield
            && facts.face_down.is_none()
            && facts.exiled_face_down.is_none()
    };
    if let Some((grant, index)) = trigger.ability.emblem_origin(txn) {
        return sources::emblem_description(txn, grant, index);
    }
    let source = trigger.source?;
    let (oracle_id, object, ability) = match trigger.ability {
        EffectiveTriggerAbility::FaceDown { index, .. } => (
            String::new(),
            trigger.source_handles.get(usize::from(viewer.0))?.into(),
            Some(index),
        ),
        EffectiveTriggerAbility::Rule { .. } => return None,
        ability => {
            // CR 603.7d: a spell's followup names that spell, which
            // resolved face up on the stack.
            let public_spell = |facts: &ObjectBefore| {
                matches!(ability, EffectiveTriggerAbility::Followup { .. })
                    && facts.zone == Zone::Stack
                    && facts.face_down.is_none()
                    && facts.exiled_face_down.is_none()
            };
            if !trigger
                .source_facts
                .as_ref()
                .is_some_and(|facts| public_permanent(facts) || public_spell(facts))
            {
                identified_candidate_object(txn, viewer, source)?;
            }
            let object = trigger.source_handles.get(usize::from(viewer.0))?.into();
            let index = match ability {
                EffectiveTriggerAbility::Intrinsic { index } => Some(index),
                _ => None,
            };
            let d = txn.face_definition(trigger.source_key().ok()?).ok()?;
            // CR 113.7: a granted trigger names the object that has it.
            let granted = matches!(
                ability,
                EffectiveTriggerAbility::Granted { .. } | EffectiveTriggerAbility::Gained { .. }
            );
            let oracle_id = if granted || d.oracle_id.starts_with("token:") {
                (txn.kept_ability_oracle_id(source, trigger.source_facts.as_ref())).ok()?
            } else {
                d.oracle_id.clone()
            };
            (oracle_id, object, index)
        }
    };
    Some(DecisionSource {
        kind: DecisionSourceKind::Triggered,
        oracle_id,
        object: Some(object),
        ability,
        text: txn
            .trigger_source_label(trigger.source_key, trigger.ability, trigger.own_grant())?
            .into_owned(),
    })
}

pub(super) fn trigger_candidate_label(
    txn: &RulesTxn,
    viewer: PlayerId,
    trigger: &TriggerHandle,
) -> Option<CandidateLabel> {
    let row = txn
        .resolve_trigger_handle(viewer, trigger)
        .ok()
        .and_then(|id| {
            txn.state
                .rules
                .pending_triggers
                .iter()
                .find(|row| row.id == id)
        })?;
    let mut label = txn.trigger_option_label(viewer, row);
    // Name the source only for display, after ordering fixed the indexes.
    if let Some(source) = &label.source {
        if let Some(handle) = &source.object
            && txn.resolve_handle(viewer, handle).is_ok()
        {
            label.text = object_candidate_text(txn, viewer, handle, false);
        } else if let Some(object) = row.source
            && let Ok(Some(name)) = txn.visible_ability_source_name(
                &source.oracle_id,
                object,
                row.source_facts.as_ref(),
            )
        {
            label.text = name.to_owned();
        }
    }
    if let Ok(ability) =
        txn.visible_trigger_ability::<_, EffectHandle>(row.ability, row.grantor.as_deref(), viewer)
    {
        if let Some(name) = ability.trigger_name() {
            label.text = if label.source.is_some() {
                name
            } else {
                format!("{name} — {}", label.text)
            };
        } else if let VisibleTriggerAbility::Followup { about } = ability {
            label.about = about;
        }
    }
    Some(label)
}

/// CR 603.3b, 608.2: how many triggers equal to the one a question belongs to
/// still follow: while it is put on the stack, those not put there yet; while
/// it resolves, those below it.
pub(super) fn waiting(txn: &RulesTxn) -> Option<usize> {
    let rules = &txn.state.rules;
    match &rules.frame {
        Frame::TriggerTargets {
            placement,
            stack_id,
        }
        | Frame::TriggerDivide {
            placement,
            stack_id,
        } => Some(placement.equal_waiting(txn, txn.entry(*stack_id).ok()?)),
        frame => {
            let id = match frame {
                Frame::Kernel { .. } => txn.kernel_root().ok()?.stack_id,
                Frame::Paying { payment } => match payment.for_ {
                    crate::engine::payment::PayFor::Step { stack, .. } => stack,
                    _ => return None,
                },
                Frame::ResolutionChoice { frame, .. } => frame.stack_id,
                _ => return None,
            };
            let entry = txn.entry(id).ok()?;
            let StackKind::Triggered { ability, .. } = &entry.kind else {
                return None;
            };
            let equal = |row: &&StackInstance| {
                row.controller == entry.controller
                    && row.source_key == entry.source_key
                    && matches!(&row.kind, StackKind::Triggered { ability: other, .. } if other == ability)
            };
            Some(
                (rules.stack.iter())
                    .take_while(|row| row.id != id)
                    .filter(equal)
                    .count(),
            )
        }
    }
}
