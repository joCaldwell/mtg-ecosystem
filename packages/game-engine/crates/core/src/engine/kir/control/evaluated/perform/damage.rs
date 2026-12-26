//! Evaluated damage source resolution, recipient merging, proposal, completion, and validation.

use std::collections::BTreeSet;

use mtg_contracts::{
    CardKind,
    kir::{
        Amount, Atom, DamageHit, DamageTo, Evaluated, Past, PlayerExpr, Ref, Resolved, SetExpr,
        StepRole, Verb, VerbSignature,
    },
};

use super::super::super::{Stage, Task};
use super::super::{DamageRow, ResultObject, StepProgress, StepResult, operands};
use crate::engine::{
    ActualJournal, Attacker, BatchCause, BatchCompletion, BodyCause, CommittedBatch, DamageGroup,
    DamageId, DamageKind, DamageRecipient, Facet, FacetKind, Frame, FrameLink, InstructionOutcome,
    ObjectBefore, ObjectId, Picks, PlayerId, Quantity, RulesTxn, StackKind, TargetEntity,
    TargetUse, effects, publish,
};

impl RulesTxn {
    /// CR 120.1, 608.2h: the object that deals the damage, with its current
    /// facts or its last-known information once it has left, and its
    /// controller. A target illegal as resolution began deals no damage
    /// (CR 608.2b); one that left during resolution ("Destroy target
    /// artifact. That artifact deals damage ...") deals it as it most
    /// recently existed (CR 608.2h, last sentence), from the target facts
    /// refreshed on every step.
    #[inline]
    pub(in crate::engine::kir::control) fn damage_source_facts(
        &self,
        task: &Task,
        source: &Ref,
    ) -> Result<Option<(ObjectBefore, PlayerId)>, String> {
        damage_source_facts(self, task, source)
    }

    /// CR 120.1, 120.3, 608.2b: the players and permanents one hit deals
    /// damage to, each once, in written order. A player who has left or an
    /// object that is no longer a creature or planeswalker is skipped.
    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_recipients(
        &self,
        task: &Task,
        to: &[DamageTo],
    ) -> Result<Vec<TargetEntity>, String> {
        evaluated_recipients(self, task, to)
    }

    #[inline]
    fn merged_damage(
        &self,
        task: &Task,
        hits: &[DamageHit],
        amounts: &[Quantity],
        members: (&[PlayerId], &[ObjectId]),
    ) -> Result<Vec<MergedDamage>, String> {
        merged_damage(self, task, hits, amounts, members)
    }

    #[inline]
    fn collect_recipients(
        &self,
        task: &Task,
        to: &DamageTo,
        out: &mut Vec<TargetEntity>,
    ) -> Result<(), String> {
        collect_recipients(self, task, to, out)
    }

    /// The handles every viewer saw for the damage source when the invocation
    /// began, or handles for another public object that deals the damage.
    #[inline]
    fn damage_source_handles(
        &mut self,
        source: &ObjectBefore,
    ) -> Result<Vec<publish::StoredObjectHandle>, String> {
        damage_source_handles(self, source)
    }

    #[inline]
    fn propose_evaluated_damage(
        &mut self,
        task: Task,
        sources: Vec<(ObjectBefore, PlayerId)>,
        rows: DamageRows,
        merged: Vec<MergedDamage>,
        block: u32,
    ) -> Result<(), String> {
        propose_evaluated_damage(self, task, sources, rows, merged, block)
    }

    /// CR 120.3, 120.4: record the damage actually dealt, after prevention.
    #[inline]
    pub(in crate::engine) fn complete_evaluated_damage(
        &mut self,
        resume: FrameLink,
        batch: &CommittedBatch,
        journal: &ActualJournal,
    ) -> Result<(), String> {
        complete_evaluated_damage(self, resume, batch, journal)
    }

    /// A damage transaction that resumes a task deals the damage its saved
    /// step read: the same source, amount and a subset of its recipients.
    #[inline]
    pub(in crate::engine) fn validate_evaluated_damage(
        &self,
        tx: &DamageGroup,
        cause: &BatchCause,
        resume: FrameLink,
    ) -> Result<(), String> {
        validate_evaluated_damage(self, tx, cause, resume)
    }
}

/// One merged recipient of one source: the sum it is dealt and the hits
/// naming it. `source` indexes the step's source members, 0 when the step
/// has one source.
pub(in crate::engine::kir::control) struct MergedDamage {
    source: usize,
    recipient: TargetEntity,
    sum: Quantity,
    hits: Vec<u32>,
}

/// A damage step's saved rows: each hit's amount per reader, and the
/// player or source members it was read for (see [`StepProgress::Damage`]).
pub(in crate::engine::kir::control) struct DamageRows {
    amounts: Vec<Quantity>,
    members: Vec<PlayerId>,
    sources: Vec<ObjectId>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn perform_damage(
    txn: &mut RulesTxn,
    task: Task,
    signature: &'static VerbSignature,
    source: &Ref,
    hits: &[DamageHit],
    block: u32,
    empty: InstructionOutcome,
    performed: StepResult,
) -> Result<(), String> {
    // CR 608.2h: each hit's amount is read once, before the source.
    let quantity = signature
        .slots
        .iter()
        .find(|slot| slot.quantity.is_some())
        .ok_or("invalid evaluated signature")?;
    // CR 608.2c: an amount that reads the player member is read for
    // each live member, hit-major, all before any damage is dealt;
    // a member's absent amount deals it nothing, and a group with
    // no live member is dealt nothing at all.
    let members = match txn.player_action_members(&task)? {
        Some(members) if hits.iter().any(|hit| hit.amount.as_fixed().is_none()) => {
            if members.is_empty() {
                return txn.complete_evaluated(&task, Some(performed), [empty]);
            }
            members
        }
        _ => vec![],
    };
    // CR 120.3, 608.2h: each object member is a source of its own,
    // its amounts read for it before any damage is dealt.
    let sources = match txn.object_action_members(&task)? {
        Some(sources) if sources.is_empty() => {
            return txn.complete_evaluated(&task, Some(performed), [empty]);
        }
        Some(sources) => sources,
        None => vec![],
    };
    let readers: Vec<&Task> = members
        .iter()
        .map(|(_, member)| member)
        .chain(sources.iter().map(|(_, member)| member))
        .collect();
    let mut amounts = Vec::with_capacity(hits.len() * readers.len().max(1));
    for hit in hits {
        if readers.is_empty() {
            let read = txn.number(&task, &hit.amount)?;
            let Some(amount) = RulesTxn::present_operand(quantity, read)? else {
                return txn.complete_evaluated(&task, None, [empty]);
            };
            amounts.push(amount.max(Quantity::zero()));
        }
        for member in &readers {
            let read = txn.number(member, &hit.amount)?;
            let amount = RulesTxn::present_operand(quantity, read)?.unwrap_or_default();
            amounts.push(amount.max(Quantity::zero()));
        }
    }
    // CR 120.3: each member's lifelink, deathtouch and infect are
    // its own, read from that member.
    let facts = if sources.is_empty() {
        let Some(facts) = txn.damage_source_facts(&task, source)? else {
            return txn.complete_evaluated(&task, None, [empty]);
        };
        vec![facts]
    } else {
        let mut facts = Vec::with_capacity(sources.len());
        for (_, member) in &sources {
            facts.push(
                txn.damage_source_facts(member, source)?
                    .ok_or("object member is not a damage source")?,
            );
        }
        facts
    };
    let members: Vec<PlayerId> = members.into_iter().map(|(player, _)| player).collect();
    let sources: Vec<ObjectId> = sources.into_iter().map(|(object, _)| object).collect();
    let merged = txn.merged_damage(&task, hits, &amounts, (&members, &sources))?;
    if merged.is_empty() {
        return txn.complete_evaluated(&task, Some(performed), [empty]);
    }
    let rows = DamageRows {
        amounts,
        members,
        sources,
    };
    txn.propose_evaluated_damage(task, facts, rows, merged, block)
}

fn damage_source_facts(
    txn: &RulesTxn,
    task: &Task,
    source: &Ref,
) -> Result<Option<(ObjectBefore, PlayerId)>, String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    Ok(Some(match source {
        Ref::Source => (txn.source_facts(entry)?, entry.controller),
        Ref::EventObject { role } => {
            let Some(facts) = entry.kind.event_binding()?.measured_object(txn, *role)? else {
                return Ok(None);
            };
            let controller = facts.controller;
            (facts, controller)
        }
        Ref::Target { .. } | Ref::BoundVar { .. } => {
            let Resolved::Present(object) = txn.evaluated_object(task, source)? else {
                return Ok(None);
            };
            let facts = if txn
                .current(object)
                .is_ok_and(|o| o.id == object && o.present_on_battlefield())
            {
                txn.object_before(object)?
            } else if let Ref::Target { slot, member } = source {
                let Some(last) = txn
                    .kernel_target_facts(frame, TargetUse::of(slot, member))?
                    .object()
                else {
                    return Ok(None);
                };
                last.clone()
            } else {
                return Ok(None);
            };
            let controller = facts.controller;
            (facts, controller)
        }
        // CR 608.2h: the permanent an earlier step left, or the one the source
        // is attached to, or as it last was.
        Ref::AttachedTo
        | Ref::Past {
            of: Past::Step { .. },
            role: StepRole::Objects,
            ..
        } => {
            let Some(facts) = operands::measured_object(txn, frame, Some(task), source)? else {
                return Ok(None);
            };
            let controller = facts.controller;
            (facts, controller)
        }
        _ => return Err("unsupported damage source".into()),
    }))
}

/// The live recipients of one hit, each once (CR 120.2).
fn evaluated_recipients(
    txn: &RulesTxn,
    task: &Task,
    to: &[DamageTo],
) -> Result<Vec<TargetEntity>, String> {
    let mut out = Vec::new();
    if let Some(members) = txn.player_action_members(task)? {
        for (_, member) in members {
            for part in to {
                txn.collect_recipients(&member, part, &mut out)?;
            }
        }
    } else {
        for part in to {
            txn.collect_recipients(task, part, &mut out)?;
        }
    }
    Ok(out)
}

/// CR 608.2c, 608.2h: the reader of each saved member row: one per player
/// member, one per source member, or none when every row is the step's own.
fn damage_readers(
    txn: &RulesTxn,
    task: &Task,
    (members, sources): (&[PlayerId], &[ObjectId]),
) -> Result<Option<Vec<Task>>, String> {
    Ok(match (members, sources) {
        ([], []) => None,
        (members, []) => Some(txn.saved_member_tasks(task, members)?),
        ([], sources) => Some(txn.saved_source_tasks(task, sources)?),
        _ => return Err("damage rows read both player and object members".into()),
    })
}

/// CR 601.2d: a divided hit deals each target its own share.
fn target_share(
    picks: &Picks,
    hit: &DamageHit,
    recipient: TargetEntity,
) -> Result<Option<Quantity>, String> {
    let Some(slot) = hit.amount.divided_share() else {
        return Ok(None);
    };
    let share = picks.share_of(slot, recipient);
    share.ok_or("divided damage to no target".into()).map(Some)
}

/// CR 120.4, 615.10, 702.64b: one source's damage to one recipient at one
/// time is one event. Each distinct recipient of each source is dealt the
/// sum of every hit naming it, in first-seen order; a hit dealing 0 names
/// no one. The one author of both the batch entries and the saved rows.
fn merged_damage(
    txn: &RulesTxn,
    task: &Task,
    hits: &[DamageHit],
    amounts: &[Quantity],
    members: (&[PlayerId], &[ObjectId]),
) -> Result<Vec<MergedDamage>, String> {
    // CR 608.2c: a member row deals its amount to that member's recipients;
    // a source member's row is dealt by that member (CR 120.3).
    let readers = damage_readers(txn, task, members)?;
    let width = readers.as_ref().map_or(1, Vec::len);
    let per_source = !members.1.is_empty();
    let mut out: Vec<MergedDamage> = Vec::new();
    let picks = &txn.entry(txn.kernel_root()?.stack_id)?.targets;
    for (index, amount) in (0u32..).zip(amounts) {
        if *amount <= Quantity::zero() {
            continue;
        }
        let row = index as usize;
        let hit = hits.get(row / width).ok_or("damage row has no hit")?;
        let recipients = match &readers {
            None => txn.evaluated_recipients(task, &hit.to)?,
            Some(readers) => {
                let mut recipients = Vec::new();
                for part in &hit.to {
                    txn.collect_recipients(&readers[row % width], part, &mut recipients)?;
                }
                recipients
            }
        };
        let source = if per_source { row % width } else { 0 };
        for recipient in recipients {
            let share = target_share(picks, hit, recipient)?;
            let amount = share.as_ref().unwrap_or(amount);
            match out
                .iter_mut()
                .find(|each| each.recipient == recipient && each.source == source)
            {
                Some(each) => {
                    each.sum.add(amount);
                    if each.hits.last() != Some(&index) {
                        each.hits.push(index);
                    }
                }
                None => out.push(MergedDamage {
                    source,
                    recipient,
                    sum: amount.clone(),
                    hits: vec![index],
                }),
            }
        }
    }
    Ok(out)
}

fn collect_recipients(
    txn: &RulesTxn,
    task: &Task,
    to: &DamageTo,
    out: &mut Vec<TargetEntity>,
) -> Result<(), String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    let push = |recipient: TargetEntity, out: &mut Vec<TargetEntity>| {
        let legal = match recipient {
            TargetEntity::Player { player } => txn.is_live(player),
            TargetEntity::Object { object } => txn.is_permanent_damage_recipient(object)?,
        };
        if legal && !out.contains(&recipient) {
            out.push(recipient);
        }
        Ok::<(), String>(())
    };
    match to {
        DamageTo::Attacked { attacker } => {
            // CR 506.4, 506.4c, 608.2h. Even a phased-out attacker still
            // has its incarnation. Only departure permits a saved destination.
            let Some(facts) = operands::measured_object(txn, frame, Some(task), attacker)? else {
                return Ok(());
            };
            let destination = if txn.current(facts.object).is_ok() {
                txn.state
                    .rules
                    .combat
                    .iter()
                    .find(|row| row.attacker == facts.object)
                    .and_then(Attacker::destination)
            } else {
                facts.attacked
            };
            match destination {
                Some(DamageRecipient::Player { player }) => {
                    push(TargetEntity::Player { player }, out)?
                }
                Some(DamageRecipient::Permanent { object })
                    if txn.is_battlefield_object(object)
                        && txn
                            .characteristics(object)?
                            .has_type(CardKind::Planeswalker) =>
                {
                    push(TargetEntity::Object { object }, out)?
                }
                Some(DamageRecipient::Permanent { .. }) | None => {}
            }
        }
        DamageTo::Ref {
            who: Ref::Target { slot, member },
        } => {
            if let Some(target) = frame.legal_entity(entry, TargetUse::of(slot, member)) {
                push(target, out)?;
            }
        }
        DamageTo::Ref {
            who:
                who @ (Ref::Controller { .. }
                | Ref::EventPlayer { .. }
                | Ref::Answer { .. }
                | Ref::Past {
                    role: StepRole::Player,
                    ..
                }),
        } => {
            if let Resolved::Present(players) =
                txn.evaluated_players(task, &PlayerExpr::Is { who: *who })?
            {
                for player in players {
                    push(TargetEntity::Player { player }, out)?;
                }
            }
        }
        DamageTo::Ref {
            who: Ref::BoundVar { id },
        } if let Some(players) = task.players(*id) => {
            for &player in &players[..] {
                push(TargetEntity::Player { player }, out)?;
            }
        }
        DamageTo::Ref { who } => {
            if let Resolved::Present(object) = txn.evaluated_object(task, who)?
                && txn.current(object).is_ok_and(|o| o.id == object)
            {
                push(TargetEntity::Object { object }, out)?;
            }
        }
        DamageTo::Players { players } => {
            if let Resolved::Present(players) = txn.evaluated_players(task, players)? {
                for player in players {
                    push(TargetEntity::Player { player }, out)?;
                }
            }
        }
        // CR 115.4, 608.2b: the targets still legal, players and permanents
        // alike.
        DamageTo::Objects {
            set: SetExpr::Targets { slots },
        } => {
            for target in frame
                .legal_picks(entry, slots)
                .filter_map(|pick| pick.target.entity())
            {
                push(target, out)?;
            }
        }
        DamageTo::Objects { set } => {
            // "each A and each B" folds into one filter whose whole predicate
            // is the printed alternatives. Recipients follow printed place:
            // each alternative's members in battlefield order, an object
            // both name where it is first named.
            let parts: Vec<Resolved<Vec<ObjectId>>> = match set {
                SetExpr::Matching { zone, filter } => match filter.0.as_slice() {
                    [Atom::AnyOf { alternatives }] => alternatives
                        .iter()
                        .map(|alternative| SetExpr::Matching {
                            zone: zone.clone(),
                            filter: alternative.clone(),
                        })
                        .map(|alternative| txn.evaluated_set(task, &alternative))
                        .collect::<Result<_, _>>()?,
                    _ => vec![txn.evaluated_objects(task, set)?],
                },
                _ => vec![txn.evaluated_objects(task, set)?],
            };
            for part in parts {
                if let Resolved::Present(objects) = part {
                    for object in objects {
                        if txn.current(object).is_ok_and(|o| o.id == object) {
                            push(TargetEntity::Object { object }, out)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn damage_source_handles(
    txn: &mut RulesTxn,
    source: &ObjectBefore,
) -> Result<Vec<publish::StoredObjectHandle>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    if source.object == entry.source_id()? {
        match &entry.kind {
            StackKind::Activated { source_handles, .. }
            | StackKind::Triggered { source_handles, .. }
            | StackKind::Body {
                by:
                    BodyCause::ManaAbility { source_handles, .. }
                    | BodyCause::ManaTrigger { source_handles },
                ..
            } => return Ok(source_handles.clone()),
            StackKind::Spell => return Ok(entry.effect_source_handles.clone()),
            StackKind::Body { .. } => {}
        }
    }
    if let StackKind::Triggered { binding, .. } = &entry.kind
        && let Some(handles) = binding.handles(source.object)
    {
        return Ok(handles.to_vec());
    }
    txn.capture_trigger_source_handles(source.object)
}

fn propose_evaluated_damage(
    txn: &mut RulesTxn,
    mut task: Task,
    sources: Vec<(ObjectBefore, PlayerId)>,
    rows: DamageRows,
    merged: Vec<MergedDamage>,
    block: u32,
) -> Result<(), String> {
    let DamageRows {
        amounts,
        members,
        sources: source_members,
    } = rows;
    let unpreventable = matches!(
        txn.node_at(&task)?.0.verb(),
        Some(Verb::Damage {
            unpreventable: true,
            ..
        })
    );
    let mut handles = Vec::with_capacity(sources.len());
    for (source, _) in &sources {
        handles.push(txn.damage_source_handles(source)?);
    }
    let entries = merged
        .iter()
        .enumerate()
        .map(|(n, each)| {
            let amount = &each.sum;
            let recipient = match each.recipient {
                TargetEntity::Player { player } => DamageRecipient::Player { player },
                TargetEntity::Object { object } => DamageRecipient::Permanent { object },
            };
            let (source, controller) = &sources[each.source];
            effects::PreparedDamage {
                source_appearance: None,
                source_handles: handles[each.source].clone(),
                id: DamageId(n as u32),
                source: source.clone(),
                controller: *controller,
                original_recipient: recipient,
                recipient,
                original_amount: amount.clone(),
                amount: amount.clone(),
                applied: vec![],
                unpreventable,
            }
        })
        .collect();
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let recipients = merged
        .into_iter()
        .map(|each| DamageRow {
            recipient: each.recipient,
            hits: each.hits,
        })
        .collect();
    task.stage = Stage::Step(StepProgress::Damage {
        amounts,
        members,
        sources: source_members,
        recipients,
    });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    txn.propose_damage(
        DamageKind::Noncombat,
        entries,
        cause,
        BatchCompletion::Evaluated { resume },
    )
}

fn complete_evaluated_damage(
    txn: &mut RulesTxn,
    resume: FrameLink,
    batch: &CommittedBatch,
    journal: &ActualJournal,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("missing kernel damage task".into());
    };
    let [receipt] = batch.occurrences.as_slice() else {
        return Err("unexpected kernel damage receipt".into());
    };
    // CR 614.9: saved rows precede replacements. Several sources can
    // name the same recipient, whose combined excess is on its last hit.
    let named = match &task.stage {
        Stage::Step(StepProgress::Damage { recipients, .. }) => recipients
            .first()
            .filter(|first| {
                recipients
                    .iter()
                    .all(|row| row.recipient == first.recipient)
            })
            .map(|first| first.recipient),
        _ => None,
    };
    let mut result = StepResult {
        events: vec![receipt.id.clone()],
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    for hit in &journal.actuals {
        let Some(Facet::Damage { hit: damage, .. }) = hit.facet(FacetKind::Damage) else {
            continue;
        };
        result
            .amount
            .as_mut()
            .expect("damage projection")
            .add(&damage.amount);
        match damage.recipient {
            DamageRecipient::Player { player } => {
                if !result.players.contains(&player) {
                    result.players.push(player);
                }
            }
            DamageRecipient::Permanent { object } => {
                if named == Some(TargetEntity::Object { object }) {
                    result.named_excess.add(&damage.excess);
                }
                if !result.objects.iter().any(|o| o.prior == object) {
                    result.objects.push(ResultObject {
                        components: Vec::new(),
                        prior: object,
                        successor: None,
                        controller_before: txn.current(object)?.controller,
                        destination: None,
                        public_card: None,
                        last_known: None,
                    });
                }
            }
        }
    }
    let outcome = InstructionOutcome::Damage {
        actual: Some(receipt.actual.clone()),
    };
    txn.complete_evaluated(&task, Some(result), [outcome])
}

#[allow(clippy::too_many_arguments)]
fn validate_damage_entries(
    txn: &RulesTxn,
    tx: &DamageGroup,
    recipients: &[DamageRow],
    amounts: &[Quantity],
    sources: &[ObjectId],
    source_rows: bool,
    width: usize,
    source_id: Option<ObjectId>,
    controller: Option<PlayerId>,
    hits: &[DamageHit],
    merged: Vec<MergedDamage>,
) -> Result<(), String> {
    let picks = &txn.entry(txn.kernel_root()?.stack_id)?.targets;
    let row_source = |row: &DamageRow| match row.hits.first() {
        Some(hit) if source_rows => *hit as usize % width,
        _ => 0,
    };
    let departure = txn.someone_left();
    for (n, (entry, row)) in tx.entries.iter().zip(recipients).enumerate() {
        // CR 120.3: a source member's row is dealt by that member.
        let source_id = match sources.get(row_source(row)) {
            Some(object) if source_rows => Some(*object),
            _ => source_id,
        };
        let mut sum = Quantity::zero();
        for (i, hit) in row.hits.iter().enumerate() {
            let Some(amount) = amounts.get(*hit as usize) else {
                return Err("kernel damage entry differs from its step".into());
            };
            if *amount <= Quantity::zero() || (i > 0 && row.hits[i - 1] >= *hit) {
                return Err("kernel damage entry differs from its step".into());
            }
            let part = (hits.get(*hit as usize / width)).ok_or("damage row has no hit")?;
            let share = target_share(picks, part, row.recipient)?;
            sum.add(share.as_ref().unwrap_or(amount));
        }
        let live = merged
            .iter()
            .find(|each| each.recipient == row.recipient && each.source == row_source(row));
        if entry.id != DamageId(n as u32)
            || (Some(entry.source.object) != source_id
                // CR 608.2h, 800.4a: a source that left still deals the damage.
                && !(departure
                    && source_id.is_none()
                    && txn.current(entry.source.object).is_err()))
            || entry.controller != controller.unwrap_or(entry.source.controller)
            || row.hits.is_empty()
            || entry.original_amount != sum
            || live.is_some_and(|live| live.hits != row.hits)
            || entry.original_recipient.entity() != row.recipient
        {
            return Err("kernel damage entry differs from its step".into());
        }
    }
    // CR 800.4a: removed seats and incarnations may still occur in the
    // proposal. The live portion must still agree with the step's scope.
    let mut surviving = vec![];
    for row in recipients {
        if match row.recipient {
            TargetEntity::Player { player } => txn.is_live(player),
            TargetEntity::Object { object } => txn.is_permanent_damage_recipient(object)?,
        } {
            surviving.push((row_source(row), row.recipient));
        }
    }
    let mut named: Vec<_> = (merged.into_iter())
        .map(|each| (each.source, each.recipient))
        .collect();
    // CR 800.4a: control a player's leaving ended can also move a permanent
    // into or out of the step's scope. Its damage was already proposed.
    if departure {
        let kept = |others: &[(usize, TargetEntity)], row: &(usize, TargetEntity)| {
            matches!(row.1, TargetEntity::Player { .. }) || others.contains(row)
        };
        let before = surviving.clone();
        surviving.retain(|row| kept(&named, row));
        named.retain(|row| kept(&before, row));
    }
    if surviving != named {
        return Err("kernel damage recipient differs from its step".into());
    }
    Ok(())
}

fn validate_damage_amounts(
    txn: &RulesTxn,
    task: &Task,
    hits: &[DamageHit],
    amounts: &[Quantity],
    members: &[PlayerId],
    sources: &[ObjectId],
) -> Result<(), String> {
    let seating = txn.seating();
    let departure = txn.someone_left();
    let readers =
        damage_readers(txn, task, (members, sources))?.unwrap_or_else(|| vec![Task::clone(task)]);
    for (row, amount) in amounts.iter().enumerate() {
        let (expression, reader) = (
            &hits[row / readers.len()].amount,
            &readers[row % readers.len()],
        );
        let bound =
            departure.then(|| crate::engine::kir::resolution_count_bound(seating, expression));
        if bound.flatten().is_some_and(|bound| *amount > bound) {
            return Err("kernel damage amount exceeds its step's bound".into());
        }
        if matches!(expression, Amount::Fixed { .. } | Amount::Var { .. })
            && txn.number(reader, expression)? != Resolved::Present(amount.clone())
        {
            return Err("kernel damage amount differs from its step".into());
        }
    }
    Ok(())
}

fn validate_evaluated_damage(
    txn: &RulesTxn,
    tx: &DamageGroup,
    cause: &BatchCause,
    resume: FrameLink,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel damage task".into());
    };
    if let Stage::Step(StepProgress::Fight { fighters }) = &task.stage {
        return super::fight::validate(txn, tx, cause, task, fighters);
    }
    let Stage::Step(StepProgress::Damage {
        amounts,
        members,
        sources,
        recipients,
    }) = &task.stage
    else {
        return Err("kernel damage task is not dealing damage".into());
    };
    let (node, block) = txn.node_at(task)?;
    let Some((_, Evaluated::Damage { source, hits })) =
        node.verb().and_then(|verb| verb.row().evaluated)
    else {
        return Err("kernel damage task does not name damage".into());
    };
    let frame = txn.kernel_root()?;
    // CR 608.2c: member rows exactly when a hit's amount reads the member.
    let member_rows = txn.player_action_scope(task)?.is_some()
        && hits.iter().any(|hit| hit.amount.as_fixed().is_none());
    // CR 120.3, 608.2h: source rows exactly for an object-distributed step,
    // one per source member it read; never both kinds.
    let source_rows = txn.object_action_scope(task)?.is_some();
    let width = members.len().max(sources.len()).max(1);
    // The source member index of a saved row, from its first hit.
    let row_source = |row: &DamageRow| match row.hits.first() {
        Some(hit) if source_rows => *hit as usize % width,
        _ => 0,
    };
    if tx.kind != DamageKind::Noncombat
        || *cause != txn.instruction_cause(frame, block)?
        || member_rows == members.is_empty()
        || source_rows == sources.is_empty()
        || !(members.is_empty() || sources.is_empty())
        || amounts.len() != hits.len() * width
        || amounts.iter().any(|amount| *amount < Quantity::zero())
        || recipients.is_empty()
        || recipients.len() > txn.damage_limit()
        || recipients
            .iter()
            .map(|row| (row_source(row), row.recipient))
            .collect::<BTreeSet<_>>()
            .len()
            != recipients.len()
        || recipients.iter().any(|row| {
            row.hits
                .iter()
                .any(|hit| source_rows && *hit as usize % width != row_source(row))
        })
        || tx.entries.len() != recipients.len()
    {
        return Err("invalid kernel damage transaction".into());
    }
    let invocation = txn.entry(frame.stack_id)?;
    let (source_id, controller) = match source {
        // Each source member's own row names it below.
        _ if source_rows => (None, None),
        Ref::Source => (invocation.source, Some(invocation.controller)),
        // CR 608.2h: a departed participant can still deal the damage.
        // Check its original identity through the same read used to deal it.
        Ref::EventObject { .. } | Ref::Past { .. } => (
            txn.damage_source_facts(task, source)?
                .map(|(facts, _)| facts.object),
            None,
        ),
        _ => (
            match txn.evaluated_object(task, source)? {
                Resolved::Present(object) => Some(object),
                Resolved::Absent(_) => None,
            },
            None,
        ),
    };
    // CR 120.4: each entry's original amount is the sum of the saved hits
    // naming its original recipient, whether that recipient is still in the
    // game or not (CR 800.4a), and compared with the original recipient so
    // it holds after a redirect moved the entry (CR 615). A live recipient's
    // hits are read again from the saved per-hit amounts.
    let merged = txn.merged_damage(task, hits, amounts, (members, sources))?;
    validate_damage_entries(
        txn,
        tx,
        recipients,
        amounts,
        sources,
        source_rows,
        width,
        source_id,
        controller,
        hits,
        merged,
    )?;
    validate_damage_amounts(txn, task, hits, amounts, members, sources)
}
