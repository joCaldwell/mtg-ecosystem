//! CR 122.5, 614.6: moving a counter is one event with two signed legs.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterTransfer {
    pub origin: StepInstance,
    pub from: ObjectId,
    pub credit: CounterPlacementMember,
}

impl CounterTransfer {
    pub(super) fn leaves(&self) -> [ProposedEvent; 2] {
        let counters = vec![CounterAmount {
            counter: self.credit.counter.clone(),
            amount: self.credit.amount.clone(),
        }];
        [
            ProposedEvent::RemoveCounters {
                object: self.from,
                counters: counters.clone(),
            },
            ProposedEvent::PutCounters {
                object: self.credit.object,
                counters,
            },
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterTransferReceipt {
    pub transfer: CounterTransfer,
    pub debit: EventId,
    pub debit_delta: Quantity,
    pub destination: OccurrenceId,
    pub credit: Option<EventId>,
    pub application: replacement::QuantityApplication,
}

impl CounterTransferReceipt {
    /// A replacement applies only to the credit. Even zero retains its
    /// occurrence and application, with no counter member (CR 614.6).
    pub(super) fn valid(&self) -> bool {
        let addition = &self.transfer.credit;
        let mut debit = Quantity::zero();
        debit.subtract(&addition.amount);
        self.transfer.from != addition.object
            && addition.amount > Quantity::zero()
            && self.debit_delta == debit
            && self.debit.member == 0
            && self.debit.occurrence.path == [0]
            && self.destination.path == [1]
            && self.destination.batch == self.debit.occurrence.batch
            && self.application.original == addition.amount
            && self.application.holder == Some(addition.object)
            && self.application.counter.as_ref() == Some(&addition.counter)
            && !self.application.amount.is_negative()
            && self
                .application
                .applied
                .iter()
                .collect::<BTreeSet<_>>()
                .len()
                == self.application.applied.len()
            && match &self.credit {
                Some(id) => {
                    self.application.amount > Quantity::zero()
                        && id.occurrence == self.destination
                        && id.member == 0
                }
                None => self.application.amount == Quantity::zero(),
            }
    }
}
