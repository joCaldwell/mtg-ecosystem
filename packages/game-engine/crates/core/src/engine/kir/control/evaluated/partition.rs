//! Scry and surveil choose from one private library prefix (CR 701.22a,
//! 701.25a). Only the chooser sees it, and their departure skips settlement
//! (CR 401.2, 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::LibraryPartitionDestination;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine::kir::control) struct CapturedPartition {
    pub(in crate::engine::kir::control) chooser: PlayerId,
    pub(in crate::engine::kir::control) pool: Vec<ObjectId>,
    phase: PartitionPhase,
}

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
    pub(super) fn begin_partition(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        amount: &Amount,
        destination: LibraryPartitionDestination,
    ) -> Result<(), String> {
        let outcome = match self.captured_chooser(&task, player)? {
            Some(chooser) if self.is_live(chooser) => {
                let pool = self.read_captured_prefix(&task, chooser, amount, None)?;
                // CR 701.22b,d, 701.25c,d: looking at an empty library
                // completes the action and still emits its event.
                if pool.is_empty() {
                    return self.settle_partition(
                        &task,
                        chooser,
                        pool,
                        vec![],
                        vec![],
                        destination,
                    );
                }
                return self.suspend_partition(task, chooser, pool, PartitionPhase::Pick);
            }
            Some(player) => InstructionOutcome::PlayerActionSkipped { player },
            None => InstructionOutcome::Effect { actual: None },
        };
        self.complete_evaluated(&task, None, [outcome])
    }

    fn partition_operands(
        &self,
        task: &Task,
    ) -> Result<(&PlayerExpr, &Amount, LibraryPartitionDestination), String> {
        if let Node::Do(verb) = self.node_at(task)?.0
            && let Some((
                _,
                Evaluated::PartitionLibrary {
                    player,
                    amount,
                    destination,
                },
            )) = verb.evaluated()
        {
            return Ok((player, amount, destination));
        }
        Err("missing library partition operands".into())
    }

    fn suspend_partition(
        &mut self,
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
        self.install_kernel(task);
        Ok(())
    }

    pub(in crate::engine::kir::control) fn partition_request(
        &self,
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
                let (_, _, destination) = self.partition_operands(task)?;
                self.pick(
                    chooser,
                    Reason::LibraryPartition { destination },
                    candidates(&captured.pool),
                    0,
                    captured.pool.len() as u32,
                )
            }
            PartitionPhase::OrderTop { selected } => {
                let top = Self::rest(&captured.pool, selected);
                self.order(
                    chooser,
                    Reason::OrderLibraryTop,
                    candidates(&top),
                    top.len() as u32,
                )
            }
            PartitionPhase::OrderBottom { selected, .. } => self.order(
                chooser,
                Reason::OrderLibraryBottom,
                candidates(selected),
                selected.len() as u32,
            ),
        })
    }

    pub(in crate::engine::kir::control) fn step_partition(
        &mut self,
        task: Task,
        captured: CapturedPartition,
    ) -> Result<(), String> {
        let CapturedPartition {
            chooser,
            pool,
            phase,
        } = captured;
        let input = self.rules_mut().pending.take();
        if !self.is_live(chooser) {
            return self.complete_evaluated(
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
        let (_, _, destination) = self.partition_operands(&task)?;
        let (selected, top) = match phase {
            PartitionPhase::Pick => {
                if !Self::subset(&pool, &chosen) {
                    return Err("invalid library partition subset".into());
                }
                let top = Self::rest(&pool, &chosen);
                if top.len() > 1 {
                    return self.suspend_partition(
                        task,
                        chooser,
                        pool,
                        PartitionPhase::OrderTop { selected: chosen },
                    );
                }
                (chosen, top)
            }
            PartitionPhase::OrderTop { selected } => {
                if !Self::same_cards(&Self::rest(&pool, &selected), &chosen) {
                    return Err("invalid library top order".into());
                }
                (selected, chosen)
            }
            PartitionPhase::OrderBottom { selected, top } => {
                if !Self::same_cards(&selected, &chosen) {
                    return Err("invalid library bottom order".into());
                }
                return self.settle_partition(&task, chooser, pool, top, chosen, destination);
            }
        };
        // CR 701.22a, 701.25a: zero or one cards need no ordering choice.
        if destination == LibraryPartitionDestination::Bottom && selected.len() > 1 {
            return self.suspend_partition(
                task,
                chooser,
                pool,
                PartitionPhase::OrderBottom { selected, top },
            );
        }
        self.settle_partition(&task, chooser, pool, top, selected, destination)
    }

    fn settle_partition(
        &mut self,
        task: &Task,
        player: PlayerId,
        looked: Vec<ObjectId>,
        top: Vec<ObjectId>,
        selected: Vec<ObjectId>,
        destination: LibraryPartitionDestination,
    ) -> Result<(), String> {
        let (_, block) = self.node_at(task)?;
        let actual = self.commit(
            ProposedEvent::PartitionLibraryTop {
                player,
                looked,
                top,
                selected,
                destination,
            },
            self.instruction_cause(self.kernel_root()?, block)?,
        )?;
        self.complete_evaluated(
            task,
            None,
            [InstructionOutcome::Effect {
                actual: Some(actual),
            }],
        )
    }

    pub(in crate::engine::kir::control) fn validate_partition(
        &self,
        task: &Task,
        captured: &CapturedPartition,
    ) -> Result<(), String> {
        let (player, amount, destination) = self.partition_operands(task)?;
        let chooser = captured.chooser;
        let pool = &captured.pool;
        let invalid = || "snapshot library partition invariant".to_owned();
        if self.captured_chooser(task, player)? != Some(chooser)
            || !self.valid_looked(self.kernel_root()?, chooser, pool, amount)?
            || (self.is_live(chooser)
                && self.read_captured_prefix(task, chooser, amount, None)? != *pool)
        {
            return Err(invalid());
        }
        let valid = match &captured.phase {
            PartitionPhase::Pick => true,
            PartitionPhase::OrderTop { selected } => {
                Self::subset(pool, selected) && pool.len() - selected.len() > 1
            }
            PartitionPhase::OrderBottom { selected, top } => {
                destination == LibraryPartitionDestination::Bottom
                    && selected.len() > 1
                    && Self::subset(pool, selected)
                    && Self::same_cards(&Self::rest(pool, selected), top)
            }
        };
        if !valid {
            return Err(invalid());
        }
        Ok(())
    }
}
