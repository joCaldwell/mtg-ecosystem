//! CR 122.5, 608.2b: prove both ends against one prior on every retry.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{Amount, CounterKind, CounterPick, PickedValue};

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
        Stage::Ask(AskKind::Choosing { .. }) => {
            matches!(
                txn.node_at(task)?.0,
                Node::Choose {
                    domain: ChoiceDomain::Value {
                        kind: ValueDomain::CounterKind { on }
                    },
                    ..
                } if task.offered_kinds(txn, on)?.is_empty()
            )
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

/// A move's live origin, each recipient's share and the kinds it can move.
type TransferPlan = (ObjectId, Vec<(ObjectId, Quantity)>, Vec<CounterKind>);

impl Task {
    /// CR 122.5, 608.2f: the live origin of `verb`, each recipient that
    /// can have counters with its amount, and the kinds the origin can
    /// move to all of them now; a recipient that cannot is left out, so
    /// its counters stay on the origin. Read from the operands so an
    /// optional can ask before it runs.
    fn transfer_kinds(&self, txn: &RulesTxn, verb: &Verb) -> Result<Option<TransferPlan>, String> {
        let Verb::TransferCounters {
            from,
            to,
            counter,
            amount,
        } = verb
        else {
            return Err("missing counter transfer verb".into());
        };
        let from = match txn.evaluated_object(self, from)? {
            Resolved::Present(id) if txn.is_battlefield_object(id) && txn.counter_recipient(id) => {
                id
            }
            _ => return Ok(None),
        };
        let mut credits = vec![];
        let mut total = Quantity::zero();
        for object in txn.counter_recipients(self, to)? {
            if object == from || !txn.is_battlefield_object(object) {
                continue;
            }
            let share = match amount {
                Amount::Share { var } => bound_share(self, *var, &Candidate::Object { object })?,
                amount => match txn.number(self, amount)? {
                    Resolved::Present(amount) => amount,
                    Resolved::Absent(_) => return Ok(None),
                },
            };
            if share > Quantity::zero() {
                total.add(&share);
                credits.push((object, share));
            }
        }
        if credits.is_empty() {
            return Ok(None);
        }
        let source = txn.current(from)?;
        let kinds = source
            .counter_kinds()
            .filter(|kind| {
                source.counter_count(kind) >= total
                    && match counter {
                        CounterPick::Named(named) => kind == named,
                        _ => true,
                    }
            })
            .collect();
        Ok(Some((from, credits, kinds)))
    }

    /// CR 122.5, 608.2d: whether `verb` can move a counter now.
    pub(super) fn transfer_possible(&self, txn: &RulesTxn, verb: &Verb) -> Result<bool, String> {
        Ok(self
            .transfer_kinds(txn, verb)?
            .is_some_and(|(_, _, kinds)| !kinds.is_empty()))
    }

    fn transfers(&self, txn: &RulesTxn) -> Result<Vec<CounterTransfer>, String> {
        let (Node::Do(verb @ Verb::TransferCounters { .. }), _) = txn.node_at(self)? else {
            return Err("missing counter transfer verb".into());
        };
        let Some((from, credits, kinds)) = self.transfer_kinds(txn, verb)? else {
            return Ok(vec![]);
        };
        let origin = txn.step_instance(self)?;
        Ok(kinds
            .into_iter()
            .map(|counter| CounterTransfer {
                origin: origin.clone(),
                from,
                credits: credits
                    .iter()
                    .map(|(object, amount)| CounterPlacementMember {
                        object: *object,
                        counter: counter.clone(),
                        amount: amount.clone(),
                    })
                    .collect(),
            })
            .collect())
    }

    /// CR 122.1, 122.5, 609.3: the kinds of counter on the permanent `on`;
    /// of them, what an enclosed transfer can move.
    pub(super) fn offered_kinds(
        &self,
        txn: &RulesTxn,
        on: &Ref,
    ) -> Result<Vec<CounterKind>, String> {
        if !matches!(
            txn.node_at(&self.child(0))?.0,
            Node::Do(Verb::TransferCounters { .. })
        ) {
            return Ok(match txn.evaluated_object(self, on)? {
                Resolved::Present(id) if txn.counter_recipient(id) => {
                    txn.current(id)?.counter_kinds().collect()
                }
                _ => vec![],
            });
        }
        Ok(self
            .child(0)
            .transfers(txn)?
            .into_iter()
            .filter_map(|t| t.credits.first().map(|credit| credit.counter.clone()))
            .collect())
    }

    fn selected_transfer(&self, txn: &RulesTxn) -> Result<Option<CounterTransfer>, String> {
        let (Node::Do(Verb::TransferCounters { counter, .. }), _) = txn.node_at(self)? else {
            return Err("missing transfer verb".into());
        };
        let kind = match counter {
            CounterPick::Named(counter) => counter,
            CounterPick::Chosen { of } => {
                let Some(PickedValue::CounterKind { counter }) = self.answer(of) else {
                    return Err("unbound counter kind".into());
                };
                counter
            }
            CounterPick::Any | CounterPick::Each => {
                return Err("a transfer moves one kind".into());
            }
        };
        Ok(self.transfers(txn)?.into_iter().find(|t| {
            t.credits
                .first()
                .is_some_and(|credit| &credit.counter == kind)
        }))
    }

    pub(super) fn start_transfer(mut self, txn: &mut RulesTxn, block: u32) -> Result<(), String> {
        let Some(transfer) = self.selected_transfer(txn)? else {
            return txn.return_kernel(self.resume);
        };
        let frame = txn.kernel_root()?.clone();
        let cause = txn.instruction_cause(&frame, block)?;
        let members = transfer.credits.clone();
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
            || tx.members != transfer.credits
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
        actuals: impl Iterator<Item = &'a Actual>,
    ) -> Result<(), String> {
        let [removed, placed @ ..] = occurrences else {
            return Err("expected every transfer occurrence".into());
        };
        if placed.len() != transfer.credits.len() {
            return Err("expected one occurrence per transfer credit".into());
        }
        let mut actuals = actuals.peekable();
        let counter = &transfer.credits[0].counter;
        let check =
            |actual: &Actual, holder: ObjectId, placers: &[PlayerId]| -> Result<Quantity, String> {
                let change = actual.counters().ok_or("missing transfer balance")?;
                if !matches!(change.holder,CounterHolder::Object {object,..} if object==holder)
                    || change.counter != *counter
                    || change.placed_by != placers
                    || change.current != txn.current(holder)?.counter_count(&change.counter)
                {
                    return Err("wrong transfer member".into());
                }
                Ok(change.delta())
            };
        let debit = actuals.next().ok_or("missing transfer debit")?;
        let debit_delta = check(debit, transfer.from, &[])?;
        if debit.id.occurrence != removed.id || !removed.quantities.is_empty() {
            return Err("invalid transfer debit".into());
        }
        let player = txn.entry(transfer.origin.stack)?.controller;
        let mut credits = Vec::with_capacity(placed.len());
        for (addition, placed) in transfer.credits.iter().zip(placed) {
            // CR 122.5, 614.1: with no replacement the credit settles at
            // the moved amount, so the batch keeps no quantity row for it.
            let application = match placed.quantities.as_slice() {
                [application] => application.clone(),
                [] => replacement::QuantityApplication {
                    holder: Some(addition.object),
                    player: None,
                    counter: Some(addition.counter.clone()),
                    original: addition.amount.clone(),
                    amount: addition.amount.clone(),
                    applied: vec![],
                },
                _ => return Err("missing transfer application".into()),
            };
            let credit = actuals.next_if(|actual| actual.id.occurrence == placed.id);
            if credit
                .map(|row| check(row, addition.object, &[player]))
                .transpose()?
                .unwrap_or_default()
                != application.amount
            {
                return Err("invalid transfer balances".into());
            }
            credits.push(CounterCreditReceipt {
                destination: placed.id.clone(),
                credit: credit.map(|a| a.id.clone()),
                application,
            });
        }
        if actuals.next().is_some() {
            return Err("surplus transfer balances".into());
        }
        let receipt = Box::new(CounterTransferReceipt {
            transfer,
            debit: debit.id.clone(),
            debit_delta,
            credits,
        });
        if !receipt.valid() {
            return Err("invalid counter transfer lineage".into());
        }
        txn.kernel_results()?
            .push(InstructionOutcome::CounterTransfer { receipt });
        txn.return_kernel(self.resume)
    }
}
