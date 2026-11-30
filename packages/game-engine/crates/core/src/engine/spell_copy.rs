//! CR 111.13, 601.2, 608.2h, 702.144, 704.5d/e, 707.9b/f, 707.10/10f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Ref, Verb};
use tokens::TokenTemplate;

pub(super) fn program_copies_spell(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|step| matches!(step.verb(), Some(Verb::CopySpell { .. })))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyTarget {
    entity: TargetEntity,
    announced: Vec<Option<publish::StoredObjectHandle>>,
}

impl RulesTxn {
    pub(crate) fn is_spell_copy(&self, entry: &StackInstance) -> bool {
        let Some(source) = entry.source else {
            return false;
        };
        entry.kind.is_spell()
            && source.incarnation == 0
            && self.state.rules.tokens.get(&source.card).is_some_and(|identity|
                matches!(identity.spec, TokenTemplate::SpellCopy { stack_id, .. } if stack_id == entry.id))
    }

    pub(super) fn stack_entry_complete(&self, entry: &StackInstance) -> bool {
        entry.paid.as_ref() == Some(&entry.total_cost) || self.is_spell_copy(entry)
    }
}

impl RulesTxn {
    pub(super) fn copy_target_from_entry(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<CopyTarget>, String> {
        match entry.entity_targets.as_slice() {
            [] => match entry.player_targets.as_slice() {
                [] => Ok(None),
                [player] => Ok(Some(CopyTarget {
                    entity: TargetEntity::Player { player: *player },
                    announced: vec![None; 4],
                })),
                _ => Err("unsupported source spell player targets".into()),
            },
            [entity] => Ok(Some(CopyTarget {
                entity: *entity,
                announced: entry
                    .announced_entity_targets
                    .iter()
                    .map(|row| row[0].clone())
                    .collect(),
            })),
            _ => Err("unsupported source spell targets".into()),
        }
    }

    fn valid_frozen_copy_target(&self, target: &CopyTarget) -> bool {
        target.announced.len() == 4
            && match target.entity {
                TargetEntity::Player { player } => {
                    player.0 < 4 && target.announced.iter().all(Option::is_none)
                }
                TargetEntity::Object { object } => {
                    self.state.rules.cards.contains_key(&object.card)
                        && target.announced.iter().all(Option::is_some)
                }
            }
    }

    pub(super) fn validate_cast_copy_target(
        &self,
        cast: &triggers::CastOccurrence,
        copying_source: bool,
    ) -> Result<bool, String> {
        if !copying_source {
            return Ok(cast.copy_target.is_none());
        }
        let definition = self.copiable_definition(cast.spell.object)?;
        Ok(match &cast.copy_target {
            Some(target) => {
                definition
                    .spell
                    .as_ref()
                    .is_some_and(|spell| spell.targets.len() == 1)
                    && self.valid_frozen_copy_target(target)
                    && match target.entity {
                        TargetEntity::Player { .. } => cast.targets.is_empty(),
                        TargetEntity::Object { object } => cast.targets == [object],
                    }
            }
            None => {
                definition
                    .spell
                    .as_ref()
                    .is_some_and(|spell| spell.targets.is_empty())
                    && cast.targets.is_empty()
            }
        })
    }

    fn source_cast(&self, frame: &Resolving) -> Result<&triggers::CastOccurrence, String> {
        let trigger = self.entry(frame.stack_id)?;
        let StackKind::Triggered {
            witness: TriggerEventWitness::SpellCast { cast },
            ..
        } = &trigger.kind
        else {
            return Err("copy requires an exact source cast occurrence".into());
        };
        if Some(cast.spell.object) != trigger.source {
            return Err("copy requires the trigger's source cast".into());
        }
        Ok(cast)
    }

    fn spell_copy_parameters(&self, frame: &Resolving) -> Result<(u32, bool), String> {
        let entry = self.entry(frame.stack_id)?;
        let Some(Verb::CopySpell {
            what: Ref::Source,
            count,
            may_retarget,
        }) = self
            .program_for(entry)?
            .instructions
            .get(frame.cursor as usize)
            .and_then(Instruction::verb)
        else {
            return Err("missing spell copy instruction".into());
        };
        let count = self.kernel_amount(frame, count)?.max(Quantity::zero());
        Ok((
            count.to_u32().ok_or("spell copy count limit")?,
            *may_retarget,
        ))
    }

    pub(super) fn validate_copy_choice(
        &self,
        frame: &Resolving,
        selected: &[CopyTarget],
    ) -> Result<(), String> {
        let cast = self.source_cast(frame)?;
        let (count, may_retarget) = self.spell_copy_parameters(frame)?;
        if cast.copy_target.is_none()
            || !may_retarget
            || selected.len() >= count as usize
            || selected
                .iter()
                .any(|target| !self.valid_frozen_copy_target(target))
        {
            return Err("snapshot spell copy target choice invariant".into());
        }
        Ok(())
    }

    pub(super) fn copy_target_request(
        &self,
        frame: &Resolving,
        selected: usize,
    ) -> Result<Option<Decision<Rules>>, String> {
        let cast = self.source_cast(frame)?;
        let (count, may_retarget) = self.spell_copy_parameters(frame)?;
        if !may_retarget || !self.is_live(cast.caster) || selected >= count as usize {
            return Ok(None);
        }
        let target = cast
            .copy_target
            .as_ref()
            .ok_or("missing original copy target")?;
        let definition = self.copiable_definition(cast.spell.object)?;
        let characteristics = &definition.characteristics;
        let player_only = definition
            .spell
            .as_ref()
            .is_some_and(|program| program.targets[0].domain == TargetDomain::AnyPlayer);
        let mut candidates = Vec::new();
        let targets = self
            .live_players()
            .into_iter()
            .map(|player| TargetEntity::Player { player })
            .chain(
                self.state
                    .rules
                    .objects
                    .values()
                    .filter(|_| !player_only)
                    .map(|row| TargetEntity::Object { object: row.id }),
            );
        for candidate in targets {
            // CR 707.10c: declining retains the original target even if it
            // is now illegal. Every newly chosen target must be legal now.
            if candidate != target.entity
                && self.damage_target_legal(candidate, cast.caster, false, || {
                    Ok(std::borrow::Cow::Borrowed(characteristics))
                })?
            {
                candidates.push(match candidate {
                    TargetEntity::Player { player } => Candidate::Player { player },
                    TargetEntity::Object { object } => Candidate::Object { object },
                });
            }
        }
        Ok((!candidates.is_empty())
            .then(|| self.pick(cast.caster, Reason::ResolveEntityChoice, candidates, 0, 1)))
    }

    pub(super) fn copy_target_step(
        &mut self,
        frame: Resolving,
        mut selected: Vec<CopyTarget>,
    ) -> Result<(), String> {
        let cast = self.source_cast(&frame)?;
        let count = self.spell_copy_parameters(&frame)?.0 as usize;
        let original = cast
            .copy_target
            .clone()
            .ok_or("missing original copy target")?;
        if !self.is_live(cast.caster) {
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        }
        if self.copy_target_request(&frame, selected.len())?.is_some() {
            let pending = self
                .rules_mut()
                .pending
                .take()
                .ok_or("missing copy target choice")?;
            self.validate_pending(&pending)?;
            let chosen = match pending.entities()?.as_slice() {
                [] => original,
                [entity] => CopyTarget {
                    entity: *entity,
                    announced: match entity {
                        TargetEntity::Player { .. } => vec![None; 4],
                        TargetEntity::Object { object } => self
                            .capture_trigger_source_handles(*object)?
                            .into_iter()
                            .map(Some)
                            .collect(),
                    },
                },
                _ => return Err("invalid copy target selection".into()),
            };
            selected.push(chosen);
        } else {
            selected.resize(count, original);
        }
        if selected.len() < count {
            self.rules_mut().frame = Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::CopyTargets { selected },
            };
            return Ok(());
        }
        self.place_spell_copies(frame, &selected)
    }

    /// CR 707.10: the cast trigger retains the original choices
    /// after the physical spell has left the stack. The new spells do not cast.
    pub(super) fn begin_spell_copies(&mut self, frame: Resolving) -> Result<(), String> {
        let cast = self.source_cast(&frame)?;
        let has_target = cast.copy_target.is_some();
        let controller = cast.caster;
        let (count, may_retarget) = self.spell_copy_parameters(&frame)?;
        if count > 0 && self.is_live(controller) {
            self.check_token_capacity(count)?;
            self.check_stack_capacity(count as usize)?;
            self.preflight_stack_ids(u64::from(count))?;
            if may_retarget && has_target {
                self.rules_mut().frame = Frame::ResolutionChoice {
                    frame,
                    choice: ResolutionChoice::CopyTargets { selected: vec![] },
                };
                return Ok(());
            }
        }
        self.place_spell_copies(frame, &[])
    }

    fn place_spell_copies(
        &mut self,
        frame: Resolving,
        selected: &[CopyTarget],
    ) -> Result<(), String> {
        let cast = self.source_cast(&frame)?;
        let count = self.spell_copy_parameters(&frame)?.0;
        let original = cast.spell.object;
        let x = cast.x.clone();
        let controller = cast.caster;
        if !self.is_live(controller) {
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        }
        let original_target = cast.copy_target.clone();
        let definition = self.copiable_definition(original)?;
        if !definition.supports_cast_snapshot_copy() {
            return Err("unsupported source for spell copy".into());
        }
        let definition = definition.clone();
        let player_only = definition
            .spell
            .as_ref()
            .and_then(|program| program.targets.first())
            .is_some_and(|target| target.domain == TargetDomain::AnyPlayer);
        self.check_token_capacity(count)?;
        self.check_stack_capacity(count as usize)?;
        self.preflight_stack_ids(u64::from(count))?;
        let mut children = Vec::with_capacity(count as usize);
        for index in 0..count {
            let target = selected.get(index as usize).or(original_target.as_ref());
            let entity = target.map(|target| target.entity);
            let (players, entities, announced) = if player_only {
                let Some(TargetEntity::Player { player }) = entity else {
                    return Err("missing spell copy player target".into());
                };
                (vec![player], vec![], vec![])
            } else {
                let announced = target.map_or_else(Vec::new, |target| {
                    target
                        .announced
                        .iter()
                        .cloned()
                        .map(|handle| vec![handle])
                        .collect()
                });
                (vec![], entity.into_iter().collect(), announced)
            };
            let card = self.next_token_card()?;
            let id = StackId(self.state.rules.next_stack_id);
            self.rules_mut().next_stack_id += 1;
            let source = ObjectId {
                card,
                face: CardFace::Front,
                incarnation: 0,
            };
            self.insert_token_definition(
                card,
                controller,
                tokens::TokenIdentity {
                    source: original,
                    spec: TokenTemplate::SpellCopy {
                        original,
                        stack_id: id,
                    },
                    definition: tokens::token_copy_definition(&definition, card),
                },
            );
            let object = self.new_zone_object(
                source,
                controller,
                Zone::Stack,
                false,
                None,
                &Default::default(),
            );
            self.rules_mut().objects.insert(card, object);
            let effect_source_handles = self.capture_trigger_source_handles(source)?;
            let source_facts = Some(self.object_before(source)?);
            let entry = StackInstance {
                target_triggers: vec![],
                mode_mask: None,
                cost_lock: None,
                hybrid_colors: vec![],
                selected_additional_costs: None,
                x: x.clone(),
                death_controller: None,
                sacrificed: None,
                sacrificed_set: vec![],
                chosen_payment: vec![],
                effect_source_handles,
                source_facts,
                entity_targets: entities,
                announced_entity_targets: announced,
                stack_targets: vec![],
                announced_stack_targets: vec![],
                kind: StackKind::Spell,
                source_face: CardFace::Front,
                source_transforms: 0,
                player_targets: players,
                id,
                source: Some(source),
                controller,
                targets: vec![],
                announced_targets: vec![vec![]; 4],
                paid: None,
                mana_uncounterable: false,
                without_mana_cost: false,
                cast_children: vec![],
                departure: StackDeparture::Unchanged,
                total_cost: zero_mana_cost(),
                play_permission: None,
                cast_from: Zone::Stack,
            };
            self.rules_mut().stack.push(entry);
            children.push(id);
            if matches!(entity, Some(TargetEntity::Object { .. })) {
                self.stage_target_triggers()?;
                self.finish_target_triggers(id)?;
            }
        }
        // The checker admits this as the entire ability. Complete it in the
        // same step that placed the new spells above its stack entry.
        self.finish_ability_with_children(frame.stack_id, true, &children)
    }
}
