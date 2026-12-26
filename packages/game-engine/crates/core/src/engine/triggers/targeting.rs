//! CR 115.1, 601.2c/i, 602.2b, 603.3d, 734.1: choosing targets captures
//! observers before the costs are paid. Successful announcements publish the
//! triggers; reversing an announcement drops its captured matches.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::engine::deeds::{Reader, Watched};
use choices::TriggerInstance;
use condition::TriggerStage;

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
    /// CR 113.7a, 113.10a: what granted a granted trigger, as it triggered;
    /// paying the costs can end the effect or move the grantor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    granted_by: Option<Box<ability_layers::GrantedBy>>,
    deed: Deed,
    /// CR 603.2d: which of the times the ability triggered.
    #[serde(default, skip_serializing_if = "is_zero")]
    repeat: u32,
}

fn is_zero(repeat: &u32) -> bool {
    *repeat == 0
}

impl TargetTriggerDraft {
    /// Whether this draft records facts of `object`: its source or, for a
    /// granted trigger, its grantor.
    pub(in crate::engine) fn reads(&self, object: ObjectId) -> bool {
        self.source.object == object
            || matches!(
                self.granted_by.as_deref(),
                Some(ability_layers::GrantedBy::Object { facts }) if facts.object == object
            )
    }

    /// CR 608.2h: the source's and a granted trigger's grantor's last known
    /// information once it leaves.
    pub(in crate::engine) fn refresh_source(&mut self, facts: &ObjectBefore) {
        if self.source.object == facts.object {
            self.last_known = Some(Box::new(facts.clone()));
        }
        if let Some(ability_layers::GrantedBy::Object { facts: grantor }) =
            self.granted_by.as_deref_mut()
            && grantor.object == facts.object
        {
            *grantor = facts.clone();
        }
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn stage_target_triggers(&mut self) -> Result<(), String> {
        stage_target_triggers(self)
    }

    #[inline]
    pub(in crate::engine) fn finish_target_triggers(&mut self, id: StackId) -> Result<(), String> {
        finish_target_triggers(self, id)
    }

    #[inline]
    pub(in crate::engine) fn validate_target_triggers(
        &self,
        entry: &StackInstance,
    ) -> Result<(), String> {
        validate_target_triggers(self, entry)
    }
}

/// CR 700.13: whether what `entry` targets makes putting it on the stack a
/// crime of its controller.
fn commits_crime(txn: &RulesTxn, entry: &StackInstance) -> bool {
    let theirs = |player: PlayerId| player != entry.controller;
    (entry.targets.iter()).any(|pick| match pick.target.candidate() {
        Candidate::Player { player } => theirs(player),
        Candidate::Stack { stack } => txn.entry(stack).is_ok_and(|other| theirs(other.controller)),
        Candidate::Object { object } => txn.current(object).is_ok_and(|object| match object.zone {
            Zone::Battlefield => theirs(object.controller),
            Zone::Graveyard { owner } => theirs(owner),
            _ => false,
        }),
        _ => false,
    })
}

/// CR 601.2i, 602.2b, 603.3d: the spell or ability is on the stack with its
/// targets. A copy or a changed target is not this action (CR 700.13).
pub(in crate::engine) fn finish_targeting(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
    finish_target_triggers(txn, id)?;
    let entry = txn.top()?;
    let player = entry.controller;
    let action = kir::EventAct::CommitsCrime;
    if !txn.is_live(player) || !commits_crime(txn, entry) || !Watched::by(txn)?.has(action) {
        return Ok(());
    }
    let cause = BatchCause::Payment {
        stack_id: id,
        player,
    };
    txn.commit(ProposedEvent::PlayerActed { player, action }, cause)?;
    Ok(())
}

fn stage_target_triggers(txn: &mut RulesTxn) -> Result<(), String> {
    let entry = txn.top()?;
    let spell = (entry.kind.is_spell())
        .then(|| entry.source_id())
        .transpose()?;
    let drafts = collect_target_drafts(txn, entry.controller, spell, entry.targets.entities())?;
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
    spell: Option<ObjectId>,
    subjects: BTreeSet<TargetEntity>,
) -> Result<Vec<TargetTriggerDraft>, String> {
    let mut drafts = Vec::new();
    let named = Deed {
        who: Some(actor),
        proof: Proof::Target {
            is_spell: spell.is_some(),
            spell: spell
                .map(|spell| txn.object_before(spell).map(Box::new))
                .transpose()?,
        },
        ..Deed::of(EventAct::BecomesTarget)
    };
    let unreserved = txn.remaining_stack_slots();
    let mut statics = None;
    let mut excess = None;
    'found: for subject in subjects {
        let target = match subject {
            TargetEntity::Player { player } => Err(player),
            TargetEntity::Object { object } => {
                if !(txn.current(object)).is_ok_and(Object::present_on_battlefield) {
                    continue;
                }
                let target = txn.object_before(object)?;
                if !txn.is_live(target.controller) {
                    continue;
                }
                Ok(target)
            }
        };
        let deed = match target {
            Ok(target) => Deed {
                what: Some(target.into()),
                ..named.clone()
            },
            Err(player) => Deed {
                whom: Some(player),
                ..named.clone()
            },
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
                let reader = Reader {
                    game: txn,
                    players: object.controller.into(),
                    turn: txn.state.rules.active,
                    restored: false,
                    identity: &|of, _| match of {
                        Ref::Source => Some(object.id),
                        Ref::AttachedTo => object.attached_to.and_then(AttachmentHost::object),
                        _ => None,
                    },
                };
                let mut events =
                    (ability.condition.event_alternatives()).filter_map(EventPattern::happening);
                let matched = events
                    .find_map(|one| reader.pick(one, &deed).transpose())
                    .transpose()?;
                if let Some(deed) = matched {
                    let statics = match &mut statics {
                        Some(statics) => statics,
                        None => statics.insert(super::observe::TriggerStatics::read(txn)?),
                    };
                    let times = 1 + statics.extra(object, effective, None)?;
                    let wanted = drafts.len() + times as usize;
                    if wanted > unreserved {
                        excess = Some(wanted);
                        break 'found;
                    }
                    let draft = TargetTriggerDraft {
                        source: Box::new(txn.object_before(object.id)?),
                        last_known: None,
                        controller: object.controller,
                        ability: effective,
                        key: held.key,
                        granted_by: effective
                            .granted()
                            .map(|grant| ability_layers::GrantedBy::read(txn, grant).map(Box::new))
                            .transpose()?,
                        deed,
                        repeat: 0,
                    };
                    drafts.extend((0..times).map(|repeat| TargetTriggerDraft {
                        repeat,
                        ..draft.clone()
                    }));
                }
            }
        }
    }
    drop(statics);
    txn.preflight_trigger_emission(excess.unwrap_or(drafts.len()))?;
    Ok(drafts)
}

pub(in crate::engine) fn publish_updated_targets(
    txn: &mut RulesTxn,
    id: TargetOccurrenceId,
    actor: PlayerId,
    newly_targeted: BTreeSet<TargetEntity>,
) -> Result<(), String> {
    // CR 702.21a: the changed spell or ability's own kind and controller.
    let entry = txn.entry(id.targeting)?;
    let spell = entry
        .kind
        .is_spell()
        .then(|| entry.source_id())
        .transpose()?;
    let drafts = collect_target_drafts(txn, actor, spell, newly_targeted.clone())?;
    record_targets(txn, &id, actor, spell.is_some(), &newly_targeted);
    publish_target_drafts(txn, id, drafts)
}

/// CR 603.2: "for the first time each turn" counts every targeting, also one
/// that nothing on the battlefield watched.
fn record_targets(
    txn: &mut RulesTxn,
    id: &TargetOccurrenceId,
    actor: PlayerId,
    spell: bool,
    targets: &BTreeSet<TargetEntity>,
) {
    let objects: Vec<_> = (targets.iter())
        .filter_map(|target| match target {
            TargetEntity::Object { object } => Some(*object),
            TargetEntity::Player { .. } => None,
        })
        .collect();
    if !objects.is_empty() {
        let fact = HistoryFact::Targeted { objects, spell };
        let id = history_query::HistoryId::Targeting(id.clone());
        let record = txn.history_record(id, actor, fact);
        txn.rules_mut().history.push(record);
    }
}

fn finish_target_triggers(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
    let entry = txn.top()?;
    if entry.id != id || !txn.stack_entry_complete(entry) {
        return Err("target occurrence requires a completed announcement".into());
    }
    let occurrence = TargetOccurrenceId {
        targeting: id,
        update: None,
    };
    let (actor, spell) = (entry.controller, entry.kind.is_spell());
    let targets = entry.targets.entities();
    record_targets(txn, &occurrence, actor, spell, &targets);
    let entry = txn.top()?;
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
    publish_target_drafts(txn, occurrence, drafts)
}

fn publish_target_drafts(
    txn: &mut RulesTxn,
    id: TargetOccurrenceId,
    drafts: Vec<TargetTriggerDraft>,
) -> Result<(), String> {
    txn.preflight_trigger_emission(drafts.iter().filter(|d| txn.is_live(d.controller)).count())?;
    for draft in drafts {
        if txn.is_live(draft.controller) {
            let mut binding = EventBinding::of(&draft.deed, txn, txn, &[])?;
            let definition = txn.effective_trigger(draft.key, draft.ability)?;
            let roles = event_object_handle_roles(&definition);
            let condition = choices::intervening(&definition)?;
            let event = (definition.condition.event().into_iter())
                .flat_map(EventPattern::happenings)
                .find(|one| draft.deed.is(one.act))
                .cloned();
            drop(definition);
            let instance = TriggerInstance {
                ability: draft.ability,
                source: Some(draft.source.object),
                key: draft.key,
                controller: draft.controller,
                source_facts: Some(&draft.source),
                deed: &draft.deed,
                binding: &binding,
            };
            if !event.map_or(Ok(true), |one| txn.event_holds(&one, &instance))? {
                continue;
            }
            let check = condition
                .map(|condition| {
                    txn.check_trigger_condition(&condition, &instance, TriggerStage::Match)
                })
                .transpose()?;
            if check.as_ref().is_some_and(|check| !check.passed) {
                continue;
            }
            binding.capture_handles(txn, roles)?;
            txn.enqueue_trigger(
                (draft.ability, draft.key),
                draft.controller.into(),
                Some(*draft.source),
                draft.granted_by.map(|granted_by| *granted_by),
                check,
                (
                    TriggerOccurrenceId::Target(id.clone()),
                    draft.deed,
                    binding,
                    draft.repeat,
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
    let targets = entry.targets.entities();
    let mut seen = BTreeSet::new();
    for draft in &entry.target_triggers {
        let deed = &draft.deed;
        let target = match (deed.subject(), deed.whom) {
            (Some(object), None) => TargetEntity::Object { object },
            (None, Some(player)) => TargetEntity::Player { player },
            _ => return Err("snapshot missing target announcement witness".into()),
        };
        let spell = matches!(deed.proof, Proof::Target { is_spell: true, .. });
        if deed.who != Some(entry.controller)
            || spell != entry.kind.is_spell()
            || draft.controller != draft.source.controller
            || !targets.contains(&target)
            || !seen.insert((
                draft.source.object,
                draft.key,
                draft.ability,
                target,
                draft.repeat,
            ))
            || !txn.seating().has(draft.controller)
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
        // CR 113.7a, 113.10a: exactly a granted draft records what granted it.
        if !match (draft.ability.granted(), &draft.granted_by) {
            (Some(grant), Some(granted_by)) => granted_by.valid_for(txn, grant),
            (grant, granted_by) => grant.is_none() && granted_by.is_none(),
        } {
            return Err("snapshot target announcement grantor invariant".into());
        }
        if let Some(last_known) = &draft.last_known {
            if last_known.object != draft.source.object
                || last_known.owner != draft.source.owner
                || last_known.zone != Zone::Battlefield
                || last_known.transforms < draft.source.transforms
                || !txn.seating().has(last_known.controller)
            {
                return Err("snapshot target announcement last-known source invariant".into());
            }
            txn.validate_fact_identity(last_known)?;
        }
        // The draft's handles are captured with its binding, on publication.
        let roles = event_object_handle_roles(&*txn.effective_trigger(draft.key, draft.ability)?);
        txn.validate_trigger_witness(
            Some(draft.source.object),
            draft.key,
            draft.ability,
            draft.controller.into(),
            (deed, &roles, Some(&draft.source)),
        )?;
    }
    Ok(())
}
