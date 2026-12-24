//! Resolution payments, cost settlement, and decision recording.

use std::borrow::Cow;

use mtg_contracts::{
    ChosenCostAction, ManaCost, ObjectCost,
    kir::{
        ManaRequirement, Node, PaidX, PaidXValue, PlayerExpr, ResolutionCost, Resolved,
        StepDecision,
    },
};

use super::super::{AskKind, Frame, FrameLink, Stage, Task, evaluated, optional_answered};
use crate::engine::{
    BatchCause, Candidate, CommittedBatch, EventGroup, Flag, ObjectId, PlayerId, ProposedEvent,
    Quantity, RulesTxn, StackKind, activation_payment, payments, triggers,
};

/// CR 118.3, 118.12, 800.4a. The node fixes the price even if the payer
/// has left. Only a payable cost supplies a debit event.
pub(super) fn scalar_payment(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    player: PlayerId,
) -> Result<(Quantity, Option<ProposedEvent>), String> {
    let (Node::IfPays { payer, payment, .. } | Node::UnlessPays { payer, payment, .. }) = node
    else {
        return Err("missing scalar payment".into());
    };
    if txn.control_players(task, payer)? != [player] {
        return Err("kernel payer differs from its node".into());
    }
    match payment {
        ResolutionCost::PayLife { amount } => {
            let defined;
            let task = match node {
                Node::IfPays { x: Some(x), .. } => {
                    let Some(value) = defined_x(txn, task, x)? else {
                        return Ok((Quantity::zero(), None));
                    };
                    defined = task.with_number(x.var, value)?;
                    &defined
                }
                _ => task,
            };
            let mut amount = txn.control_amount(task, amount)?;
            if let Some(times) = payment_times(txn, task, node)? {
                amount.multiply(&times);
            }
            let event = (txn.is_live(player) && txn.can_pay_life(player, &amount)?)
                .then(|| activation_payment::life_cost_event(player, amount.clone()));
            Ok((amount, event))
        }
        ResolutionCost::RemovePlayerCounters { counter, amount } => {
            let event = txn.can_pay_counters(player, *counter, amount).then(|| {
                ProposedEvent::RemovePlayerCounters {
                    player,
                    counter: *counter,
                    amount: amount.clone(),
                }
            });
            Ok((amount.clone(), event))
        }
        _ => Err("invalid scalar cost".into()),
    }
}

/// CR 107.3c, 608.2h: the value the text gives a payment's X, determined
/// once: read as the payment is offered, then the number the waiting offer
/// holds, which a player's departure doesn't change. `None` when nothing
/// supplies it. CR 107.1b: never below zero.
pub(super) fn defined_x(
    txn: &RulesTxn,
    task: &Task,
    x: &PaidX,
) -> Result<Option<Quantity>, String> {
    let PaidXValue::Defined { amount } = &x.value else {
        return Err("a chosen X is not paid in life".into());
    };
    if let Some(held) = task.scalar_payment() {
        return Ok(Some(held.clone()));
    }
    Ok(match txn.evaluated_amount(task, amount)? {
        Resolved::Present(value) => Some(value.max(Quantity::zero())),
        Resolved::Absent(_) => None,
    })
}

/// CR 608.2h, 702.24a: how many times the payment of `node` is made, all or
/// none, read as it is offered; `None` for a payment made once.
fn payment_times(txn: &RulesTxn, task: &Task, node: &Node) -> Result<Option<Quantity>, String> {
    match node {
        Node::UnlessPays {
            times: Some(times), ..
        } => txn.control_amount(task, times).map(Some),
        _ => Ok(None),
    }
}

impl RulesTxn {
    /// [`payment_times`] of the payment waiting at `task`.
    pub(in crate::engine) fn resolution_times(
        &self,
        task: &Task,
    ) -> Result<Option<Quantity>, String> {
        payment_times(self, task, self.node_at(task)?.0)
    }

    /// CR 107.3f: the most X the payer of the payment waiting at `resume`
    /// may choose, read now; `None` when the text prints no maximum.
    #[inline]
    pub(in crate::engine) fn payment_x_maximum(
        &self,
        resume: FrameLink,
    ) -> Result<Option<Quantity>, String> {
        payment_x_maximum(self, resume)
    }

    /// CR 118.12. The pending choice stays installed through this one debit.
    #[inline]
    pub(in crate::engine) fn accepted_counter_payment(
        &self,
    ) -> Result<(BatchCause, EventGroup), String> {
        accepted_counter_payment(self)
    }

    #[inline]
    pub(in crate::engine) fn kernel_mana_requirement(
        &self,
        resume: FrameLink,
    ) -> Result<(PlayerId, u32, Cow<'_, ManaRequirement>), String> {
        kernel_mana_requirement(self, resume)
    }

    #[inline]
    /// CR 107.3f: `x` is the X the payer chose; until they choose, the
    /// price reads X as 0.
    pub(in crate::engine) fn bind_resolution_mana(
        &self,
        task: &Task,
        requirement: &ManaRequirement,
        x: Option<&Quantity>,
    ) -> Result<ManaCost, String> {
        bind_resolution_mana(self, task, requirement, x)
    }

    /// CR 118.3, 118.12: `able` is whether the payer could pay: false when
    /// the payment was abandoned or could not be completed. CR 107.3f: a
    /// paid body reads the X `payment` chose.
    #[inline]
    pub(in crate::engine) fn finish_kernel_payment(
        &mut self,
        resume: FrameLink,
        payment: Option<(&CommittedBatch, Option<Quantity>)>,
        able: bool,
    ) -> Result<(), String> {
        finish_kernel_payment(self, resume, payment, able)
    }

    /// CR 118.3, 118.12, 608.2d: settle one decision step, one player's
    /// optional action or a resolution payment, and continue. The one place
    /// a decision is recorded for a later sibling's "if you do/don't"
    /// (`Cond::Decision`). `able` is whether the player could start the
    /// action or payment (CR 118.3): a player who couldn't recorded "can't",
    /// whatever they answered. `accepted` is whether they chose to; a
    /// replacement of what they then did doesn't change it (CR 118.11-12).
    /// An optional action and `IfPays` perform their node when accepted,
    /// `UnlessPays` when not (CR 118.12a).
    #[inline]
    pub(in crate::engine::kir::control) fn decide(
        &mut self,
        task: Task,
        node: &Node,
        able: bool,
        accepted: bool,
    ) -> Result<(), String> {
        decide(self, task, node, able, accepted)
    }
}

fn accepted_counter_payment(txn: &RulesTxn) -> Result<(BatchCause, EventGroup), String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Err("missing payment task".into());
    };
    let Stage::Ask(AskKind::ScalarPayment { payer, amount }) = &task.stage else {
        return Err("missing payment offer".into());
    };
    let (node, block) = txn.node_at(task)?;
    let (price, Some(proposed)) = scalar_payment(txn, task, node, *payer)? else {
        return Err("unpayable cost".into());
    };
    if price != *amount
        || !txn
            .state
            .rules
            .pending
            .as_ref()
            .ok_or("missing payment decision")?
            .flag(Flag::Accept)?
    {
        return Err("payment was not accepted".into());
    }
    Ok((
        txn.instruction_cause(txn.kernel_root()?, block)?,
        EventGroup::Occurrence { proposed },
    ))
}

pub(super) fn step_object_payment_answer(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    block: u32,
    payer: PlayerId,
) -> Result<(), String> {
    let input = txn.rules_mut().pending.take();
    let required = matches!(node, Node::IfPays { required: true, .. });
    if !txn.is_live(payer) || !txn.still_offered(&task)? {
        return txn.decide(task, node, false, false);
    }
    // CR 402.3: inability and decline give the same public answer.
    let input = input.ok_or("missing object payment decision")?;
    let choice = input.one()?;
    optional_answered(
        txn,
        &task,
        node,
        payer,
        matches!(choice, Candidate::Object { .. }),
        None,
    )?;
    let candidates = txn.object_payment_candidates(payer, node)?;
    match choice {
        // CR 118.3: declining a private offer with no eligible
        // card is being unable to pay.
        Candidate::Flag {
            flag: Flag::Decline,
        } if !required => txn.decide(task, node, !candidates.is_empty(), false),
        Candidate::Object { object } => {
            if !candidates.contains(object) {
                return Err("ineligible kernel object payment".into());
            }
            let cost =
                RulesTxn::resolution_object_cost(node).ok_or("missing resolution object cost")?;
            pay_object(txn, task, node, block, payer, *object, cost.action)
        }
        _ => Err("invalid object payment decision".into()),
    }
}

pub(super) fn step_scalar_payment_answer(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    block: u32,
) -> Result<(), String> {
    let Stage::Ask(AskKind::ScalarPayment { payer, amount }) = &task.stage else {
        return Err("missing payment offer".into());
    };
    let (payer, amount) = (*payer, amount.clone());
    let offered = txn.is_live(payer) && txn.still_offered(&task)?;
    let accepted = offered
        && txn
            .state
            .rules
            .pending
            .as_ref()
            .ok_or("missing kernel decision")?
            .flag(Flag::Accept)?;
    if offered {
        optional_answered(txn, &task, node, payer, accepted, None)?;
    }
    if !accepted {
        txn.rules_mut().pending = None;
        return txn.decide(task, node, offered, false);
    }
    let (price, Some(proposed)) = scalar_payment(txn, &task, node, payer)? else {
        return Err("unpayable kernel cost".into());
    };
    if price != amount {
        return Err("kernel payment amount changed".into());
    }
    let batch = if price > Quantity::zero() {
        let frame = txn.kernel_root()?.clone();
        Some(txn.settle_resolution_cost(&frame, block, proposed)?)
    } else {
        None
    };
    txn.rules_mut().pending = None;
    // CR 107.3c: the body reads the X that was paid.
    let task = match node {
        Node::IfPays { x: Some(x), .. } => task.with_number(x.var, price)?,
        _ => task,
    };
    paid(txn, task, node, batch.as_ref())
}

pub(super) fn step_payment_node(
    txn: &mut RulesTxn,
    mut task: Task,
    node: &Node,
    block: u32,
    payer: &PlayerExpr,
    payment: &ResolutionCost,
) -> Result<(), String> {
    // CR 800.4a: a payer who has left the game pays nothing.
    let Some(player) = txn.chooser(&task, payer)? else {
        return txn.decide(task, node, false, false);
    };
    if matches!(node, Node::IfPays { .. }) && action_spent(txn)? {
        return txn.decide(task, node, true, false);
    }
    match payment {
        ResolutionCost::Object {
            cost: ObjectCost::Source { action },
        } => {
            // CR 400.7, 701.21a, 701.13a: only sacrifice needs control.
            let source = txn.entry(txn.kernel_root()?.stack_id)?.source_id()?;
            let legal = match *action {
                ChosenCostAction::Sacrifice => txn.sacrificeable(player, source),
                ChosenCostAction::EXILE_FROM_BATTLEFIELD => txn.is_battlefield_object(source),
                _ => return Err("unsupported source payment".into()),
            };
            if !legal {
                return txn.decide(task, node, false, false);
            }
            pay_object(txn, task, node, block, player, source, *action)
        }
        // Keep a private discard offer even with no matching card.
        // CR 400.2: only the payer may see the eligible hand objects.
        ResolutionCost::Object {
            cost: ObjectCost::Chosen(_),
        } => {
            task.stage = Stage::Ask(AskKind::ObjectPayment { payer: player });
            txn.install_kernel(task);
            Ok(())
        }
        ResolutionCost::PayLife { .. } | ResolutionCost::RemovePlayerCounters { .. } => {
            if let (amount, Some(_)) = scalar_payment(txn, &task, node, player)? {
                task.stage = Stage::Ask(AskKind::ScalarPayment {
                    payer: player,
                    amount,
                });
                txn.install_kernel(task);
            } else {
                txn.decide(task, node, false, false)?;
            }
            Ok(())
        }
        ResolutionCost::Mana { cost } => {
            // CR 605.3a, 608.2h: the instruction determines this
            // price before the payer can activate mana abilities.
            let times = payment_times(txn, &task, node)?;
            // CR 118.3: no one has the mana for more symbols than a price holds.
            let symbols = cost.colored.len() + cost.hybrid_mana.len();
            let most = ManaCost::MAX_REPEATED_COLORED.checked_div(symbols);
            if let (Some(times), Some(most)) = (&times, most)
                && times.to_usize().is_none_or(|n| n > most)
            {
                return txn.decide(task, node, false, false);
            }
            let locked = txn.bind_resolution_mana(&task, cost, None)?;
            // A payment made as often as its payer chooses is offered to one
            // who may pay it once.
            let least = match node.pays_times() {
                true => txn.bind_resolution_mana(&task, cost, Some(&1.into()))?,
                false => locked.clone(),
            };
            if (cost.colored.is_empty() && cost.parts.is_empty())
                || txn.can_pay_for(
                    player,
                    &least,
                    payments::ManaUse::other(
                        txn,
                        player,
                        payments::CostMarks::of(&least).with_x(cost.contains_x),
                    )?,
                )?
                || txn
                    .state
                    .rules
                    .objects
                    .values()
                    .any(|object| txn.validate_mana_activation(player, object.id).is_ok())
            {
                txn.begin_kernel_payment(task, player, locked, node.asks_amount(), times)?;
            } else {
                txn.decide(task, node, false, false)?;
            }
            Ok(())
        }
        _ => Err("unsupported resolution payment".into()),
    }
}

fn kernel_mana_requirement(
    txn: &RulesTxn,
    resume: FrameLink,
) -> Result<(PlayerId, u32, Cow<'_, ManaRequirement>), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel payment parent".into());
    };
    let (node, block) = txn.node_at(task)?;
    match node {
        Node::UnlessPays {
            payer,
            payment: ResolutionCost::Mana { cost },
            ..
        }
        | Node::IfPays {
            payer,
            payment: ResolutionCost::Mana { cost },
            ..
        } => {
            let players = txn.control_players(task, payer)?;
            let [player] = players.as_slice() else {
                return Err("invalid kernel payer".into());
            };
            Ok((*player, block, Cow::Borrowed(cost)))
        }
        _ => Err("invalid kernel mana payment parent".into()),
    }
}

fn bind_resolution_mana(
    txn: &RulesTxn,
    task: &Task,
    requirement: &ManaRequirement,
    x: Option<&Quantity>,
) -> Result<ManaCost, String> {
    let chosen;
    let task = match txn.node_at(task)?.0 {
        Node::IfPays { x: Some(paid), .. } => {
            chosen = task.with_number(paid.var, x.cloned().unwrap_or_default())?;
            &chosen
        }
        _ if x.is_some() => return Err("payment X without its binder".into()),
        _ => task,
    };
    let once = requirement.of(txn.control_amount(task, &requirement.generic)?);
    let times = match txn.node_at(task)?.0 {
        Node::IfPays {
            times: Some(times), ..
        } => Some(txn.control_amount(task, times)?),
        _ => txn.resolution_times(task)?,
    };
    Ok(match times {
        Some(times) => once.times(&times)?,
        None => once,
    })
}

fn payment_x_maximum(txn: &RulesTxn, resume: FrameLink) -> Result<Option<Quantity>, String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel payment parent".into());
    };
    let Node::IfPays {
        payment: ResolutionCost::Mana { cost },
        x: Some(PaidX {
            value: PaidXValue::Chosen { maximum },
            ..
        }),
        ..
    } = txn.node_at(task)?.0
    else {
        return Ok(None);
    };
    let printed = match maximum {
        Some(maximum) => match txn.evaluated_amount(task, maximum)? {
            Resolved::Present(value) => Some(value.max(Quantity::zero())),
            Resolved::Absent(_) => {
                return Err("payment X maximum read an absent operand".into());
            }
        },
        None => None,
    };
    // CR 118.3: no one has the mana for more symbols than a price holds.
    let held = (txn.node_at(task)?.0.pays_times())
        .then(|| ManaCost::MAX_REPEATED_COLORED.checked_div(cost.colored.len()))
        .flatten()
        .map(|most| Quantity::from_u64(most as u64));
    Ok(printed.into_iter().chain(held).min())
}

fn finish_kernel_payment(
    txn: &mut RulesTxn,
    resume: FrameLink,
    payment: Option<(&CommittedBatch, Option<Quantity>)>,
    able: bool,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("invalid kernel payment parent".into());
    };
    let node = txn.node_at(&task)?.0.clone();
    if able {
        let payer = txn.kernel_mana_requirement(resume)?.0;
        let x = payment.as_ref().and_then(|(_, x)| x.as_ref());
        optional_answered(txn, &task, &node, payer, payment.is_some(), x)?;
    }
    match (payment, &node) {
        (
            Some((batch, Some(x))),
            Node::IfPays {
                x: Some(paid_x), ..
            },
        ) => paid(txn, task.with_number(paid_x.var, x)?, &node, Some(batch)),
        (Some((batch, None)), Node::IfPays { x: None, .. } | Node::UnlessPays { .. }) => {
            paid(txn, *task, &node, Some(batch))
        }
        (Some(_), _) => Err("resolution payment X binding invariant".into()),
        (None, _) => txn.decide(*task, &node, able, false),
    }
}

/// CR 118.11, 118.12: "If you do" reads the legal start of payment,
/// even if replacement changes or prevents the event in the committed batch.
fn pay_object(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    block: u32,
    payer: PlayerId,
    object: ObjectId,
    action: ChosenCostAction,
) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let event = activation_payment::object_cost_event(
        txn,
        payer,
        object,
        action,
        txn.entry(frame.stack_id)?.source,
    )?;
    let batch = txn.settle_resolution_cost(&frame, block, event)?;
    paid(txn, task, node, Some(&batch))
}

/// CR 118.12: the payer paid `node`'s cost by `batch`. CR 603.12: "When
/// you do" is that payment, the event of the original ability, so its
/// reflexive body triggers here, once (CR 603.12a).
fn paid(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    batch: Option<&CommittedBatch>,
) -> Result<(), String> {
    if let Some((_, payment, _)) = node.reflexive_payment() {
        let batch = batch.ok_or("reflexive payment without its event")?;
        // CR 107.3f: what the payer chose for X.
        let x = match node {
            Node::IfPays { x: Some(paid), .. } => {
                Some(super::super::bound_number(&task, paid.var)?)
            }
            _ => None,
        };
        txn.collect_reflexive_payment(payment, x, batch)?;
    }
    txn.decide(task, node, true, true)
}

/// CR 603.2h, 603.3: the resolving trigger's allowance as stored when it
/// triggered, for the ability's controller.
fn resolving_action(txn: &RulesTxn) -> Result<Option<triggers::ActionUse>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(match &entry.kind {
        StackKind::Triggered {
            action_use: Some(used),
            ..
        } => Some(triggers::ActionUse {
            player: entry.controller,
            ..*used
        }),
        _ => None,
    })
}

/// CR 603.2h: an action limited to once each turn that the ability's
/// controller already took this turn is declined.
pub(super) fn action_spent(txn: &RulesTxn) -> Result<bool, String> {
    Ok(resolving_action(txn)?.is_some_and(|used| txn.state.rules.action_uses.contains(&used)))
}

/// CR 608.2c: the mana of one "pay any amount of mana", for its own name or
/// added to its loop's.
fn record_paid(txn: &mut RulesTxn, task: &Task, node: &Node, paid: bool) -> Result<(), String> {
    let amount = match node {
        Node::IfPays { x: Some(x), .. } if paid => super::super::bound_number(task, x.var)?,
        _ => Quantity::zero(),
    };
    let mut around = task.clone();
    around.path.pop();
    if task.path.is_empty() || !txn.node_at(&around)?.0.pays_any() {
        return evaluated::record_number(txn, task, amount);
    }
    around.iterations.pop();
    evaluated::add_number(txn, &around, &amount)
}

fn decide(
    txn: &mut RulesTxn,
    task: Task,
    node: &Node,
    able: bool,
    accepted: bool,
) -> Result<(), String> {
    let decision = match (able, accepted) {
        (false, _) => StepDecision::Unable,
        (true, true) => StepDecision::Accepted,
        (true, false) => StepDecision::Declined,
    };
    let perform = match node {
        Node::Optional { .. } | Node::Attempt { .. } | Node::IfPays { .. } => {
            decision == StepDecision::Accepted
        }
        Node::UnlessPays { .. } => decision != StepDecision::Accepted,
        _ => return Err("invalid kernel decision node".into()),
    };
    txn.record_decision(&task, decision)?;
    if node.pays_any() {
        record_paid(txn, &task, node, perform)?;
    }
    // CR 603.2h: taking the indicated action spends the turn's allowance
    // before the action is performed. A payment has been made by now; a
    // trigger its own events caused is declined as it resolves.
    if perform
        && matches!(node, Node::Optional { .. } | Node::IfPays { .. })
        && let Some(used) = resolving_action(txn)?
    {
        txn.rules_mut().action_uses.insert(used);
    }
    if perform {
        txn.install_kernel(task.child(0));
        Ok(())
    } else {
        txn.return_kernel(task.resume)
    }
}
