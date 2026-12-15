//! CR 122.5, 608.2b: prove both ends against one prior on every retry.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{CounterKind, CounterSelection};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn revalidate_transfer_departure(&mut self) -> Result<(), String> {
        revalidate_transfer_departure(self)
    }
}

/// CR 122.5, 800.4a. A replacement choice saves the running instruction
/// before either leg commits. Drop that retry or the kind prompt together
/// with its answer when the transfer can no longer happen.
fn revalidate_transfer_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Some(task) = txn.active_kernel_task() else {
        return Ok(());
    };
    let impossible = match task.stage {
        Stage::Ask(AskKind::Value { .. }) => {
            matches!(
                txn.node_at(task)?.0,
                Node::Choose {
                    domain: ChoiceDomain::Value {
                        kind: ValueDomain::CounterKind
                    },
                    ..
                }
            ) && task.movable_kinds(txn)?.is_empty()
        }
        Stage::Run => {
            matches!(
                txn.node_at(task)?.0,
                Node::Do(Verb::TransferCounters { .. })
            ) && task.selected_transfer(txn)?.is_none()
        }
        _ => false,
    };
    if impossible {
        let resume = task.resume;
        txn.rules_mut().pending = None;
        txn.return_kernel(resume)?;
    }
    Ok(())
}

impl Task {
    /// CR 122.5: the live ends of `verb` and the kinds it can move now,
    /// read from its operands so an optional can ask before it runs.
    fn transfer_kinds(
        &self,
        txn: &RulesTxn,
        verb: &Verb,
    ) -> Result<Option<(ObjectId, ObjectId, Vec<CounterKind>)>, String> {
        let Verb::TransferCounters {
            from,
            to,
            counter,
            amount,
        } = verb
        else {
            return Err("missing counter transfer verb".into());
        };
        let resolve = |object| -> Result<Option<ObjectId>, String> {
            Ok(match txn.evaluated_object(self, object)? {
                Resolved::Present(id)
                    if txn.is_battlefield_object(id) && txn.counter_recipient(id) =>
                {
                    Some(id)
                }
                _ => None,
            })
        };
        let (Some(from), Some(object)) = (resolve(from)?, resolve(to)?) else {
            return Ok(None);
        };
        if from == object {
            return Ok(None);
        }
        let source = txn.current(from)?;
        let kinds = source
            .counter_kinds()
            .filter(|kind| {
                source.counter_count(kind) >= *amount
                    && match counter {
                        CounterSelection::Named(named) => kind == named,
                        CounterSelection::Chosen { .. } => true,
                    }
            })
            .collect();
        Ok(Some((from, object, kinds)))
    }

    /// CR 122.5, 608.2d: whether `verb` can move a counter now.
    pub(super) fn transfer_possible(&self, txn: &RulesTxn, verb: &Verb) -> Result<bool, String> {
        Ok(self
            .transfer_kinds(txn, verb)?
            .is_some_and(|(_, _, kinds)| !kinds.is_empty()))
    }

    fn transfers(&self, txn: &RulesTxn) -> Result<Vec<CounterTransfer>, String> {
        let (Node::Do(verb @ Verb::TransferCounters { amount, .. }), _) = txn.node_at(self)? else {
            return Err("missing counter transfer verb".into());
        };
        let Some((from, object, kinds)) = self.transfer_kinds(txn, verb)? else {
            return Ok(vec![]);
        };
        let origin = txn.step_instance(self)?;
        Ok(kinds
            .into_iter()
            .map(|counter| CounterTransfer {
                origin: origin.clone(),
                from,
                credit: CounterPlacementMember {
                    object,
                    counter,
                    amount: amount.clone(),
                },
            })
            .collect())
    }

    pub(super) fn movable_kinds(&self, txn: &RulesTxn) -> Result<Vec<CounterKind>, String> {
        Ok(self
            .child(0)
            .transfers(txn)?
            .into_iter()
            .map(|t| t.credit.counter)
            .collect())
    }

    fn selected_transfer(&self, txn: &RulesTxn) -> Result<Option<CounterTransfer>, String> {
        let (Node::Do(Verb::TransferCounters { counter, .. }), _) = txn.node_at(self)? else {
            return Err("missing transfer verb".into());
        };
        let kind = match counter {
            CounterSelection::Named(counter) => counter,
            CounterSelection::Chosen { var } => {
                let Some(Binding::Value(ChosenValue::CounterKind { counter })) =
                    self.bindings.get(var)
                else {
                    return Err("unbound counter kind".into());
                };
                counter
            }
        };
        Ok(self
            .transfers(txn)?
            .into_iter()
            .find(|t| &t.credit.counter == kind))
    }

    pub(super) fn start_transfer(mut self, txn: &mut RulesTxn, block: u32) -> Result<(), String> {
        let Some(transfer) = self.selected_transfer(txn)? else {
            return txn.return_kernel(self.resume);
        };
        let frame = txn.kernel_root()?.clone();
        let cause = txn.instruction_cause(&frame, block)?;
        let members = vec![transfer.credit.clone()];
        self.stage = Stage::Step(StepProgress::Transfer {
            transfer: Box::new(transfer),
        });
        let resume = txn.save_frame(Frame::Kernel {
            task: Box::new(self),
        });
        txn.begin_kernel_counter_placements(frame, members, cause, resume)
    }

    pub(in crate::engine) fn pending_transfer(&self) -> Option<&CounterTransfer> {
        match &self.stage {
            Stage::Step(StepProgress::Transfer { transfer }) => Some(transfer),
            _ => None,
        }
    }

    pub(in crate::engine) fn validate_transfer(
        &self,
        txn: &RulesTxn,
        tx: &CounterPlacementTransaction,
    ) -> Result<(), String> {
        let transfer = tx.transfer.as_deref().ok_or("missing transfer")?;
        let (_, block) = txn.node_at(self)?;
        if tx.action.is_some()
            || tx.has_players()
            || tx.members.as_slice() != std::slice::from_ref(&transfer.credit)
            || self.pending_transfer() != Some(transfer)
            || self.selected_transfer(txn)?.as_ref() != Some(transfer)
            || tx.cause != txn.instruction_cause(txn.kernel_root()?, block)?
        {
            return Err("unbound counter transfer".into());
        }
        Ok(())
    }

    pub(in crate::engine) fn finish_transfer<'a>(
        &self,
        txn: &mut RulesTxn,
        transfer: CounterTransfer,
        occurrences: &[OccurrenceResult],
        mut actuals: impl Iterator<Item = &'a Actual>,
    ) -> Result<(), String> {
        let [removed, placed] = occurrences else {
            return Err("expected both transfer occurrences".into());
        };
        // CR 122.5, 614.1: with no replacement the credit settles at the
        // moved amount, so the batch keeps no quantity row for it.
        let unreplaced;
        let application = match placed.quantities.as_slice() {
            [application] => application,
            [] => {
                unreplaced = replacement::QuantityApplication {
                    holder: Some(transfer.credit.object),
                    player: None,
                    counter: Some(transfer.credit.counter.clone()),
                    original: transfer.credit.amount.clone(),
                    amount: transfer.credit.amount.clone(),
                    applied: vec![],
                };
                &unreplaced
            }
            _ => return Err("missing transfer application".into()),
        };
        let debit = actuals.next().ok_or("missing transfer debit")?;
        let credit = actuals.next();
        let check =
            |actual: &Actual, holder: ObjectId, placers: &[PlayerId]| -> Result<Quantity, String> {
                let change = actual.counters().ok_or("missing transfer balance")?;
                if !matches!(change.holder,CounterHolder::Object {object,..} if object==holder)
                    || change.counter != transfer.credit.counter
                    || change.placed_by != placers
                    || change.current != txn.current(holder)?.counter_count(&change.counter)
                {
                    return Err("wrong transfer member".into());
                }
                Ok(change.delta())
            };
        let debit_delta = check(debit, transfer.from, &[])?;
        let player = txn.entry(transfer.origin.stack)?.controller;
        if actuals.next().is_some()
            || debit.id.occurrence != removed.id
            || !removed.quantities.is_empty()
            || credit
                .map(|row| check(row, transfer.credit.object, &[player]))
                .transpose()?
                .unwrap_or_default()
                != application.amount
        {
            return Err("invalid transfer balances".into());
        }
        let receipt = Box::new(CounterTransferReceipt {
            transfer,
            debit: debit.id.clone(),
            debit_delta,
            destination: placed.id.clone(),
            credit: credit.map(|a| a.id.clone()),
            application: application.clone(),
        });
        if !receipt.valid() {
            return Err("invalid counter transfer lineage".into());
        }
        txn.kernel_results()?
            .push(InstructionOutcome::CounterTransfer { receipt });
        txn.return_kernel(self.resume)
    }
}
