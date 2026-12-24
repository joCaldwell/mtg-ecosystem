//! Snapshot and invariant validation for suspended kernel tasks.

use std::collections::BTreeSet;

use mtg_contracts::{
    ObjectCost,
    kir::{
        Amount, ChoiceBy, ChoiceDomain, Domain, Node, PlayerExpr, Pred, ResolutionCost, SetExpr,
        Verb,
    },
};

use super::super::{AskKind, Frame, FrameLink, REPEAT_LIMIT, Stage, StepProgress, Task, in_turn};
use super::choose::{capped, current_pick, inspected_pick, vote_order};
use super::payment::{defined_x, scalar_payment};
use crate::engine::{ActionBinding, ObjectId, PlayerId, Quantity, Resolving, RulesTxn, Zone};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn validate_kernel_task(
        &self,
        task: &Task,
        depth: usize,
    ) -> Result<(), String> {
        validate_kernel_task(self, task, depth)
    }
}

fn validate_finish_action(
    txn: &RulesTxn,
    task: &Task,
    binding: &ActionBinding,
) -> Result<(), String> {
    // The action itself may already have changed the participant's
    // counters and characteristics. Authenticate the original actor
    // and incarnation independently of those mutable facts.
    txn.validate_fact_identity(&binding.participant)?;
    let current = task.participant(txn)?.ok_or("invalid suspended action")?;
    if binding.origin != current.origin
        || binding.role != current.role
        || binding.action != current.action
        || binding.participant.zone != Zone::Battlefield
        || binding.participant.object != current.participant.object
        // CR 701.44a–b, 800.4a. A change of control cannot reassign
        // an action in progress. The child binding and any placement
        // record authenticate the actor independently of current control.
        || !txn.state.rules.original_seating.contains(&binding.participant.controller)
    {
        return Err("invalid suspended action".into());
    }
    Ok(())
}

fn validate_vote_stage(
    txn: &RulesTxn,
    task: &Task,
    starting: &PlayerExpr,
    words: &[String],
    remaining: &[PlayerId],
    record: u64,
) -> Result<(), String> {
    let [starting] = txn.control_players(task, starting)?[..] else {
        return Err("a vote starts with one player".into());
    };
    let cast = txn.own_ballots(record, words)?;
    if vote_order(starting).any(|seat| {
        txn.is_live(seat)
            && !remaining.contains(&seat)
            && cast.iter().all(|ballot| ballot.voter != seat)
    }) {
        return Err("a live seat is missing from its vote".into());
    }
    let mut ordered = cast
        .iter()
        .map(|ballot| ballot.voter)
        .chain(remaining.iter().copied());
    let mut next = ordered.next();
    for seat in vote_order(starting) {
        if next == Some(seat) {
            next = ordered.next();
        }
    }
    if remaining.is_empty() || next.is_some() {
        return Err("invalid vote progress".into());
    }
    Ok(())
}

fn validate_optional_draws_stage(
    txn: &RulesTxn,
    task: &Task,
    named: &PlayerExpr,
    up_to: bool,
    remaining: &[PlayerId],
    choices: &[(PlayerId, Quantity)],
) -> Result<(), String> {
    // CR 107.1c: a count from 0 to N, or all or none of the draw.
    let most = txn.optional_draw_count(task)?;
    if choices.iter().any(|(_, count)| {
        count.is_negative()
            || *count > most
            || (!up_to && *count != Quantity::zero() && *count != most)
    }) {
        return Err("invalid optional draw count".into());
    }
    if !named.is_group() {
        return if remaining.len() == 1 && choices.is_empty() {
            Ok(())
        } else {
            Err("invalid optional draw chooser".into())
        };
    }
    // CR 800.4a: a player who left since keeps the choice already made.
    let players = txn.control_players(task, named)?;
    let mut ordered = choices
        .iter()
        .map(|(player, _)| *player)
        .chain(remaining.iter().copied());
    let mut next = ordered.next();
    for player in txn
        .apnap_seats()
        .filter(|&player| players.contains(&player) || !txn.is_live(player))
    {
        if next == Some(player) {
            next = ordered.next();
        }
    }
    if remaining.is_empty() || next.is_some() {
        return Err("invalid optional draw choices".into());
    }
    Ok(())
}

fn validate_scalar_payment_stage(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    payer: PlayerId,
    amount: &Quantity,
) -> Result<(), String> {
    let (price, event) = scalar_payment(txn, task, node, payer)?;
    // CR 104.3a, 800.4a/j. Between concession and the next step a
    // departed payer still owns the offer that will be skipped.
    if price != *amount || (txn.is_live(payer) && event.is_none()) {
        return Err("kernel payment differs from its node".into());
    }
    // CR 608.2h: the held X was read as the payment was offered;
    // only a player's departure since then can change that reading.
    if let Node::IfPays { x: Some(x), .. } = node {
        let mut offered = task.clone();
        offered.stage = Stage::Run;
        if defined_x(txn, &offered, x)?.as_ref() != Some(amount)
            && (0..4).all(|seat| txn.is_live(PlayerId(seat)))
        {
            return Err("kernel payment X differs from its definition".into());
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_pick_stage(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    chooser: PlayerId,
    remaining: &[ObjectId],
    minimum: usize,
    maximum: usize,
    named: &PlayerExpr,
    from: &SetExpr,
    admitted_minimum: &Amount,
    admitted_maximum: &Amount,
) -> Result<(), String> {
    if node.attachment_operands().is_some() {
        return if current_pick(txn, task, node)? {
            Ok(())
        } else {
            Err("kernel attachment pick differs from its legal pairs".into())
        };
    }
    if txn.control_players(task, named)? != [chooser] {
        return Err("kernel choice differs from its chooser".into());
    }
    // CR 800.4a: a departure can change eligibility in either
    // direction. The saved bounds describe the original offer.
    let bound = |amount: &Amount| -> Result<usize, String> {
        if matches!(amount, Amount::Count { set } if set == from) {
            return Ok(remaining.len());
        }
        Ok(capped(&txn.control_amount(task, amount)?, remaining.len()))
    };
    if minimum != bound(admitted_minimum)? || maximum != bound(admitted_maximum)? {
        return Err("kernel choice differs from its bounds".into());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_pick_inspected_stage(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    chooser: PlayerId,
    eligible: &[ObjectId],
    minimum: usize,
    maximum: usize,
    named: &PlayerExpr,
    from: &SetExpr,
    pool_var: u32,
    except: Option<u32>,
    admitted_minimum: &Amount,
    admitted_maximum: &Amount,
) -> Result<(), String> {
    if txn.control_players(task, named)? != [chooser] {
        return Err("kernel choice differs from its chooser".into());
    }
    if !txn.is_live(chooser) {
        return Ok(());
    }
    let bound = |q: Quantity| (q.to_u32().unwrap_or(u32::MAX) as usize).min(eligible.len());
    // CR 800.4a: a concession may remove inspected cards after the
    // question was installed; the rest are still the eligible ones.
    let pool = txn.revealed_objects(task, pool_var, &Pred::default(), except)?;
    if !inspected_pick(task, node, pool_var)
        || eligible
            .iter()
            .any(|object| txn.current(*object).is_ok() && !pool.contains(object))
        || txn.control_objects(task, from)? != txn.inspected_offer(eligible)
        || bound(txn.control_amount(task, admitted_minimum)?) != minimum
        || bound(txn.control_amount(task, admitted_maximum)?) != maximum
        || minimum > maximum
    {
        return Err("invalid inspected choice".into());
    }
    Ok(())
}

fn validate_pick_players_stage(
    txn: &RulesTxn,
    task: &Task,
    chooser: PlayerId,
    candidates: &[PlayerId],
    named: &PlayerExpr,
    players: &PlayerExpr,
) -> Result<(), String> {
    if txn.control_players(task, named)? != [chooser] {
        return Err("kernel choice differs from its chooser".into());
    }
    let permitted = txn.control_players(task, players)?;
    if candidates
        .iter()
        .any(|player| txn.is_live(*player) && !permitted.contains(player))
    {
        return Err("kernel choice includes an unrelated player".into());
    }
    Ok(())
}

fn validate_ask_stage(
    txn: &RulesTxn,
    task: &Task,
    root: &Resolving,
    ask: &AskKind,
    node: &Node,
) -> Result<(), String> {
    match (ask, node) {
        (AskKind::Divide { .. }, node) => txn.validate_division(task, node),
        (AskKind::Mana { .. }, node) => txn.validate_mana(task, node),
        // The saved chooser is the one the admitted node names.
        (
            AskKind::Optional { chooser },
            Node::Optional {
                chooser: named,
                up_to: false,
                node: child,
            },
        ) => {
            if txn.control_players(task, named)? != [*chooser]
                || (child.attachment_operands().is_some() && !txn.performable(task, child)?)
            {
                return Err("kernel chooser differs from its node".into());
            }
            Ok(())
        }
        (
            AskKind::Value { chooser },
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain: ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. },
                ..
            },
        ) if txn.control_players(task, named)? == [*chooser] => Ok(()),
        (
            AskKind::Each { .. },
            node @ Node::Choose {
                chooser: ChoiceBy::Each { .. },
                ..
            },
        ) => txn.validate_each_stage(task, node),
        // CR 701.38a: the vote is this resolution's own record between the
        // node's words; the ballots cast and the voters left are a
        // subsequence of the seats in turn order from the starting player,
        // and every player still in the game is among them, so each votes.
        // A ballot cast before its voter left stays (CR 800.4a).
        (
            AskKind::Vote { remaining, record },
            Node::Choose {
                chooser: ChoiceBy::Vote { starting },
                domain: ChoiceDomain::Words { words },
                ..
            },
        ) => validate_vote_stage(txn, task, starting, words, remaining, *record),
        (
            AskKind::OptionalDraws { remaining, choices },
            Node::Optional {
                chooser: named,
                up_to,
                node,
            },
        ) if (named.is_group() || *up_to)
            && matches!(node.verb(), Some(Verb::Draw { player, .. }) if player == named) =>
        {
            validate_optional_draws_stage(txn, task, named, *up_to, remaining, choices)
        }
        (
            AskKind::ObjectPayment { payer },
            Node::IfPays {
                payer: named,
                payment:
                    ResolutionCost::Object {
                        cost: ObjectCost::Chosen(_),
                    },
                ..
            }
            | Node::UnlessPays {
                payer: named,
                payment:
                    ResolutionCost::Object {
                        cost: ObjectCost::Chosen(_),
                    },
                ..
            },
        ) => {
            if txn.control_players(task, named)? != [*payer] {
                return Err("kernel object payment differs from its node".into());
            }
            Ok(())
        }
        // CR 118.12: the saved payer and amount are the admitted terms.
        (AskKind::ScalarPayment { payer, amount }, _) => {
            validate_scalar_payment_stage(txn, task, node, *payer, amount)
        }
        (
            AskKind::Pick {
                chooser,
                remaining,
                minimum,
                maximum,
                ..
            },
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum: admitted_minimum,
                        maximum: admitted_maximum,
                    },
                ..
            },
        ) if !matches!(from, SetExpr::Revealed { var, .. } if inspected_pick(task, node, *var))
            && minimum <= maximum
            && !remaining.is_empty()
            && *maximum > 0
            && remaining.iter().collect::<BTreeSet<_>>().len() == remaining.len() =>
        {
            validate_pick_stage(
                txn,
                task,
                node,
                *chooser,
                remaining,
                *minimum,
                *maximum,
                named,
                from,
                admitted_minimum,
                admitted_maximum,
            )
        }
        // CR 700.3, 701.20e: one choice over the inspected pool, with the
        // eligible cards and bounds the node gives now.
        (
            AskKind::PickInspected {
                chooser,
                eligible,
                minimum,
                maximum,
            },
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain:
                    ChoiceDomain::Objects {
                        set:
                            from @ SetExpr::Revealed {
                                var: pool_var,
                                except,
                                ..
                            },
                        minimum: admitted_minimum,
                        maximum: admitted_maximum,
                    },
                ..
            },
        ) => validate_pick_inspected_stage(
            txn,
            task,
            node,
            *chooser,
            eligible,
            *minimum,
            *maximum,
            named,
            from,
            *pool_var,
            *except,
            admitted_minimum,
            admitted_maximum,
        ),
        // CR 608.2d, 800.4a: the saved candidates are the admitted
        // domain's players, less any who have since left the game.
        (
            AskKind::PickPlayers {
                chooser,
                candidates,
                minimum,
                maximum,
            },
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named },
                domain: ChoiceDomain::Players { players, .. },
                ..
            },
        ) if minimum <= maximum
            && *maximum <= candidates.len()
            && !candidates.is_empty()
            && candidates.iter().collect::<BTreeSet<_>>().len() == candidates.len() =>
        {
            validate_pick_players_stage(txn, task, *chooser, candidates, named, players)
        }
        _ => Err("invalid kernel suspension".into()),
    }
}

fn validate_kernel_task(txn: &RulesTxn, task: &Task, depth: usize) -> Result<(), String> {
    let (node, _) = txn.node_at(task)?;
    let root = txn.kernel_root()?;
    txn.validate_resolving(root)?;
    if root
        .condition_check
        .as_ref()
        .is_some_and(|check| !check.passed)
    {
        return Err("snapshot kernel task after failed intervening condition".into());
    }
    if task.chooser().is_some_and(|p| p.0 >= 4) {
        return Err("invalid kernel chooser".into());
    }
    if !matches!(task.stage, Stage::Complete { .. })
        && !matches!(txn.state.rules.frames.get(1), Some(Frame::Kernel { task }) if matches!(task.stage, Stage::Complete { .. }))
    {
        return Err("missing kernel completion".into());
    }
    txn.validate_step_address(task)?;
    // The step the current frame resumes still owns its picks and progress
    // while that frame's decision is active: a replacement order replays it
    // (CR 616.1) and a reveal as drawn continues its draws (CR 702.94a).
    let resumed = txn.state.rules.frame.parent() == Some(FrameLink(depth));
    let active = depth == txn.state.rules.frames.len() || resumed;
    match (&task.stage, node) {
        (Stage::Step(StepProgress::Search { search: progress }), Node::Do(Verb::Search { .. }))
            if active =>
        {
            txn.validate_search(task, progress)
        }
        (Stage::Step(StepProgress::PartitionCaptured { captured }), Node::Do(_)) if active => {
            txn.validate_partition(task, captured)
        }
        (Stage::Step(progress), Node::Do(verb @ Verb::Draw { .. })) if active => {
            txn.validate_sequence(task, progress, verb, resumed)
        }
        // CR 608.2h, 121.2c: a member's draws, staged with the count fixed
        // before the first member drew, wait for the members before it.
        (Stage::Step(progress), Node::Do(verb @ Verb::Draw { .. }))
            if txn.player_action_scope(task)?.is_some() && progress.unstarted_sequence() =>
        {
            txn.validate_sequence(task, progress, verb, false)
        }
        (
            Stage::Step(progress @ StepProgress::Collect { .. }),
            Node::Do(Verb::Sacrifice { .. } | Verb::Discard { .. }),
        ) if active => txn.validate_collect(task, progress),
        (
            Stage::Step(progress @ StepProgress::Sample { .. }),
            Node::Do(Verb::Discard { random: true, .. }),
        ) if active => txn.validate_sample(task, progress),
        (
            Stage::Step(StepProgress::RandomChoice { .. }),
            Node::Choose {
                chooser: ChoiceBy::Random { .. },
                ..
            },
        ) if active => txn.validate_random_choice(task),
        (Stage::Step(StepProgress::Plays { play }), Node::Do(Verb::Play { .. })) => {
            txn.validate_plays(task, play, depth)
        }
        (Stage::Step(progress @ StepProgress::Moves { .. }), Node::Do(Verb::Move { .. }))
            if active =>
        {
            txn.validate_moves(task, progress)
        }
        (Stage::Ask(ask), _) => validate_ask_stage(txn, task, root, ask, node),
        (Stage::Step(StepProgress::Transfer { .. }), Node::Do(Verb::TransferCounters { .. }))
            if txn.specialist_resumes(depth) =>
        {
            Ok(())
        }
        // A specialist transaction holds this saved task as its parent.
        (Stage::Step(StepProgress::Damage { .. } | StepProgress::Counters { .. }), Node::Do(_))
            if txn.specialist_resumes(depth) =>
        {
            Ok(())
        }
        (Stage::Complete { outcomes, .. }, _)
            if task.resume == FrameLink(0)
                && task.path.is_empty()
                && task.iterations.is_empty()
                && task.bindings.is_empty()
                && depth == 1
                && depth < txn.state.rules.frames.len() =>
        {
            txn.validate_step_results()?;
            let instruction =
                &txn.program_for(txn.entry(root.stack_id)?)?.instructions[root.cursor as usize];
            for outcome in outcomes {
                txn.validate_counter_outcome(root, root.cursor, instruction, outcome)?;
            }
            Ok(())
        }
        (Stage::AwaitProcedure, Node::Do(verb))
            if depth < txn.state.rules.frames.len() && txn.procedure_child(depth, verb) =>
        {
            Ok(())
        }
        (Stage::FinishPlayerAction { .. }, Node::Perform { .. }) => task.completion(txn).map(drop),
        (Stage::FinishAction { binding }, Node::Perform { .. }) => {
            validate_finish_action(txn, task, binding)
        }
        (Stage::Run, _) => Ok(()),
        // CR 608.2c: between passes; a capped repeat keeps its remaining count.
        (Stage::Repeat { iteration, more }, Node::Repeat { more: capped, .. })
            if *iteration < REPEAT_LIMIT && more.is_some() == capped.is_some() =>
        {
            Ok(())
        }
        (
            Stage::Order { remaining, done },
            Node::ForEach {
                over:
                    Domain::Objects {
                        set: SetExpr::TappedFor { .. },
                    },
                ..
            },
        ) => in_turn::validate_order(txn, remaining, *done),
        _ => Err("invalid kernel suspension".into()),
    }
}
