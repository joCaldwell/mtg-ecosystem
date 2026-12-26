//! Evaluated counter placement, existing-counter proliferation, player counter awards, and validation.

use mtg_contracts::kir::{
    self, Amount, CounterKind, CounterPart, CounterPick, Evaluated, OfEachKind, PlayerExpr, Ref, Resolved, SetExpr, StepRole,
    Verb, VerbSignature,
};

use super::super::super::{Stage, Task, chosen_kind};
use super::super::{ResultObject, StepProgress, StepResult};
use crate::engine::{
    Actual, Binder, CounterHolder, CounterPlacementMember, EventGroup, Frame, FrameLink,
    InstructionOutcome, ObjectId, PlayerId, ProposedEvent, Quantity, RulesTxn, counter_placement,
};

impl RulesTxn {
    /// CR 122.1, 122.6: the live permanents that can receive this kind now.
    #[inline]
    pub(in crate::engine::kir::control) fn counter_recipients(
        &self,
        task: &Task,
        on: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        counter_recipients(self, task, on)
    }

    #[inline]
    pub(super) fn begin_kernel_counters(
        &mut self,
        task: Task,
        amounts: Vec<Quantity>,
        recipients: Vec<Vec<ObjectId>>,
        members: Vec<CounterPlacementMember>,
        block: u32,
    ) -> Result<(), String> {
        begin_kernel_counters(self, task, amounts, recipients, members, block)
    }

    /// CR 701.34a, 800.4a: of the chosen holders, the permanents still on
    /// the battlefield and the players still in the game that have a counter.
    #[inline]
    pub(in crate::engine::kir::control) fn existing_counter_holders(
        &self,
        task: &Task,
        on: Option<&SetExpr>,
        players: Option<&PlayerExpr>,
    ) -> Result<(Vec<ObjectId>, Vec<PlayerId>), String> {
        existing_counter_holders(self, task, on, players)
    }

    #[inline]
    pub(super) fn begin_existing_counters(
        &mut self,
        task: Task,
        objects: Vec<ObjectId>,
        players: Vec<PlayerId>,
        number: &OfEachKind,
        block: u32,
    ) -> Result<(), String> {
        begin_existing_counters(self, task, objects, players, number, block)
    }

    /// Whether the kernel step `resume` saved adds existing counters.
    #[inline]
    pub(in crate::engine) fn kernel_places_existing_counters(
        &self,
        resume: FrameLink,
    ) -> Result<bool, String> {
        kernel_places_existing_counters(self, resume)
    }

    /// CR 122.6: record the counters actually put on each permanent.
    #[inline]
    pub(in crate::engine) fn finish_kernel_counters<'a>(
        &mut self,
        resume: FrameLink,
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<(), String> {
        finish_kernel_counters(self, resume, actuals)
    }

    /// The counter placement a task saved is the one its step read.
    #[inline]
    pub(in crate::engine) fn validate_kernel_counters(
        &self,
        tx: &counter_placement::CounterPlacementTransaction,
        resume: FrameLink,
    ) -> Result<(), String> {
        validate_kernel_counters(self, tx, resume)
    }
}

pub(super) fn perform_counters(
    txn: &mut RulesTxn,
    task: Task,
    signature: &'static VerbSignature,
    parts: &[CounterPart],
    block: u32,
    empty: InstructionOutcome,
    performed: StepResult,
) -> Result<(), String> {
    // CR 608.2c, 608.2h: each part's amount and recipients are read
    // once, before the one placement.
    let quantity = signature
        .slots
        .iter()
        .find(|slot| slot.quantity.is_some())
        .ok_or("invalid evaluated signature")?;
    let mut amounts = Vec::with_capacity(parts.len());
    let mut recipients = Vec::with_capacity(parts.len());
    for part in parts {
        let objects = txn.counter_recipients(&task, &part.on)?;
        if part.amount.reads_per_recipient() {
            for &object in &objects {
                amounts.push(own_amount(txn, &task, part, object)?);
            }
            recipients.push(objects);
            continue;
        }
        let read = txn.number(&task, &part.amount)?;
        let Some(amount) = RulesTxn::present_operand(quantity, read)? else {
            return txn.complete_evaluated(&task, None, [empty]);
        };
        amounts.push(amount.max(Quantity::zero()));
        recipients.push(objects);
    }
    let members = counter_members(&task, parts, &amounts, &recipients)?;
    if members.is_empty() {
        return txn.complete_evaluated(&task, Some(performed), [empty]);
    }
    txn.begin_kernel_counters(task, amounts, recipients, members, block)
}

fn counter_recipients(txn: &RulesTxn, task: &Task, on: &SetExpr) -> Result<Vec<ObjectId>, String> {
    let Resolved::Present(objects) = txn.evaluated_objects(task, on)? else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    for object in objects {
        if txn.current(object).is_ok_and(|o| o.id == object)
            && txn.counter_recipient(object)
            && !out.contains(&object)
        {
            out.push(object);
        }
    }
    Ok(out)
}

/// CR 122.1, 608.2d, 701.10e: what `object` alone gets: as many of the kind as
/// it has, or the share its division gave it.
pub(in crate::engine::kir::control::evaluated) fn own_amount(
    txn: &RulesTxn,
    task: &Task,
    part: &CounterPart,
    object: ObjectId,
) -> Result<Quantity, String> {
    let recipients = [object];
    let binder = Binder::resolving(txn, txn.kernel_root()?, Some(task))?.acting_on(&recipients);
    binder.amount(txn, &part.amount)
}

/// CR 608.2d: the kind one part places.
fn placed_kind(task: &Task, counter: &CounterPick) -> Result<CounterKind, String> {
    match counter {
        CounterPick::Named(kind) => Ok(kind.clone()),
        CounterPick::Chosen { of } => chosen_kind(task, of),
        CounterPick::Any | CounterPick::Each => Err("a part places one kind".into()),
    }
}

/// CR 122.6, 608.2c: the folded members of a placement whose parts read
/// one amount per part or, for a balance, one per recipient in part order.
fn counter_members(
    task: &Task,
    parts: &[CounterPart],
    amounts: &[Quantity],
    recipients: &[Vec<ObjectId>],
) -> Result<Vec<CounterPlacementMember>, String> {
    let mut amounts = amounts.iter();
    let mut rows = vec![];
    let kinds = (parts.iter().map(|part| placed_kind(task, &part.counter)))
        .collect::<Result<Vec<_>, _>>()?;
    for ((part, kind), objects) in parts.iter().zip(&kinds).zip(recipients) {
        if part.amount.reads_per_recipient() {
            for object in objects {
                rows.push((
                    kind,
                    amounts.next().ok_or("missing recipient balance")?,
                    std::slice::from_ref(object),
                ));
            }
        } else {
            rows.push((
                kind,
                amounts.next().ok_or("missing placement amount")?,
                objects.as_slice(),
            ));
        }
    }
    if amounts.next().is_some() {
        return Err("surplus counter amounts".into());
    }
    Ok(counter_placement::folded_counter_members(rows))
}

impl Task {
    /// CR 107.1b, 608.2f/h: read one award before placing any counters.
    pub(in crate::engine::kir::control) fn give_counters(
        mut self,
        txn: &mut RulesTxn,
        player: &PlayerExpr,
        counter: kir::PlayerCounterKind,
        amount: &Amount,
        block: u32,
    ) -> Result<(), String> {
        let Resolved::Present(players) = txn.evaluated_players(&self, player)? else {
            return txn.return_kernel(self.resume);
        };
        let Resolved::Present(n) = txn.number(&self, amount)? else {
            return txn.return_kernel(self.resume);
        };
        if players.is_empty() || n <= Quantity::zero() {
            return txn.return_kernel(self.resume);
        }
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        self.stage = Stage::Step(StepProgress::Counters {
            action: self.action_parent(txn)?.cloned().map(Box::new),
            amounts: vec![n.clone()],
            recipients: vec![],
            players: players.clone(),
        });
        let resume = txn.save_frame(Frame::Kernel {
            task: Box::new(self),
        });
        txn.give_counters(&players, counter, &n, cause, resume)
    }

    /// CR 122.1, 608.2h, 729.1: the counters this step removes from its one
    /// player, no more than they have; `None` when that is none.
    pub(in crate::engine) fn player_counter_removal(
        &self,
        txn: &RulesTxn,
        player: &PlayerExpr,
        counter: kir::PlayerCounterKind,
        amount: &Amount,
    ) -> Result<Option<EventGroup>, String> {
        let Resolved::Present(player) = txn.measured_player(self, player)? else {
            return Ok(None);
        };
        let Resolved::Present(amount) = txn.number(self, amount)? else {
            return Ok(None);
        };
        let amount = amount.min(txn.player_counter_total(player, Some(counter)));
        Ok(amount.is_positive().then_some(EventGroup::Occurrence {
            proposed: ProposedEvent::RemovePlayerCounters {
                player,
                counter,
                amount,
            },
        }))
    }
}

fn begin_kernel_counters(
    txn: &mut RulesTxn,
    mut task: Task,
    amounts: Vec<Quantity>,
    recipients: Vec<Vec<ObjectId>>,
    members: Vec<CounterPlacementMember>,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    task.stage = Stage::Step(StepProgress::Counters {
        action: task.action_parent(txn)?.cloned().map(Box::new),
        amounts,
        recipients,
        players: vec![],
    });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    let frame = txn.kernel_root()?.clone();
    txn.begin_kernel_counter_placements(frame, members, cause, resume)
}

fn existing_counter_holders(
    txn: &RulesTxn,
    task: &Task,
    on: Option<&SetExpr>,
    players: Option<&PlayerExpr>,
) -> Result<(Vec<ObjectId>, Vec<PlayerId>), String> {
    let mut objects = Vec::new();
    if let Some(on) = on
        && let Resolved::Present(chosen) = txn.evaluated_objects(task, on)?
    {
        for object in chosen {
            if txn.current(object).is_ok_and(|o| o.id == object)
                && txn.has_object_counters(object)
                && !objects.contains(&object)
            {
                objects.push(object);
            }
        }
    }
    let mut holders = Vec::new();
    if let Some(players) = players
        && let Resolved::Present(chosen) = txn.evaluated_players(task, players)?
    {
        for player in chosen {
            if txn.has_player_counters(player) && !holders.contains(&player) {
                holders.push(player);
            }
        }
    }
    Ok((objects, holders))
}

/// CR 122.8, 608.2h: what each of `objects` gets of each kind of counter on
/// `held`, as it last was.
pub(in crate::engine::kir::control) fn given_counters(
    txn: &RulesTxn,
    task: &Task,
    held: &Ref,
    objects: &[ObjectId],
) -> Result<Vec<CounterPlacementMember>, String> {
    let binder = Binder::resolving(txn, txn.kernel_root()?, Some(task))?;
    let kinds = binder.counters_of_each(txn, held)?;
    let given = |object| {
        (kinds.iter().cloned()).map(move |(counter, amount)| CounterPlacementMember {
            object,
            counter,
            amount,
        })
    };
    Ok(objects.iter().copied().flat_map(given).collect())
}

/// One number for every kind, or none when each has its own.
fn fixed_number(number: &OfEachKind) -> Option<&Quantity> {
    match number {
        OfEachKind::Fixed { count } => Some(count),
        OfEachKind::AsHeld | OfEachKind::HeldBy { .. } => None,
    }
}

fn begin_existing_counters(
    txn: &mut RulesTxn,
    mut task: Task,
    objects: Vec<ObjectId>,
    players: Vec<PlayerId>,
    number: &OfEachKind,
    block: u32,
) -> Result<(), String> {
    let amount = fixed_number(number);
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    // CR 608.2h: save the very amounts that enter the placement transaction.
    let mut members = Vec::new();
    for &object in &objects {
        members.extend(txn.existing_object_counters(object, amount)?);
    }
    let amounts = match amount {
        Some(n) => vec![n.clone()],
        None => members.iter().map(|m| m.amount.clone()).collect(),
    };
    task.stage = Stage::Step(StepProgress::Counters {
        action: None,
        amounts,
        recipients: vec![objects],
        players: players.clone(),
    });
    let resume = txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    });
    let frame = txn.kernel_root()?.clone();
    txn.begin_kernel_existing_counters(frame, members, &players, amount, cause, resume)
}

fn kernel_places_existing_counters(txn: &RulesTxn, resume: FrameLink) -> Result<bool, String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel counter task".into());
    };
    Ok(matches!(
        txn.node_at(task)?
            .0
            .verb()
            .and_then(|verb| verb.row().evaluated),
        Some((_, Evaluated::ExistingCounters { number, .. }))
            if !matches!(number, OfEachKind::HeldBy { .. })
    ))
}

fn finish_kernel_counters<'a>(
    txn: &mut RulesTxn,
    resume: FrameLink,
    actuals: impl IntoIterator<Item = &'a Actual>,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("missing kernel counter task".into());
    };
    // Only a producer records a result for later steps. Giving player
    // counters has no projection, and proliferating projects no objects.
    let node = txn.node_at(&task)?.0;
    let row = node.verb().map(Verb::row);
    let recorded = row.as_ref().is_some_and(|row| row.kind.is_some());
    let projects_objects = row.is_some_and(|row| row.tells(StepRole::Objects));
    let mut result = StepResult::default();
    let mut amount = Quantity::zero();
    let mut events = vec![];
    for actual in actuals {
        let Some(change) = actual.counters() else {
            return Err("counter step received a non-counter actual".into());
        };
        let delta = change.delta();
        if delta <= Quantity::zero() {
            return Err("counter step received a non-placement".into());
        }
        amount.add(&delta);
        events.push(actual.id.clone());
        if result.events.last() != Some(&actual.id.occurrence) {
            result.events.push(actual.id.occurrence.clone());
        }
        let (object, controller) = match change.holder {
            CounterHolder::Object { object, controller } => (object, controller),
            CounterHolder::Player { player } => {
                if !result.players.contains(&player) {
                    result.players.push(player);
                }
                continue;
            }
        };
        if projects_objects && !result.objects.iter().any(|o| o.prior == object) {
            result.objects.push(ResultObject {
                components: Vec::new(),
                prior: object,
                successor: None,
                controller_before: controller,
                destination: None,
                public_card: None,
                last_known: None,
            });
        }
    }
    result.amount = Some(amount);
    txn.complete_evaluated(
        &task,
        recorded.then_some(result),
        [InstructionOutcome::CounterPlacements { events }],
    )
}

fn validate_kernel_counters(
    txn: &RulesTxn,
    tx: &counter_placement::CounterPlacementTransaction,
    resume: FrameLink,
) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)? else {
        return Err("missing kernel counter task".into());
    };
    let Stage::Step(StepProgress::Counters {
        action,
        amounts,
        recipients,
        players,
    }) = &task.stage
    else {
        return Err("kernel counter task is not placing counters".into());
    };
    let (node, block) = txn.node_at(task)?;
    if tx.cause != txn.instruction_cause(txn.kernel_root()?, block)?
        || amounts.iter().any(|amount| *amount < Quantity::zero())
    {
        return Err("kernel counter placement differs from its step".into());
    }
    if tx.action != *action
        || action.as_deref() != task.action_parent(txn)?
        || action.as_ref().is_some_and(|binding| {
            tx.members
                .iter()
                .any(|m| m.object != binding.participant.object)
        })
    {
        return Err("counter placement participant mismatch".into());
    }
    if let Some(Verb::GiveCounters {
        player,
        counter,
        amount,
    }) = node.verb()
    {
        // CR 104.3a, 608.2h, 800.4a: a concession can change a count.
        // Check every recipient against the one amount frozen at application.
        let [award] = amounts.as_slice() else {
            return Err("missing common counter award".into());
        };
        if !recipients.is_empty()
            || players.is_empty()
            || *award <= Quantity::zero()
            || amount.as_fixed().is_some_and(|n| n != award)
            || !matches!(txn.evaluated_players(task, player)?, Resolved::Present(live) if live == *players)
            || !tx.matches_award(players, *counter, award)
        {
            return Err("player counter allocation mismatch".into());
        }
        return Ok(());
    }
    let parts = match node.verb().and_then(|verb| verb.row().evaluated) {
        Some((_, Evaluated::Counters { parts }))
            if players.is_empty() && parts.len() == recipients.len() =>
        {
            parts
        }
        Some((_, Evaluated::ExistingCounters { number, .. })) => {
            let [objects] = recipients.as_slice() else {
                return Err("kernel counter placement differs from its step".into());
            };
            if let OfEachKind::HeldBy { object: held } = number {
                let own = tx.members.iter().map(|m| &m.amount).eq(amounts);
                if !own
                    || tx.has_players()
                    || !players.is_empty()
                    || tx.members != given_counters(txn, task, held, objects)?
                {
                    return Err("kernel counter placement differs from its step".into());
                }
                return Ok(());
            }
            let fixed = fixed_number(number);
            let matches_step = match fixed {
                Some(n) => *n > Quantity::zero() && amounts.as_slice() == std::slice::from_ref(n),
                None => tx.members.iter().map(|m| &m.amount).eq(amounts),
            };
            if !matches_step {
                return Err("kernel counter placement differs from its step".into());
            }
            return txn.validate_existing_allocation(tx, objects, players, fixed);
        }
        _ => return Err("kernel counter task does not name counters".into()),
    };
    // CR 122.6, 608.2c: the members are exactly the fold of the parts as
    // read; a holder's same-kind contributions arrive as one member.
    if tx.has_players() || tx.members != counter_members(task, parts, amounts, recipients)? {
        return Err("kernel counter placement differs from its step".into());
    }
    Ok(())
}
