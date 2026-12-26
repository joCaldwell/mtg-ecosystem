//! Sacrifice and discard collection, move commitment, and collection validation.

use std::collections::{BTreeMap, BTreeSet};

use mtg_contracts::{
    PickFate,
    kir::{Amount, Evaluated, PlayerExpr, Resolved, SetExpr, Verb, VerbSignature},
};

use super::super::super::{Stage, Task};
use super::super::hidden::{PlayerCounts, any_number, count_of, counts_fit};
use super::super::{StepProgress, StepResult, departed_facts};
use crate::engine::{
    Candidate, CommittedBatch, Decision, EventFacts, EventGroup, InstructionOutcome, ObjectId,
    PlayerId, ProposedEvent, Quantity, Reason, Rules, RulesTxn, Zone, ZoneAction,
};

impl RulesTxn {
    /// CR 701.21a: whether `player` can sacrifice `object` now.
    #[inline]
    pub(in crate::engine) fn sacrificeable(&self, player: PlayerId, object: ObjectId) -> bool {
        sacrificeable(self, player, object)
    }

    /// CR 701.21a, 608.2h: the permanents `player` may choose to sacrifice:
    /// those they control that match the filter now, or only the ones with
    /// the greatest power among them, every tie included.
    #[inline]
    pub(in crate::engine::kir::control) fn kernel_sacrifice_candidates(
        &self,
        task: &Task,
        operands: &Evaluated<'_>,
        player: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        kernel_sacrifice_candidates(self, task, operands, player)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn collect_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        collect_request(self, task)
    }

    #[inline]
    fn collection_candidates(
        &self,
        task: &Task,
        operands: &Evaluated<'_>,
        player: PlayerId,
    ) -> Result<Vec<ObjectId>, String> {
        collection_candidates(self, task, operands, player)
    }

    /// CR 101.4: collect each player's choice, then commit the live
    /// selected objects in one event.
    #[inline]
    pub(in crate::engine::kir::control) fn step_collect(
        &mut self,
        task: Task,
    ) -> Result<(), String> {
        step_collect(self, task)
    }

    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn commit_kernel_moves(
        &mut self,
        task: Task,
        chosen: Vec<(PlayerId, ObjectId)>,
        block: u32,
    ) -> Result<(), String> {
        commit_kernel_moves(self, task, chosen, block)
    }

    #[inline]
    fn propose_kernel_move(
        verb: &Verb,
        player: PlayerId,
        object: ObjectId,
    ) -> Result<ProposedEvent, String> {
        propose_kernel_move(verb, player, object)
    }

    /// CR 400.7, 701.9, 701.21: a committed movement supplies its exact prior
    /// and succeeding incarnations. Public decisions never read this result.
    #[inline]
    fn finish_moves(&mut self, task: &Task, batch: Option<&CommittedBatch>) -> Result<(), String> {
        finish_moves(self, task, batch)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_collect(
        &self,
        task: &Task,
        progress: &StepProgress,
    ) -> Result<(), String> {
        validate_collect(self, task, progress)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn perform_named_discard(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    amount: Option<&Amount>,
    random: bool,
    what: &SetExpr,
    block: u32,
    empty: InstructionOutcome,
) -> Result<(), String> {
    if amount.is_some() || random {
        return Err("named discard with a count or random selection".into());
    }
    let Resolved::Present(players) = txn.evaluated_players(&task, player)? else {
        return txn.complete_evaluated(&task, None, [empty]);
    };
    let Resolved::Present(objects) = txn.evaluated_objects(&task, what)? else {
        return txn.complete_evaluated(&task, None, [empty]);
    };
    let mut chosen = vec![];
    for object in objects {
        let Ok(current) = txn.current(object) else {
            continue;
        };
        if let Zone::Hand { owner } = current.zone
            && players.contains(&owner)
            && txn.is_live(owner)
        {
            chosen.push((owner, object));
        }
    }
    txn.commit_kernel_moves(task, chosen, block)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn perform_sacrifice(
    txn: &mut RulesTxn,
    task: Task,
    signature: &'static VerbSignature,
    operands: &Evaluated<'_>,
    player: &PlayerExpr,
    up_to: bool,
    amount: Quantity,
    block: u32,
    empty: InstructionOutcome,
    performed: StepResult,
) -> Result<(), String> {
    let recipient = &signature.slots[0];
    let Some(players) =
        RulesTxn::present_operand(recipient, txn.evaluated_players(&task, player)?)?
    else {
        return txn.complete_evaluated(&task, None, [empty]);
    };
    let amount = match operands.amount() {
        None if up_to => any_number(),
        _ => amount,
    };
    if operands.amount().is_none() && !up_to {
        // CR 701.21a: "sacrifices all ... they control": every
        // qualifying permanent each player controls, without a
        // choice, in one event.
        let mut chosen = vec![];
        for player in players {
            for object in txn.kernel_sacrifice_candidates(&task, operands, player)? {
                chosen.push((player, object));
            }
        }
        return txn.commit_kernel_moves(task, chosen, block);
    }
    if let Some(object) = (operands.designated()).filter(|_| amount > Quantity::zero()) {
        // CR 701.21a: a player sacrifices only a permanent they
        // control; a new incarnation is not "it" (CR 400.7).
        let Resolved::Present(object) = txn.evaluated_object(&task, object)? else {
            return txn.complete_evaluated(&task, Some(performed), [empty]);
        };
        let chosen: Vec<_> = players
            .into_iter()
            .filter(|p| txn.sacrificeable(*p, object))
            .take(1)
            .map(|p| (p, object))
            .collect();
        return txn.commit_kernel_moves(task, chosen, block);
    }
    let counts = players.into_iter().map(|p| (p, amount.clone())).collect();
    ask_sacrifices(txn, task, counts, empty, performed)
}

/// CR 101.4, 701.21a: each player chooses as many as their number, in turn
/// order, before any permanent is sacrificed.
pub(in crate::engine::kir::control::evaluated) fn ask_sacrifices(
    txn: &mut RulesTxn,
    mut task: Task,
    counts: PlayerCounts,
    empty: InstructionOutcome,
    performed: StepResult,
) -> Result<(), String> {
    if counts.iter().all(|(_, count)| count.is_zero()) {
        return txn.complete_evaluated(&task, Some(performed), [empty]);
    }
    task.stage = Stage::Step(StepProgress::Collect {
        remaining: counts.iter().map(|(player, _)| *player).collect(),
        chosen: vec![],
        counts,
        shown: Some(PickFate::Sacrificed),
    });
    txn.install_kernel(task);
    Ok(())
}

fn sacrificeable(txn: &RulesTxn, player: PlayerId, object: ObjectId) -> bool {
    txn.is_live(player)
        && txn
            .current(object)
            .is_ok_and(|o| o.id == object && o.present_on_battlefield() && o.controller == player)
}

fn kernel_sacrifice_candidates(
    txn: &RulesTxn,
    task: &Task,
    operands: &Evaluated<'_>,
    player: PlayerId,
) -> Result<Vec<ObjectId>, String> {
    let bound;
    let task = if let Some(members) = txn.player_action_members(task)? {
        let Some((_, member)) = members.into_iter().find(|(seat, _)| *seat == player) else {
            return Ok(vec![]);
        };
        bound = member;
        &bound
    } else {
        task
    };
    let Evaluated::Sacrifice { what, .. } = *operands else {
        return Err("sacrifice candidates outside a sacrifice".into());
    };
    if !txn.is_live(player) {
        return Ok(vec![]);
    }
    let Resolved::Present(objects) = txn.evaluated_objects(task, what)? else {
        return Ok(vec![]);
    };
    Ok(objects
        .into_iter()
        .filter(|object| txn.sacrificeable(player, *object))
        .collect())
}

fn collect_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Collect {
        remaining, counts, ..
    }) = &task.stage
    else {
        return Ok(None);
    };
    let Some(&player) = remaining.first().filter(|p| txn.is_live(**p)) else {
        return Ok(None);
    };
    let (node, _) = txn.node_at(task)?;
    let (_, operands) = node
        .verb()
        .and_then(|verb| verb.row().evaluated)
        .ok_or("missing collection signature")?;
    let options = txn.collection_candidates(task, &operands, player)?;
    let count = count_of(counts, player).to_u32().unwrap_or(u32::MAX) as usize;
    let count = count.min(options.len());
    let reason = match operands {
        Evaluated::Discard { .. } => Reason::ResolveDiscard,
        Evaluated::Sacrifice { player, .. }
            if player.is_group() || txn.player_action_scope(task)?.is_some() =>
        {
            Reason::ForcedSacrifice
        }
        _ => Reason::Sacrifice,
    };
    // CR 608.2d: a player with exactly as many legal objects as the count
    // has no choice to make; `step_collect` takes them all.
    if operands.up_to() {
        return Ok((count != 0).then(|| {
            let candidates = options
                .into_iter()
                .map(|object| Candidate::Object { object });
            txn.pick(player, reason, candidates.collect(), 0, count as u32)
        }));
    }
    Ok((count != 0 && count < options.len())
        .then(|| txn.pick_objects(player, reason, options, count)))
}

fn collection_candidates(
    txn: &RulesTxn,
    task: &Task,
    operands: &Evaluated<'_>,
    player: PlayerId,
) -> Result<Vec<ObjectId>, String> {
    match operands {
        Evaluated::Discard { .. } => Ok(if txn.is_live(player) {
            txn.action_hand(player)
        } else {
            vec![]
        }),
        Evaluated::Sacrifice { .. } => txn.kernel_sacrifice_candidates(task, operands, player),
        _ => Err("unsupported collection operands".into()),
    }
}

fn step_collect(txn: &mut RulesTxn, mut task: Task) -> Result<(), String> {
    let (node, block) = txn.node_at(&task)?;
    let node = node.clone();
    let (_, operands) = node
        .verb()
        .and_then(|verb| verb.row().evaluated)
        .ok_or("missing collection signature")?;
    let Stage::Step(StepProgress::Collect {
        mut remaining,
        mut chosen,
        counts,
        shown,
    }) = task.stage.clone()
    else {
        return Err("missing sacrifice collection".into());
    };
    let Some(player) = remaining.first().copied() else {
        chosen.retain(|(player, object)| {
            if shown.is_none() {
                txn.is_live(*player) && txn.zone(*object) == Some(Zone::Hand { owner: *player })
            } else {
                txn.sacrificeable(*player, *object)
            }
        });
        return txn.commit_kernel_moves(task, chosen, block);
    };
    let input = txn.rules_mut().pending.take();
    let options = txn.collection_candidates(&task, &operands, player)?;
    if !options.is_empty() {
        let wanted = count_of(&counts, player).to_u32().unwrap_or(u32::MAX) as usize;
        let wanted = wanted.min(options.len());
        let objects = match input {
            None if wanted == 0 => vec![],
            None if wanted == options.len() && !operands.up_to() => options.clone(),
            input => input.ok_or("missing object choice")?.objects()?,
        };
        if objects.len() > wanted
            || objects.len() != wanted && !operands.up_to()
            || objects.iter().any(|o| !options.contains(o))
            || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        {
            return Err("ineligible object choice".into());
        }
        chosen.extend(objects.into_iter().map(|object| (player, object)));
    }
    remaining.remove(0);
    task.stage = Stage::Step(StepProgress::Collect {
        remaining,
        chosen,
        counts,
        shown,
    });
    txn.install_kernel(task);
    Ok(())
}

fn commit_kernel_moves(
    txn: &mut RulesTxn,
    task: Task,
    chosen: Vec<(PlayerId, ObjectId)>,
    block: u32,
) -> Result<(), String> {
    if chosen.is_empty() {
        return txn.finish_moves(&task, None);
    }
    let verb = txn
        .node_at(&task)?
        .0
        .verb()
        .ok_or("missing movement verb")?;
    let mut occurrences: Vec<_> = chosen
        .iter()
        .map(|&(player, object)| RulesTxn::propose_kernel_move(verb, player, object))
        .collect::<Result<_, _>>()?;
    let group = if occurrences.len() == 1 && matches!(verb, Verb::Sacrifice { .. }) {
        EventGroup::Occurrence {
            proposed: occurrences.remove(0),
        }
    } else {
        EventGroup::Simultaneous { occurrences }
    };
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let batch = txn.commit_batch(cause, group)?;
    txn.finish_moves(&task, Some(&batch))
}

fn propose_kernel_move(
    verb: &Verb,
    player: PlayerId,
    object: ObjectId,
) -> Result<ProposedEvent, String> {
    match verb {
        Verb::Discard { .. } => Ok(ProposedEvent::DiscardCard { player, object }),
        Verb::Sacrifice { .. } => Ok(ProposedEvent::Sacrifice { player, object }),
        _ => Err("unexpected kernel movement verb".into()),
    }
}

fn finish_moves(
    txn: &mut RulesTxn,
    task: &Task,
    batch: Option<&CommittedBatch>,
) -> Result<(), String> {
    let discard = matches!(txn.node_at(task)?.0.verb(), Some(Verb::Discard { .. }));
    let mut members = if discard {
        txn.player_action_members(task)?.map(|members| {
            members
                .into_iter()
                .map(|(player, task)| {
                    let result = StepResult {
                        amount: Some(Quantity::zero()),
                        ..StepResult::default()
                    };
                    (player, (task, result))
                })
                .collect::<BTreeMap<_, _>>()
        })
    } else {
        None
    };
    let mut result = StepResult {
        amount: Some(Quantity::zero()),
        ..StepResult::default()
    };
    let mut outcomes = Vec::new();
    let mut discarded = Vec::new();
    for receipt in batch.into_iter().flat_map(|batch| &batch.occurrences) {
        let EventFacts {
            movements,
            action: Some(action),
            ..
        } = &receipt.actual
        else {
            return Err("unexpected kernel movement receipt".into());
        };
        let [movement] = movements.as_slice() else {
            return Err("unexpected kernel movement cardinality".into());
        };
        let (player, facts) = match action {
            ZoneAction::Sacrifice { player } => {
                outcomes.push(InstructionOutcome::Sacrificed {
                    player: *player,
                    movement: Some(movement.clone()),
                });
                (*player, None)
            }
            ZoneAction::Discard { player, .. } => {
                discarded.push(movement.clone());
                (*player, txn.public_move_characteristics(movement, batch)?)
            }
            ZoneAction::Mill { .. } => return Err("unexpected kernel movement action".into()),
        };
        let actual = match &mut members {
            Some(members) => &mut members.get_mut(&player).ok_or("unbound discard actor")?.1,
            None => &mut result,
        };
        actual.events.push(receipt.id.clone());
        actual.record_move(player, movement, facts, departed_facts(movement, batch));
    }
    if let Some(members) = members {
        for (_, (task, result)) in members {
            txn.record_result(&task, result)?;
        }
        return txn.complete_evaluated(task, None, [InstructionOutcome::Effect { actual: None }]);
    }
    if let Some(Verb::Discard { player, .. }) = txn.node_at(task)?.0.verb()
        && !player.is_group()
        && let Resolved::Present(players) = txn.evaluated_players(task, player)?
        && let [player] = players.as_slice()
    {
        outcomes.push(InstructionOutcome::Discarded {
            player: *player,
            movements: discarded,
        });
    }
    if outcomes.is_empty() {
        outcomes.push(InstructionOutcome::Effect { actual: None });
    }
    txn.complete_evaluated(task, Some(result), outcomes)
}

fn validate_collect(txn: &RulesTxn, task: &Task, progress: &StepProgress) -> Result<(), String> {
    let StepProgress::Collect {
        remaining,
        chosen,
        counts,
        shown,
    } = progress
    else {
        return Err("missing sacrifice collection".into());
    };
    let (node, _) = txn.node_at(task)?;
    let (_, operands) = node
        .verb()
        .and_then(|verb| verb.row().evaluated)
        .ok_or("missing collection signature")?;
    let player = match operands {
        Evaluated::Sacrifice { player, .. } if *shown == Some(PickFate::Sacrificed) => player,
        Evaluated::Discard {
            player,
            amount,
            up_to,
            random: false,
            what: None,
        } if shown.is_none() && (amount.is_some() || up_to) => {
            let bound = (amount, up_to);
            return txn.validate_private_choices(task, player, remaining, chosen, counts, bound);
        }
        _ => return Err("invalid object collection mode".into()),
    };
    let players = match txn.evaluated_players(task, player)? {
        Resolved::Present(players) => players,
        Resolved::Absent(_) => vec![],
    };
    let most = |p| count_of(counts, p).to_u32().unwrap_or(u32::MAX) as usize;
    if !counts_fit(txn, counts, remaining, &players)
        || operands.designated().is_some()
        || chosen.iter().any(|(p, _)| remaining.contains(p))
        || chosen
            .chunk_by(|a, b| a.0 == b.0)
            .any(|group| group.len() > most(group[0].0))
        || chosen.iter().map(|(_, o)| o).collect::<BTreeSet<_>>().len() != chosen.len()
        || chosen
            .iter()
            .any(|(_, o)| !txn.state.rules.cards.contains_key(&o.card))
    {
        return Err("invalid object collection".into());
    }
    Ok(())
}
