//! CR 122.5, 614.6: moving a counter is one event with signed legs: one
//! removal and, for each recipient, one placement (CR 608.2f).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterTransfer {
    pub origin: StepInstance,
    pub from: ObjectId,
    /// One kind to distinct recipients, each able to have it (CR 122.5).
    pub credits: Vec<CounterPlacementMember>,
}

impl CounterTransfer {
    /// CR 122.5: the origin loses what every recipient is credited.
    fn debit(&self) -> Quantity {
        let mut total = Quantity::zero();
        for credit in &self.credits {
            total.add(&credit.amount);
        }
        total
    }

    pub(super) fn leaves(&self) -> Vec<ProposedEvent> {
        let Some(first) = self.credits.first() else {
            return vec![];
        };
        let amount = |amount: Quantity| {
            vec![CounterAmount {
                counter: first.counter.clone(),
                amount,
            }]
        };
        std::iter::once(ProposedEvent::RemoveCounters {
            object: self.from,
            counters: amount(self.debit()),
        })
        .chain(
            self.credits
                .iter()
                .map(|credit| ProposedEvent::PutCounters {
                    object: credit.object,
                    counters: amount(credit.amount.clone()),
                }),
        )
        .collect()
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterTransferReceipt {
    pub transfer: CounterTransfer,
    pub debit: EventId,
    pub debit_delta: Quantity,
    /// One per credit, in the transfer's order.
    pub credits: Vec<CounterCreditReceipt>,
}

/// CR 614.6: a credit's placement occurrence, its replaced amount and, when
/// that amount is positive, its counter member.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterCreditReceipt {
    pub destination: OccurrenceId,
    pub credit: Option<EventId>,
    pub application: replacement::QuantityApplication,
}

impl CounterTransferReceipt {
    /// A replacement applies only to a credit. Even zero retains its
    /// occurrence and application, with no counter member (CR 614.6).
    pub(super) fn valid(&self) -> bool {
        let transfer = &self.transfer;
        let mut debit = Quantity::zero();
        debit.subtract(&transfer.debit());
        !transfer.credits.is_empty()
            && transfer.credits.len() == self.credits.len()
            && transfer
                .credits
                .iter()
                .map(|credit| credit.object)
                .chain([transfer.from])
                .collect::<BTreeSet<_>>()
                .len()
                == transfer.credits.len() + 1
            && self.debit_delta == debit
            && self.debit.member == 0
            && self.debit.occurrence.path == [0]
            && transfer.credits.iter().zip(&self.credits).zip(1..).all(
                |((addition, receipt), path)| {
                    let application = &receipt.application;
                    addition.counter == transfer.credits[0].counter
                        && addition.amount > Quantity::zero()
                        && receipt.destination.path == [path]
                        && receipt.destination.batch == self.debit.occurrence.batch
                        && application.original == addition.amount
                        && application.holder == Some(addition.object)
                        && application.counter.as_ref() == Some(&addition.counter)
                        && !application.amount.is_negative()
                        && application.applied.iter().collect::<BTreeSet<_>>().len()
                            == application.applied.len()
                        && match &receipt.credit {
                            Some(id) => {
                                application.amount > Quantity::zero()
                                    && id.occurrence == receipt.destination
                                    && id.member == 0
                            }
                            None => application.amount == Quantity::zero(),
                        }
                },
            )
    }
}
