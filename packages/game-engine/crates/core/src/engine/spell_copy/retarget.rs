//! CR 115.7a/d–f, 603.2: in-place target changes and their restore evidence.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// An update is issued by one completed instruction of one spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetUpdateId {
    issuer: StackId,
    cursor: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetUpdate {
    affected: StackId,
    previous: Option<TargetUpdateId>,
    issuer_fact: Box<ObjectBefore>,
    issuer_modes: Option<u8>,
    issuer_costs: Option<Vec<String>>,
    source_block: u32,
    affected_fact: Box<ObjectBefore>,
    pub(super) before: SpellAnnouncement,
    pub(super) after: Vec<AnnouncedTarget>,
    stack_limit: StackId,
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn begin_retarget(&mut self, frame: Resolving) -> Result<(), String> {
        begin_retarget(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn retarget_request(
        &self,
        frame: &Resolving,
        affected: StackId,
    ) -> Result<Option<Decision<Rules>>, String> {
        retarget_request(self, frame, affected)
    }

    #[inline]
    pub(in crate::engine) fn retarget_step(
        &mut self,
        frame: Resolving,
        affected: StackId,
    ) -> Result<(), String> {
        retarget_step(self, frame, affected)
    }
}

fn retarget_operand<'a>(
    txn: &'a RulesTxn,
    frame: &Resolving,
) -> Result<(stack_operand::StackOperand<'a>, RetargetMode), String> {
    let (node, _) = txn.resolving_node(frame)?;
    let Some(Verb::RetargetSpell { what, mode }) = node.verb() else {
        return Err("missing retarget instruction".into());
    };
    if frame.procedure.is_some() || !matches!(what, Ref::Target { .. }) {
        return Err("retarget instruction does not own the resolution".into());
    }
    Ok((txn.stack_operand(frame, *what)?, *mode))
}

fn begin_retarget(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let affected = retarget_operand(txn, &frame)?.0.id;
    if txn.retarget_request(&frame, affected)?.is_none() {
        return txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None });
    }
    txn.rules_mut().frame = Frame::ResolutionChoice {
        frame,
        choice: ResolutionChoice::Retarget { affected },
    };
    Ok(())
}

fn retarget_request(
    txn: &RulesTxn,
    frame: &Resolving,
    affected: StackId,
) -> Result<Option<Decision<Rules>>, String> {
    let (operand, mode) = retarget_operand(txn, frame)?;
    if operand.id != affected || frame.stack_id == affected {
        return Err("snapshot retarget invocation invariant".into());
    }
    let chooser = txn.entry(frame.stack_id)?.controller;
    let Some(entry) = txn.live_stack_operand(&operand, chooser) else {
        return Ok(None);
    };
    if !entry.kind.is_spell() || !txn.is_live(chooser) {
        return Ok(None);
    }
    let program = txn.program_for(entry)?;
    let original = freeze_target_tuple(entry, program)?;
    if mode == RetargetMode::ChangeAll && original.len() != 1 {
        return Err("retarget needs exactly one announced target".into());
    }
    let mut options = Vec::with_capacity(original.len());
    for (slot, target) in original.iter().enumerate() {
        let spec = target_spec_at(program, slot).ok_or("missing retarget specification")?;
        let alternatives =
            target_alternatives(txn, spec, target.candidate(), TargetingSpell::Live(entry))?;
        options.push(alternatives);
    }
    if !can_change_target_tuple(program, &original, &options) {
        return Ok(None);
    }
    tuple_offer(txn, chooser, program, &original, options, mode).map(Some)
}

/// The old tuple is a valid assignment for the distinct edges. Try each
/// first change, then repair only the old slots it conflicts with. A kept
/// target need not be independently legal (CR 115.7d–e).
fn can_change_target_tuple(
    program: &SpellProgram,
    original: &[AnnouncedTarget],
    options: &[Vec<Candidate<Rules>>],
) -> bool {
    fn complete(
        program: &SpellProgram,
        options: &[Vec<Candidate<Rules>>],
        original: &[Candidate<Rules>],
        selected: &mut [Option<Candidate<Rules>>],
    ) -> bool {
        for (slot, chosen) in selected.iter().enumerate() {
            let Some(chosen) = chosen else { continue };
            for other in 0..selected.len() {
                if other == slot || !distinct_slots(program, slot, other) {
                    continue;
                }
                if selected[other].as_ref().unwrap_or(&original[other]) != chosen {
                    continue;
                }
                if selected[other].is_some() {
                    return false;
                }
                for candidate in &options[other] {
                    selected[other] = Some(candidate.clone());
                    if complete(program, options, original, selected) {
                        return true;
                    }
                }
                selected[other] = None;
                return false;
            }
        }
        true
    }
    let original: Vec<_> = original.iter().map(AnnouncedTarget::candidate).collect();
    if original.len() > 1
        && (program.target_group().is_some() || program.variable_target_count().is_some())
    {
        // Every member of an expanded occurrence has the same domain and
        // filter. A new legal object can fill any slot, and two old legal
        // objects can exchange slots. With only one old legal object no
        // distinct tuple can move it and fill the slot it left.
        let candidates = &options[0];
        return candidates
            .iter()
            .any(|candidate| !original.contains(candidate))
            || candidates.len() + usize::from(options[1].contains(&original[0])) >= 2;
    }
    let mut selected = vec![None; original.len()];
    for (slot, choices) in options.iter().enumerate() {
        for choice in choices {
            selected[slot] = Some(choice.clone());
            if complete(program, options, &original, &mut selected) {
                return true;
            }
        }
        selected[slot] = None;
    }
    false
}

fn retarget_step(txn: &mut RulesTxn, frame: Resolving, affected: StackId) -> Result<(), String> {
    if txn.retarget_request(&frame, affected)?.is_some() {
        let pending = txn
            .rules_mut()
            .pending
            .take()
            .ok_or("missing retarget choice")?;
        txn.validate_pending(&pending)?;
        let Answer::Pick { picks } = &pending.answer else {
            return Err("expected retarget picks".into());
        };
        let entry = txn.entry(affected)?;
        let before = txn.freeze_spell_announcement(entry)?;
        let program = txn.program_for(entry)?;
        let branches: Vec<_> = (0..before.targets.len())
            .map(|slot| {
                target_spec_at(program, slot)
                    .is_some_and(|s| s.domain == TargetDomain::StackOrBattlefield)
            })
            .collect();
        if picks.len() != before.targets.len() {
            return Err("incorrect retarget tuple length".into());
        }
        let mut after = Vec::with_capacity(picks.len());
        for (slot, (old, picks)) in before.targets.iter().zip(picks).enumerate() {
            let candidate = match picks.as_slice() {
                [] => None,
                [index] => Some(pending.decision.candidate(*index)?),
                _ => return Err("too many replacement targets for slot".into()),
            };
            after.push(txn.changed_target(old.clone(), candidate, branches[slot])?);
        }
        if after != before.targets {
            commit_target_update(txn, &frame, affected, before, after)?;
        }
    }
    txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
}

fn commit_target_update(
    txn: &mut RulesTxn,
    frame: &Resolving,
    affected: StackId,
    before: SpellAnnouncement,
    after: Vec<AnnouncedTarget>,
) -> Result<(), String> {
    let issuer = txn.entry(frame.stack_id)?;
    let entry = txn.entry(affected)?;
    let actor = entry.controller;
    let previous = entry.target_update;
    let source_block = txn.resolving_node(frame)?.1;
    let id = TargetUpdateId {
        issuer: frame.stack_id,
        cursor: frame.cursor,
    };
    let update = TargetUpdate {
        affected,
        previous,
        issuer_fact: Box::new(txn.source_facts(issuer)?),
        issuer_modes: issuer.mode_mask,
        issuer_costs: issuer.selected_additional_costs.clone(),
        source_block,
        affected_fact: Box::new(txn.source_facts(entry)?),
        before,
        after,
        stack_limit: StackId(txn.state.rules.next_stack_id),
    };
    let new_objects = updated_permanents(&update);
    let mut result = entry.clone();
    write_target_tuple(&mut result, &update.after);
    result.target_update = Some(id);
    let record = txn.history_record(
        history_query::HistoryId::TargetUpdate(id),
        issuer.controller,
        history_query::HistoryFact::TargetUpdate {
            update: Box::new(update),
        },
    );
    let matching = txn
        .rules_mut()
        .stack
        .iter_mut()
        .find(|entry| entry.id == affected)
        .ok_or("retarget needs a live spell")?;
    *matching = result;
    txn.rules_mut().history.push(record);
    triggers::targeting::publish_updated_targets(
        txn,
        triggers::TargetOccurrenceId {
            targeting: affected,
            update: Some(id),
        },
        actor,
        new_objects,
    )
}

fn objects_in_tuple(targets: &[AnnouncedTarget]) -> BTreeSet<ObjectId> {
    targets
        .iter()
        .filter_map(|target| match target.candidate() {
            Candidate::Object { object } => Some(object),
            _ => None,
        })
        .collect()
}

fn updated_permanents(update: &TargetUpdate) -> BTreeSet<ObjectId> {
    objects_in_tuple(&update.after)
        .difference(&objects_in_tuple(&update.before.targets))
        .copied()
        .collect()
}

pub(super) fn updates_for(
    txn: &RulesTxn,
    affected: StackId,
) -> impl DoubleEndedIterator<Item = (TargetUpdateId, &TargetUpdate)> {
    txn.state
        .rules
        .history
        .records
        .iter()
        .filter_map(move |record| {
            use history_query::{HistoryFact, HistoryId};
            match (&record.id, &record.fact) {
                (HistoryId::TargetUpdate(id), HistoryFact::TargetUpdate { update })
                    if update.affected == affected =>
                {
                    Some((*id, update.as_ref()))
                }
                _ => None,
            }
        })
}

pub(in crate::engine) fn valid_target_update(
    txn: &RulesTxn,
    id: TargetUpdateId,
    player: PlayerId,
    update: &TargetUpdate,
) -> Result<bool, String> {
    for fact in [&update.issuer_fact, &update.affected_fact] {
        txn.validate_fact_identity(fact)?;
    }
    if update.affected >= id.issuer
        || id.issuer >= update.stack_limit
        || update.stack_limit.0 > txn.state.rules.next_stack_id
        || update.before.targets.len() != update.after.len()
        || update.before.targets == update.after
        || update.issuer_fact.controller != player
        || update.issuer_fact.zone != Zone::Stack
        || update.affected_fact.zone != Zone::Stack
    {
        return Ok(false);
    }
    let issuer = txn.fact_definition(
        update.issuer_fact.object,
        update.issuer_fact.transforms,
        update.issuer_fact.face_down,
    )?;
    let issuer_program =
        state::spell_program(issuer, update.issuer_modes, update.issuer_costs.as_deref())?;
    let Some(Instruction::Kernel { node, source_block }) =
        issuer_program.instructions.get(id.cursor as usize)
    else {
        return Ok(false);
    };
    let Some(Verb::RetargetSpell {
        what: Ref::Target { slot },
        mode,
    }) = node.verb()
    else {
        return Ok(false);
    };
    if *source_block != update.source_block
        || *mode == RetargetMode::ChangeAll && update.after.len() != 1
        || !invocation_matches(txn, id.issuer, &update.issuer_fact)
        || !invocation_matches(txn, update.affected, &update.affected_fact)
    {
        return Ok(false);
    }
    if let Ok(entry) = txn.entry(id.issuer)
        && (entry.mode_mask != update.issuer_modes
            || entry.selected_additional_costs != update.issuer_costs
            || txn.bound_stack_target(entry, *slot as usize) != Some(&update.affected))
    {
        return Ok(false);
    }
    if matches!(
        &txn.state.rules.frame,
        Frame::Resolve { frame } | Frame::ResolutionChoice { frame, .. }
            if frame.stack_id == id.issuer && frame.cursor <= id.cursor
    ) {
        return Ok(false);
    }
    let prior = updates_for(txn, update.affected)
        .take_while(|(key, _)| *key != id)
        .last();
    let upper_before = match prior {
        Some((prior_id, prior_update)) => {
            let mut expected = prior_update.before.clone();
            expected.targets.clone_from(&prior_update.after);
            if update.previous != Some(prior_id)
                || expected != update.before
                || prior_update.affected_fact.object != update.affected_fact.object
                || prior_update.affected_fact.controller != update.affected_fact.controller
            {
                return Ok(false);
            }
            prior_update.stack_limit
        }
        None => {
            if update.previous.is_some() {
                return Ok(false);
            }
            if let Some(hash) = txn
                .state
                .rules
                .history
                .cast(update.affected)
                .and_then(|cast| cast.announcement_sha256.as_ref())
                && *hash != mtg_contracts::digest(&update.before)?
            {
                return Ok(false);
            }
            update.affected
        }
    };
    let affected = txn.fact_definition(
        update.affected_fact.object,
        update.affected_fact.transforms,
        update.affected_fact.face_down,
    )?;
    let program = state::spell_program(
        affected,
        update.before.mode_mask,
        update.before.costs.as_deref(),
    )?;
    if !txn.valid_target_tuple(program, &update.before, upper_before) {
        return Ok(false);
    }
    let mut after = update.before.clone();
    after.targets.clone_from(&update.after);
    if !txn.valid_target_tuple(program, &after, update.stack_limit) {
        return Ok(false);
    }
    Ok(update
        .before
        .targets
        .iter()
        .zip(&update.after)
        .all(|(old, new)| {
            if old.candidate() == new.candidate() {
                return old == new;
            }
            match new {
                AnnouncedTarget::Stack { stack, handles } => {
                    *stack != update.affected
                        && handles.iter().enumerate().all(|(seat, handle)| {
                            txn.stack_handle_id(PlayerId(seat as u8), *stack)
                                .map_or_else(
                                    |_| handle.issued_to(seat as u8),
                                    |expected| expected == handle,
                                )
                        })
                }
                AnnouncedTarget::Object { object, handles } => {
                    handles.iter().enumerate().all(|(seat, handle)| {
                        txn.object_handle_id(PlayerId(seat as u8), *object)
                            .map_or_else(
                                |_| handle.issued_to(seat as u8),
                                |expected| expected == handle,
                            )
                    })
                }
                AnnouncedTarget::Entity {
                    entity: TargetEntity::Object { object },
                    handles,
                } => handles.iter().enumerate().all(|(seat, handle)| {
                    handle.as_ref().is_some_and(|handle| {
                        txn.object_handle_id(PlayerId(seat as u8), *object)
                            .map_or_else(
                                |_| handle.issued_to(seat as u8),
                                |expected| expected == handle,
                            )
                    })
                }),
                _ => true,
            }
        }))
}

fn invocation_matches(txn: &RulesTxn, id: StackId, fact: &ObjectBefore) -> bool {
    if let Ok(entry) = txn.entry(id) {
        return entry.kind.is_spell()
            && entry.source == Some(fact.object)
            && entry.controller == fact.controller
            && txn.stack_entry_complete(entry);
    }
    txn.state.rules.history.cast(id).is_some_and(|cast| {
        cast.spell.object == Some(fact.object) && cast.spell.controller == fact.controller
    }) || txn.state.rules.tokens.get(&fact.object.card).is_some_and(
        |token| matches!(token.spec, TokenTemplate::SpellCopy { stack_id, .. } if stack_id == id),
    )
}

pub(in crate::engine) fn validate_live_target_update(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<bool, String> {
    let latest = updates_for(txn, entry.id).next_back();
    match (entry.target_update, latest) {
        (None, None) => Ok(false),
        (Some(id), Some((last, update))) if id == last => {
            let mut expected = update.before.clone();
            expected.targets.clone_from(&update.after);
            if txn.freeze_spell_announcement(entry)? != expected {
                return Err("snapshot retarget endpoint invariant".into());
            }
            Ok(true)
        }
        _ => Err("snapshot retarget receipt missing or stale".into()),
    }
}

pub(in crate::engine) fn validate_target_occurrence(
    txn: &RulesTxn,
    id: &triggers::TargetOccurrenceId,
    target: ObjectId,
    actor: PlayerId,
    is_spell: bool,
) -> bool {
    if let Some(receipt) = id.update {
        return is_spell
            && updates_for(txn, id.targeting).any(|(key, update)| {
                key == receipt
                    && update.affected_fact.controller == actor
                    && updated_permanents(update).contains(&target)
            });
    }
    if let Some((_, first)) = updates_for(txn, id.targeting).next() {
        return is_spell
            && first.affected_fact.controller == actor
            && objects_in_tuple(&first.before.targets).contains(&target);
    }
    id.targeting.0 < txn.state.rules.next_stack_id
        && txn.entry(id.targeting).map_or(true, |entry| {
            entry.controller == actor
                && entry.kind.is_spell() == is_spell
                && RulesTxn::targeted_permanents(entry).contains(&target)
                && txn.stack_entry_complete(entry)
        })
}
