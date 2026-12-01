//! CR 111.13, 601.2, 608.2h, 702.144, 704.5d/e, 707.9b/f, 707.10/10f.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{Ref, Verb};
use tokens::TokenTemplate;

pub(super) fn copies_event_spell(program: &SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|Instruction::Kernel { node, .. }| {
            let mut copies = false;
            mtg_contracts::kir::visit_verbs(node, &mut |verb| {
                copies |= matches!(
                    verb,
                    Verb::CopySpell {
                        what: Ref::EventStackObject,
                        ..
                    }
                );
            });
            copies
        })
}

/// The choices copied under CR 707.10, including the object a resolution
/// can read from the original sacrifice cost. Cast and mana receipts belong
/// to the original invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpellAnnouncement {
    mode_mask: Option<u8>,
    x: Option<Quantity>,
    costs: Option<Vec<String>>,
    hybrid: Vec<HybridPayment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sacrificed: Option<Box<ObjectBefore>>,
    targets: Vec<CopyTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "snake_case", deny_unknown_fields)]
enum CopyTarget {
    Object {
        object: ObjectId,
        handles: Vec<publish::StoredObjectHandle>,
    },
    Player {
        player: PlayerId,
    },
    Entity {
        entity: TargetEntity,
        handles: Vec<Option<publish::StoredObjectHandle>>,
    },
    Stack {
        stack: StackId,
        handles: Vec<publish::HandleId<b's'>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyProgress {
    copier: PlayerId,
    selected: Vec<CopyTarget>,
}

struct Copies<'a> {
    original: ObjectId,
    original_face_down: bool,
    definition: &'a Definition,
    announcement: SpellAnnouncement,
    copier: PlayerId,
    count: u32,
    may_retarget: bool,
}

impl CopyTarget {
    fn candidate(&self) -> Candidate<Rules> {
        match *self {
            Self::Object { object, .. }
            | Self::Entity {
                entity: TargetEntity::Object { object },
                ..
            } => Candidate::Object { object },
            Self::Player { player }
            | Self::Entity {
                entity: TargetEntity::Player { player },
                ..
            } => Candidate::Player { player },
            Self::Stack { stack, .. } => Candidate::Stack { stack },
        }
    }

    fn apply(&self, entry: &mut StackInstance) {
        match self {
            Self::Object { object, handles } => {
                entry.targets.push(*object);
                for (row, handle) in entry.announced_targets.iter_mut().zip(handles) {
                    row.push(handle.clone());
                }
            }
            Self::Player { player } => entry.player_targets.push(*player),
            Self::Entity { entity, handles } => {
                entry.entity_targets.push(*entity);
                entry.announced_entity_targets.resize_with(4, Vec::new);
                for (row, handle) in entry.announced_entity_targets.iter_mut().zip(handles) {
                    row.push(handle.clone());
                }
            }
            Self::Stack { stack, handles } => {
                entry.stack_targets.push(*stack);
                entry.announced_stack_targets.resize_with(4, Vec::new);
                for (row, handle) in entry.announced_stack_targets.iter_mut().zip(handles) {
                    row.push(handle.clone());
                }
            }
        }
    }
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
    pub(super) fn freeze_spell_announcement(
        &self,
        entry: &StackInstance,
    ) -> Result<SpellAnnouncement, String> {
        fn column<T: Clone>(rows: &[Vec<T>], slot: usize) -> Result<Vec<T>, String> {
            if rows.len() != 4 {
                return Err("missing announced target handles".into());
            }
            rows.iter()
                .map(|row| {
                    row.get(slot)
                        .cloned()
                        .ok_or_else(|| "missing target slot handle".into())
                })
                .collect()
        }
        let mut targets = Vec::new();
        for (slot, &object) in entry.targets.iter().enumerate() {
            targets.push(CopyTarget::Object {
                object,
                handles: column(&entry.announced_targets, slot)?,
            });
        }
        for &player in &entry.player_targets {
            targets.push(CopyTarget::Player { player });
        }
        for (slot, &entity) in entry.entity_targets.iter().enumerate() {
            targets.push(CopyTarget::Entity {
                entity,
                handles: column(&entry.announced_entity_targets, slot)?,
            });
        }
        for (slot, &stack) in entry.stack_targets.iter().enumerate() {
            targets.push(CopyTarget::Stack {
                stack,
                handles: column(&entry.announced_stack_targets, slot)?,
            });
        }
        Ok(SpellAnnouncement {
            mode_mask: entry.mode_mask,
            x: entry.x.clone(),
            costs: entry.selected_additional_costs.clone(),
            hybrid: entry.hybrid_colors.clone(),
            sacrificed: self
                .program_for(entry)?
                .printed_sacrifice()
                .and(entry.sacrificed.as_ref())
                .map(|fact| Box::new(fact.clone())),
            targets,
        })
    }

    pub(super) fn validate_frozen_announcement(
        &self,
        cast: &CastOccurrence,
        needed: bool,
    ) -> Result<bool, String> {
        let Some(announcement) = &cast.announcement else {
            return Ok(!needed);
        };
        if !needed || announcement.x != cast.x {
            return Ok(false);
        }
        let Some(receipt) = self.state.rules.history.cast(cast.stack_id) else {
            return Ok(false);
        };
        if receipt.announcement_sha256.as_ref() != Some(&mtg_contracts::digest(announcement)?) {
            return Ok(false);
        }
        if let Some(live) = self
            .state
            .rules
            .stack
            .iter()
            .find(|entry| entry.id == cast.stack_id)
        {
            return Ok(live.source == Some(cast.spell.object)
                && self.freeze_spell_announcement(live)? == *announcement);
        }
        let definition = self.fact_definition(
            cast.spell.object,
            cast.spell.transforms,
            cast.spell.face_down,
        )?;
        let program = state::spell_program(
            definition,
            announcement.mode_mask,
            announcement.costs.as_deref(),
        )?;
        let mut mana_value = definition.characteristics.printed_mana_value();
        if let Some(x) = &announcement.x {
            mana_value.add(x);
        }
        if mana_value != receipt.mana_value
            || announcement.x.is_some() != definition.x_mana_cost
            || announcement.mode_mask.is_some() != definition.modal_spell.is_some()
            || announcement.costs.as_deref().unwrap_or_default() != receipt.paid_costs
            || announcement.sacrificed.is_some() != program.printed_sacrifice().is_some()
        {
            return Ok(false);
        }
        if let Some((fact, cost)) = announcement
            .sacrificed
            .as_ref()
            .zip(program.printed_sacrifice())
        {
            self.validate_sacrificed_fact(fact, &cost.filter)?;
            if fact.controller != cast.caster {
                return Ok(false);
            }
        }
        let objects = announcement
            .targets
            .iter()
            .filter_map(|target| match target.candidate() {
                Candidate::Object { object } => Some(object),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        Ok(objects.into_iter().eq(cast.targets.iter().copied())
            && self.valid_copy_targets(program, announcement, cast.stack_id))
    }

    fn valid_copy_targets(
        &self,
        program: &SpellProgram,
        announcement: &SpellAnnouncement,
        upper_stack: StackId,
    ) -> bool {
        use mtg_contracts::kir::VariableTargetCount;
        let targets = &announcement.targets;
        let count = targets.len();
        let count_valid = match program.variable_target_count() {
            Some(VariableTargetCount::Any) => true,
            Some(VariableTargetCount::ExactlyX) => announcement
                .x
                .as_ref()
                .and_then(Quantity::to_u32)
                .is_some_and(|x| count == x as usize),
            Some(VariableTargetCount::UpToX) => announcement
                .x
                .as_ref()
                .is_some_and(|x| x.to_u32().is_none_or(|x| count <= x as usize)),
            None => (program.minimum_target_count()..=program.targets.len()).contains(&count),
        };
        count_valid
            && targets.iter().enumerate().all(|(slot, target)| {
                let Some(spec) = copy_spec(program, slot) else {
                    return false;
                };
                self.valid_copy_target(target, spec, upper_stack)
                    && targets[..slot].iter().enumerate().all(|(other, prior)| {
                        !distinct_slots(program, slot, other)
                            || target.candidate() != prior.candidate()
                    })
            })
    }

    fn valid_copy_target(
        &self,
        target: &CopyTarget,
        spec: &TargetSpec,
        upper_stack: StackId,
    ) -> bool {
        let known_object = |object: ObjectId| self.state.rules.cards.contains_key(&object.card);
        match target {
            CopyTarget::Object { object, handles } => {
                !matches!(
                    spec.domain,
                    TargetDomain::AnyPlayer
                        | TargetDomain::OpponentPlayer
                        | TargetDomain::AnyDamageTarget
                        | TargetDomain::PlayerOrPlaneswalker
                        | TargetDomain::Stack { .. }
                ) && handles.len() == 4
                    && known_object(*object)
            }
            CopyTarget::Player { player } => {
                matches!(
                    spec.domain,
                    TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
                ) && player.0 < 4
            }
            CopyTarget::Entity { entity, handles } => {
                matches!(
                    spec.domain,
                    TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker
                ) && handles.len() == 4
                    && match *entity {
                        TargetEntity::Player { player } => {
                            player.0 < 4 && handles.iter().all(Option::is_none)
                        }
                        TargetEntity::Object { object } => {
                            known_object(object) && handles.iter().all(Option::is_some)
                        }
                    }
            }
            CopyTarget::Stack { stack, handles } => {
                matches!(spec.domain, TargetDomain::Stack { .. })
                    && *stack < upper_stack
                    && handles.len() == 4
            }
        }
    }

    fn copy_plan(&self, frame: &Resolving) -> Result<Option<Copies<'_>>, String> {
        let (node, _) = self.resolving_node(frame)?;
        let Some(Verb::CopySpell {
            what,
            copier,
            count,
            may_retarget,
        }) = node.verb()
        else {
            return Err("missing spell copy instruction".into());
        };
        let Some(copier) = self.spell_copier(frame, copier)? else {
            return Ok(None);
        };
        let count = self
            .kernel_amount(frame, count)?
            .max(Quantity::zero())
            .to_u32()
            .ok_or("spell copy count limit")?;
        if count == 0 || !self.is_live(copier) {
            return Ok(None);
        }
        let operand = self.stack_operand(frame, *what)?;
        let (original, original_face_down, definition, announcement) =
            if let Some(cast) = operand.event_cast {
                (
                    cast.spell.object,
                    cast.spell.face_down,
                    self.fact_definition(
                        cast.spell.object,
                        cast.spell.transforms,
                        cast.spell.face_down,
                    )?,
                    cast.announcement
                        .clone()
                        .ok_or("missing frozen spell announcement")?,
                )
            } else if let Some(live) =
                self.live_stack_operand(&operand, self.entry(frame.stack_id)?.controller)
            {
                if !live.kind.is_spell() {
                    return Err("spell copy operand is an ability".into());
                }
                let original = live.source_id()?;
                (
                    original,
                    self.is_face_down(original),
                    self.stack_definition(live)?,
                    self.freeze_spell_announcement(live)?,
                )
            } else {
                return Ok(None);
            };
        Ok(Some(Copies {
            original,
            original_face_down,
            definition,
            announcement,
            copier,
            count,
            may_retarget: *may_retarget,
        }))
    }

    pub(super) fn copy_operand_present(
        &self,
        frame: &Resolving,
        what: Ref,
    ) -> Result<bool, String> {
        let operand = self.stack_operand(frame, what)?;
        Ok(operand.event_cast.is_some()
            || self
                .live_stack_operand(&operand, self.entry(frame.stack_id)?.controller)
                .is_some())
    }

    fn spell_copier(
        &self,
        frame: &Resolving,
        copier: &mtg_contracts::kir::PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        if let Some(link) = frame.procedure {
            return self.procedure_player(link, copier);
        }
        Ok(match self.kernel_players(frame, copier)? {
            kir::Players::One(player) => Some(player),
            kir::Players::Nobody => None,
            kir::Players::EachOpponent => return Err("copy needs one copier".into()),
        })
    }

    pub(super) fn validate_copy_choice(
        &self,
        frame: &Resolving,
        progress: &CopyProgress,
    ) -> Result<(), String> {
        if frame.procedure.is_some() {
            self.validate_procedure_owner(frame)?;
        }
        let Some(copy) = self.copy_plan(frame)? else {
            // CR 800.4a: a concession can remove the chooser or the stack
            // operand while the choice is suspended.
            let (node, _) = self.resolving_node(frame)?;
            let Some(Verb::CopySpell {
                what,
                copier,
                may_retarget: true,
                ..
            }) = node.verb()
            else {
                return Err("missing spell copy instruction".into());
            };
            return if self.spell_copier(frame, copier)? == Some(progress.copier)
                && (!self.is_live(progress.copier) || !self.copy_operand_present(frame, *what)?)
            {
                Ok(())
            } else {
                Err("missing spell copy plan".into())
            };
        };
        let program = copy.program()?;
        let n = copy.announcement.targets.len();
        if copy.copier != progress.copier
            || !copy.may_retarget
            || n == 0
            || progress.selected.len() >= n.saturating_mul(copy.count as usize)
            || (constrained(program) && !progress.selected.len().is_multiple_of(n))
            || progress.selected.chunks(n).any(|targets| {
                targets.iter().enumerate().any(|(slot, target)| {
                    targets[..slot].iter().enumerate().any(|(other, prior)| {
                        distinct_slots(program, slot, other)
                            && prior.candidate() == target.candidate()
                    })
                })
            })
            || progress.selected.iter().enumerate().any(|(index, target)| {
                !copy_spec(program, index % n).is_some_and(|spec| {
                    self.valid_copy_target(target, spec, StackId(self.state.rules.next_stack_id))
                })
            })
        {
            return Err("snapshot spell copy target choice invariant".into());
        }
        Ok(())
    }

    /// CR 115.7d, 707.10c: choose a final set of different targets
    /// together when the printed slots constrain one another. An old
    /// target is always an option, including an illegal one.
    pub(super) fn copy_target_request(
        &self,
        frame: &Resolving,
        progress: &CopyProgress,
    ) -> Result<Option<Decision<Rules>>, String> {
        let Some(copy) = self.copy_plan(frame)? else {
            return Ok(None);
        };
        let program = copy.program()?;
        let n = copy.announcement.targets.len();
        if n == 0 {
            return Err("missing copy target slots".into());
        }
        if constrained(program) && n > 1 {
            let mut candidates = Vec::new();
            let mut slots = Vec::new();
            let mut rules = Vec::new();
            let mut changes = false;
            for (index, target) in copy.announcement.targets.iter().enumerate() {
                let original = target.candidate();
                let mut choices = self.copy_slot_candidates(&copy, program, index)?;
                changes |= !choices.is_empty();
                choices.push(original);
                let allowed = choices
                    .into_iter()
                    .map(|choice| {
                        let at = candidates
                            .iter()
                            .position(|candidate| *candidate == choice)
                            .unwrap_or_else(|| {
                                candidates.push(choice);
                                candidates.len() - 1
                            });
                        at as u32
                    })
                    .collect();
                slots.push(Slot {
                    role: SlotRole::Target { spec: index as u32 },
                    subject: None,
                    allowed,
                    min: 1,
                    max: 1,
                    repeat: false,
                });
                for other in 0..index {
                    if distinct_slots(program, index, other) {
                        rules.push(JointRule::Distinct {
                            slots: vec![other as u32, index as u32],
                        });
                    }
                }
            }
            return Ok(changes.then(|| {
                self.decision(
                    copy.copier,
                    Reason::ResolveEntityChoice,
                    candidates,
                    Shape::Pick { slots, rules },
                )
            }));
        }
        let slot = progress.selected.len() % n;
        let candidates = self.copy_slot_candidates(&copy, program, slot)?;
        Ok((!candidates.is_empty())
            .then(|| self.pick(copy.copier, Reason::ResolveEntityChoice, candidates, 0, 1)))
    }

    fn copy_slot_candidates(
        &self,
        copy: &Copies<'_>,
        program: &SpellProgram,
        slot: usize,
    ) -> Result<Vec<Candidate<Rules>>, String> {
        let spec = copy_spec(program, slot).ok_or("missing copy target spec")?;
        let original = copy.announcement.targets[slot].candidate();
        let mut candidates = Vec::new();
        match copy.announcement.targets[slot] {
            CopyTarget::Player { .. } => {
                candidates.extend(
                    self.eligible_players(&spec.domain, copy.copier)
                        .into_iter()
                        .map(|player| Candidate::Player { player }),
                );
            }
            CopyTarget::Entity { .. } => {
                candidates.extend(
                    self.live_players()
                        .into_iter()
                        .map(|player| Candidate::Player { player }),
                );
                for row in self.state.rules.objects.values() {
                    let object = row.id;
                    if self.damage_target_legal(
                        TargetEntity::Object { object },
                        copy.copier,
                        spec.domain == TargetDomain::PlayerOrPlaneswalker,
                        || Ok(std::borrow::Cow::Borrowed(&copy.definition.characteristics)),
                    )? {
                        candidates.push(Candidate::Object { object });
                    }
                }
            }
            CopyTarget::Object { .. } => {
                for row in self.state.rules.objects.values() {
                    if self.object_target_legal_by(
                        row.id,
                        copy.copier,
                        &copy.definition.characteristics,
                        None,
                        spec,
                        XBound::Entry(copy.announcement.x.as_ref()),
                    )? {
                        candidates.push(Candidate::Object { object: row.id });
                    }
                }
            }
            CopyTarget::Stack { .. } => {
                candidates.extend(
                    self.eligible_stack_targets_for(spec, copy.copier, None)
                        .into_iter()
                        .map(|stack| Candidate::Stack { stack }),
                );
            }
        }
        // CR 707.10c: do not require the original target to be legal now.
        candidates.retain(|candidate| *candidate != original);
        Ok(candidates)
    }

    fn changed_copy_target(
        &mut self,
        original: CopyTarget,
        candidate: Option<&Candidate<Rules>>,
    ) -> Result<CopyTarget, String> {
        let Some(candidate) = candidate.filter(|candidate| **candidate != original.candidate())
        else {
            return Ok(original);
        };
        match (original, candidate) {
            (CopyTarget::Player { .. }, Candidate::Player { player }) => {
                Ok(CopyTarget::Player { player: *player })
            }
            (CopyTarget::Entity { .. }, Candidate::Player { player }) => Ok(CopyTarget::Entity {
                entity: TargetEntity::Player { player: *player },
                handles: vec![None; 4],
            }),
            (CopyTarget::Entity { .. }, Candidate::Object { object }) => Ok(CopyTarget::Entity {
                entity: TargetEntity::Object { object: *object },
                handles: self
                    .capture_trigger_source_handles(*object)?
                    .into_iter()
                    .map(Some)
                    .collect(),
            }),
            (CopyTarget::Object { .. }, Candidate::Object { object }) => Ok(CopyTarget::Object {
                object: *object,
                handles: self.capture_trigger_source_handles(*object)?,
            }),
            (CopyTarget::Stack { .. }, Candidate::Stack { stack }) => Ok(CopyTarget::Stack {
                stack: *stack,
                handles: (0..4)
                    .map(|p| self.stack_handle_id(PlayerId(p), *stack).cloned())
                    .collect::<Result<_, _>>()?,
            }),
            _ => Err("invalid copy target".into()),
        }
    }

    pub(super) fn copy_target_step(
        &mut self,
        frame: Resolving,
        mut progress: CopyProgress,
    ) -> Result<(), String> {
        let Some(copy) = self.copy_plan(&frame)? else {
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        };
        let n = copy.announcement.targets.len();
        if n == 0 {
            return Err("missing copy target slots".into());
        }
        let total = n
            .checked_mul(copy.count as usize)
            .ok_or("copy target resource limit")?;
        let slot = progress.selected.len() % n;
        let originals = if n > 1 && constrained(copy.program()?) {
            copy.announcement.targets
        } else {
            vec![copy.announcement.targets[slot].clone()]
        };
        if self.copy_target_request(&frame, &progress)?.is_some() {
            let pending = self
                .rules_mut()
                .pending
                .take()
                .ok_or("missing copy target choice")?;
            self.validate_pending(&pending)?;
            let Answer::Pick { picks } = &pending.answer else {
                return Err("expected copy target picks".into());
            };
            if picks.len() != originals.len() {
                return Err("incorrect copy target slot count".into());
            }
            for (original, pick) in originals.into_iter().zip(picks) {
                let candidate = match pick.as_slice() {
                    [] => None,
                    [index] => Some(pending.decision.candidate(*index)?),
                    _ => return Err("too many replacement targets for slot".into()),
                };
                progress
                    .selected
                    .push(self.changed_copy_target(original, candidate)?);
            }
        } else {
            progress.selected.extend(originals);
        }
        if progress.selected.len() < total {
            self.rules_mut().frame = Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::CopyTargets { progress },
            };
            return Ok(());
        }
        self.place_spell_copies(frame, &progress.selected)
    }

    pub(super) fn begin_spell_copies(&mut self, frame: Resolving) -> Result<(), String> {
        let Some(copy) = self.copy_plan(&frame)? else {
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        };
        let count = copy.count;
        let chooser =
            (copy.may_retarget && !copy.announcement.targets.is_empty()).then_some(copy.copier);
        self.check_token_capacity(count)?;
        self.check_stack_capacity(count as usize)?;
        self.preflight_stack_ids(u64::from(count))?;
        if let Some(copier) = chooser {
            let progress = CopyProgress {
                copier,
                selected: vec![],
            };
            self.rules_mut().frame = Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::CopyTargets { progress },
            };
            Ok(())
        } else {
            self.place_spell_copies(frame, &[])
        }
    }

    fn place_spell_copies(
        &mut self,
        frame: Resolving,
        selected: &[CopyTarget],
    ) -> Result<(), String> {
        let Some(Copies {
            original,
            original_face_down,
            announcement,
            copier: controller,
            count,
            ..
        }) = self.copy_plan(&frame)?
        else {
            return self.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
        };
        let (definition, face) = self.spell_copy_definition(original, original_face_down)?;
        let definition = definition.clone();
        self.check_token_capacity(count)?;
        self.check_stack_capacity(count as usize)?;
        self.preflight_stack_ids(u64::from(count))?;
        let mut children = Vec::with_capacity(count as usize);
        for index in 0..count {
            let card = self.next_token_card()?;
            let id = StackId(self.state.rules.next_stack_id);
            self.rules_mut().next_stack_id += 1;
            let source = ObjectId {
                card,
                face,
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
                        original_face_down,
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
            let mut entry = StackInstance {
                target_triggers: vec![],
                mode_mask: announcement.mode_mask,
                cost_lock: None,
                hybrid_colors: announcement.hybrid.clone(),
                selected_additional_costs: announcement.costs.clone(),
                x: announcement.x.clone(),
                death_controller: None,
                sacrificed: announcement.sacrificed.as_deref().cloned(),
                sacrificed_set: vec![],
                chosen_payment: vec![],
                effect_source_handles,
                source_facts,
                entity_targets: vec![],
                announced_entity_targets: vec![],
                stack_targets: vec![],
                announced_stack_targets: vec![],
                kind: StackKind::Spell,
                source_face: CardFace::Front,
                source_transforms: 0,
                player_targets: vec![],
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
            let targets = if selected.is_empty() {
                announcement.targets.as_slice()
            } else {
                let n = announcement.targets.len();
                &selected[index as usize * n..(index as usize + 1) * n]
            };
            for target in targets {
                target.apply(&mut entry);
            }
            self.rules_mut().stack.push(entry);
            self.stage_target_triggers()?;
            self.finish_target_triggers(id)?;
            children.push(id);
        }
        let rules = self.rules_mut();
        rules
            .stack
            .iter_mut()
            .chain(rules.detached.values_mut())
            .find(|entry| entry.id == frame.stack_id)
            .ok_or("missing resolving copy owner")?
            .cast_children
            .extend(children);
        self.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
    }
}

impl Copies<'_> {
    fn program(&self) -> Result<&SpellProgram, String> {
        state::spell_program(
            self.definition,
            self.announcement.mode_mask,
            self.announcement.costs.as_deref(),
        )
    }
}

fn copy_spec(program: &SpellProgram, slot: usize) -> Option<&TargetSpec> {
    program.targets.get(slot).or_else(|| {
        program
            .variable_target_count()
            .and_then(|_| program.targets.first())
    })
}

fn distinct_slots(program: &SpellProgram, slot: usize, other: usize) -> bool {
    program.target_group().is_some()
        || program.variable_target_count().is_some()
        || program.targets[slot.max(other)]
            .announcement
            .distinct_from
            .contains(&(slot.min(other) as u32))
}

fn constrained(program: &SpellProgram) -> bool {
    program.target_group().is_some()
        || program.variable_target_count().is_some()
        || program
            .targets
            .iter()
            .any(|spec| !spec.announcement.distinct_from.is_empty())
}
