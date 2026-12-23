//! CR 115.1, 601.2c/i, 602.2b, 603.3d, 734.1: choosing targets captures
//! observers before the costs are paid. Successful announcements publish the
//! triggers; reversing an announcement drops its captured matches.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct TargetTriggerDraft {
    source: Box<ObjectBefore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_known: Option<Box<ObjectBefore>>,
    controller: PlayerId,
    ability: EffectiveTriggerAbility,
    /// CR 113.7a: the values the ability is read from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<copiable_identity::ValuesKey>,
    /// CR 113.7a, 113.10a: a granted trigger's grantor as it triggered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grantor: Option<Box<ObjectBefore>>,
    witness: TriggerEventWitness,
}

impl TargetTriggerDraft {
    /// Whether this draft records facts of `object`: its source or, for a
    /// granted trigger, its grantor.
    pub(in crate::engine) fn reads(&self, object: ObjectId) -> bool {
        self.source.object == object
            || self
                .grantor
                .as_ref()
                .is_some_and(|grantor| grantor.object == object)
    }

    /// CR 608.2h: the source's and a granted trigger's grantor's last known
    /// information once it leaves.
    pub(in crate::engine) fn refresh_source(&mut self, facts: &ObjectBefore) {
        if self.source.object == facts.object {
            self.last_known = Some(Box::new(facts.clone()));
        }
        if let Some(grantor) = &mut self.grantor
            && grantor.object == facts.object
        {
            **grantor = facts.clone();
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn targeted_permanents(entry: &StackInstance) -> BTreeSet<ObjectId> {
        targeted_permanents(entry)
    }

    #[inline]
    pub(in crate::engine) fn stage_target_triggers(&mut self) -> Result<(), String> {
        stage_target_triggers(self)
    }

    #[inline]
    pub(in crate::engine) fn finish_target_triggers(&mut self, id: StackId) -> Result<(), String> {
        finish_target_triggers(self, id)
    }

    #[inline]
    pub(super) fn valid_target_match(
        &self,
        source: ObjectId,
        controller: PlayerId,
        pattern: &EventPattern,
        facts: Frozen<'_>,
        actor: PlayerId,
        is_spell: bool,
    ) -> Result<bool, String> {
        valid_target_match(self, source, controller, pattern, facts, actor, is_spell)
    }

    #[inline]
    pub(in crate::engine) fn validate_target_triggers(
        &self,
        entry: &StackInstance,
    ) -> Result<(), String> {
        validate_target_triggers(self, entry)
    }
}

fn targeted_permanents(entry: &StackInstance) -> BTreeSet<ObjectId> {
    entry
        .targets
        .iter()
        .copied()
        .chain(
            entry
                .entity_targets
                .iter()
                .filter_map(|target| match target {
                    TargetEntity::Object { object } => Some(*object),
                    TargetEntity::Player { .. } => None,
                }),
        )
        .collect()
}
fn stage_target_triggers(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    let drafts = collect_target_drafts(
        txn,
        entry.controller,
        entry.kind.is_spell(),
        RulesTxn::targeted_permanents(entry),
    )?;
    if !drafts.is_empty() {
        txn.rules_mut()
            .stack
            .last_mut()
            .ok_or("missing targeting entry")?
            .target_triggers = drafts;
    }
    Ok(())
}

fn collect_target_drafts(
    txn: &mut RulesTxn,
    actor: PlayerId,
    is_spell: bool,
    subjects: BTreeSet<ObjectId>,
) -> Result<Vec<TargetTriggerDraft>, String> {
    let mut drafts = Vec::new();
    let unreserved = txn.remaining_stack_slots();
    for subject in subjects {
        if !txn
            .current(subject)
            .is_ok_and(Object::present_on_battlefield)
        {
            continue;
        }
        let target = txn.object_before(subject)?;
        let target_controller_live = txn.is_live(target.controller);
        if !target_controller_live {
            continue;
        }
        let facts = Frozen {
            names: None,
            facts: &target,
            token: txn.is_token_card(target.components()),
            commander: None,
            live: target_controller_live,
        };
        for object in txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield() && txn.is_live(o.controller))
        {
            for held in txn.object_triggered_abilities(object.id)? {
                let (effective, ability) = (held.ability, held.definition);
                if !super::in_turn_window(txn, ability.condition.turn(), object.controller) {
                    continue;
                }
                let identity = |r: &Ref| match r {
                    Ref::Source => Some(object.id),
                    Ref::AttachedTo => object.attached_to.and_then(AttachmentHost::object),
                    _ => None,
                };
                let matched = ability.condition.event_alternatives().any(|event| {
                    matches!(event, EventPattern::BecomesTarget { object: pred, by, kind }
                            if kind.matches(is_spell)
                                && player_in(by, Some(actor), object.controller.into())
                                && holds(pred, Some(&facts), object.controller.into(), subject, &identity))
                });
                if matched {
                    if drafts.len() >= unreserved {
                        return txn
                            .preflight_trigger_emission(drafts.len() + 1)
                            .map(|()| drafts);
                    }
                    drafts.push(TargetTriggerDraft {
                        source: Box::new(txn.object_before(object.id)?),
                        last_known: None,
                        controller: object.controller,
                        ability: effective,
                        key: held.key,
                        grantor: effective
                            .granted()
                            .and_then(|grant| grant.grantor().copied())
                            .map(|grantor| txn.object_before(grantor).map(Box::new))
                            .transpose()?,
                        witness: TriggerEventWitness::BecameTarget {
                            target: Box::new(target.clone()),
                            target_controller_live,
                            actor,
                            is_spell,
                            controller_at_match: object.controller,
                        },
                    });
                }
            }
        }
    }
    txn.preflight_trigger_emission(drafts.len())?;
    Ok(drafts)
}

pub(in crate::engine) fn publish_updated_targets(
    txn: &mut RulesTxn,
    id: TargetOccurrenceId,
    actor: PlayerId,
    is_spell: bool,
    newly_targeted: BTreeSet<ObjectId>,
) -> Result<(), String> {
    // CR 702.21a: the changed spell or ability's own kind and controller.
    let drafts = collect_target_drafts(txn, actor, is_spell, newly_targeted)?;
    publish_target_drafts(txn, id, drafts)
}

fn finish_target_triggers(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
    let entry = txn.top()?;
    if entry.id != id || !txn.stack_entry_complete(entry) {
        return Err("target occurrence requires a completed announcement".into());
    }
    if entry.target_triggers.is_empty() {
        return Ok(());
    }
    let drafts = std::mem::take(
        &mut txn
            .rules_mut()
            .stack
            .last_mut()
            .ok_or("missing targeting entry")?
            .target_triggers,
    );
    publish_target_drafts(
        txn,
        TargetOccurrenceId {
            targeting: id,
            update: None,
        },
        drafts,
    )
}

fn publish_target_drafts(
    txn: &mut RulesTxn,
    id: TargetOccurrenceId,
    drafts: Vec<TargetTriggerDraft>,
) -> Result<(), String> {
    txn.preflight_trigger_emission(drafts.iter().filter(|d| txn.is_live(d.controller)).count())?;
    for draft in drafts {
        if txn.is_live(draft.controller) {
            let binding = txn.followup_event_binding(&draft.witness)?;
            // The draft keeps a static's grantor; an effect is still live.
            let granted_by = match (draft.grantor, draft.ability.granted()) {
                (Some(grantor), _) => Some(ability_layers::GrantedBy::Object(*grantor)),
                (None, Some(grant @ ability_layers::GrantKey::Effect { .. })) => {
                    Some(ability_layers::GrantedBy::read(txn, grant)?)
                }
                (None, _) => None,
            };
            txn.enqueue_trigger(
                (draft.ability, draft.key),
                draft.controller.into(),
                Some(*draft.source),
                granted_by,
                None,
                None,
                (
                    TriggerOccurrenceId::Target(id.clone()),
                    draft.witness,
                    binding,
                    0,
                ),
            )?;
            // Enqueue with the announcement face, then supply any later
            // LKI to the pending invocation (CR 113.7a, 608.2h).
            if let Some(last_known) = draft.last_known {
                txn.rules_mut()
                    .pending_triggers
                    .last_mut()
                    .ok_or("missing collected target trigger")?
                    .source_facts = Some(*last_known);
            }
        }
    }
    Ok(())
}
fn valid_target_match(
    txn: &RulesTxn,
    source: ObjectId,
    controller: PlayerId,
    pattern: &EventPattern,
    facts: Frozen<'_>,
    actor: PlayerId,
    is_spell: bool,
) -> Result<bool, String> {
    let EventPattern::BecomesTarget { object, by, kind } = pattern else {
        return Ok(false);
    };
    // A departure after targeting cannot change the controller's
    // liveness at the event. Replay authenticates the captured liveness.
    let target = facts.facts;
    txn.validate_fact_identity(target)?;
    let identity = |reference: &Ref| match reference {
        Ref::Source => Some(source),
        Ref::AttachedTo => (target.object != source).then_some(target.object),
        _ => None,
    };
    let seated = |id: PlayerId| txn.state.rules.original_seating.contains(&id);
    Ok(kind.matches(is_spell)
        && facts.live
        && seated(actor)
        && seated(target.controller)
        && seated(target.default_controller)
        && target.zone == Zone::Battlefield
        && txn
            .state
            .rules
            .cards
            .get(&target.object.card)
            .is_some_and(|c| c.owner == target.owner)
        && (target.object != source || controller == target.controller)
        && player_in(by, Some(actor), controller.into())
        && holds(
            object,
            Some(&facts),
            controller.into(),
            target.object,
            &identity,
        ))
}
fn validate_target_triggers(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    if entry.target_triggers.is_empty() {
        return Ok(());
    }
    if entry.target_triggers.len() > txn.stack_limit()
        || txn.stack_entry_complete(entry)
        || matches!(entry.kind, StackKind::Triggered { .. })
    {
        return Err("snapshot target announcement evidence invariant".into());
    }
    let targets = RulesTxn::targeted_permanents(entry);
    let mut seen = BTreeSet::new();
    for draft in &entry.target_triggers {
        let TriggerEventWitness::BecameTarget {
            target,
            actor,
            is_spell,
            ..
        } = &draft.witness
        else {
            return Err("snapshot missing target announcement witness".into());
        };
        if *actor != entry.controller
            || *is_spell != entry.kind.is_spell()
            || draft.controller != draft.source.controller
            || !targets.contains(&target.object)
            || !seen.insert((draft.source.object, draft.key, draft.ability, target.object))
            || !txn.state.rules.original_seating.contains(&draft.controller)
            || draft.source.zone != Zone::Battlefield
            || txn
                .state
                .rules
                .cards
                .get(&draft.source.object.card)
                .is_none_or(|c| c.owner != draft.source.owner)
        {
            return Err("snapshot target announcement witness invariant".into());
        }
        txn.validate_fact_identity(&draft.source)?;
        if !match draft.ability {
            EffectiveTriggerAbility::FaceDown { .. } => draft.key.is_none(),
            EffectiveTriggerAbility::Gained { gained } => draft.key == Some(gained.key),
            _ => txn.fact_has_values(&draft.source, draft.key)?,
        } {
            return Err("snapshot target announcement values invariant".into());
        }
        // CR 113.7a, 113.10a: exactly a granted draft records its grantor,
        // as it was on the battlefield when the trigger was staged.
        if draft
            .ability
            .granted()
            .and_then(|grant| grant.grantor().copied())
            != draft.grantor.as_ref().map(|grantor| grantor.object)
            || draft
                .grantor
                .as_ref()
                .is_some_and(|grantor| grantor.zone != Zone::Battlefield)
        {
            return Err("snapshot target announcement grantor invariant".into());
        }
        if let Some(grantor) = &draft.grantor {
            txn.validate_fact_identity(grantor)?;
        }
        if let Some(last_known) = &draft.last_known {
            if last_known.object != draft.source.object
                || last_known.owner != draft.source.owner
                || last_known.zone != Zone::Battlefield
                || last_known.transforms < draft.source.transforms
                || !txn
                    .state
                    .rules
                    .original_seating
                    .contains(&last_known.controller)
            {
                return Err("snapshot target announcement last-known source invariant".into());
            }
            txn.validate_fact_identity(last_known)?;
        }
        txn.validate_trigger_witness(
            draft.source.object,
            draft.key,
            draft.ability,
            draft.controller.into(),
            None,
            (&draft.witness, &BTreeSet::new(), Some(&draft.source)),
        )?;
    }
    Ok(())
}
