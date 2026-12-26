//! Evaluated procedures share the ordinary rules transactions and choices.
//! A suspended transaction names the owning checked step by its frame link.
//! Destruction uses CR 701.8, countering uses CR 701.6, and status and face changes use
//! CR 701.26–701.27.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{ClearedStatus, Evaluated};

impl RulesTxn {
    #[inline]
    pub(super) fn evaluate_procedure(
        &mut self,
        task: Task,
        operands: Evaluated<'_>,
        block: u32,
    ) -> Result<(), String> {
        evaluate_procedure(self, task, operands, block)
    }

    #[inline]
    pub(super) fn begin_evaluated_procedure(&mut self, task: Task) -> Result<Resolving, String> {
        begin_evaluated_procedure(self, task)
    }

    #[inline]
    pub(in crate::engine) fn finish_evaluated_procedure(
        &mut self,
        frame: Resolving,
        outcome: InstructionOutcome,
    ) -> Result<(), String> {
        finish_evaluated_procedure(self, frame, outcome)
    }

    #[inline]
    pub(in crate::engine) fn procedure_player(
        &self,
        link: FrameLink,
        expression: &PlayerExpr,
    ) -> Result<Option<PlayerId>, String> {
        procedure_player(self, link, expression)
    }

    #[inline]
    pub(in crate::engine) fn procedure_players(
        &self,
        link: FrameLink,
        players: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        self.evaluated_players(self.procedure_task(link)?, players)
    }

    #[inline]
    pub(super) fn procedure_child(&self, depth: usize, verb: &Verb) -> bool {
        procedure_child(self, depth, verb)
    }
}

fn evaluate_procedure(
    txn: &mut RulesTxn,
    task: Task,
    operands: Evaluated<'_>,
    block: u32,
) -> Result<(), String> {
    let frame = txn.begin_evaluated_procedure(task.clone())?;
    match operands {
        // CR 701.3d: each attached member becomes unattached, all together.
        Evaluated::ClearStatus {
            what,
            status: ClearedStatus::Attachment,
        } => {
            let mut objects = match txn.evaluated_objects(&task, what)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            };
            objects.retain(|&object| attachments::attached(txn, object));
            objects.sort_unstable();
            objects.dedup();
            let occurrences: Vec<_> = (objects.into_iter())
                .map(|object| ProposedEvent::Attach {
                    object,
                    target: None,
                })
                .collect();
            if !occurrences.is_empty() {
                let cause = txn.instruction_cause(&frame, block)?;
                txn.commit_batch(cause, EventGroup::Simultaneous { occurrences })?;
            }
            txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None })
        }
        Evaluated::PhaseOut { what } | Evaluated::ClearStatus { what, .. } => {
            let mut objects = match txn.evaluated_objects(&task, what)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            };
            let event: fn(Vec<ObjectId>) -> ProposedEvent = match operands {
                Evaluated::ClearStatus {
                    status: ClearedStatus::Damage,
                    ..
                } => |objects| ProposedEvent::ClearDamage {
                    objects,
                    marked: true,
                },
                Evaluated::ClearStatus {
                    status: ClearedStatus::Combat,
                    ..
                } => {
                    // CR 506.4: only a permanent in combat can leave it.
                    objects.retain(|&object| combat::in_combat(txn, object));
                    |objects| ProposedEvent::RemoveFromCombat { objects }
                }
                _ => |objects| ProposedEvent::PhaseOut { objects },
            };
            txn.kernel_group_status(frame, objects, event, block)
        }
        Evaluated::Counter { what, to, only } => {
            // CR 614.6: what is said of the spell is read as it is countered.
            let to = match (to, only) {
                (Some(_), Some(only)) if !txn.counters_described(&frame, *what, only)? => None,
                (to, _) => to.cloned(),
            };
            txn.execute_counter(frame, *what, to, block)
        }
        Evaluated::ChangeFace { what, to } => {
            let objects = txn.turning_members(&task, what, to)?;
            txn.kernel_change_faces(frame, objects, to, block)
        }
        Evaluated::Destroy { what, .. } => {
            let objects = match txn.evaluated_objects(&task, what)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            };
            txn.destroy_board_objects(frame, objects, block)
        }
        _ => Err("evaluated procedure requires a procedure verb".into()),
    }
}
fn begin_evaluated_procedure(txn: &mut RulesTxn, mut task: Task) -> Result<Resolving, String> {
    let mut frame = txn.kernel_root()?.suspended();
    task.stage = Stage::AwaitProcedure;
    frame.procedure = Some(txn.save_frame(Frame::Kernel {
        task: Box::new(task),
    }));
    Ok(frame)
}
fn finish_evaluated_procedure(
    txn: &mut RulesTxn,
    frame: Resolving,
    outcome: InstructionOutcome,
) -> Result<(), String> {
    let link = frame.procedure.ok_or("missing procedure link")?;
    let resume = txn.procedure_task(link)?.resume;
    // A responding departure can refresh a target's last-known facts
    // while the native transaction holds the resolving frame.
    let Some(Frame::Resolve { frame: root }) = txn.rules_mut().frames.first_mut() else {
        return Err("missing procedure invocation".into());
    };
    root.target_facts = frame.target_facts;
    txn.kernel_results()?.push(outcome);
    txn.return_kernel(resume)
}
fn procedure_player(
    txn: &RulesTxn,
    link: FrameLink,
    expression: &PlayerExpr,
) -> Result<Option<PlayerId>, String> {
    txn.chooser(txn.procedure_task(link)?, expression)
}
fn procedure_child(txn: &RulesTxn, depth: usize, verb: &Verb) -> bool {
    let next = txn
        .state
        .rules
        .frames
        .get(depth + 1)
        .unwrap_or(&txn.state.rules.frame);
    let frame = match (next, verb) {
        (
            Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::CopyTargets { .. },
            },
            Verb::CopyStackObject { .. },
        )
        | (
            Frame::ResolutionChoice {
                frame,
                choice: ResolutionChoice::Retarget { .. },
            },
            Verb::RetargetStackObject { .. },
        ) => frame,
        (Frame::SettleBatch { batch }, Verb::Destroy { .. }) => {
            let BatchCompletion::Instruction { frame } = &batch.completion else {
                return false;
            };
            frame
        }
        _ => return false,
    };
    frame.procedure == Some(FrameLink(depth)) && txn.validate_procedure_owner(frame).is_ok()
}
