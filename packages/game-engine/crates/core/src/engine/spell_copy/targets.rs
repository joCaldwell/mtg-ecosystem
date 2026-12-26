//! Copy-plan construction, copy target choice offers, validation, and stepping.
use mtg_contracts::{
    Definition, SpellProgram,
    kir::{Ref, RetargetMode, Verb},
};

use super::{AnnouncedTarget, Copied, Copies, CopyProgress, updates_for};
use crate::engine::{
    Answer, Binder, Candidate, Decision, Flag, Frame, InstructionOutcome, JointRule, ObjectId,
    PendingInput, Pick, PlayerId, Quantity, Reason, ResolutionChoice, Resolving, Rules, RulesTxn,
    Shape, Slot, SlotRole, StackId, StackKind, candidate_index, copiable_identity, modal,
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
    // CR 608.2b, 608.2h: only a copy already past its target check
    // may read an original that left while choosing new targets.
    let held = || match &txn.state.rules.frame {
        Frame::ResolutionChoice {
            frame: resolving,
            choice: ResolutionChoice::CopyTargets { progress },
        } if resolving.stack_id == frame.stack_id
            && operand.legal
            && progress.original == Some(operand.id) =>
        {
            txn.state.rules.detached.get(&operand.id)
        }
        _ => None,
    };
    let (copied, announcement, controller) = if let Some((cast, spell)) = operand.event_cast {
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
                original: spell.object,
                face_down: spell.face_down.is_some(),
                definition: changed(txn.fact_definition(spell)?),
            },
            announcement,
            spell.controller,
        )
    } else if let Some(live) = txn.live_stack_operand(&operand).or_else(held) {
        let copied = match live.kind {
            StackKind::Spell => {
                let original = live.source_id()?;
                let departed = live
                    .source_facts
                    .as_ref()
                    .filter(|_| txn.current(original).is_err());
                let (face_down, definition) = match departed {
                    Some(fact) => (fact.face_down.is_some(), txn.fact_definition(fact)?),
                    None => (txn.is_face_down(original), txn.stack_definition(live)?),
                };
                Copied::Spell {
                    original,
                    face_down,
                    definition: changed(definition),
                }
            }
            StackKind::Triggered { .. } | StackKind::Activated { .. } => Copied::Ability {
                entry: live,
                program: txn.program_for(live)?,
                characteristics: txn.targeting_characteristics(live)?,
            },
            StackKind::Body { .. } => return Err("a body is not on the stack".into()),
        };
        (
            copied,
            txn.freeze_spell_announcement(live)?,
            live.controller,
        )
    } else {
        return Ok(None);
    };
    let mut copy = Copies {
        original: operand.event_cast.is_none().then_some(operand.id),
        copied,
        exceptions,
        announcement,
        copier,
        count,
        may_retarget: *may_retarget,
    };
    // CR 102.2–3, 601.2c, 707.10: the number of targets is fixed, but
    // "each opponent" is relative to the copy. Everyone else keeps their
    // pick. The original controller takes the copier's place, even if the
    // old target is now illegal (CR 115.7d). Never fill an omitted pick.
    if controller != copier {
        let mut targets = std::mem::take(&mut copy.announcement.targets);
        for (spec, group) in copy.program()?.targets.iter().zip(&mut targets.0) {
            let Some(each) = &spec.number.each else {
                continue;
            };
            if each.is_opponents_of_you() {
                for pick in group.iter_mut() {
                    if pick.player == Some(copier) {
                        pick.player = Some(controller);
                    }
                }
            }
            group.sort_by_key(|pick| pick.player.map(|p| txn.seating().distance(copier, p)));
        }
        copy.announcement.targets = targets;
    }
    Ok(Some(copy))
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
    let copy = txn.copy_plan(frame)?.ok_or("missing spell copy plan")?;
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
            copy.copier,
            limit,
        )
    };
    if copy.original != progress.original
        || copy.copier != progress.copier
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

/// CR 115.7d–e, 707.10c: judge the final set together. Even when
/// the old set no longer fits, keeping the entire set is legal.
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
    let keep = mode == RetargetMode::ChooseNew;
    let mut unchanged = vec![];
    for spec in program
        .targets
        .iter()
        .filter(|s| keep && s.together.is_some() && s.related_player().is_none())
    {
        let group: Vec<u32> = (0..)
            .zip(original)
            .filter_map(|(i, (slot, _))| (*slot == spec.slot).then_some(i))
            .collect();
        let kept = group
            .iter()
            .map(|&i| original[i as usize].1.target.candidate())
            .collect();
        if !txn.holds_together(by, spec, kept)? {
            unchanged.push(group);
        }
    }
    // A former target without a current handle can still constrain the
    // others through its last known information. Only show "keep" for it.
    let mut hidden = vec![];
    for (index, ((slot, old), mut choices)) in
        (original.iter().zip(options.iter().cloned())).enumerate()
    {
        let together = (program.targets.get(*slot as usize)).is_some_and(|s| s.together.is_some());
        let left = together && !stands(txn, &old.target);
        let old = old.target.candidate();
        let unseen = keep && txn.viewer_candidate(chooser, old.clone()).is_err();
        if unseen && options.iter().any(|choices| choices.contains(&old)) {
            return Err("a legal alternative has no permitted target handle".into());
        }
        let implicit = keep && (unseen || left);
        let optional = (implicit && !together)
            || unchanged
                .iter()
                .any(|group| group.contains(&(index as u32)));
        if keep && !implicit {
            choices.push(old.clone());
        }
        let mut allowed: Vec<u32> = choices
            .into_iter()
            .map(|choice| candidate_index(&mut candidates, choice))
            .collect();
        if implicit && together {
            let at = candidate_index(&mut candidates, old);
            hidden.push(at as usize);
            allowed.push(at);
        }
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
    // CR 115.7d: either explicitly pick every member (including the
    // kept ones), or leave the whole group alone. No partial bypass.
    for group in unchanged {
        let index = candidate_index(&mut candidates, Candidate::Flag { flag: Flag::Keep });
        let keep_slot = slots.len() as u32;
        slots.push(Slot {
            role: SlotRole::Choice,
            subject: None,
            allowed: vec![index],
            min: 0,
            max: 1,
            repeat: false,
        });
        for target in group {
            rules.push(JointRule::Filled {
                slots: vec![target, keep_slot],
                min: 1,
                max: 1,
            });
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
        // CR 115.7d–e: each relationship to a targeted player stands
        // alone. Only the unchanged pair may keep an old mismatch.
        if let Some(player) = spec.related_player() {
            let Some(at) = original.iter().position(|(slot, _)| *slot == player) else {
                continue;
            };
            let kept = |index: usize| {
                let old = original[index].1.target.candidate();
                candidates.iter().position(|candidate| *candidate == old)
            };
            for index in own {
                let pair = vec![at as u32, index as u32];
                let Some(JointRule::Keys {
                    slots,
                    mut keys,
                    same: true,
                }) = txn.together_rule(by, spec, pair, &candidates, &members)?
                else {
                    return Err("missing target player comparison".into());
                };
                if keep && let (Some(who), Some(what)) = (kept(at), kept(index)) {
                    keys[who].push(u32::MAX);
                    keys[what].push(u32::MAX);
                }
                rules.push(JointRule::Keys {
                    slots,
                    keys,
                    same: true,
                });
            }
        } else {
            let own = own.into_iter().map(|index| index as u32).collect();
            rules.extend(txn.together_rule(by, spec, own, &candidates, &members)?);
        }
    }
    for index in hidden {
        candidates[index] = Candidate::Flag {
            flag: Flag::Decline,
        };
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

/// The leading slots answer one target each. Any trailing choices
/// enforce keeping an entire group and never become targets themselves.
pub(super) fn chosen_targets<'a>(
    txn: &mut RulesTxn,
    pending: &PendingInput,
    originals: impl ExactSizeIterator<Item = &'a AnnouncedTarget>,
) -> Result<Vec<AnnouncedTarget>, String> {
    txn.validate_pending(pending)?;
    let (Answer::Pick { picks }, Shape::Pick { slots, .. }) =
        (&pending.answer, &pending.decision.shape)
    else {
        return Err("expected target picks".into());
    };
    let Some(extra) = slots.get(originals.len()..) else {
        return Err("missing retarget slot".into());
    };
    if picks.len() != slots.len() || extra.iter().any(|s| s.role != SlotRole::Choice) {
        return Err("incorrect retarget tuple length".into());
    }
    originals
        .zip(picks)
        .map(|(old, picked)| {
            let candidate = match picked.as_slice() {
                [] => return Ok(old.clone()),
                [i] => pending.decision.candidate(*i)?,
                _ => return Err("too many replacement targets for slot".into()),
            };
            if matches!(
                candidate,
                Candidate::Flag {
                    flag: Flag::Decline
                }
            ) || *candidate == old.candidate()
            {
                Ok(old.clone())
            } else {
                txn.capture_target(candidate)
            }
        })
        .collect()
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
        progress
            .selected
            .extend(chosen_targets(txn, &pending, originals.iter())?);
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
