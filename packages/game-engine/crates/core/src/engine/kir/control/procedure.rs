//! Evaluated procedures share the ordinary rules transactions and choices.
//! A suspended transaction names the owning checked step by its frame link.
//! Search, shuffle and partition use CR 701.22–701.25, destruction uses
//! CR 701.8, countering uses CR 701.6, and status and face changes use
//! CR 701.26–701.27.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::Evaluated;

impl RulesTxn {
    pub(super) fn evaluate_procedure(
        &mut self,
        mut task: Task,
        verb: &Verb,
        operands: Evaluated<'_>,
        block: u32,
    ) -> Result<(), String> {
        let mut frame = self.kernel_root()?.clone();
        task.stage = Stage::AwaitProcedure;
        frame.procedure = Some(self.save_frame(Frame::Kernel {
            task: Box::new(task.clone()),
        }));
        match operands {
            Evaluated::TapStatus {
                what: SetExpr::One { object },
                tap,
            } => self.kernel_tap_one(frame, *object, tap, block),
            Evaluated::TapStatus { what, tap } => {
                let objects = match self.evaluated_objects(&task, what)? {
                    Resolved::Present(objects) => objects,
                    Resolved::Absent(_) => vec![],
                };
                self.kernel_tap_objects(frame, objects, tap, block)
            }
            Evaluated::Counter { what } => self.execute_counter(frame, *what, block),
            Evaluated::ChangeFace { .. } => self.kernel_change_source_face(frame, block),
            Evaluated::Destroy {
                what:
                    SetExpr::One {
                        object: Ref::Target { slot },
                    },
                ..
            } => self.kernel_destroy_target(frame, *slot, false, block),
            Evaluated::Destroy { what, .. } => {
                let objects = match self.evaluated_objects(&task, what)? {
                    Resolved::Present(objects) => objects,
                    Resolved::Absent(_) => vec![],
                };
                self.move_board_objects(frame, objects, wipes::SetMove::Destroy, block, false)
            }
            Evaluated::Search { .. }
            | Evaluated::Shuffle { .. }
            | Evaluated::PartitionLibrary { .. } => self.kernel_library(frame, verb.clone(), block),
            _ => Err("evaluated procedure requires a procedure verb".into()),
        }
    }

    pub(in crate::engine) fn finish_evaluated_procedure(
        &mut self,
        frame: Resolving,
        outcome: InstructionOutcome,
    ) -> Result<(), String> {
        let link = frame.procedure.ok_or("missing procedure link")?;
        let resume = self.procedure_task(link)?.resume;
        // A responding departure can refresh a target's last-known facts
        // while the native transaction holds the resolving frame.
        let Some(Frame::Resolve { frame: root }) = self.rules_mut().frames.first_mut() else {
            return Err("missing procedure invocation".into());
        };
        root.target_facts = frame.target_facts;
        self.kernel_results()?.push(outcome);
        self.return_kernel(resume)
    }

    pub(super) fn procedure_child(&self, depth: usize, verb: &Verb) -> bool {
        let next = self
            .state
            .rules
            .frames
            .get(depth + 1)
            .unwrap_or(&self.state.rules.frame);
        let frame = match (next, verb) {
            (
                Frame::ResolutionChoice {
                    frame,
                    choice:
                        ResolutionChoice::Search { .. }
                        | ResolutionChoice::SearchSplit { .. }
                        | ResolutionChoice::SearchEntry { .. },
                }
                | Frame::CommanderReturn {
                    continuation: CommanderContinuation::Search { frame, .. },
                    ..
                },
                Verb::Search { .. },
            ) => frame,
            (Frame::SampleSearch { frame, .. }, Verb::Search { search, .. }) if search.random => {
                frame
            }
            (
                Frame::ResolutionChoice {
                    frame,
                    choice: ResolutionChoice::PartitionLibraryTop { .. },
                },
                Verb::PartitionLibraryTop { .. },
            ) => frame,
            (Frame::ZoneChangeGroup { tx }, Verb::Destroy { .. }) => {
                let GroupFinish::Instruction { frame, .. } = &tx.finish else {
                    return false;
                };
                frame
            }
            _ => return false,
        };
        frame.procedure == Some(FrameLink(depth)) && self.validate_procedure_owner(frame).is_ok()
    }
}
