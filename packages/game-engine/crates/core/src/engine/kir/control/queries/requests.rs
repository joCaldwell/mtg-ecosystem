//! Decision requests, offered picks, payment candidates, and choice context for suspended kernel tasks.

use std::collections::BTreeSet;

use mtg_contracts::{
    BasicLandType, ChosenCostAction, ChosenObjectCost, Color, ObjectCost,
    kir::{
        CardPick, ChoiceDomain, CreatureType, Node, Pred, ResolutionCost, SetExpr, ValueDomain,
        ValueKind,
    },
};

use super::super::{AskKind, Stage, StepProgress, Task, execution, in_turn};
use crate::engine::{
    Candidate, Decision, Flag, Frame, ObjectId, PlayerId, Quantity, Reason, Rules, RulesTxn, Shape,
    stored_history,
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
    pub(in crate::engine::kir::control) fn resolution_object_cost(
        node: &Node,
    ) -> Option<&ChosenObjectCost> {
        resolution_object_cost(node)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn is_sacrifice_payment(node: &Node) -> bool {
        is_sacrifice_payment(node)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn object_payment_candidates(
        &self,
        player: PlayerId,
        node: &Node,
    ) -> Result<Vec<ObjectId>, String> {
        object_payment_candidates(self, player, node)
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

fn object_payment_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let (node, _) = txn.node_at(task)?;
    let required = matches!(node, Node::IfPays { required: true, .. });
    let decline = (!required).then_some(Candidate::Flag {
        flag: Flag::Decline,
    });
    let candidates = txn.object_payment_candidates(player, node)?;
    Ok(Some(
        txn.pick(
            player,
            if required {
                Reason::Sacrifice
            } else {
                Reason::OptionalEffect
            },
            decline
                .into_iter()
                .chain(
                    candidates
                        .into_iter()
                        .map(|object| Candidate::Object { object }),
                )
                .collect(),
            1,
            1,
        ),
    ))
}

fn value_choice_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let (Node::Choose { domain, .. }, _) = txn.node_at(task)? else {
        return Err("missing value choice node".into());
    };
    let (kind, candidates, minimum, maximum) = match domain {
        ChoiceDomain::Value {
            kind: ValueDomain::CounterKind,
        } => (
            ValueKind::CounterKind,
            task.movable_kinds(txn)?
                .into_iter()
                .map(|counter| Candidate::CounterKind { counter })
                .collect(),
            1,
            1,
        ),
        ChoiceDomain::Value {
            kind: ValueDomain::CreatureType,
        } => (
            ValueKind::CreatureType,
            CreatureType::all()
                .map(|kind| Candidate::CreatureType { kind })
                .collect(),
            1,
            1,
        ),
        ChoiceDomain::Value {
            kind: ValueDomain::BasicLandType,
        } => (
            ValueKind::BasicLandType,
            BasicLandType::ALL
                .map(|kind| Candidate::BasicLandType { kind })
                .into(),
            1,
            1,
        ),
        ChoiceDomain::Value {
            kind: ValueDomain::CardType { among },
        } => (
            ValueKind::CardType,
            among
                .iter()
                .map(|&kind| Candidate::CardType { kind })
                .collect(),
            1,
            1,
        ),
        // CR 105.4: the five colors; colorless is not a color.
        &ChoiceDomain::Value {
            kind: ValueDomain::Colors { minimum, maximum },
        } => (
            ValueKind::Colors,
            [Color::W, Color::U, Color::B, Color::R, Color::G]
                .into_iter()
                .map(|color| Candidate::Color { color })
                .collect(),
            minimum,
            maximum,
        ),
        // CR 608.2d, 800.4a: a concession can remove the last
        // possible option while the chooser is deciding.
        ChoiceDomain::Instructions { options } => {
            let possible = txn.possible_options(task, options)?;
            if possible.is_empty() {
                return Ok(None);
            }
            (
                ValueKind::Instruction,
                possible
                    .into_iter()
                    .map(|index| Candidate::Instruction { index })
                    .collect(),
                1,
                1,
            )
        }
        ChoiceDomain::Objects { .. }
        | ChoiceDomain::Division { .. }
        | ChoiceDomain::PerType { .. }
        | ChoiceDomain::Players { .. }
        | ChoiceDomain::Words { .. }
        | ChoiceDomain::Value {
            kind: ValueDomain::Coin { .. } | ValueDomain::Die { .. },
        } => {
            return Err("missing value choice node".into());
        }
    };
    Ok(Some(txn.pick(
        player,
        Reason::ChooseValue { kind: kind.into() },
        candidates,
        minimum,
        maximum,
    )))
}

fn vote_request(
    txn: &RulesTxn,
    task: &Task,
    player: PlayerId,
) -> Result<Option<Decision<Rules>>, String> {
    let (
        Node::Choose {
            domain: ChoiceDomain::Words { words },
            ..
        },
        _,
    ) = txn.node_at(task)?
    else {
        return Err("missing vote node".into());
    };
    let candidates = (0..words.len())
        .map(|index| {
            u8::try_from(index)
                .map(|index| Candidate::Instruction { index })
                .map_err(|_| "too many vote words".to_string())
        })
        .collect::<Result<_, _>>()?;
    Ok(Some(txn.pick(
        player,
        Reason::ChooseValue {
            kind: mtg_view::ChooseValueKind::Vote,
        },
        candidates,
        1,
        1,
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
    if matches!(txn.node_at(task)?.0, Node::Optional { up_to: true, .. }) {
        return Ok(Some(txn.decision(
            player,
            reason,
            vec![],
            Shape::Number {
                min: Quantity::zero(),
                max: Some(txn.optional_draw_count(task)?),
            },
        )));
    }
    Ok(Some(txn.pick_flags(
        player,
        reason,
        &[Flag::Accept, Flag::Decline],
    )))
}

fn pick_players_request(
    txn: &RulesTxn,
    player: PlayerId,
    candidates: &[PlayerId],
    minimum: usize,
    maximum: usize,
) -> Result<Option<Decision<Rules>>, String> {
    // CR 608.2d, 800.4a: one answer names every chosen player; a
    // player who has left is not offered.
    let offered: Vec<_> = candidates
        .iter()
        .filter(|player| txn.is_live(**player))
        .map(|&player| Candidate::Player { player })
        .collect();
    let maximum = maximum.min(offered.len());
    let bound = |n: usize| u32::try_from(n).map_err(|_| "too many player candidates");
    Ok(Some(txn.pick(
        player,
        Reason::ResolveEntityChoice,
        offered,
        bound(minimum.min(maximum))?,
        bound(maximum)?,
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
            if txn.node_at(task)?.0.pile_partition().is_some() {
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
        return Ok(Some(txn.order(
            player,
            if cards.is_some_and(|cards| cards.beneath()) {
                Reason::OrderLibraryBottom
            } else {
                Reason::OrderLibraryTop
            },
            candidates,
            bound(maximum)?,
        )));
    }
    Ok(
        if candidates.is_empty() && !cards.as_ref().is_some_and(CardPick::hidden) {
            None
        } else {
            Some(txn.pick(
                player,
                if cards.is_some() {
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
        },
    )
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
    let Some(player) = task.chooser().filter(|p| txn.is_live(*p)) else {
        return Ok(None);
    };
    if !txn.still_offered(task)? {
        return Ok(None);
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
    if let Some(progress) = task.search_progress() {
        return txn.search_request(task, progress);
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
    if matches!(task.stage, Stage::Ask(AskKind::ObjectPayment { .. })) {
        return object_payment_request(txn, task, player);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Value { .. })) {
        return value_choice_request(txn, task, player);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Each { .. })) {
        return txn.each_request(task, player);
    }
    // CR 701.38a: the voter names one of the vote's words; the ballots
    // already cast are public in the vote record (CR 101.4b).
    if matches!(task.stage, Stage::Ask(AskKind::Vote { .. })) {
        return vote_request(txn, task, player);
    }
    if let Stage::Ask(AskKind::OptionalDraws { choices, .. }) = &task.stage {
        return optional_draws_request(txn, task, player, choices);
    }
    if let Stage::Ask(AskKind::PickPlayers {
        candidates,
        minimum,
        maximum,
        ..
    }) = &task.stage
    {
        return pick_players_request(txn, player, candidates, *minimum, *maximum);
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
        domain: ChoiceDomain::Objects { set, .. },
        ..
    } = node
    else {
        return Err("missing object choice".into());
    };
    let permitted: BTreeSet<_> = txn.control_objects(task, set)?.into_iter().collect();
    let objects: Vec<_> = remaining
        .iter()
        .copied()
        .filter(|id| txn.current(*id).is_ok() && permitted.contains(id))
        .collect();
    let size = objects.len();
    Ok((objects, minimum.min(size), maximum.min(size)))
}

fn still_offered(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    match (&task.stage, txn.node_at(task)?.0) {
        (Stage::Ask(AskKind::Optional { .. }), Node::Optional { node, .. }) => {
            txn.performable(task, node)
        }
        (Stage::Ask(AskKind::PickPlayers { candidates, .. }), _) => {
            Ok(candidates.iter().any(|player| txn.is_live(*player)))
        }
        (Stage::Ask(AskKind::Divide { candidates, .. }), _) => Ok(txn.division_offered(candidates)),
        // CR 701.20e, 800.4a: asked while any inspected card remains, even
        // when none qualifies.
        (
            Stage::Ask(AskKind::PickInspected { .. }),
            Node::Choose {
                domain:
                    ChoiceDomain::Objects {
                        set: SetExpr::Revealed { var, except, .. },
                        ..
                    },
                ..
            },
        ) => Ok(!txn
            .revealed_objects(task, *var, &Pred::default(), *except)?
            .is_empty()),
        (Stage::Ask(AskKind::Pick { .. }), node) if node.attachment_operands().is_some() => {
            execution::current_pick(txn, task, node)
        }
        (Stage::Ask(AskKind::ObjectPayment { payer }), node)
            if RulesTxn::is_sacrifice_payment(node) =>
        {
            Ok(!txn.object_payment_candidates(*payer, node)?.is_empty())
        }
        _ => Ok(true),
    }
}

fn resolution_object_cost(node: &Node) -> Option<&ChosenObjectCost> {
    match node {
        Node::IfPays { payment, .. } | Node::UnlessPays { payment, .. } => match payment {
            ResolutionCost::Object {
                cost: ObjectCost::Chosen(cost),
            } => Some(cost),
            _ => None,
        },
        _ => None,
    }
}

fn is_sacrifice_payment(node: &Node) -> bool {
    RulesTxn::resolution_object_cost(node)
        .is_some_and(|cost| cost.action == ChosenCostAction::Sacrifice)
}

fn object_payment_candidates(
    txn: &RulesTxn,
    player: PlayerId,
    node: &Node,
) -> Result<Vec<ObjectId>, String> {
    let cost = RulesTxn::resolution_object_cost(node).ok_or("missing resolution object cost")?;
    // CR 118.12a: the activation cost's candidates for any action; "another"
    // excludes the resolving source. A resolution payment keeps no receipt,
    // so a token may pay a return (it then ceases to exist, CR 111.7).
    let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
    txn.eligible_cost_objects(player, source, cost, false, false)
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
