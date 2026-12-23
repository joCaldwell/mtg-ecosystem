//! Copy-plan construction, copy target choice offers, validation, and stepping.
use mtg_contracts::{
    Definition, SpellProgram, TargetDomain, TargetSpec,
    kir::{Ref, RetargetMode, Verb},
};

use super::announcement::{capture_target, check_tuple_domains, freeze_target_tuple};
use super::{AnnouncedTarget, Copied, Copies, CopyProgress, updates_for};
use crate::engine::{
    Answer, Candidate, Decision, Frame, InstructionOutcome, JointRule, ObjectId, PlayerId,
    Quantity, Reason, ResolutionChoice, Resolving, Rules, RulesTxn, Shape, Slot, SlotRole, StackId,
    StackInstance, StackKind, TargetEntity, TargetRoute, XBound, choices, modal, removal,
};

impl RulesTxn {
    #[inline]
    pub(super) fn copy_plan(&self, frame: &Resolving) -> Result<Option<Copies<'_>>, String> {
        copy_plan(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn copy_operand_present(
        &self,
        frame: &Resolving,
        what: Ref,
    ) -> Result<bool, String> {
        copy_operand_present(self, frame, what)
    }

    #[inline]
    fn spell_copier(
        &self,
        frame: &Resolving,
        copier: &mtg_contracts::kir::PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        spell_copier(self, frame, copier)
    }

    #[inline]
    pub(in crate::engine) fn validate_copy_choice(
        &self,
        frame: &Resolving,
        progress: &CopyProgress,
    ) -> Result<(), String> {
        validate_copy_choice(self, frame, progress)
    }

    /// CR 115.7d, 707.10c: choose a final set of different targets
    /// together when the printed slots constrain one another. An old
    /// target is always an option, including an illegal one.
    #[inline]
    pub(in crate::engine) fn copy_target_request(
        &self,
        frame: &Resolving,
        progress: &CopyProgress,
    ) -> Result<Option<Decision<Rules>>, String> {
        copy_target_request(self, frame, progress)
    }

    #[inline]
    fn copy_slot_candidates(
        &self,
        copy: &Copies<'_>,
        program: &SpellProgram,
        slot: usize,
    ) -> Result<Vec<Candidate<Rules>>, String> {
        copy_slot_candidates(self, copy, program, slot)
    }

    #[inline]
    pub(super) fn changed_target(
        &mut self,
        original: AnnouncedTarget,
        candidate: Option<&Candidate<Rules>>,
        mixed: bool,
    ) -> Result<AnnouncedTarget, String> {
        changed_target(self, original, candidate, mixed)
    }

    #[inline]
    pub(in crate::engine) fn copy_target_step(
        &mut self,
        frame: Resolving,
        progress: CopyProgress,
    ) -> Result<(), String> {
        copy_target_step(self, frame, progress)
    }
}

fn copy_plan<'txn>(txn: &'txn RulesTxn, frame: &Resolving) -> Result<Option<Copies<'txn>>, String> {
    let (node, _) = txn.resolving_node(frame)?;
    let Some(Verb::CopyStackObject {
        what,
        copier,
        count,
        may_retarget,
    }) = node.verb()
    else {
        return Err("missing spell copy instruction".into());
    };
    let Some(copier) = txn.spell_copier(frame, copier)? else {
        return Ok(None);
    };
    let count = txn
        .kernel_amount(frame, count)?
        .max(Quantity::zero())
        .to_u32()
        .ok_or("spell copy count limit")?;
    if count == 0 || !txn.is_live(copier) {
        return Ok(None);
    }
    let operand = txn.stack_operand(frame, *what)?;
    let (copied, announcement) = if let Some(cast) = operand.event_cast {
        let mut announcement = cast
            .announcement
            .clone()
            .ok_or("missing frozen spell announcement")?;
        if let Some(live) = txn.live_stack_operand(&operand, cast.caster) {
            announcement.targets = freeze_target_tuple(live, txn.program_for(live)?)?;
            (announcement.declaration.target_players).clone_from(&live.declaration.target_players);
        } else if let Some((_, update)) = updates_for(txn, cast.stack_id).next_back() {
            announcement.targets.clone_from(&update.after);
        }
        (
            Copied::Spell {
                original: cast.spell.object,
                face_down: cast.spell.face_down.is_some(),
                definition: txn.fact_definition(&cast.spell)?,
            },
            announcement,
        )
    } else if let Some(live) =
        txn.live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
    {
        let copied = match live.kind {
            StackKind::Spell => {
                let original = live.source_id()?;
                Copied::Spell {
                    original,
                    face_down: txn.is_face_down(original),
                    definition: txn.stack_definition(live)?,
                }
            }
            StackKind::Triggered { .. } | StackKind::Activated { .. } => Copied::Ability {
                entry: live,
                program: txn.program_for(live)?,
                characteristics: txn.targeting_characteristics(live)?,
            },
            StackKind::Replacement { .. } => return Err("a replacement is not on the stack".into()),
        };
        (copied, txn.freeze_spell_announcement(live)?)
    } else {
        return Ok(None);
    };
    let copy = Copies {
        copied,
        announcement,
        copier,
        count,
        may_retarget: *may_retarget,
    };
    check_tuple_domains(copy.program()?)?;
    Ok(Some(copy))
}

fn copy_operand_present(txn: &RulesTxn, frame: &Resolving, what: Ref) -> Result<bool, String> {
    let operand = txn.stack_operand(frame, what)?;
    Ok(operand.event_cast.is_some()
        || txn
            .live_stack_operand(&operand, txn.entry(frame.stack_id)?.controller)
            .is_some())
}

fn spell_copier(
    txn: &RulesTxn,
    frame: &Resolving,
    copier: &mtg_contracts::kir::PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    if let Some(link) = frame.procedure {
        return txn.procedure_player(link, copier);
    }
    Ok(match txn.kernel_players(frame, copier)?.as_slice() {
        [player] => Some(*player),
        [] => None,
        _ => return Err("copy needs one copier".into()),
    })
}

fn validate_copy_choice(
    txn: &RulesTxn,
    frame: &Resolving,
    progress: &CopyProgress,
) -> Result<(), String> {
    if frame.procedure.is_some() {
        txn.validate_procedure_owner(frame)?;
    }
    let Some(copy) = txn.copy_plan(frame)? else {
        // CR 800.4a: a concession can remove the chooser or the stack
        // operand while the choice is suspended.
        let (node, _) = txn.resolving_node(frame)?;
        let Some(Verb::CopyStackObject {
            what,
            copier,
            may_retarget: true,
            ..
        }) = node.verb()
        else {
            return Err("missing spell copy instruction".into());
        };
        return if txn.spell_copier(frame, copier)? == Some(progress.copier)
            && (!txn.is_live(progress.copier) || !txn.copy_operand_present(frame, *what)?)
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
                    distinct_slots(program, slot, other) && prior.candidate() == target.candidate()
                })
            })
        })
        || progress.selected.iter().enumerate().any(|(index, target)| {
            !target_spec_at(program, index % n, n).is_some_and(|spec| {
                txn.valid_tuple_target(
                    target,
                    spec,
                    StackId(txn.state.rules.next_stack_id),
                    program.uses_mixed_entity_targets(),
                )
            })
        })
    {
        return Err("snapshot spell copy target choice invariant".into());
    }
    Ok(())
}

/// CR 707.10: what a copy-target choice copies, read from the copy plan
/// rather than the live original, which may have left the stack.
pub(in crate::engine) enum CopiedSpell<'a> {
    Spell {
        definition: &'a Definition,
        face_down: bool,
    },
    AbilitySource(ObjectId),
}

/// The spell, or the ability's source, a copy-target choice copies; none
/// for a retarget.
pub(in crate::engine) fn copied_spell<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
    choice: &ResolutionChoice,
) -> Option<CopiedSpell<'txn>> {
    let ResolutionChoice::CopyTargets { .. } = choice else {
        return None;
    };
    match txn.copy_plan(frame).ok()??.copied {
        Copied::Spell {
            definition,
            face_down,
            ..
        } => Some(CopiedSpell::Spell {
            definition,
            face_down,
        }),
        Copied::Ability { entry, .. } => entry.source_id().ok().map(CopiedSpell::AbilitySource),
    }
}

/// An old target with the printed line of the mode it was chosen for.
type OriginalSlot = (Candidate<Rules>, Option<String>);

/// CR 115.7, 707.10. Use the same frozen tuple and cursor as the pending offer.
/// An unconstrained copy asks for one occurrence at a time. Each target comes
/// with the printed line of the mode it was chosen for (CR 700.2c), if any.
pub(in crate::engine) fn original_targets(
    txn: &RulesTxn,
    frame: &Resolving,
    choice: &ResolutionChoice,
) -> Result<Vec<OriginalSlot>, String> {
    match choice {
        ResolutionChoice::MergePlace => Ok(vec![]),
        ResolutionChoice::Retarget { affected } => {
            let entry = txn.entry(*affected)?;
            let program = txn.program_for(entry)?;
            let targets = freeze_target_tuple(entry, program)?;
            let modes = txn.announced_modes(entry);
            Ok(with_modes(program, &targets, 0..targets.len(), modes))
        }
        ResolutionChoice::CopyTargets { progress } => {
            let copy = txn.copy_plan(frame)?.ok_or("missing copy plan")?;
            let program = copy.program()?;
            let targets = &copy.announcement.targets;
            let asked = if !constrained(program) || targets.len() <= 1 {
                let slot = progress
                    .selected
                    .len()
                    .checked_rem(targets.len())
                    .ok_or("missing copy target")?;
                slot..slot + 1
            } else {
                0..targets.len()
            };
            Ok(with_modes(program, targets, asked, copy.modes(txn)))
        }
    }
}

/// The `asked` slots of `targets`, each with its mode's line. Modes that
/// cannot be read leave out only the line.
fn with_modes(
    program: &SpellProgram,
    targets: &[AnnouncedTarget],
    asked: std::ops::Range<usize>,
    modes: Result<Option<modal::AnnouncedModes>, String>,
) -> Vec<OriginalSlot> {
    let labels = modes.ok().flatten().map_or(vec![], |(_, labels)| labels);
    asked
        .map(|slot| {
            let mode = target_spec_at(program, slot, targets.len()).and_then(|spec| spec.mode);
            (
                targets[slot].candidate(),
                mode.and_then(|mode| labels.get(usize::from(mode)).cloned()),
            )
        })
        .collect()
}

fn copy_target_request(
    txn: &RulesTxn,
    frame: &Resolving,
    progress: &CopyProgress,
) -> Result<Option<Decision<Rules>>, String> {
    let Some(copy) = txn.copy_plan(frame)? else {
        return Ok(None);
    };
    let program = copy.program()?;
    let n = copy.announcement.targets.len();
    if n == 0 {
        return Err("missing copy target slots".into());
    }
    if constrained(program) && n > 1 {
        let options = (0..n)
            .map(|index| txn.copy_slot_candidates(&copy, program, index))
            .collect::<Result<Vec<_>, _>>()?;
        return if options.iter().any(|choices| !choices.is_empty()) {
            Ok(Some(tuple_offer(
                txn,
                copy.copier,
                program,
                &copy.announcement.targets,
                options,
                RetargetMode::ChooseNew,
            )?))
        } else {
            Ok(None)
        };
    }
    let slot = progress.selected.len() % n;
    let candidates = txn.copy_slot_candidates(&copy, program, slot)?;
    Ok((!candidates.is_empty())
        .then(|| txn.pick(copy.copier, Reason::ResolveEntityChoice, candidates, 0, 1)))
}

pub(super) fn tuple_offer(
    txn: &RulesTxn,
    chooser: PlayerId,
    program: &SpellProgram,
    original: &[AnnouncedTarget],
    options: Vec<Vec<Candidate<Rules>>>,
    mode: RetargetMode,
) -> Result<Decision<Rules>, String> {
    let mut candidates = Vec::new();
    let mut slots = Vec::new();
    let mut rules = Vec::new();
    for (index, (old, mut choices)) in original.iter().zip(options.iter().cloned()).enumerate() {
        let old = old.candidate();
        let keep = mode == RetargetMode::ChooseNew;
        let optional = keep && txn.viewer_candidate(chooser, old.clone()).is_err();
        if optional && options.iter().any(|choices| choices.contains(&old)) {
            return Err("a legal alternative has no permitted target handle".into());
        }
        if keep && !optional {
            choices.push(old);
        }
        let allowed = choices
            .into_iter()
            .map(|choice| {
                let index = candidates
                    .iter()
                    .position(|candidate| *candidate == choice)
                    .unwrap_or_else(|| {
                        candidates.push(choice);
                        candidates.len() - 1
                    });
                index as u32
            })
            .collect();
        slots.push(Slot {
            role: SlotRole::Target { spec: index as u32 },
            subject: None,
            allowed,
            min: u32::from(!optional),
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
    Ok(txn.decision(
        chooser,
        Reason::ResolveEntityChoice,
        candidates,
        Shape::Pick { slots, rules },
    ))
}

fn copy_slot_candidates(
    txn: &RulesTxn,
    copy: &Copies<'_>,
    program: &SpellProgram,
    slot: usize,
) -> Result<Vec<Candidate<Rules>>, String> {
    let spec = target_spec_at(program, slot, copy.announcement.targets.len())
        .ok_or("missing copy target spec")?;
    target_alternatives(
        txn,
        spec,
        copy.announcement.targets[slot].candidate(),
        TargetingSpell::Copy(copy),
        copy.announcement
            .declaration
            .target_players
            .get(slot)
            .copied(),
    )
}

pub(super) enum TargetingSpell<'a> {
    Live(&'a StackInstance),
    Copy(&'a Copies<'a>),
}

pub(super) fn target_alternatives(
    txn: &RulesTxn,
    spec: &TargetSpec,
    original: Candidate<Rules>,
    spell: TargetingSpell<'_>,
    pick: Option<PlayerId>,
) -> Result<Vec<Candidate<Rules>>, String> {
    let (controller, exclude) = match &spell {
        TargetingSpell::Live(entry) => (entry.controller, Some(entry.id)),
        TargetingSpell::Copy(copy) => (copy.copier, None),
    };
    let mut candidates = Vec::new();
    match spec.domain {
        TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => {
            candidates.extend(
                txn.eligible_players(&spec.domain, controller)?
                    .into_iter()
                    .map(|player| Candidate::Player { player }),
            );
        }
        TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => {
            candidates.extend(
                txn.targetable_players(controller)?
                    .into_iter()
                    .map(|player| Candidate::Player { player }),
            );
            for row in txn.state.rules.objects.values() {
                let object = row.id;
                if txn.damage_target_legal(
                    TargetEntity::Object { object },
                    controller,
                    spec.domain == TargetDomain::PlayerOrPlaneswalker,
                    || match &spell {
                        TargetingSpell::Live(entry) => txn.targeting_characteristics(entry),
                        TargetingSpell::Copy(copy) => {
                            Ok(std::borrow::Cow::Borrowed(copy.characteristics()))
                        }
                    },
                )? {
                    candidates.push(Candidate::Object { object });
                }
            }
        }
        _ => {
            if matches!(
                spec.domain,
                TargetDomain::Stack { .. } | TargetDomain::StackOrBattlefield
            ) {
                candidates.extend(
                    txn.eligible_stack_targets_for(spec, controller, exclude)
                        .into_iter()
                        .map(|stack| Candidate::Stack { stack }),
                );
            }
            if !matches!(spec.domain, TargetDomain::Stack { .. }) {
                for row in txn.state.rules.objects.values() {
                    let legal = match &spell {
                        TargetingSpell::Live(entry) => {
                            txn.object_target_legal_for(entry, row.id, spec, pick)?
                        }
                        TargetingSpell::Copy(copy) => {
                            let ability = copy.ability();
                            txn.object_target_legal_by(
                                row.id,
                                controller,
                                copy.characteristics(),
                                ability.and_then(|entry| entry.source),
                                spec,
                                XBound::Entry(copy.announcement.declaration.x.as_ref()),
                                removal::TargetBinding {
                                    entry: ability,
                                    pick,
                                },
                            )?
                        }
                    };
                    if legal {
                        candidates.push(Candidate::Object { object: row.id });
                    }
                }
            }
        }
    }
    // CR 115.7d, 707.10c: retaining an original does not require present legality.
    candidates.retain(|candidate| *candidate != original);
    Ok(candidates)
}

fn changed_target(
    txn: &mut RulesTxn,
    original: AnnouncedTarget,
    candidate: Option<&Candidate<Rules>>,
    mixed: bool,
) -> Result<AnnouncedTarget, String> {
    let Some(candidate) = candidate.filter(|candidate| **candidate != original.candidate()) else {
        return Ok(original);
    };
    let route = match original {
        AnnouncedTarget::Player { .. } => TargetRoute::Player,
        AnnouncedTarget::Entity { .. } => TargetRoute::Entity,
        _ if mixed => TargetRoute::StackOrBattlefield,
        AnnouncedTarget::Object { .. } => TargetRoute::Object,
        AnnouncedTarget::Stack { .. } => TargetRoute::Stack,
    };
    capture_target(txn, route, candidate)
}

fn copy_target_step(
    txn: &mut RulesTxn,
    frame: Resolving,
    mut progress: CopyProgress,
) -> Result<(), String> {
    let Some(copy) = txn.copy_plan(&frame)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let n = copy.announcement.targets.len();
    if n == 0 {
        return Err("missing copy target slots".into());
    }
    let total = n
        .checked_mul(copy.count as usize)
        .ok_or("copy target resource limit")?;
    let slot = progress.selected.len() % n;
    let mixed = target_spec_at(copy.program()?, slot, n)
        .is_some_and(|spec| spec.domain == TargetDomain::StackOrBattlefield);
    let originals = if n > 1 && constrained(copy.program()?) {
        copy.announcement.targets
    } else {
        vec![copy.announcement.targets[slot].clone()]
    };
    if txn.copy_target_request(&frame, &progress)?.is_some() {
        let pending = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing copy target choice")?;
        txn.validate_pending(&pending)?;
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
                .push(txn.changed_target(original, candidate, mixed)?);
        }
    } else {
        progress.selected.extend(originals);
    }
    if progress.selected.len() < total {
        txn.rules_mut().frame = Frame::ResolutionChoice {
            frame,
            choice: ResolutionChoice::CopyTargets { progress },
        };
        return Ok(());
    }
    txn.place_spell_copies(frame, &progress.selected)
}

/// CR 707.10c: copies and retargeting keep precisely the chosen occurrences.
pub(super) fn target_spec_at(
    program: &SpellProgram,
    slot: usize,
    count: usize,
) -> Option<&TargetSpec> {
    choices::target_bindings(program, count)
        .ok()?
        .nth(slot)
        .map(|(spec, _, _)| spec)
}

pub(super) fn distinct_slots(program: &SpellProgram, slot: usize, other: usize) -> bool {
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
