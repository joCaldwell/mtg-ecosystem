//! Kernel task stepping and dispatch across suspended stages and node families.
//! - `choose`: object and inspected choice stepping and binding.
//! - `control`: control-flow stepping, loops, optionals, and inspections.
//! - `payment`: resolution payments, cost settlement, and decision recording.
//! - `validate`: snapshot and invariant validation for suspended kernel tasks.
//! - `verbs`: kernel verb step helpers for marks, counter removal, and distributed results.

use mtg_contracts::kir::{
    ChoiceBy, ChoiceDomain, Domain, Node, Past, ReflexiveWhen, SetExpr, ValueDomain, Verb,
};

use super::{AskKind, Stage, StepProgress, Task, choosing, in_turn};
use crate::engine::{InstructionOutcome, PlayerId, RulesTxn};

mod choose;
mod control;
mod payment;
mod performable;
mod validate;
mod verbs;

pub(super) use choose::{capped, current_pick, hidden_pick, ordered, pickable};
pub(in crate::engine) use payment::Paid;
pub(in crate::engine::kir::control) use payment::{action_spent, spend_action};
pub(super) use performable::offered_without_private_read;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn step_kernel_task(&mut self, task: Task) -> Result<(), String> {
        step_kernel_task(self, task)
    }
}

/// Resume a suspended stage or answer a pending decision; returns `Some(task)`
/// when the task is at `Stage::Run` and ready to step its node.
fn step_suspended_stage(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    block: u32,
) -> Result<Option<Task>, String> {
    if task.pending_action().is_some() || matches!(task.stage, Stage::FinishPlayerAction { .. }) {
        control::step_action_completion(txn, task, block)?;
        return Ok(None);
    }
    if task.object_pick().is_some() {
        choose::step_object_pick_answer(txn, task, node)?;
        return Ok(None);
    }
    match &task.stage {
        Stage::Step(StepProgress::PartitionCaptured { captured }) => {
            let captured = captured.clone();
            txn.step_partition(task, captured)?;
            return Ok(None);
        }
        Stage::Step(StepProgress::Sequence { .. }) => {
            txn.step_sequence(task)?;
            return Ok(None);
        }
        Stage::Step(StepProgress::Collect { .. }) => {
            txn.step_collect(task)?;
            return Ok(None);
        }
        Stage::Step(StepProgress::Sample { .. }) => {
            txn.step_sample(task)?;
            return Ok(None);
        }
        Stage::Step(StepProgress::RandomChoice { .. }) => {
            txn.step_random_choice(task)?;
            return Ok(None);
        }
        Stage::Step(StepProgress::Moves { .. }) => {
            txn.step_moves(task)?;
            return Ok(None);
        }
        Stage::Step(StepProgress::Plays { .. }) => {
            txn.step_plays(task)?;
            return Ok(None);
        }
        Stage::Step(_) => return Err("a specialist transaction resumes this step".into()),
        &Stage::Repeat { iteration, more } => {
            control::repeat_after(txn, task, node, iteration, more)?;
            return Ok(None);
        }
        Stage::Order { remaining, done } => {
            let (remaining, done) = (remaining.clone(), *done);
            in_turn::advance(txn, task, remaining, done)?;
            return Ok(None);
        }
        _ => {}
    }
    if matches!(task.stage, Stage::Ask(AskKind::Choosing { .. })) {
        choosing::answer(txn, task, node)?;
        return Ok(None);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Divide { .. })) {
        txn.answer_division(task, node)?;
        return Ok(None);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Mana { .. })) {
        txn.answer_mana(task)?;
        return Ok(None);
    }
    if matches!(task.stage, Stage::Ask(AskKind::PickInspected { .. })) {
        choose::step_pick_inspected_answer(txn, task, node)?;
        return Ok(None);
    }
    if matches!(task.stage, Stage::Ask(AskKind::Route { .. })) {
        verbs::venture(txn, task, node, block)?;
        return Ok(None);
    }
    if let Some(player) = task.chooser() {
        control::step_chooser_answer(txn, task, node, player)?;
        return Ok(None);
    }
    Ok(Some(task))
}

/// CR 608.2d: one player's choice among objects, made by `by` when the player
/// the node names has left (CR 800.4g).
pub(super) fn choose_by(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    by: Option<PlayerId>,
) -> Result<(), String> {
    match node {
        Node::Choose {
            var,
            chooser: ChoiceBy::Decision {
                player: chooser, ..
            },
            domain: ChoiceDomain::Objects { set: from, .. },
            ..
        } => choose::step_object_choice(txn, task, node, *var, chooser, from, by),
        _ => txn.start_division(task, node, by),
    }
}

fn step_kernel_task(txn: &mut RulesTxn, task: Task) -> Result<(), String> {
    let (node, block) = txn.node_at(&task)?;
    let node = node.clone();
    let Some(task) = step_suspended_stage(txn, task, &node, block)? else {
        return Ok(());
    };
    // CR 608.2b: sequences, choices and guards can have independent
    // children. Test each child when reached, against the frozen mask.
    if !task.path().is_empty() {
        let frame = txn.kernel_root()?;
        if mtg_contracts::kir::target_uses(&node)
            .into_iter()
            .any(|at| !frame.legal(at) && mtg_contracts::kir::requires_target(&node, at))
        {
            return txn.return_kernel(task.resume);
        }
    }
    match &node {
        Node::Perform { actor, action, .. } => {
            control::step_perform_node(txn, task, *actor, *action)?;
        }
        Node::BindObjects { var, set, .. } => {
            control::step_bind_objects_node(txn, task, *var, set)?;
        }
        Node::Seq(nodes) => {
            txn.schedule(task.resume, (0..nodes.len() as u32).map(|i| task.child(i)))?
        }
        // CR 608.2c, 608.2h: a capped repeat fixes its count as it begins.
        // CR 107.1b: a computed count below zero (an action performed N <= 0
        // times) performs no pass at all.
        Node::Repeat { more, .. } => return control::step_repeat_node(txn, task, more.as_ref()),
        Node::If {
            condition,
            otherwise,
            ..
        } => {
            // CR 608.2b: with no answer, neither half happens.
            match txn.answered(&task, condition)? {
                Some(true) => txn.install_kernel(task.child(0)),
                Some(false) if otherwise.is_some() => txn.install_kernel(task.child(1)),
                _ => txn.return_kernel(task.resume)?,
            }
        }
        Node::Optional {
            chooser,
            up_to,
            node: child,
        } => control::step_optional_node(txn, task, &node, chooser, *up_to, child)?,
        Node::Attempt { actor, node: child } => {
            // CR 118.12, 800.4a: a departed player can't take the action.
            if txn.chooser(&task, actor)?.is_none() {
                return txn.decide(task, &node, false, false);
            }
            // CR 609.3: what can't be done whole is still done in part.
            let able = txn.performable(&task.child(0), child)?;
            // CR 121.2b: a mandatory draw cost cannot be paid in part.
            let start = able || !matches!(child.unnamed(), Node::Do(Verb::Draw { .. }));
            return txn.decide(task, &node, able, start);
        }
        Node::ForEach {
            over: Domain::Players { .. },
            ..
        } if txn.player_action_scope(&task.child(0))?.is_some() => {
            // CR 608.2e: schedule the actions, then bind each player when
            // the action is evaluated. A Seq child advances the action
            // address only after its earlier siblings have completed.
            txn.install_kernel(task.child(0));
        }
        // CR 120.3, 608.2h: every member deals its damage in the one event;
        // the action binds each member when it reads the member's amount.
        // An owner return moves its whole set the same way (CR 110.2a).
        Node::ForEach {
            over: Domain::Objects { .. },
            ..
        } if txn.object_action_scope(&task.child(0))?.is_some() => {
            txn.install_kernel(task.child(0));
        }
        Node::ForEach {
            over: Domain::Objects {
                set: SetExpr::TappedFor { .. },
            },
            ..
        } => return in_turn::start(txn, task),
        Node::ForEach { var, over, .. } => {
            control::step_for_each_node(txn, task, &node, *var, over)?
        }
        // CR 705.1-705.2: a coin flip asks nobody. It takes one word of the
        // flipper's seeded stream in this step, so no flip is ever in
        // flight; replay re-derives it. A flipper who has left the game
        // flips nothing (CR 800.4a).
        Node::Choose {
            var,
            chooser: ChoiceBy::Random { player },
            domain:
                ChoiceDomain::Value {
                    kind: ValueDomain::Coin { called },
                },
            ..
        } => choose::step_coin_flip_choice(txn, task, &node, *var, player, *called)?,
        // CR 608.2d, 706.1: a die roll or a random pick may need several
        // words, so it settles through its own suspended stage.
        Node::Choose {
            chooser: ChoiceBy::Random { .. },
            ..
        } => return txn.begin_random_choice(task),
        // CR 101.4, 608.2d, 701.38a: every question in order, then the body once.
        Node::Choose {
            chooser: ChoiceBy::Each { .. },
            ..
        }
        | Node::Choose {
            chooser: ChoiceBy::Decision { .. },
            domain:
                ChoiceDomain::Value { .. }
                | ChoiceDomain::Instructions { .. }
                | ChoiceDomain::Pile { .. }
                | ChoiceDomain::Players { .. },
            ..
        } => return choosing::begin(txn, task, &node),
        Node::Inspect {
            var,
            viewer,
            source,
            visibility,
            ..
        } => control::step_inspect_node(txn, task, *var, viewer, source, *visibility)?,
        Node::Choose {
            domain: ChoiceDomain::Objects { .. } | ChoiceDomain::Division { .. },
            ..
        } => return choose_by(txn, task, &node, None),
        // `kir::check` admits a per-type domain only for each player.
        Node::Choose {
            domain: ChoiceDomain::PerType { .. },
            ..
        } => return Err("a per-type choice is made for each player".into()),
        // `kir::check` admits words only for a vote.
        Node::Choose {
            domain: ChoiceDomain::Words { .. },
            ..
        } => return Err("a vote is cast only over named words".into()),
        Node::Pay(pay) => return payment::step_pay(txn, task, pay),
        Node::Read { amount } => {
            if let mtg_contracts::kir::Resolved::Present(number) = txn.number(&task, amount)? {
                super::evaluated::record_number(txn, &task, number)?;
            }
            return txn.return_kernel(task.resume);
        }
        Node::Do(Verb::CopyStackObject { .. }) => {
            let frame = txn.begin_evaluated_procedure(task)?;
            txn.begin_spell_copies(frame)?;
        }
        Node::Do(verb @ (Verb::Mark { .. } | Verb::MarkExiled { .. })) => {
            return verbs::step_mark(txn, task, verb, block);
        }
        Node::Do(Verb::Fight { first, second }) => {
            return super::evaluated::fight(txn, task, first, second, block);
        }
        Node::Do(Verb::GiveCounters {
            player,
            counter,
            amount,
        }) => {
            return task.give_counters(txn, player, *counter, amount, block);
        }
        Node::Do(Verb::RemovePlayerCounters {
            player,
            counter,
            amount,
        }) => {
            if let Some(group) = task.player_counter_removal(txn, player, *counter, amount)? {
                let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
                txn.commit_batch(cause, group)?;
            }
            txn.kernel_results()?
                .push(InstructionOutcome::Effect { actual: None });
            return txn.return_kernel(task.resume);
        }
        Node::Do(Verb::TransferCounters { .. }) => return task.start_transfer(txn, block),
        Node::Do(Verb::AddMana { .. }) => return txn.start_mana(task, &node),
        Node::Do(Verb::RemoveCounters {
            from,
            counter,
            amount,
        }) => {
            verbs::step_remove_counters(txn, task, from, counter, amount.as_ref(), block)?;
        }
        // CR 608.2c, 611.2c: subsequent effects of a distributed creation
        // each read only that member's actual result, in action order.
        _ if let Some(id) = node.verb().and_then(Verb::member_result)
            && let Some(members) = txn.player_action_members(&task)? =>
        {
            verbs::step_member_result(txn, task, id, members)?;
        }
        // CR 608.2n: the spell itself leaves as its last instruction.
        Node::Do(verb)
            if let Some(to) = verb.spell_departure()
                && txn.entry(txn.kernel_root()?.stack_id)?.kind.is_spell() =>
        {
            let (to, frame) = (to.clone(), txn.kernel_root()?.clone());
            let host = match txn.writing_instruction()?.write() {
                Some(mtg_contracts::kir::LinkWrite::Join { other, .. }) => {
                    let mtg_contracts::kir::Resolved::Present(id) =
                        txn.evaluated_object(&task, other)?
                    else {
                        return txn.return_kernel(task.resume);
                    };
                    Some(id)
                }
                _ => None,
            };
            txn.move_resolving_spell(frame, block, &to, host)?;
        }
        Node::Do(
            verb @ (Verb::Draw { .. }
            | Verb::GainLife { .. }
            | Verb::LoseLife { .. }
            | Verb::SetLife { .. }
            | Verb::Damage { .. }
            | Verb::Destroy { .. }
            | Verb::Move { .. }
            | Verb::Tap { .. }
            | Verb::Untap { .. }
            | Verb::PhaseOut { .. }
            | Verb::ExchangeControl { .. }
            | Verb::ClearStatus { .. }
            | Verb::PutCounters { .. }
            | Verb::AddExistingCounters { .. }
            | Verb::CreateTokens { .. }
            | Verb::Mill { .. }
            | Verb::ExileLibraryTop { .. }
            | Verb::LetLook { .. }
            | Verb::Permit { .. }
            | Verb::CopyCard { .. }
            | Verb::Play { .. }
            | Verb::Discard { .. }
            | Verb::Sacrifice { .. }
            | Verb::Counter { .. }
            | Verb::ChangeFace { .. }
            | Verb::PartitionLibraryTop { .. }
            | Verb::Shuffle { .. }),
        ) => txn.evaluate_step(task, verb, block)?,
        Node::Do(verb @ Verb::Continuous(_)) => {
            let verb = verb.clone();
            txn.apply_continuous(task, &verb, block)?;
        }
        Node::Do(verb @ (Verb::InstallReplacement { .. } | Verb::InstallRule { .. })) => {
            let verb = verb.clone();
            txn.nested_effect(task, &verb, block)?;
        }
        Node::Do(Verb::Attach { what, to }) => {
            let what = what.clone();
            let to = *to;
            txn.nested_attach(task, &what, &to, block)?;
        }
        Node::Do(Verb::AddPhases { phases }) => {
            let phases = phases.clone();
            txn.nested_add_phases(task, &phases)?;
        }
        Node::Do(Verb::Venture { .. }) => verbs::venture(txn, task, &node, block)?,
        Node::Do(Verb::SetDayNight { to }) => {
            let to = *to;
            txn.nested_set_day_night(task, to, block)?;
        }
        Node::Do(Verb::AddTurns { player, count }) => {
            let (player, count) = (player.clone(), *count);
            txn.nested_add_turns(task, &player, count)?;
        }
        Node::Do(Verb::GameResult { player, result }) => {
            let (player, result) = (player.clone(), *result);
            txn.nested_game_result(task, &player, result, block)?;
        }
        Node::Do(Verb::LoseMana { player }) => {
            let player = player.clone();
            txn.nested_lose_mana(task, &player, block)?;
        }
        Node::Do(Verb::Skip {
            player,
            what,
            times,
            during,
        }) => {
            let (player, skip) = (player.clone(), (*what, *times, *during));
            txn.nested_add_skips(task, &player, skip)?;
        }
        Node::Do(Verb::RetargetStackObject { .. }) => {
            let frame = txn.begin_evaluated_procedure(task)?;
            txn.begin_retarget(frame)?;
        }
        Node::Do(Verb::ExchangeLife {
            player,
            object,
            stat,
        }) => {
            let (player, object, stat) = (player.clone(), *object, *stat);
            let path = task.path.clone();
            let frame = txn.begin_evaluated_procedure(task)?;
            txn.kernel_exchange_life((frame, &path), &player, &object, stat, block)?;
        }
        Node::Do(
            verb @ (Verb::ReturnFromLinkedExile | Verb::CreateEmblem { .. } | Verb::EndTurn {}),
        ) => {
            let verb = verb.clone();
            let frame = txn.begin_evaluated_procedure(task)?;
            match &verb {
                Verb::CreateEmblem { player, .. } => txn.create_emblems(&frame, player, &verb)?,
                Verb::EndTurn {} => txn.end_turn(&frame, block)?,
                _ => txn.release_linked_exile(txn.entry(frame.stack_id)?.source_id()?),
            }
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })?;
        }
        Node::Reflexive {
            when:
                ReflexiveWhen {
                    of: Past::Step { id },
                    filter,
                    condition,
                },
            ..
        } => {
            let (id, filter) = (*id, filter.clone());
            // CR 603.4, 603.12: "When you do, if ...".
            let met = match condition {
                Some(condition) => txn.answered(&task, condition)? == Some(true),
                None => true,
            };
            if met {
                txn.collect_reflexive_step(&task, id, &filter)?;
            }
            txn.return_kernel(task.resume)?;
        }
        Node::Delayed { take, .. } => {
            let (frame, take) = (txn.kernel_root()?.clone(), take.clone());
            txn.create_delayed_trigger(&frame, &take)?;
            txn.return_kernel(task.resume)?;
        }
        Node::Reflexive { .. } => return Err("unsupported kernel trigger control".into()),
        Node::Keep { .. } => return Err("a kernel step is read without its name".into()),
    }
    Ok(())
}
