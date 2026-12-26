//! Decision requests, offered picks, payment candidates, and choice context for suspended kernel tasks.

use std::collections::BTreeSet;

use mtg_contracts::kir::{CardPick, ChoiceDomain, Node, SetExpr, ValueDomain, ValueKind};

use super::super::{AskKind, Stage, StepProgress, Task, choosing, execution, finding, in_turn};
use crate::engine::{
    Candidate, Decision, Flag, Frame, ObjectId, PlayerId, Quantity, Reason, Rules, RulesTxn, Shape,
    kept, stored_history,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn kernel_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        kernel_request(self, task)
    }

    /// CR 608.2d, 800.4a: a suspended optional choice is offered only while
    /// accepting it is still possible. A departure while it waits (the
    /// affected player conceding, a target leaving) withdraws the offer, as
    /// a departed chooser does; the continuation then skips the node.
    #[inline]
    pub(in crate::engine::kir::control) fn still_offered(
        &self,
        task: &Task,
    ) -> Result<bool, String> {
        still_offered(self, task)
    }

    #[inline]
    pub(in crate::engine) fn kernel_choice_context(
        &self,
        task: &Task,
    ) -> Result<(u32, Option<ObjectId>), String> {
        kernel_choice_context(self, task)
    }

    #[inline]
    pub(in crate::engine) fn kernel_charge(&self) -> usize {
        kernel_charge(self)
    }
}

pub(in crate::engine::kir::control) fn value_choice_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let (Node::Choose { domain, .. }, _) = txn.node_at(task)? else {
        return Err("missing value choice node".into());
    };
    let (kind, candidates, minimum, maximum) = match domain {
        ChoiceDomain::Value {
            kind: ValueDomain::CounterKind { on },
        } => (
            ValueKind::CounterKind.into(),
            task.offered_kinds(txn, on)?
                .into_iter()
                .map(|counter| Candidate::CounterKind { counter })
                .collect(),
            1,
            1,
        ),
        // CR 608.2d, 800.4a: a concession can remove the last
        // possible option while the chooser is deciding.
        ChoiceDomain::Instructions { .. } => {
            let possible = txn.possible_options(task, domain, task.chooser())?;
            if possible.is_empty() {
                return Ok(None);
            }
            (
                ValueKind::Instruction.into(),
                possible
                    .into_iter()
                    .map(|index| Candidate::Instruction { index })
                    .collect(),
                1,
                1,
            )
        }
        ChoiceDomain::Pile { .. } => (
            ValueKind::Instruction.into(),
            (0..2)
                .map(|index| Candidate::Instruction { index })
                .collect(),
            1,
            1,
        ),
        domain if let Some((candidates, shape)) = kept::unlisted_shape(txn, player, domain)? => {
            let kind = match &shape {
                Shape::Name { .. } => ValueKind::CardName.into(),
                _ => ValueKind::Number.into(),
            };
            let reason = Reason::ChooseValue { kind };
            return Ok(Some(txn.decision(player, reason, candidates, shape)));
        }
        domain => {
            let candidates = kept::candidates(domain)?.ok_or("missing value choice node")?;
            let (kind, minimum, maximum) = match domain {
                ChoiceDomain::Value { kind } => {
                    let (minimum, maximum) = match kind {
                        &ValueDomain::Colors {
                            minimum, maximum, ..
                        } => (minimum, maximum),
                        _ => (1, 1),
                    };
                    let kind = kind.kind().ok_or("missing value choice node")?;
                    (kind.into(), minimum, maximum)
                }
                _ => (mtg_view::ChooseValueKind::Word, 1, 1),
            };
            (kind, candidates, minimum, maximum)
        }
    };
    Ok(Some(txn.pick(
        player,
        Reason::ChooseValue { kind },
        candidates,
        minimum,
        maximum,
    )))
}

fn optional_draws_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
    choices: &[(PlayerId, Quantity)],
) -> Result<Option<Decision<Rules>>, String> {
    let reason = Reason::OptionalResolution {
        previous: choices.to_vec(),
    };
    // CR 107.1c: "up to N" names any count from 0 to N.
    Ok(Some(txn.decision(
        player,
        reason,
        vec![],
        Shape::Number {
            min: Quantity::zero(),
            max: Some(txn.optional_draw_count(task, player)?),
        },
    )))
}

fn pick_inspected_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
    eligible: &[ObjectId],
    minimum: usize,
    maximum: usize,
) -> Result<Option<Decision<Rules>>, String> {
    // CR 701.20e: one question, even when no card qualifies, so the
    // other players learn nothing from whether it is asked.
    // CR 800.4a: a card that left the game is not offered.
    let offered = txn.inspected_offer(eligible);
    let maximum = maximum.min(offered.len());
    let bound = |n: usize| u32::try_from(n).map_err(|_| "too many inspected candidates");
    Ok(Some(
        txn.pick(
            player,
            if txn.node_at(task)?.0.separated().is_some() {
                Reason::SeparatePiles
            } else {
                Reason::ChooseInspected
            },
            offered
                .into_iter()
                .map(|object| Candidate::Object { object })
                .collect(),
            bound(minimum.min(maximum))?,
            bound(maximum)?,
        ),
    ))
}

fn object_pick_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
    remaining: &[ObjectId],
    minimum: usize,
    maximum: usize,
) -> Result<Option<Decision<Rules>>, String> {
    let node = txn.node_at(task)?.0;
    let (objects, minimum, maximum) = offered_pick(txn, task, node, remaining, minimum, maximum)?;
    let candidates: Vec<_> = objects
        .into_iter()
        .map(|object| Candidate::Object { object })
        .collect();
    let bound = |n| u32::try_from(n).map_err(|_| "too many public candidates");
    let cards = node.card_pick();
    if cards.as_ref().is_some_and(CardPick::ordered) && maximum > 1 {
        return Ok(Some(txn.order_some(
            player,
            if cards.is_some_and(|cards| cards.beneath()) {
                Reason::OrderLibraryBottom
            } else {
                Reason::OrderLibraryTop
            },
            candidates,
            bound(minimum.min(maximum))?..=bound(maximum)?,
        )));
    }
    Ok(if candidates.is_empty() && !task.picks_hidden(node) {
        None
    } else {
        Some(txn.pick(
            player,
            if node.separated().is_some() {
                Reason::SeparatePiles
            } else if task.finds(node) {
                Reason::SearchLibrary
            } else if task.picks_unseen(node) {
                Reason::ChooseInspected
            } else if cards.is_some() {
                Reason::ResolveCardChoice
            } else if minimum == 1 && maximum == 1 {
                Reason::ResolveObjectChoice
            } else {
                Reason::ResolveEntityChoice
            },
            candidates,
            bound(minimum)?,
            bound(maximum)?,
        ))
    })
}

fn kernel_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    // CR 401.4: each owner in turn orders their own cards.
    if matches!(
        task.stage,
        Stage::Step(StepProgress::Moves {
            controller: None,
            ..
        })
    ) {
        return txn.move_request(task);
    }
    if let Stage::Order { remaining, .. } = &task.stage {
        return in_turn::request(txn, remaining);
    }
    if matches!(
        task.stage,
        Stage::Ask(AskKind::Choosing { naming: true, .. })
    ) {
        return choosing::naming_request(txn).map(Some);
    }
    let Some(player) = task.chooser().filter(|p| txn.is_live(*p)) else {
        return Ok(None);
    };
    if !txn.still_offered(task)? {
        return Ok(None);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Route { .. })) {
        let options = crate::engine::dungeons::destinations(txn, player, None);
        let kind = if txn.state.rules.players[player.0 as usize].dungeon.is_some() {
            mtg_view::ChooseValueKind::Room
        } else {
            mtg_view::ChooseValueKind::Dungeon
        };
        return Ok(Some(
            txn.pick(
                player,
                Reason::ChooseValue { kind },
                (0..options.len() as u8)
                    .map(|index| Candidate::Instruction { index })
                    .collect(),
                1,
                1,
            ),
        ));
    }
    if matches!(task.stage, Stage::Ask(AskKind::Divide { .. })) {
        return txn.division_request(task, player);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Mana { .. })) {
        return txn.mana_request(task);
    }
    if matches!(task.stage, Stage::Step(StepProgress::Collect { .. })) {
        return txn.collect_request(task);
    }
    if let Stage::Step(StepProgress::PartitionCaptured { captured }) = &task.stage {
        return txn.partition_request(task, captured).map(Some);
    }
    if matches!(task.stage, Stage::Step(StepProgress::Moves { .. })) {
        return txn.move_request(task);
    }
    if matches!(task.stage, Stage::Step(StepProgress::Plays { .. })) {
        return txn.play_request(task);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Choosing { .. })) {
        return choosing::request(txn, task, player);
    }
    if let Stage::Ask(AskKind::OptionalDraws { choices, .. }) = &task.stage {
        return optional_draws_request(txn, task, player, choices);
    }
    if let Stage::Ask(AskKind::PickInspected {
        eligible,
        minimum,
        maximum,
        ..
    }) = &task.stage
    {
        return pick_inspected_request(txn, task, player, eligible, *minimum, *maximum);
    }
    if let Some((_, remaining, minimum, maximum)) = task.object_pick() {
        return object_pick_request(txn, task, player, remaining, minimum, maximum);
    }
    Ok(Some(txn.pick_flags(
        player,
        Reason::OptionalEffect,
        &[Flag::Accept, Flag::Decline],
    )))
}

/// CR 608.2d, 609.3, 800.4a: keep the original order and exclude
/// newly eligible objects. Only surviving legal choices count toward bounds.
pub(in crate::engine::kir::control) fn offered_pick(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    remaining: &[ObjectId],
    minimum: usize,
    maximum: usize,
) -> Result<(Vec<ObjectId>, usize, usize), String> {
    let Node::Choose {
        domain: domain @ ChoiceDomain::Objects { set, .. },
        ..
    } = node
    else {
        return Err("missing object choice".into());
    };
    let permitted: BTreeSet<_> = (execution::pickable(txn, task, node, set)?.into_iter()).collect();
    let objects: Vec<_> = remaining
        .iter()
        .copied()
        .filter(|id| {
            permitted.contains(id)
                && (matches!(set, SetExpr::DamageSources { .. }) || txn.current(*id).is_ok())
        })
        .collect();
    if let (Some(together), Some((picked, maximum))) = (node.found_together(), task.found_so_far())
    {
        let fit = match picked.len() < maximum {
            true => finding::fitting(txn, task, together, &objects, picked)?,
            false => vec![],
        };
        let one = usize::from(!fit.is_empty());
        let owed = usize::from(finding::owes(txn, task, domain, picked, &fit)?);
        return Ok((fit, owed, one));
    }
    // CR 701.23b: what must be found is not asked about.
    let found = task.found_so_far().map_or(&[][..], |(found, _)| found);
    // CR 701.23a: a search for no cards still looks, and is asked alike
    // whatever is there.
    let none = maximum == 0 && task.finds(node);
    let objects: Vec<_> = (objects.into_iter())
        .filter(|card| !none && !found.contains(card))
        .collect();
    let size = objects.len();
    let left = |bound: usize| bound.saturating_sub(found.len()).min(size);
    Ok((objects, left(minimum), left(maximum)))
}

fn still_offered(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    match (&task.stage, txn.node_at(task)?.0) {
        (Stage::Ask(AskKind::Optional { .. }), Node::Optional { node, .. }) => {
            txn.performable(&task.child(0), node)
        }
        (Stage::Ask(AskKind::Divide { .. }), _) => txn.division_offered(task),
        // CR 701.20e, 800.4a: asked while any inspected card remains, even
        // when none qualifies.
        (
            Stage::Ask(AskKind::PickInspected { .. }),
            Node::Choose {
                domain: ChoiceDomain::Objects { set, .. },
                ..
            },
        ) if let Some(shown) = set.shown_cards() => {
            Ok(!txn.revealed_objects(task, shown.any())?.is_empty())
        }
        (Stage::Ask(AskKind::Pick { .. }), node) if node.attachment_operands().is_some() => {
            execution::current_pick(txn, task, node)
        }
        _ => Ok(true),
    }
}

fn kernel_choice_context(txn: &RulesTxn, task: &Task) -> Result<(u32, Option<ObjectId>), String> {
    let (node, block) = txn.node_at(task)?;
    Ok((block, task.candidate(node)))
}

fn kernel_charge(txn: &RulesTxn) -> usize {
    let charge = |frame: &Frame| match frame {
        Frame::Kernel { task } => stored_history::payload_charge(task),
        _ => 0,
    };
    (txn.state.rules.all_frames()).fold(0, |sum, f| sum.saturating_add(charge(f)))
}
