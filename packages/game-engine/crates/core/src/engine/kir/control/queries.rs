//! Kernel control frame lifecycle, node lookup, scheduling, and procedure queries.
//! - `bindings`: control-set queries, distributed action scopes, amounts, and conditions.
//! - `requests`: decision requests, offered picks, payment candidates, and choice context.

use std::collections::BTreeMap;

use mtg_contracts::{
    Instruction,
    kir::{ChoiceBy, Node, Pay, Ref, Resolved, SetExpr, Verb},
};

use super::{Stage, Task};
use crate::engine::{Frame, FrameLink, InstructionOutcome, ObjectId, Resolving, RulesTxn};

mod bindings;
mod requests;

pub(super) use requests::{offered_pick, value_choice_request};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn bought_at(
        &self,
        task: &Task,
    ) -> Result<Option<(&Pay, bool, &Node)>, String> {
        bought_at(self, task)
    }

    #[inline]
    pub(in crate::engine::kir) fn begin_kernel_control(
        &mut self,
        frame: Resolving,
    ) -> Result<(), String> {
        begin_kernel_control(self, frame)
    }

    #[inline]
    pub(super) fn install_kernel(&mut self, task: Task) {
        install_kernel(self, task)
    }

    #[inline]
    pub(in crate::engine) fn active_kernel_task(&self) -> Option<&Task> {
        active_kernel_task(self)
    }

    #[inline]
    pub(in crate::engine) fn kernel_root(&self) -> Result<&Resolving, String> {
        kernel_root(self)
    }

    #[inline]
    pub(in crate::engine) fn instruction_link(&self) -> Result<Option<u32>, String> {
        Ok(self.writing_instruction()?.link())
    }

    pub(in crate::engine) fn writing_instruction(&self) -> Result<&Node, String> {
        let frame = self.kernel_root()?;
        let program = self.program_for(self.entry(frame.stack_id)?)?;
        let Instruction::Kernel { node, .. } = program
            .instructions
            .get(frame.cursor as usize)
            .ok_or("missing kept instruction")?;
        Ok(node)
    }

    pub(in crate::engine) fn node_at(&self, task: &Task) -> Result<(&Node, u32), String> {
        node_at(self, task)
    }

    /// Read the original checked node at a procedure's call site.
    #[inline]
    pub(in crate::engine) fn resolving_node(
        &self,
        frame: &Resolving,
    ) -> Result<(&Node, u32), String> {
        resolving_node(self, frame)
    }

    /// CR 608.2h: the members of a set the performing instruction names, none
    /// when what it names is gone.
    #[inline]
    pub(in crate::engine) fn instruction_objects(
        &self,
        frame: &Resolving,
        set: &SetExpr,
    ) -> Result<Vec<ObjectId>, String> {
        instruction_objects(self, frame, set)
    }

    #[inline]
    pub(super) fn procedure_task(&self, link: FrameLink) -> Result<&Task, String> {
        procedure_task(self, link)
    }

    #[inline]
    pub(in crate::engine) fn validate_procedure_owner(
        &self,
        frame: &Resolving,
    ) -> Result<(), String> {
        validate_procedure_owner(self, frame)
    }

    #[inline]
    pub(in crate::engine) fn active_kernel_node(&self) -> Result<(&Resolving, &Node, u32), String> {
        active_kernel_node(self)
    }

    #[inline]
    pub(super) fn return_kernel(&mut self, resume: FrameLink) -> Result<(), String> {
        return_kernel(self, resume)
    }

    /// The saved resolving invocation is followed by the task that collects
    /// this instruction's leaf results in execution order, across suspensions.
    #[inline]
    pub(super) fn kernel_results(&mut self) -> Result<&mut Vec<InstructionOutcome>, String> {
        kernel_results(self)
    }

    #[inline]
    pub(super) fn schedule(
        &mut self,
        resume: FrameLink,
        tasks: impl DoubleEndedIterator<Item = Task>,
    ) -> Result<(), String> {
        schedule(self, resume, tasks)
    }
}

fn begin_kernel_control(txn: &mut RulesTxn, frame: Resolving) -> Result<(), String> {
    let first_batch = txn.state.rules.next_batch_id;
    let resume = txn.save_frame(Frame::Resolve { frame });
    let root = Task {
        resume,
        path: Vec::new(),
        iterations: Vec::new(),
        bindings: BTreeMap::new(),
        stage: Stage::Complete {
            outcomes: Vec::new(),
            first_batch,
        },
    };
    let mut task = Task {
        stage: Stage::Run,
        ..root.clone()
    };
    task.resume = txn.save_frame(Frame::Kernel {
        task: Box::new(root),
    });
    if let (Node::Do(verb), block) = txn.node_at(&task)?
        && verb.row().evaluated.is_some()
    {
        return txn.evaluate_step(task, &verb.clone(), block);
    }
    txn.install_kernel(task);
    Ok(())
}

fn install_kernel(txn: &mut RulesTxn, task: Task) {
    txn.rules_mut().frame = Frame::Kernel {
        task: Box::new(task),
    };
}

// A replacement pauses the producer without changing its inspection scope.
fn active_kernel_task(txn: &RulesTxn) -> Option<&Task> {
    let mut frame = &txn.state.rules.frame;
    if let Frame::ReplacementOrder { order } = frame {
        frame = txn.saved_frame(order.resume).ok()?;
    }
    match frame {
        Frame::Kernel { task } => Some(task),
        _ => None,
    }
}

fn kernel_root(txn: &RulesTxn) -> Result<&Resolving, String> {
    match txn.state.rules.frames.first() {
        Some(Frame::Resolve { frame }) => Ok(frame),
        _ => Err("missing kernel invocation".into()),
    }
}

fn node_at<'txn>(txn: &'txn RulesTxn, task: &Task) -> Result<(&'txn Node, u32), String> {
    node_at_path(txn, task.path())
}

/// CR 118.12: the payment at `task`, whether the step after it acts when the
/// price was paid, and that step ([`Node::bought`]).
fn bought_at<'txn>(
    txn: &'txn RulesTxn,
    task: &Task,
) -> Result<Option<(&'txn Pay, bool, &'txn Node)>, String> {
    let (own, next) = match task.path.split_last() {
        None => {
            let frame = txn.kernel_root()?;
            let program = txn.program_for(txn.entry(frame.stack_id)?)?;
            let mut steps = (program.instructions.iter().skip(frame.cursor as usize))
                .map(|Instruction::Kernel { node, .. }| node);
            (steps.next(), steps.next())
        }
        Some((at, above)) => {
            let around = node_at_path(txn, above)?.0;
            (around.written_child(*at), around.written_child(at + 1))
        }
    };
    Ok(own.zip(next).and_then(|(own, next)| own.bought(next)))
}

/// Read an instruction or one of its ancestors without cloning task bindings.
pub(super) fn node_at_path<'txn>(
    txn: &'txn RulesTxn,
    path: &[u32],
) -> Result<(&'txn Node, u32), String> {
    let frame = txn.kernel_root()?;
    let Some(Instruction::Kernel { node, source_block }) = txn
        .program_for(txn.entry(frame.stack_id)?)?
        .instructions
        .get(frame.cursor as usize)
    else {
        return Err("missing kernel instruction".into());
    };
    let node = node.at(path).ok_or("invalid kernel continuation address")?;
    Ok((node, *source_block))
}

/// Whether this step puts counters on what each player chose for themself.
pub(in crate::engine) fn places_own_choice(txn: &RulesTxn, task: &Task) -> Result<bool, String> {
    let Some(SetExpr::Pool {
        pool: Ref::BoundVar { id },
    }) = txn
        .node_at(task)?
        .0
        .verb()
        .and_then(Verb::sole_counter_part)
        .map(|part| &part.on)
    else {
        return Ok(false);
    };
    for depth in (0..task.path().len()).rev() {
        if let Node::Choose { var, chooser, .. } = node_at_path(txn, &task.path()[..depth])?.0
            && var == id
        {
            return Ok(matches!(chooser, ChoiceBy::Each { decider: None, .. }));
        }
    }
    Ok(false)
}

fn resolving_node<'txn>(
    txn: &'txn RulesTxn,
    frame: &Resolving,
) -> Result<(&'txn Node, u32), String> {
    if let Some(link) = frame.procedure {
        return txn.node_at(txn.procedure_task(link)?);
    }
    let instruction = txn
        .program_for(txn.entry(frame.stack_id)?)?
        .instructions
        .get(frame.cursor as usize)
        .ok_or("missing resolving instruction")?;
    let Instruction::Kernel { node, source_block } = instruction;
    Ok((node, *source_block))
}

fn instruction_objects(
    txn: &RulesTxn,
    frame: &Resolving,
    set: &SetExpr,
) -> Result<Vec<ObjectId>, String> {
    let task = txn.procedure_task(frame.procedure.ok_or("missing procedure link")?)?;
    Ok(match txn.evaluated_objects(task, set)? {
        Resolved::Present(objects) => objects,
        Resolved::Absent(_) => vec![],
    })
}

fn procedure_task(txn: &RulesTxn, link: FrameLink) -> Result<&Task, String> {
    match txn.saved_frame(link)? {
        Frame::Kernel { task } if task.stage == Stage::AwaitProcedure => Ok(task),
        _ => Err("missing evaluated procedure owner".into()),
    }
}

fn validate_procedure_owner(txn: &RulesTxn, frame: &Resolving) -> Result<(), String> {
    let link = frame.procedure.ok_or("missing procedure link")?;
    txn.procedure_task(link)?;
    let root = txn.kernel_root()?;
    if frame.stack_id != root.stack_id
        || frame.cursor != root.cursor
        || frame.legal_targets != root.legal_targets
        || frame.outcomes != root.outcomes
        || frame.condition_check != root.condition_check
        || !frame.kept.is_empty()
    {
        return Err("snapshot procedure invocation invariant".into());
    }
    Ok(())
}

fn active_kernel_node(txn: &RulesTxn) -> Result<(&Resolving, &Node, u32), String> {
    let Frame::Kernel { task } = &txn.state.rules.frame else {
        return Err("missing active kernel task".into());
    };
    let (node, block) = txn.node_at(task)?;
    Ok((txn.kernel_root()?, node, block))
}

fn return_kernel(txn: &mut RulesTxn, resume: FrameLink) -> Result<(), String> {
    let Frame::Kernel { task } = txn.saved_frame(resume)?.clone() else {
        return Err("invalid kernel return frame".into());
    };
    if let Stage::Complete { mut outcomes, .. } = task.stage {
        let outcome = match outcomes.len() {
            0 => InstructionOutcome::Effect { actual: None },
            1 => outcomes.remove(0),
            _ => InstructionOutcome::Kernel { outcomes },
        };
        txn.finish_instruction(txn.kernel_root()?.clone(), outcome)
    } else {
        txn.install_kernel(*task);
        Ok(())
    }
}

fn kernel_results(txn: &mut RulesTxn) -> Result<&mut Vec<InstructionOutcome>, String> {
    let Some(Frame::Kernel { task }) = txn.rules_mut().frames.get_mut(1) else {
        return Err("missing kernel completion".into());
    };
    let Stage::Complete { outcomes, .. } = &mut task.stage else {
        return Err("missing kernel result collector".into());
    };
    Ok(outcomes)
}

fn schedule(
    txn: &mut RulesTxn,
    resume: FrameLink,
    tasks: impl DoubleEndedIterator<Item = Task>,
) -> Result<(), String> {
    let mut tasks = tasks.rev().peekable();
    let mut parent = resume;
    while let Some(mut task) = tasks.next() {
        task.resume = parent;
        if tasks.peek().is_none() {
            txn.install_kernel(task);
            return Ok(());
        }
        parent = txn.save_frame(Frame::Kernel {
            task: Box::new(task),
        });
    }
    txn.return_kernel(parent)
}
