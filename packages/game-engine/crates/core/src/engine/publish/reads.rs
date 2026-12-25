//! CR 400.7, 601.2h, 603.2, 608.2h: per-seat disclosures fixed before resolution.
//! Resolution reads the event binding or payment, never these aliases.
use super::*;

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct ObjectRead {
    pub(in crate::engine) object: ObjectId,
    handles: Seats<Option<StoredObjectHandle>>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct AmountRead {
    pub(in crate::engine) value: Quantity,
    /// Every contributing incarnation must have been disclosed to the viewer.
    pub(in crate::engine) objects: Vec<ObjectRead>,
}

impl ObjectRead {
    pub(in crate::engine) fn capture(txn: &RulesTxn, object: ObjectId) -> Self {
        Self {
            object,
            handles: publish::visibility::disclosed_object_handles(txn, object),
        }
    }

    pub(in crate::engine) fn fill(&mut self, txn: &RulesTxn, viewer: PlayerId) {
        let alias = &mut self.handles[usize::from(viewer.0)];
        if alias.is_none() {
            *alias = txn.disclosed_trigger_object(viewer, self.object).cloned();
        }
    }

    pub(in crate::engine) fn known(&self, viewer: PlayerId) -> bool {
        self.handles[usize::from(viewer.0)].is_some()
    }

    /// The viewer's frozen handle, and whether it no longer joins a row.
    pub(in crate::engine) fn project(
        &self,
        txn: &RulesTxn,
        viewer: PlayerId,
    ) -> Option<(&StoredObjectHandle, bool)> {
        let handle = self.handles[usize::from(viewer.0)].as_ref()?;
        let gone = !txn
            .current(self.object)
            .is_ok_and(|o| txn.visible_to(viewer, o))
            || txn.object_handle_id(viewer, self.object).as_ref() != Ok(&handle);
        Some((handle, gone))
    }

    // Historical aliases cannot be recovered from the current table.
    // Check their seats and any surviving links, then compare operands only.
    pub(in crate::engine) fn check_witness(&mut self, txn: &RulesTxn) -> bool {
        for (viewer, handle) in self.handles.iter_mut().enumerate() {
            let Some(handle) = handle.take() else {
                continue;
            };
            if !handle.issued_to(viewer as u8)
                || txn
                    .resolve_handle(PlayerId(viewer as u8), &(&handle).into())
                    .is_ok_and(|object| object != self.object)
            {
                return false;
            }
        }
        true
    }
}

impl AmountRead {
    pub(in crate::engine) fn project(&self, viewer: PlayerId) -> Option<Quantity> {
        self.objects
            .iter()
            .all(|read| read.known(viewer))
            .then(|| self.value.clone())
    }
}

/// CR 601.2h, 603.3b: what a stack entry bound before it resolves, a
/// payment's or its trigger event's, never both.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(in crate::engine) enum StackBound {
    Payment(PaymentReads),
    Trigger(triggers::TriggerReads),
}

impl StackBound {
    pub(in crate::engine) fn payment(&self) -> Option<&PaymentReads> {
        match self {
            Self::Payment(reads) => Some(reads),
            Self::Trigger(_) => None,
        }
    }

    pub(in crate::engine) fn validate(
        txn: &RulesTxn,
        saved: Option<&Self>,
        expected: Option<Self>,
    ) -> Result<(), String> {
        let same = match (saved.cloned(), expected) {
            (None, None) => return Ok(()),
            (Some(Self::Payment(mut saved)), Some(Self::Payment(mut expected))) => {
                saved.check_witness(txn) && expected.check_witness(txn) && saved == expected
            }
            (Some(Self::Trigger(mut saved)), Some(Self::Trigger(mut expected))) => {
                saved.check_witness(txn) && expected.check_witness(txn) && saved == expected
            }
            _ => return Err("snapshot missing or unexpected bound read".into()),
        };
        same.then_some(())
            .ok_or_else(|| "snapshot bound read invariant".into())
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PaymentReads {
    objects: Vec<ObjectRead>,
    amount: Option<AmountRead>,
}

impl PaymentReads {
    pub(in crate::engine) fn new(
        objects: Vec<ObjectRead>,
        amount: Option<AmountRead>,
    ) -> Option<Box<Self>> {
        (!objects.is_empty() || amount.is_some()).then(|| Box::new(Self { objects, amount }))
    }

    /// CR 400.7, 406.3a: use only aliases already issued for the paid
    /// incarnation. Seeing a face-down card's back does not disclose its stat.
    pub(in crate::engine) fn payment(
        txn: &RulesTxn,
        object: ObjectId,
        action: Act,
        stat: Option<Quantity>,
    ) -> Option<Box<Self>> {
        // CR 400.7: a returned permanent has only its public receipt.
        // Never bind the new hand object, even for its owner or a copy.
        if action == Act::Return {
            return None;
        }
        let mut handles = txn.issued_object_handles(object);
        for (seat, handle) in handles.iter_mut().enumerate() {
            let viewer = PlayerId(seat as u8);
            if !txn
                .current(object)
                .is_ok_and(|o| txn.visible_to(viewer, o) && txn.object_identity_visible(viewer, o))
            {
                *handle = None;
            }
        }
        let read = ObjectRead { object, handles };
        let amount = stat.map(|value| AmountRead {
            value,
            objects: vec![read.clone()],
        });
        // Sacrifices already have a named receipt in paid_costs.
        Self::new(
            (action != Act::Sacrifice)
                .then_some(read)
                .into_iter()
                .collect(),
            amount,
        )
    }

    fn check_witness(&mut self, txn: &RulesTxn) -> bool {
        if let Some(amount) = &self.amount
            && !self.objects.is_empty()
            && self.objects != amount.objects
        {
            return false;
        }
        self.objects
            .iter_mut()
            .chain(
                self.amount
                    .iter_mut()
                    .flat_map(|amount| &mut amount.objects),
            )
            .all(|read| read.check_witness(txn))
    }

    pub(super) fn project<O: for<'a> From<&'a StoredObjectHandle>>(
        &self,
        txn: &RulesTxn,
        viewer: PlayerId,
        entry: &StackInstance,
    ) -> Option<VisibleBound<O>> {
        let objects: Vec<_> = self
            .objects
            .iter()
            .filter_map(|read| {
                let handle = read.handles[usize::from(viewer.0)].as_ref()?;
                Some(VisibleTarget {
                    legal: None,
                    announced: O::from(handle),
                    current: txn.object_handle_id(viewer, read.object).ok().map(O::from),
                })
            })
            .collect();
        let amount = self.amount.as_ref().and_then(|read| read.project(viewer));
        let action = (!objects.is_empty() && !entry.declaration.paid.is_empty())
            .then(|| txn.paid_object_cost(entry).ok().flatten())
            .flatten()
            .map(|cost| (&cost).into());
        (!objects.is_empty() || amount.is_some()).then_some(VisibleBound {
            objects,
            amount,
            action,
        })
    }
}
