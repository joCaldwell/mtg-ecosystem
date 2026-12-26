//! Spell, ability, draw, keyword-action, tap, status, mana, counter, and coin-flip trigger collection.
use super::{observed, observed_off_objects, observes};
use crate::engine::triggers::{
    ActivationOccurrence, ActivationOccurrenceId, CastOccurrence, CastOccurrenceId, CopyOccurrence,
    CopyOccurrenceId, CreatureTypeSet, EffectiveTriggerAbility, ManaSpentOccurrenceId,
    RandomOccurrenceId, TriggerEventWitness, TriggerOccurrenceId, spent_on, type_comparison_sets,
};
use crate::engine::{
    Actual, AttachmentHost, CompletedAction, CounterHolder, DrawStatus, EventId, Facet, FacetKind,
    Mark, Object, ObjectId, OccurrenceResult, PlayerId, RulesTxn, StackId, StackInstance, Zone,
    spell_copy,
};
use crate::query::{self, ObjectFacts, Tri};
use mtg_contracts::kir::{self, EventPattern};
use mtg_view::Candidate;

pub(super) fn tap_witness(
    txn: &RulesTxn,
    object: ObjectId,
    untapped: bool,
) -> Result<Option<TriggerEventWitness>, String> {
    let current = txn.current(object)?;
    if !current.present_on_battlefield() || current.tapped == untapped {
        return Ok(None);
    }
    Ok(Some(TriggerEventWitness::Tapped {
        payment: None,
        object: Box::new(txn.object_before(object)?),
        untapped,
    }))
}

pub(super) fn status_witness(
    txn: &RulesTxn,
    status: mtg_contracts::kir::ObjectStatus,
    object: ObjectId,
) -> Result<Option<TriggerEventWitness>, String> {
    let current = txn.current(object)?;
    if !current.present_on_battlefield() {
        return Ok(None);
    }
    let watches = |pattern: &EventPattern| matches!(pattern, EventPattern::BecomesStatus { status: expected, .. } if *expected == status);
    let watched = if status.watched_by_others() {
        current.face_down.is_none() && observed(txn, watches)?
    } else {
        observes(txn, object, watches)? || observed_off_objects(txn, watches)?
    };
    Ok(if watched {
        Some(TriggerEventWitness::BecameStatus {
            status,
            object: Box::new(txn.object_before(object)?),
            x: None,
        })
    } else {
        None
    })
}

pub(super) fn mark_witness(
    txn: &RulesTxn,
    holder: AttachmentHost,
    mark: Mark,
    by: PlayerId,
) -> Result<Option<TriggerEventWitness>, String> {
    if mark.name != kir::MarkName::Initiative
        && !observed(
            txn,
            |pattern| matches!(pattern, EventPattern::MarkGained { name, is, .. } if mark.gained(*name, is.as_ref())),
        )?
    {
        return Ok(None);
    }
    let (object, player) = match holder {
        AttachmentHost::Object(object) => (Some(Box::new(txn.object_before(object)?)), None),
        AttachmentHost::Player { player } => (None, Some(player)),
    };
    Ok(Some(TriggerEventWitness::MarkGained {
        object,
        player,
        mark,
        by,
    }))
}

pub(super) fn collect_draw_static_keyword(
    txn: &RulesTxn,
    occurrence: &OccurrenceResult,
    members: &[Actual],
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    for member in members {
        if let Some(Facet::Draw {
            player,
            status: DrawStatus::Completed,
        }) = member.facet(FacetKind::Draw)
        {
            witnesses.push(TriggerEventWitness::CardDrawn {
                player: *player,
                controller_at_match: *player,
                member: member.id.clone(),
            });
        }
        if let Some(&Facet::StaticApplied { object, ability }) =
            member.facet(FacetKind::StaticApplied)
        {
            witnesses.push(TriggerEventWitness::StaticApplied {
                object,
                ability,
                // CR 108.4: a card in no zone where it has a
                // controller has its owner's abilities.
                controller_at_match: match txn.current(object) {
                    Ok(o) if o.present_on_battlefield() => o.controller,
                    _ => {
                        txn.state
                            .rules
                            .cards
                            .get(&object.card)
                            .ok_or("missing static-applied card")?
                            .owner
                    }
                },
                member: member.id.clone(),
            });
        }
        if let Some(Facet::KeywordAction {
            player,
            action,
            completion,
        }) = member.facet(FacetKind::KeywordAction)
        {
            witnesses.push(TriggerEventWitness::KeywordAction {
                player: *player,
                action: *action,
                looked: (occurrence.actual.library.as_ref())
                    .filter(|_| *action == kir::KeywordAction::Scry)
                    .map(|seen| (seen.top.len() + seen.bottom.len()) as u32),
                // CR 603.10, 608.2h. Test the completed action against the
                // current incarnation or its last battlefield appearance.
                chosen: completion.as_deref().and_then(CompletedAction::chosen),
                participant: completion
                    .as_deref()
                    .and_then(CompletedAction::object)
                    .map(|start| {
                        if txn
                            .current(start.object)
                            .is_ok_and(|o| o.present_on_battlefield())
                        {
                            txn.object_before(start.object).map(Box::new)
                        } else {
                            Ok(Box::new(start.clone()))
                        }
                    })
                    .transpose()?,
                controller_at_match: *player,
                member: member.id.clone(),
            });
        }
    }
    Ok(())
}

pub(super) fn collect_taps<'a>(
    txn: &RulesTxn,
    occurrence: &OccurrenceResult,
    taps: impl Iterator<Item = (ObjectId, bool, &'a EventId)>,
    tap_observed: bool,
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    for (object, untapped, member) in taps.filter(|_| tap_observed) {
        let Some(mut tap) = txn.tap_witness(object, untapped)? else {
            continue;
        };
        if let Some(proof) = &occurrence.actual.contribution
            && let TriggerEventWitness::Tapped { payment, .. } = &mut tap
        {
            *payment = proof.witness(txn, member)?.map(Box::new);
        }
        witnesses.push(tap);
    }
    Ok(())
}

pub(super) fn collect_mana_and_counters(
    txn: &RulesTxn,
    members: &[Actual],
    witnesses: &mut Vec<TriggerEventWitness>,
) -> Result<(), String> {
    for member in members {
        if let Some(Facet::ManaProduced {
            recipient,
            production,
        }) = member.facet(FacetKind::ManaProduced)
            && production.producer.is_some()
        {
            witnesses.push(TriggerEventWitness::ManaProduced {
                member: member.id.clone(),
                recipient: *recipient,
                production: production.clone(),
            });
        }
        if let Some(change) = member.counters()
            && let CounterHolder::Object { object, .. } = change.holder
            && change.current != change.previous
            && txn.current(object).is_ok_and(Object::holds_counters)
        {
            witnesses.push(TriggerEventWitness::CounterChanged {
                member: member.id.clone(),
                change: Box::new(change.clone()),
                holder: Box::new(txn.object_before(object)?),
                ordinal: None,
            });
        }
    }
    Ok(())
}

pub(super) fn present_targets<'a>(
    txn: &'a RulesTxn,
    cast: &'a CastOccurrence,
) -> impl Iterator<Item = &'a Object> {
    cast.targets
        .iter()
        .filter_map(|target| match target {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .filter_map(|object| {
            txn.current(object)
                .ok()
                .filter(|o| o.present_on_battlefield())
        })
}

pub(super) fn collect_cast_triggers(
    txn: &mut RulesTxn,
    entry: &StackInstance,
) -> Result<(), String> {
    let completed = txn.top()?;
    if completed.id != entry.id || !completed.kind.is_spell() || completed.payment.paid.is_none() {
        return Err("cast occurrence requires a completed paid spell".into());
    }
    let from = entry.cast_facts()?.from;
    let witness = TriggerEventWitness::SpellCast {
        cast: Box::new(CastOccurrence {
            x: entry.declaration.x.clone(),
            stack_id: entry.id,
            caster: entry.controller,
            cast_from: from,
            priority_paid_exile: from == Zone::Exile,
            spell: txn.object_before(entry.source_id()?)?,
            announcement: None,
            targets: entry.targets.distinct(),
            target_facts: vec![],
            comparison_types: vec![],
        }),
    };
    let TriggerEventWitness::SpellCast { cast } = &witness else {
        return Err("cast occurrence witness invariant".into());
    };
    let cast = cast.clone();
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Cast(CastOccurrenceId { cast: entry.id }),
        witness,
    )?;
    let mut staged = txn.fork();
    staged.in_rule_step = txn.in_rule_step;
    match staged.collect_mana_spent_triggers(*cast) {
        Ok(()) => {
            txn.commit_staged_state(staged);
            Ok(())
        }
        Err(reason) => {
            txn.rules_mut().typed_fault = staged.state.rules.typed_fault.clone();
            Err(reason)
        }
    }
}

pub(super) fn collect_copy_triggers(txn: &mut RulesTxn, copy: StackId) -> Result<(), String> {
    let entry = txn.top()?;
    if entry.id != copy || !entry.kind.is_spell() || entry.payment.paid.is_some() {
        return Err("copy occurrence requires an unpaid spell copy".into());
    }
    let witness = TriggerEventWitness::SpellCopied {
        copy: Box::new(CopyOccurrence {
            x: entry.declaration.x.clone(),
            stack_id: entry.id,
            copier: entry.controller,
            spell: txn.object_before(entry.source_id()?)?,
        }),
    };
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Copy(CopyOccurrenceId { copy }),
        witness,
    )
}

/// CR 602.2, 603.2c: a completed non-mana activation, its source as
/// announced or last known (CR 602.2b, 608.2h).
pub(super) fn collect_activation_triggers(
    txn: &mut RulesTxn,
    activation: StackId,
    player: PlayerId,
) -> Result<(), String> {
    let entry = txn.entry(activation)?;
    let source = (entry.source_facts.clone()).ok_or("missing activation source facts")?;
    let ability = txn.entry_activated(entry)?;
    let (loyalty, keyword) = (ability.cost().terms.is_loyalty(), ability.keyword);
    let witness = TriggerEventWitness::AbilityActivated {
        activation: Box::new(ActivationOccurrence {
            stack_id: activation,
            player,
            from: source.zone,
            source,
            loyalty,
            keyword,
        }),
    };
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Activation(ActivationOccurrenceId { activation }),
        witness,
    )
}

pub(super) fn collect_mana_spent_triggers(
    txn: &mut RulesTxn,
    cast: CastOccurrence,
) -> Result<(), String> {
    let groups = txn
        .state
        .rules
        .history
        .cast(cast.stack_id)
        .ok_or("missing committed cast")?
        .spend_triggers
        .clone();
    let mut start = 0;
    for group in groups {
        let source = group.source;
        let key = group.key;
        let ability = group.ability;
        let units = start..group.end;
        start = group.end;
        let definition = txn
            .face_definition(key)?
            .triggered
            .get(ability as usize)
            .cloned()
            .ok_or("missing mana-spent trigger")?;
        let Some(EventPattern::ManaSpent { spell }) = definition.condition.event() else {
            return Err("mana-spent trigger pattern invariant".into());
        };
        let mut cast = cast.clone();
        cast.comparison_types = type_comparison_sets(spell)
            .map(|set| txn.set_creature_types(cast.caster, set))
            .collect::<Result<_, _>>()?;
        let matched = spent_on(txn, spell, &cast, cast.caster);
        if !matched {
            continue;
        }
        if spell_copy::freezes_announcement(&definition) {
            cast.announcement = Some(txn.freeze_spell_announcement(txn.top()?)?);
        }
        for unit in units {
            let occurrence = TriggerOccurrenceId::ManaSpent(ManaSpentOccurrenceId {
                cast: cast.stack_id,
                unit,
            });
            let facts = txn.mana_producer_facts(source)?;
            let witness = TriggerEventWitness::SpellCast {
                cast: Box::new(cast.clone()),
            };
            let binding = txn.followup_event_binding(&witness)?;
            txn.enqueue_trigger(
                (
                    EffectiveTriggerAbility::Intrinsic { index: ability },
                    Some(key),
                ),
                cast.caster.into(),
                Some(facts),
                None,
                None,
                None,
                (occurrence, witness, binding, 0),
            )?;
        }
    }
    Ok(())
}

pub(super) fn set_creature_types(
    txn: &RulesTxn,
    player: PlayerId,
    set: &kir::SetExpr,
) -> Result<CreatureTypeSet, String> {
    let kir::SetExpr::Matching { zone, filter } = set else {
        return Err("unsupported creature type comparison set".into());
    };
    let mut types = CreatureTypeSet::default();
    for object in txn.state.rules.objects.values() {
        let facts = txn.object_facts(object);
        if query::matches_zone_pred(&facts, player, zone, filter) != Tri::Yes {
            continue;
        }
        let characteristics = facts
            .derived()
            .ok_or_else(|| "missing comparison set characteristics".to_string())?;
        types.add(&characteristics);
    }
    Ok(types)
}

/// CR 705.2: a called flip has one result regardless of how many abilities observe it.
pub(super) fn collect_flip_triggers(
    txn: &mut RulesTxn,
    outcome: u64,
    player: PlayerId,
    won: bool,
) -> Result<(), String> {
    txn.collect_trigger_witness(
        None,
        TriggerOccurrenceId::Random(RandomOccurrenceId { outcome }),
        TriggerEventWitness::CoinFlip {
            player,
            won,
            controller_at_match: player,
        },
    )
}
