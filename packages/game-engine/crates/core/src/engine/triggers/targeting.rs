//! CR 115.1, 601.2c/i, 602.2b, 603.3d, 734.1: choosing targets captures
//! observers before the costs are paid. Successful announcements publish the
//! triggers; reversing an announcement drops its captured matches.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::collect::observed;
use super::*;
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
    witness: TriggerEventWitness,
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
        witness: &TriggerEventWitness,
    ) -> Result<bool, String> {
        valid_target_match(self, source, controller, pattern, witness)
    }

    #[inline]
    pub(in crate::engine) fn validate_target_triggers(
        &self,
        entry: &StackInstance,
    ) -> Result<(), String> {
        validate_target_triggers(self, entry)
    }
}

/// The players and the objects outside the stack this entry targets.
pub(in crate::engine) fn targeted(entry: &StackInstance) -> BTreeSet<TargetEntity> {
    let objects = entry.targets.iter();
    objects
        .map(|&object| TargetEntity::Object { object })
        .chain(entry.entity_targets.iter().copied())
        .collect()
}

fn targeted_permanents(entry: &StackInstance) -> BTreeSet<ObjectId> {
    targeted(entry)
        .into_iter()
        .filter_map(|target| match target {
            TargetEntity::Object { object } => Some(object),
            TargetEntity::Player { .. } => None,
        })
        .collect()
}

/// CR 115.1, 603.2: one stack object targeting one thing.
struct Targeting<'a> {
    target: Result<Frozen<'a>, PlayerId>,
    spell: Option<Frozen<'a>>,
    is_spell: bool,
    actor: PlayerId,
}

impl Targeting<'_> {
    /// `identity` answers for the target; the spell's filter names no object.
    fn holds(
        &self,
        pattern: &EventPattern,
        you: PlayerId,
        identity: &impl Fn(&Ref) -> Option<ObjectId>,
    ) -> bool {
        let EventPattern::BecomesTarget {
            player,
            object,
            by,
            kind,
            spell,
        } = pattern
        else {
            return false;
        };
        kind.matches(self.is_spell)
            && player_in(by, Some(self.actor), you.into())
            && match (player, &self.target) {
                (None, Ok(target)) => {
                    let id = target.facts.object;
                    holds(object, Some(target), you.into(), id, identity)
                }
                (Some(who), Err(player)) => player_in(who, Some(*player), you.into()),
                _ => false,
            }
            && (spell.is_empty()
                || self.spell.as_ref().is_some_and(|facts| {
                    let id = facts.facts.object;
                    holds(spell, Some(facts), you.into(), id, &|_: &Ref| None)
                }))
    }
}

/// CR 700.13: whether what `entry` targets makes putting it on the stack a
/// crime of its controller.
fn commits_crime(txn: &RulesTxn, entry: &StackInstance) -> bool {
    let theirs = |player: PlayerId| player != entry.controller;
    let controls = |id: &StackId| txn.entry(*id).is_ok_and(|other| theirs(other.controller));
    entry.stack_targets.iter().any(controls)
        || targeted(entry).into_iter().any(|target| match target {
            TargetEntity::Player { player } => theirs(player),
            TargetEntity::Object { object } => {
                txn.current(object).is_ok_and(|object| match object.zone {
                    Zone::Battlefield => theirs(object.controller),
                    Zone::Graveyard { owner } => theirs(owner),
                    _ => false,
                })
            }
        })
}

/// CR 601.2i, 602.2b, 603.3d: the spell or ability is on the stack with its
/// targets. A copy or a changed target is not this action (CR 700.13).
pub(in crate::engine) fn finish_targeting(txn: &mut RulesTxn, id: StackId) -> Result<(), String> {
    finish_target_triggers(txn, id)?;
    let entry = txn.top()?;
    let player = entry.controller;
    let action = kir::KeywordAction::CommitCrime;
    if !txn.is_live(player)
        || !commits_crime(txn, entry)
        || !observed(
            txn,
            |pattern| matches!(pattern, EventPattern::KeywordAction { action: watched, .. } if *watched == action),
        )?
    {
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
    let spell = entry
        .kind
        .is_spell()
        .then(|| entry.source_id())
        .transpose()?;
    let drafts = collect_target_drafts(txn, entry.controller, spell, targeted(entry))?;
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
    let is_spell = spell.is_some();
    let spell = spell.map(|spell| txn.object_before(spell)).transpose()?;
    let unreserved = txn.remaining_stack_slots();
    let mut statics = None;
    for subject in subjects {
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
        let targeting = Targeting {
            target: match &target {
                Ok(facts) => Ok(Frozen {
                    commander: None,
                    ..txn.frozen_event_fact(facts)
                }),
                Err(player) => Err(*player),
            },
            spell: spell.as_ref().map(|facts| txn.frozen_event_fact(facts)),
            is_spell,
            actor,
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
                let matched = (ability.condition.event_alternatives())
                    .find(|event| targeting.holds(event, object.controller, &identity));
                if let Some(event) = matched {
                    let asks_spell = matches!(event, EventPattern::BecomesTarget { spell, .. }
                        if !spell.is_empty());
                    let statics = match &mut statics {
                        Some(statics) => statics,
                        None => statics.insert(super::witness::TriggerStatics::read(txn)?),
                    };
                    let times = 1 + statics.extra(object, effective, None)?;
                    if drafts.len() + times as usize > unreserved {
                        return txn
                            .preflight_trigger_emission(drafts.len() + times as usize)
                            .map(|()| drafts);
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
                        witness: match &target {
                            Ok(target) => TriggerEventWitness::BecameTarget {
                                target: Box::new(target.clone()),
                                target_controller_live: true,
                                actor,
                                is_spell,
                                spell: spell.clone().filter(|_| asks_spell).map(Box::new),
                                controller_at_match: object.controller,
                            },
                            Err(player) => TriggerEventWitness::PlayerBecameTarget {
                                player: *player,
                                actor,
                                is_spell,
                                controller_at_match: object.controller,
                            },
                        },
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
    txn.preflight_trigger_emission(drafts.len())?;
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
    let (actor, spell, targets) = (entry.controller, entry.kind.is_spell(), targeted(entry));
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
            let mut binding = txn.followup_event_binding(&draft.witness)?;
            let definition = txn.effective_trigger(draft.key, draft.ability)?;
            let roles = event_object_handle_roles(&definition);
            let condition = choices::match_condition(&definition)?;
            drop(definition);
            let check = condition
                .map(|condition| {
                    let instance = TriggerInstance {
                        ability: draft.ability,
                        source: Some(draft.source.object),
                        key: draft.key,
                        controller: draft.controller,
                        source_facts: Some(&draft.source),
                        witness: &draft.witness,
                        binding: &binding,
                    };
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
                None,
                check,
                (
                    TriggerOccurrenceId::Target(id.clone()),
                    draft.witness,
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
fn valid_target_match(
    txn: &RulesTxn,
    source: ObjectId,
    controller: PlayerId,
    pattern: &EventPattern,
    witness: &TriggerEventWitness,
) -> Result<bool, String> {
    let seated = |id: PlayerId| txn.state.rules.original_seating.contains(&id);
    let (TriggerEventWitness::BecameTarget {
        actor,
        is_spell,
        controller_at_match,
        ..
    }
    | TriggerEventWitness::PlayerBecameTarget {
        actor,
        is_spell,
        controller_at_match,
        ..
    }) = witness
    else {
        return Ok(false);
    };
    let (actor, is_spell) = (*actor, *is_spell);
    if *controller_at_match != controller || !seated(actor) {
        return Ok(false);
    }
    let TriggerEventWitness::BecameTarget {
        target,
        target_controller_live,
        spell,
        ..
    } = witness
    else {
        let TriggerEventWitness::PlayerBecameTarget { player, .. } = witness else {
            return Ok(false);
        };
        let targeting = Targeting {
            target: Err(*player),
            spell: None,
            is_spell,
            actor,
        };
        return Ok(seated(*player) && targeting.holds(pattern, controller, &|_: &Ref| None));
    };
    txn.validate_fact_identity(target)?;
    if let Some(spell) = spell {
        txn.validate_fact_identity(spell)?;
    }
    let identity = |reference: &Ref| match reference {
        Ref::Source => Some(source),
        Ref::AttachedTo => (target.object != source).then_some(target.object),
        _ => None,
    };
    let targeting = Targeting {
        // A departure after targeting cannot change the controller's
        // liveness at the event. Replay authenticates the captured liveness.
        target: Ok(Frozen {
            live: *target_controller_live,
            ..txn.frozen_event_fact(target)
        }),
        spell: spell.as_deref().map(|facts| Frozen {
            live: true,
            ..txn.frozen_event_fact(facts)
        }),
        is_spell,
        actor,
    };
    let asks_spell =
        matches!(pattern, EventPattern::BecomesTarget { spell, .. } if !spell.is_empty());
    Ok(*target_controller_live
        && spell.is_some() == asks_spell
        && (spell.as_ref()).is_none_or(|spell| is_spell && spell.zone == Zone::Stack)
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
        && targeting.holds(pattern, controller, &identity))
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
    let targets = targeted(entry);
    let mut seen = BTreeSet::new();
    for draft in &entry.target_triggers {
        let (target, actor, is_spell) = match &draft.witness {
            TriggerEventWitness::BecameTarget {
                target,
                actor,
                is_spell,
                ..
            } => {
                let object = target.object;
                (TargetEntity::Object { object }, actor, is_spell)
            }
            TriggerEventWitness::PlayerBecameTarget {
                player,
                actor,
                is_spell,
                ..
            } => (TargetEntity::Player { player: *player }, actor, is_spell),
            _ => return Err("snapshot missing target announcement witness".into()),
        };
        if *actor != entry.controller
            || *is_spell != entry.kind.is_spell()
            || draft.controller != draft.source.controller
            || !targets.contains(&target)
            || !seen.insert((
                draft.source.object,
                draft.key,
                draft.ability,
                target,
                draft.repeat,
            ))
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
        // The draft's handles are captured with its binding, on publication.
        let roles = event_object_handle_roles(&*txn.effective_trigger(draft.key, draft.ability)?);
        txn.validate_trigger_witness(
            Some(draft.source.object),
            draft.key,
            draft.ability,
            draft.controller.into(),
            None,
            (&draft.witness, &roles, Some(&draft.source)),
        )?;
    }
    Ok(())
}
