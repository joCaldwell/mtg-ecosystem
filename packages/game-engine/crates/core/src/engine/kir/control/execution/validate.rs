//! Snapshot and invariant validation for suspended kernel tasks.

use std::collections::BTreeSet;

use mtg_contracts::kir::{Amount, ChoiceBy, ChoiceDomain, Domain, Node, PlayerExpr, SetExpr, Verb};

use super::super::{
    AskKind, Asked, Frame, FrameLink, REPEAT_LIMIT, Stage, StepProgress, Task, choosing, finding,
    in_turn,
};
use super::choose::{capped, current_pick, inspected_pick};
use crate::engine::{ActionBinding, ObjectId, PlayerId, Quantity, RulesTxn, Zone};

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
        || !txn.seating().has(binding.participant.controller)
    {
        return Err("invalid suspended action".into());
    }
    Ok(())
}

fn validate_optional_draws_stage(
    txn: &RulesTxn,
    task: &Task,
    named: &PlayerExpr,
    remaining: &[PlayerId],
    choices: &[(PlayerId, Quantity)],
) -> Result<(), String> {
    // CR 107.1c: a count from 0 to N.
    for (player, count) in choices {
        if count.is_negative() || *count > txn.optional_draw_count(task, *player)? {
            return Err("invalid optional draw count".into());
        }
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

/// CR 800.4g: the saved chooser is the one the node names, or stands in for
/// them once they have left.
fn chosen_by(
    txn: &RulesTxn,
    task: &Task,
    named: &PlayerExpr,
    chooser: PlayerId,
) -> Result<(), String> {
    match txn.control_players(task, named)?[..] {
        [named] if choosing::chooses_for(txn, chooser, named) => Ok(()),
        _ => Err("kernel choice differs from its chooser".into()),
    }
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
    chosen_by(txn, task, named, chooser)?;
    // CR 800.4a: a departure can change eligibility in either
    // direction. The saved bounds describe the original offer.
    let bound = |amount: &Amount| -> Result<usize, String> {
        if amount.counts_all_of(from) {
            return Ok(remaining.len());
        }
        Ok(capped(&txn.amount(task, amount)?, remaining.len()))
    };
    // CR 608.2h: a computed number was read once, before anyone left.
    let left = || remaining.iter().any(|card| txn.current(*card).is_err());
    let known = |amount: &Amount| amount.as_fixed().is_some() || amount.counts_all_of(from);
    // One question for each card that must fit: how many could ever fit is
    // no limit of its own (`finding::pick_bounds`).
    let most = |amount: &Amount| match node.found_together() {
        Some(_) if !amount.counts_all_of(from) => {
            Ok(capped(&txn.amount(task, amount)?, usize::MAX))
        }
        _ => bound(amount),
    };
    let same = |now: usize, bound: Result<usize, String>| Ok::<_, String>(bound? == now);
    let lawful = match known(admitted_minimum) && known(admitted_maximum) {
        true => same(minimum, bound(admitted_minimum))? && same(maximum, most(admitted_maximum))?,
        false => {
            (maximum <= remaining.len() || node.found_together().is_some())
                && (left()
                    || same(minimum, bound(admitted_minimum))?
                        && same(maximum, most(admitted_maximum))?)
        }
    };
    if !lawful {
        return Err("kernel choice differs from its bounds".into());
    }
    if let Some((picked, _)) = task.found_so_far()
        && let Some(together) = node.found_together()
        && !picked.is_empty()
        && !(picked.len() < maximum
            && picked.iter().all(|card| remaining.contains(card))
            && (picked.iter().any(|card| txn.current(*card).is_err())
                || finding::fits(txn, task, together, picked)?))
    {
        return Err("picked objects don't fit together".into());
    }
    Ok(())
}

/// CR 701.23a-b: the cards on offer are the ones the search shows that fit,
/// and those found so far are among them, fit together and leave room.
fn validate_finding_stage(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    chooser: PlayerId,
    named: &PlayerExpr,
    domain: &ChoiceDomain,
) -> Result<(), String> {
    chosen_by(txn, task, named, chooser)?;
    let (
        Stage::Ask(AskKind::Pick {
            remaining,
            minimum,
            maximum,
            picked,
            ..
        }),
        ChoiceDomain::Objects { set, .. },
    ) = (&task.stage, domain)
    else {
        return Err("missing search".into());
    };
    let gone = |card: &ObjectId| txn.current(*card).is_err();
    let offered = txn.control_objects(task, set)?;
    let lawful = remaining
        .iter()
        .all(|card| gone(card) || offered.contains(card))
        && offered.iter().all(|card| remaining.contains(card))
        && (remaining.iter().any(gone)
            || finding::pick_bounds(txn, task, domain, remaining)? == (*minimum, *maximum))
        && match node.found_together() {
            // A found card whose owner has left the game is gone too.
            None => (picked.iter().filter(|card| !gone(card)).copied())
                .eq(finding::found_first(txn, task, domain, remaining)?),
            _ if picked.is_empty() => true,
            Some(together) => {
                picked.len() < *maximum
                    && picked.iter().all(|card| remaining.contains(card))
                    && (picked.iter().any(gone) || finding::fits(txn, task, together, picked)?)
            }
        };
    if lawful {
        Ok(())
    } else {
        Err("invalid search progress".into())
    }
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
    admitted_minimum: &Amount,
    admitted_maximum: &Amount,
) -> Result<(), String> {
    chosen_by(txn, task, named, chooser)?;
    if !txn.is_live(chooser) {
        return Ok(());
    }
    let bound = |q: Quantity| (q.to_u32().unwrap_or(u32::MAX) as usize).min(eligible.len());
    // CR 800.4a: a concession may remove inspected cards after the
    // question was installed; the rest are still the eligible ones.
    let shown = from.shown_cards().ok_or("missing inspected pool")?;
    let pool = txn.revealed_objects(task, shown.any())?;
    if !inspected_pick(task, node, shown.var)
        || eligible
            .iter()
            .any(|object| txn.current(*object).is_ok() && !pool.contains(object))
        || txn.control_objects(task, from)? != txn.inspected_offer(eligible)
        || bound(txn.amount(task, admitted_minimum)?) != minimum
        // Any number of them is as many as there were when it was asked.
        || !(node.separates() && maximum == eligible.len())
            && bound(txn.amount(task, admitted_maximum)?) != maximum
        || minimum > maximum
    {
        return Err("invalid inspected choice".into());
    }
    Ok(())
}

fn validate_ask_stage(
    txn: &RulesTxn,
    task: &Task,
    ask: &AskKind,
    node: &Node,
) -> Result<(), String> {
    match (ask, node) {
        (AskKind::Route { chooser }, Node::Do(Verb::Venture { player, .. })) => {
            if txn.control_players(task, player)? != [*chooser]
                || crate::engine::dungeons::destinations(txn, *chooser, None).len() < 2
            {
                return Err("invalid route choice".into());
            }
            Ok(())
        }
        (AskKind::Divide { .. }, node) => txn.validate_division(task, node),
        (AskKind::Mana { .. }, node) => txn.validate_mana(task, node),
        (
            AskKind::Choosing {
                asked,
                remaining,
                answers,
                vote: None,
                naming: true,
            },
            Node::Optional {
                chooser,
                up_to: false,
                ..
            },
        ) => {
            let Some(gone) = choosing::named_chooser(txn, task, chooser)? else {
                return Err("missing optional chooser".into());
            };
            if txn.is_live(gone)
                || asked[..] != [Asked::own(gone)]
                || asked != remaining
                || !answers.is_empty()
            {
                return Err("invalid optional choice delegation".into());
            }
            Ok(())
        }
        (AskKind::Choosing { .. }, node) => choosing::validate(txn, task, node),
        // The named chooser or a live substitute (CR 800.4g).
        (
            AskKind::Optional { chooser },
            Node::Optional {
                chooser: named,
                up_to: false,
                node: child,
            },
        ) => {
            let Some(named) = choosing::named_chooser(txn, task, named)? else {
                return Err("missing optional chooser".into());
            };
            if !choosing::optional_chooser(txn, named, *chooser)?
                || (child.attachment_operands().is_some()
                    && !txn.performable(&task.child(0), child)?)
            {
                return Err("kernel chooser differs from its node".into());
            }
            Ok(())
        }
        (
            AskKind::OptionalDraws { remaining, choices },
            Node::Optional {
                chooser: named,
                up_to: true,
                node,
            },
        ) if matches!(node.verb(), Some(Verb::Draw { player, .. }) if player == named) => {
            validate_optional_draws_stage(txn, task, named, remaining, choices)
        }
        (
            AskKind::Pick {
                chooser,
                remaining,
                minimum,
                maximum,
                search,
                picked,
            },
            Node::Choose {
                chooser: ChoiceBy::Decision { player: named, .. },
                domain:
                    domain @ ChoiceDomain::Objects {
                        set: from,
                        minimum: admitted_minimum,
                        maximum: admitted_maximum,
                        ..
                    },
                ..
            },
        ) if (node.found_together().is_some()
            || !(from.shown_cards())
                .is_some_and(|shown| inspected_pick(task, node, shown.var)))
            && minimum <= maximum
            && (*maximum > 0 || task.picks_hidden(node))
            && (picked.is_empty() || task.finds(node) || node.found_together().is_some())
            && remaining.iter().collect::<BTreeSet<_>>().len() == remaining.len() =>
        {
            if *search != finding::measure(txn, task, domain)? {
                return Err("saved search differs from its domain".into());
            }
            if task.finds(node) {
                return validate_finding_stage(txn, task, node, *chooser, named, domain);
            }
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
                chooser: ChoiceBy::Decision { player: named, .. },
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum: admitted_minimum,
                        maximum: admitted_maximum,
                        together: None,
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
            admitted_minimum,
            admitted_maximum,
        ),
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
    if task.chooser().is_some_and(|p| !txn.seating().has(p)) {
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
        (Stage::Ask(ask), _) => validate_ask_stage(txn, task, ask, node),
        (Stage::Step(StepProgress::Transfer { .. }), Node::Do(Verb::TransferCounters { .. }))
            if txn.specialist_resumes(depth) =>
        {
            Ok(())
        }
        // A specialist transaction holds this saved task as its parent.
        (
            Stage::Step(
                StepProgress::Damage { .. }
                | StepProgress::Fight { .. }
                | StepProgress::Counters { .. },
            ),
            Node::Do(_),
        ) if txn.specialist_resumes(depth) => Ok(()),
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
