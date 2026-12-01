//! Finite mode selection, independent target occurrences and intervening-if.
//! CR 601.2b-c, 603.3d/603.4/603.10a and 608.2a-b, pinned official rules:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Cond, CondSite, check_cond};
#[cfg(feature = "testkit")]
pub const SEEDS: &str = "dd3d4d96-1e88-49e1-8276-7f62c22ad91a";

/// CR 603.4: the audited intervening clause of a triggered ability, as the
/// condition it reads.
pub(super) fn intervening(definition: &TriggeredAbility) -> Result<Option<Cond>, String> {
    definition
        .condition
        .intervening_if()
        .map(|condition| {
            let site = CondSite::Trigger {
                pattern: definition.condition.pattern(),
            };
            check_cond(site, condition).map(|()| condition.clone())
        })
        .transpose()
        .map_err(|e| format!("unaudited intervening condition: {e}"))
}

/// What a trigger instance, pending or on the stack, carries for its
/// intervening condition.
pub(super) struct TriggerInstance<'a> {
    pub ability: EffectiveTriggerAbility,
    pub source: Option<ObjectId>,
    pub face: CardFace,
    pub controller: PlayerId,
    pub source_facts: Option<&'a ObjectBefore>,
    pub witness: &'a TriggerEventWitness,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
pub enum InterveningStage {
    Match { occurrence: TriggerOccurrenceId },
    ResolutionStart { stack_id: StackId },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerPlacementFailure {
    NoLegalTargets,
    NoModesChosen,
}

impl RulesTxn {
    pub(super) fn bound_player_target<'a>(
        &self,
        entry: &'a StackInstance,
        slot: usize,
    ) -> Option<&'a PlayerId> {
        entry.player_targets.get(slot)
    }
    pub(super) fn bound_damage_target<'a>(
        &self,
        entry: &'a StackInstance,
        slot: usize,
    ) -> Option<&'a TargetEntity> {
        entry.entity_targets.get(slot)
    }
    pub(super) fn bound_object_target<'a>(
        &self,
        entry: &'a StackInstance,
        slot: usize,
    ) -> Option<&'a ObjectId> {
        entry.targets.get(slot)
    }

    pub(super) fn bound_stack_target<'a>(
        &self,
        entry: &'a StackInstance,
        slot: usize,
    ) -> Option<&'a StackId> {
        entry.stack_targets.get(slot)
    }
    /// CR 603.4: the intervening condition of a trigger of any kind. Only
    /// a printed trigger has one; a follow-up or rule trigger has none.
    pub(super) fn trigger_condition(
        &self,
        ability: EffectiveTriggerAbility,
        source: Option<ObjectId>,
        face: CardFace,
    ) -> Result<Option<Cond>, String> {
        match ability {
            EffectiveTriggerAbility::Intrinsic { .. } => intervening(&*self.effective_trigger(
                source.ok_or("missing trigger source")?,
                face,
                ability,
            )?),
            EffectiveTriggerAbility::Followup { .. } | EffectiveTriggerAbility::Rule { .. } => {
                Ok(None)
            }
        }
    }

    // CR603.4 checks twice; CR608.2h/113.7a use current expected-zone
    // information or the last battlefield incarnation (CR400.7,110.5d).
    // The existing per-invocation ObjectBefore is refreshed at departure by
    // retain_source_lki, including taps AFTER collection. Its lifetime is
    // bounded by outstanding stack/pending entries, independent of tracing.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    pub(super) fn check_trigger_condition(
        &self,
        condition: &Cond,
        instance: &TriggerInstance<'_>,
        stage: TriggerStage,
    ) -> Result<ConditionEvidence, String> {
        if !self.is_live(instance.controller) {
            return Err("intervening condition requested after controller departure".into());
        }
        self.condition_evidence(&self.trigger_ctx(instance, stage)?, condition)
    }

    fn trigger_ctx<'a>(
        &'a self,
        instance: &TriggerInstance<'a>,
        stage: TriggerStage,
    ) -> Result<CondCtx<'a>, String> {
        Ok(CondCtx::Trigger(TriggerRead {
            controller: instance.controller,
            source: instance.source.ok_or("missing trigger source")?,
            last_known: instance
                .source_facts
                .ok_or("missing trigger source facts")?,
            witness: instance.witness,
            stage,
        }))
    }

    pub(crate) fn check_resolution_condition(
        &mut self,
        stack: &StackInstance,
    ) -> Result<Option<ConditionEvidence>, String> {
        let Some(instance) = stack.trigger_instance() else {
            return Ok(None);
        };
        let Some(condition) =
            self.trigger_condition(instance.ability, instance.source, instance.face)?
        else {
            return Ok(None);
        };
        let check =
            self.check_trigger_condition(&condition, &instance, TriggerStage::Resolution)?;
        self.record_event(Event::TriggerConditionChecked {
            source: stack.source_id()?,
            controller: stack.controller,
            ability: instance.ability,
            stage: InterveningStage::ResolutionStart { stack_id: stack.id },
            check: check.clone(),
        })?;
        Ok(Some(check))
    }

    pub(super) fn validate_choices_state(&self) -> Result<(), String> {
        if let Frame::Resolve { frame } | Frame::ResolutionChoice { frame, .. } =
            &self.state.rules.frame
        {
            self.validate_condition_cache(frame)?;
        }
        Ok(())
    }
    /// Snapshot validation: the resolving trigger's condition evidence is
    /// what its condition could have read as it began to resolve, and a
    /// failed check ends the resolution (CR 603.4).
    pub(crate) fn validate_condition_cache(&self, frame: &Resolving) -> Result<(), String> {
        let entry = self.entry(frame.stack_id)?;
        let invalid = || "invalid resolution condition cache".to_string();
        let instance = entry.trigger_instance();
        let expected = match &instance {
            Some(instance) => {
                self.trigger_condition(instance.ability, instance.source, instance.face)?
            }
            None => None,
        };
        match (expected, &frame.condition_check, instance) {
            (None, None, _) => Ok(()),
            (Some(condition), Some(check), Some(instance)) => {
                if !check.passed && frame.cursor != 0 {
                    return Err("snapshot progressed after failed intervening condition".into());
                }
                let ctx = self.trigger_ctx(&instance, TriggerStage::Resolution)?;
                self.validate_condition_evidence(&ctx, &condition, check)
                    .map_err(|_| invalid())
            }
            _ => Err(invalid()),
        }
    }
}

impl RulesTxn {
    /// Snapshot validation of a trigger instance's match evidence (CR 603.4):
    /// a trigger whose definition has a condition carries passing evidence
    /// that condition could have read. A trigger with no condition has no evidence.
    pub(super) fn validate_match_condition(
        &self,
        instance: &TriggerInstance<'_>,
        check: Option<&ConditionEvidence>,
    ) -> Result<(), String> {
        let invalid = || "invalid trigger match condition proof".to_string();
        let expected = self.trigger_condition(instance.ability, instance.source, instance.face)?;
        let (condition, check) = match (expected, check) {
            (None, None) => return Ok(()),
            (Some(condition), Some(check)) if check.passed => (condition, check),
            _ => return Err(invalid()),
        };
        let ctx = self.trigger_ctx(instance, TriggerStage::Match)?;
        self.validate_condition_evidence(&ctx, &condition, check)
            .map_err(|_| invalid())
    }
}
impl RulesTxn {
    pub(super) fn origin_programs<'a>(
        &'a self,
        origin: &EffectOrigin,
    ) -> Result<Vec<&'a SpellProgram>, String> {
        // CR 113.7a: the program of the face that created the effect.
        let d = self.face_definition(origin.source.card, origin.source_face)?;
        if let Some(index) = origin.activated_ability {
            return Ok(d
                .activated
                .get(index as usize)
                .ok_or("missing activated effect origin")?
                .programs()
                .collect());
        }
        let programs: Vec<_> = d
            .spell_programs()
            .chain(d.activated.iter().flat_map(|a| a.programs()))
            .chain(d.triggered.iter().flat_map(|a| a.programs()))
            .collect();
        // CR 603.7e, 603.12: a follow-up has the original source and its
        // own instruction cursor. Replay checks the actual invocation.
        let followups = programs.iter().filter_map(|program| {
            let Instruction::Kernel { node, .. } = program.instructions.last()?;
            node.resolution_followup().map(|(_, program)| program)
        });
        Ok(programs.iter().copied().chain(followups).collect())
    }
}
