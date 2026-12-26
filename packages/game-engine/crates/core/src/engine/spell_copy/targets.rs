//! Copy-plan construction, copy target choice offers, validation, and stepping.
use mtg_contracts::{
    Definition, SpellProgram,
    kir::{Ref, RetargetMode, Verb},
};

use super::{AnnouncedTarget, Copied, Copies, CopyProgress, updates_for};
use crate::engine::{
    Answer, Binder, Candidate, Decision, Frame, InstructionOutcome, JointRule, ObjectId, Pick,
    PlayerId, Quantity, Reason, ResolutionChoice, Resolving, Rules, RulesTxn, Shape, Slot,
    SlotRole, StackId, StackKind, copiable_identity, modal,
    targets::{Targeting, must_differ},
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
        exceptions,
    }) = node.verb()
    else {
        return Err("missing spell copy instruction".into());
    };
    let Some(copier) = txn.spell_copier(frame, copier)? else {
        return Ok(None);
    };
    let count = Binder::resolving(txn, frame, None)?
        .amount(txn, count)?
        .max(Quantity::zero())
        .to_u32()
        .ok_or("spell copy count limit")?;
    if count == 0 || !txn.is_live(copier) {
        return Ok(None);
    }
    // CR 707.9, 707.10c: a copy's new targets are chosen for the changed spell.
    let changed = |definition: &'txn Definition| {
        let mut definition = std::borrow::Cow::Borrowed(definition);
        if !exceptions.is_empty() {
            copiable_identity::change_definition(definition.to_mut(), exceptions);
        }
        definition
    };
    let operand = txn.stack_operand(frame, *what)?;
    let (copied, announcement) = if let Some(cast) = operand.event_cast {
        let mut announcement = cast
            .announcement
            .clone()
            .ok_or("missing frozen spell announcement")?;
        if let Some(live) = txn.live_stack_operand(&operand) {
            announcement.targets.clone_from(&live.targets);
        } else if let Some((_, update)) = updates_for(txn, cast.stack_id).next_back() {
            announcement.targets.clone_from(&update.after);
        }
        (
            Copied::Spell {
                original: cast.spell.object,
                face_down: cast.spell.face_down.is_some(),
                definition: changed(txn.fact_definition(&cast.spell)?),
            },
            announcement,
        )
    } else if let Some(live) = txn.live_stack_operand(&operand) {
        let copied = match live.kind {
            StackKind::Spell => {
                let original = live.source_id()?;
                Copied::Spell {
                    original,
                    face_down: txn.is_face_down(original),
                    definition: changed(txn.stack_definition(live)?),
                }
            }
            StackKind::Triggered { .. } | StackKind::Activated { .. } => Copied::Ability {
                entry: live,
                program: txn.program_for(live)?,
                characteristics: txn.targeting_characteristics(live)?,
            },
            StackKind::Body { .. } => return Err("a body is not on the stack".into()),
        };
        (copied, txn.freeze_spell_announcement(live)?)
    } else {
        return Ok(None);
    };
    Ok(Some(Copies {
        copied,
        exceptions,
        announcement,
        copier,
        count,
        may_retarget: *may_retarget,
    }))
}

fn copy_operand_present(txn: &RulesTxn, frame: &Resolving, what: Ref) -> Result<bool, String> {
    let operand = txn.stack_operand(frame, what)?;
    Ok(operand.event_cast.is_some() || txn.live_stack_operand(&operand).is_some())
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
    let original: Vec<_> = (copy.announcement.targets.iter())
        .map(|pick| pick.target.clone())
        .collect();
    let n = original.len();
    let limit = StackId(txn.state.rules.next_stack_id);
    let valid = |chosen: &[AnnouncedTarget]| {
        // The targets not asked for yet are still the original's.
        let mut targets = original.clone();
        targets[..chosen.len()].clone_from_slice(chosen);
        txn.valid_picks(
            program,
            &copy.announcement.targets.retargeted(&targets),
            copy.announcement.declaration.x.as_ref(),
            None,
            limit,
        )
    };
    if copy.copier != progress.copier
        || !copy.may_retarget
        || n == 0
        || progress.selected.len() >= n.saturating_mul(copy.count as usize)
        || (constrained(program) && !progress.selected.len().is_multiple_of(n))
        || !progress.selected.chunks(n).all(valid)
    {
        return Err("snapshot spell copy target choice invariant".into());
    }
    Ok(())
}

/// CR 707.10: what a copy-target choice copies, read from the copy plan
/// rather than the live original, which may have left the stack.
pub(in crate::engine) enum CopiedSpell<'a> {
    Spell {
        definition: std::borrow::Cow<'a, Definition>,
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
            let targets: Vec<_> = entry.targets.placed().collect();
            Ok(with_modes(program, &targets, txn.announced_modes(entry)))
        }
        ResolutionChoice::CopyTargets { progress } => {
            let copy = txn.copy_plan(frame)?.ok_or("missing copy plan")?;
            let program = copy.program()?;
            let targets: Vec<_> = copy.announcement.targets.placed().collect();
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
            Ok(with_modes(program, &targets[asked], copy.modes(txn)))
        }
    }
}

/// The `asked` picks, each with its mode's line. Modes that cannot be read
/// leave out only the line.
fn with_modes(
    program: &SpellProgram,
    asked: &[(u32, &Pick)],
    modes: Result<Option<modal::AnnouncedModes>, String>,
) -> Vec<OriginalSlot> {
    let labels = modes.ok().flatten().map_or(vec![], |(_, labels)| labels);
    asked
        .iter()
        .map(|(slot, pick)| {
            let mode = (program.targets.get(*slot as usize)).and_then(|spec| spec.mode);
            (
                pick.target.candidate(),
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
    let original: Vec<_> = copy.announcement.targets.placed().collect();
    let n = original.len();
    if n == 0 {
        return Err("missing copy target slots".into());
    }
    let by = copy.targeting();
    let together = program.targets.iter().any(|spec| spec.together.is_some());
    if constrained(program) && (n > 1 || together) {
        let options = alternatives(txn, &by, program, &original)?;
        return if options.iter().any(|choices| !choices.is_empty()) {
            let mode = RetargetMode::ChooseNew;
            tuple_offer(txn, copy.copier, &by, program, &original, options, mode).map(Some)
        } else {
            Ok(None)
        };
    }
    let asked = progress.selected.len() % n;
    let options = alternatives(txn, &by, program, &original[asked..=asked])?;
    let candidates = options.into_iter().flatten().collect::<Vec<_>>();
    Ok((!candidates.is_empty())
        .then(|| txn.pick(copy.copier, Reason::ResolveEntityChoice, candidates, 0, 1)))
}

/// The joint choice of new targets. A slot left empty keeps its target, legal
/// or not (CR 707.10c): the way to keep one its chooser may not see, one that
/// has left, or one of a group that no longer satisfies its own condition,
/// which then reads only what is picked.
pub(super) fn tuple_offer(
    txn: &RulesTxn,
    chooser: PlayerId,
    by: &Targeting<'_>,
    program: &SpellProgram,
    original: &[(u32, &Pick)],
    options: Vec<Vec<Candidate<Rules>>>,
    mode: RetargetMode,
) -> Result<Decision<Rules>, String> {
    let mut candidates = Vec::new();
    let mut slots = Vec::new();
    let mut rules = Vec::new();
    let mut broken = std::collections::BTreeSet::new();
    for spec in &program.targets {
        let kept = (original.iter())
            .filter(|(slot, pick)| {
                (*slot == spec.slot || spec.related_player() == Some(*slot))
                    && stands(txn, &pick.target)
            })
            .map(|(_, pick)| pick.target.candidate())
            .collect();
        if spec.together.is_some() && !txn.holds_together(by, spec, kept)? {
            broken.insert(spec.slot);
        }
    }
    for (index, ((slot, old), mut choices)) in
        (original.iter().zip(options.iter().cloned())).enumerate()
    {
        let together = (program.targets.get(*slot as usize)).is_some_and(|s| s.together.is_some());
        let left = together && !stands(txn, &old.target);
        let old = old.target.candidate();
        let keep = mode == RetargetMode::ChooseNew;
        let unseen = keep && txn.viewer_candidate(chooser, old.clone()).is_err();
        if unseen && options.iter().any(|choices| choices.contains(&old)) {
            return Err("a legal alternative has no permitted target handle".into());
        }
        if keep && !unseen && !left {
            choices.push(old);
        }
        let optional = keep && (unseen || left || broken.contains(slot));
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
        for (other, (prior, _)) in original[..index].iter().enumerate() {
            if must_differ(program, *slot, *prior) {
                rules.push(JointRule::Distinct {
                    slots: vec![other as u32, index as u32],
                });
            }
        }
    }
    for spec in program
        .targets
        .iter()
        .filter(|spec| spec.together.is_some())
    {
        let own: Vec<usize> = (0..original.len())
            .filter(|index| original[*index].0 == spec.slot)
            .collect();
        let members: Vec<u32> = (own.iter())
            .flat_map(|index| slots[*index].allowed.iter().copied())
            .collect();
        let owner = spec.related_player();
        let own = (0..original.len())
            .filter(|index| own.contains(index) || Some(original[*index].0) == owner)
            .map(|index| index as u32)
            .collect();
        rules.extend(txn.together_rule(by, spec, own, &candidates, &members)?);
    }
    Ok(txn.decision(
        chooser,
        Reason::ResolveEntityChoice,
        candidates,
        Shape::Pick { slots, rules },
    ))
}

/// CR 115.7d, 707.10c: the legal targets each of these picks could change to.
/// Keeping an original does not require that it is still legal.
pub(super) fn alternatives(
    txn: &RulesTxn,
    by: &Targeting<'_>,
    program: &SpellProgram,
    original: &[(u32, &Pick)],
) -> Result<Vec<Vec<Candidate<Rules>>>, String> {
    (original.iter())
        .map(|(slot, pick)| {
            let spec = (program.targets.get(*slot as usize)).ok_or("missing target group")?;
            let kept = pick.target.candidate();
            let mut legal = txn.legal_targets(by, spec, pick.player)?;
            legal.retain(|candidate| *candidate != kept);
            Ok(legal)
        })
        .collect()
}

/// Whether a target is still where it was announced.
fn stands(txn: &RulesTxn, target: &AnnouncedTarget) -> bool {
    target
        .object()
        .is_none_or(|object| txn.current(object).is_ok())
}

pub(super) fn changed_target(
    txn: &mut RulesTxn,
    original: &AnnouncedTarget,
    candidate: Option<&Candidate<Rules>>,
) -> Result<AnnouncedTarget, String> {
    match candidate.filter(|candidate| **candidate != original.candidate()) {
        Some(candidate) => txn.capture_target(candidate),
        None => Ok(original.clone()),
    }
}

/// Whether some of the picks must differ from others, so that they are
/// chosen together.
fn constrained(program: &SpellProgram) -> bool {
    (program.targets.iter()).any(|spec| {
        spec.number.is_several() || !spec.distinct_from.is_empty() || spec.together.is_some()
    })
}

fn copy_target_step(
    txn: &mut RulesTxn,
    frame: Resolving,
    mut progress: CopyProgress,
) -> Result<(), String> {
    let Some(copy) = txn.copy_plan(&frame)? else {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    };
    let mut originals: Vec<_> = (copy.announcement.targets.iter())
        .map(|pick| pick.target.clone())
        .collect();
    let n = originals.len();
    if n == 0 {
        return Err("missing copy target slots".into());
    }
    let total = n
        .checked_mul(copy.count as usize)
        .ok_or("copy target resource limit")?;
    if n == 1 || !constrained(copy.program()?) {
        originals = vec![originals.swap_remove(progress.selected.len() % n)];
    }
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
                .push(changed_target(txn, &original, candidate)?);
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
