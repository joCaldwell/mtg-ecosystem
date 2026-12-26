//! Scry and surveil choose from one private library prefix (CR 701.22a,
//! 701.25a). Only the chooser sees it, and their departure skips settlement
//! (CR 401.2, 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::LibraryPartitionDestination;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine::kir::control) struct CapturedPartition {
    pub(in crate::engine::kir::control) chooser: PlayerId,
    pub(in crate::engine::kir::control) pool: Vec<ObjectId>,
    phase: PartitionPhase,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
enum PartitionPhase {
    Pick,
    OrderTop {
        selected: Vec<ObjectId>,
    },
    OrderBottom {
        selected: Vec<ObjectId>,
        top: Vec<ObjectId>,
    },
}

impl RulesTxn {
    #[inline]
    pub(super) fn captured_chooser(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        captured_chooser(self, task, player)
    }

    #[inline]
    fn read_captured_prefix(
        &self,
        task: &Task,
        chooser: PlayerId,
        amount: &Amount,
    ) -> Result<Vec<ObjectId>, String> {
        read_captured_prefix(self, task, chooser, amount)
    }

    #[inline]
    pub(super) fn begin_partition(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        amount: &Amount,
        destination: LibraryPartitionDestination,
    ) -> Result<(), String> {
        begin_partition(self, task, player, amount, destination)
    }

    #[inline]
    fn partition_operands(
        &self,
        task: &Task,
    ) -> Result<(&PlayerExpr, &Amount, LibraryPartitionDestination), String> {
        partition_operands(self, task)
    }

    #[inline]
    fn suspend_partition(
        &mut self,
        task: Task,
        chooser: PlayerId,
        pool: Vec<ObjectId>,
        phase: PartitionPhase,
    ) -> Result<(), String> {
        suspend_partition(self, task, chooser, pool, phase)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn partition_request(
        &self,
        task: &Task,
        captured: &CapturedPartition,
    ) -> Result<Decision<Rules>, String> {
        partition_request(self, task, captured)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn step_partition(
        &mut self,
        task: Task,
        captured: CapturedPartition,
    ) -> Result<(), String> {
        step_partition(self, task, captured)
    }

    #[inline]
    fn settle_partition(
        &mut self,
        task: &Task,
        player: PlayerId,
        looked: Vec<ObjectId>,
        top: Vec<ObjectId>,
        selected: Vec<ObjectId>,
        destination: LibraryPartitionDestination,
    ) -> Result<(), String> {
        settle_partition(self, task, player, looked, top, selected, destination)
    }

    #[inline]
    pub(in crate::engine::kir::control) fn validate_partition(
        &self,
        task: &Task,
        captured: &CapturedPartition,
    ) -> Result<(), String> {
        validate_partition(self, task, captured)
    }
}

/// The one player a library action denotes, or `None` when none remains
/// (CR 800.4a).
fn captured_chooser(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    match txn.denoted_players(task, player)? {
        Resolved::Present(players) if players.len() == 1 => Ok(players.first().copied()),
        Resolved::Present(_) => Err("captured library action requires one chooser".into()),
        Resolved::Absent(_) => Ok(None),
    }
}

/// CR 401.2: the top `amount` cards of `chooser`'s library.
fn read_captured_prefix(
    txn: &RulesTxn,
    task: &Task,
    chooser: PlayerId,
    amount: &Amount,
) -> Result<Vec<ObjectId>, String> {
    let Resolved::Present(amount) = txn.number(task, amount)? else {
        return Err("captured library action requires a count".into());
    };
    txn.library_prefix(chooser, &amount)
}

fn begin_partition(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    amount: &Amount,
    destination: LibraryPartitionDestination,
) -> Result<(), String> {
    let outcome = match txn.captured_chooser(&task, player)? {
        Some(chooser) if txn.is_live(chooser) => {
            // CR 701.22b, 701.25c: an instruction of 0 is no event.
            if matches!(txn.number(&task, amount)?,
                Resolved::Present(count) if count <= Quantity::zero())
            {
                return txn.complete_evaluated(
                    &task,
                    None,
                    [InstructionOutcome::Effect { actual: None }],
                );
            }
            let pool = txn.read_captured_prefix(&task, chooser, amount)?;
            // CR 701.22b,d, 701.25c,d: looking at an empty library
            // completes the action and still emits its event.
            if pool.is_empty() {
                return txn.settle_partition(&task, chooser, pool, vec![], vec![], destination);
            }
            return txn.suspend_partition(task, chooser, pool, PartitionPhase::Pick);
        }
        Some(player) => InstructionOutcome::PlayerActionSkipped { player },
        None => InstructionOutcome::Effect { actual: None },
    };
    txn.complete_evaluated(&task, None, [outcome])
}
fn partition_operands<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<(&'txn PlayerExpr, &'txn Amount, LibraryPartitionDestination), String> {
    if let Node::Do(verb) = txn.node_at(task)?.0
        && let Some((
            _,
            Evaluated::PartitionLibrary {
                player,
                amount,
                destination,
            },
        )) = verb.row().evaluated
    {
        return Ok((player, amount, destination));
    }
    Err("missing library partition operands".into())
}
fn suspend_partition(
    txn: &mut RulesTxn,
    mut task: Task,
    chooser: PlayerId,
    pool: Vec<ObjectId>,
    phase: PartitionPhase,
) -> Result<(), String> {
    task.stage = Stage::Step(StepProgress::PartitionCaptured {
        captured: CapturedPartition {
            chooser,
            pool,
            phase,
        },
    });
    txn.install_kernel(task);
    Ok(())
}
fn partition_request(
    txn: &RulesTxn,
    task: &Task,
    captured: &CapturedPartition,
) -> Result<Decision<Rules>, String> {
    let candidates = |objects: &[ObjectId]| {
        objects
            .iter()
            .map(|&object| Candidate::Object { object })
            .collect()
    };
    let chooser = captured.chooser;
    Ok(match &captured.phase {
        PartitionPhase::Pick => {
            let (_, _, destination) = txn.partition_operands(task)?;
            txn.pick(
                chooser,
                Reason::LibraryPartition {
                    destination: destination.into(),
                },
                candidates(&captured.pool),
                0,
                captured.pool.len() as u32,
            )
        }
        PartitionPhase::OrderTop { selected } => {
            let top = RulesTxn::rest(&captured.pool, selected);
            txn.order(
                chooser,
                Reason::OrderLibraryTop,
                candidates(&top),
                top.len() as u32,
            )
        }
        PartitionPhase::OrderBottom { selected, .. } => txn.order(
            chooser,
            Reason::OrderLibraryBottom,
            candidates(selected),
            selected.len() as u32,
        ),
    })
}
fn step_partition(
    txn: &mut RulesTxn,
    task: Task,
    captured: CapturedPartition,
) -> Result<(), String> {
    let CapturedPartition {
        chooser,
        pool,
        phase,
    } = captured;
    let input = txn.rules_mut().pending.take();
    if !txn.is_live(chooser) {
        return txn.complete_evaluated(
            &task,
            None,
            [InstructionOutcome::PlayerActionSkipped { player: chooser }],
        );
    }
    let input = input.ok_or("missing library partition answer")?;
    if input.player != chooser {
        return Err("library partition chooser invariant".into());
    }
    let chosen = input.objects()?;
    let (_, _, destination) = txn.partition_operands(&task)?;
    let (selected, top) = match phase {
        PartitionPhase::Pick => {
            if !RulesTxn::subset(&pool, &chosen) {
                return Err("invalid library partition subset".into());
            }
            let top = RulesTxn::rest(&pool, &chosen);
            if top.len() > 1 {
                return txn.suspend_partition(
                    task,
                    chooser,
                    pool,
                    PartitionPhase::OrderTop { selected: chosen },
                );
            }
            (chosen, top)
        }
        PartitionPhase::OrderTop { selected } => {
            if !RulesTxn::same_cards(&RulesTxn::rest(&pool, &selected), &chosen) {
                return Err("invalid library top order".into());
            }
            (selected, chosen)
        }
        PartitionPhase::OrderBottom { selected, top } => {
            if !RulesTxn::same_cards(&selected, &chosen) {
                return Err("invalid library bottom order".into());
            }
            return txn.settle_partition(&task, chooser, pool, top, chosen, destination);
        }
    };
    // CR 701.22a, 701.25a: zero or one cards need no ordering choice.
    if destination == LibraryPartitionDestination::Bottom && selected.len() > 1 {
        return txn.suspend_partition(
            task,
            chooser,
            pool,
            PartitionPhase::OrderBottom { selected, top },
        );
    }
    txn.settle_partition(&task, chooser, pool, top, selected, destination)
}
fn settle_partition(
    txn: &mut RulesTxn,
    task: &Task,
    player: PlayerId,
    looked: Vec<ObjectId>,
    top: Vec<ObjectId>,
    selected: Vec<ObjectId>,
    destination: LibraryPartitionDestination,
) -> Result<(), String> {
    let (_, block) = txn.node_at(task)?;
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    let proposed = ProposedEvent::PartitionLibraryTop {
        player,
        looked,
        top,
        selected,
        destination,
    };
    let batch = txn.commit_batch(cause, EventGroup::Occurrence { proposed })?;
    let actual = batch.result(&[]).cloned();
    let events = batch.occurrences.into_iter().map(|receipt| receipt.id);
    record_done(txn, task, events.collect())?;
    txn.complete_evaluated(task, None, [InstructionOutcome::Effect { actual }])
}
fn validate_partition(
    txn: &RulesTxn,
    task: &Task,
    captured: &CapturedPartition,
) -> Result<(), String> {
    let (player, amount, destination) = txn.partition_operands(task)?;
    let chooser = captured.chooser;
    let pool = &captured.pool;
    let invalid = || "snapshot library partition invariant".to_owned();
    if txn.captured_chooser(task, player)? != Some(chooser)
        || !txn.valid_looked(txn.kernel_root()?, chooser, pool, amount)?
        || (txn.is_live(chooser) && txn.read_captured_prefix(task, chooser, amount)? != *pool)
    {
        return Err(invalid());
    }
    let valid = match &captured.phase {
        PartitionPhase::Pick => true,
        PartitionPhase::OrderTop { selected } => {
            RulesTxn::subset(pool, selected) && pool.len() - selected.len() > 1
        }
        PartitionPhase::OrderBottom { selected, top } => {
            destination == LibraryPartitionDestination::Bottom
                && selected.len() > 1
                && RulesTxn::subset(pool, selected)
                && RulesTxn::same_cards(&RulesTxn::rest(pool, selected), top)
        }
    };
    if !valid {
        return Err(invalid());
    }
    Ok(())
}
