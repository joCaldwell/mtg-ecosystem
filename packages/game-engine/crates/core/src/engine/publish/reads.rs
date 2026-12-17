//! CR 400.7, 601.2h, 603.2, 608.2h: per-seat disclosures fixed before resolution.
//! Resolution reads the event binding or payment, never these aliases.
use super::*;
use mtg_contracts::kir::EventPlayerRole;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct ObjectRead {
    pub(in crate::engine) object: ObjectId,
    handles: [Option<StoredObjectHandle>; 4],
}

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

    pub(in crate::engine) fn project(
        &self,
        txn: &RulesTxn,
        viewer: PlayerId,
    ) -> Option<TriggerSourceRef> {
        let handle = self.handles[usize::from(viewer.0)].as_ref()?;
        Some(TriggerSourceRef {
            object: handle.into(),
            gone: !txn
                .current(self.object)
                .is_ok_and(|o| txn.visible_to(viewer, o))
                || txn.object_handle_id(viewer, self.object).as_ref() != Ok(&handle),
        })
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct BoundReads {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    players: BTreeMap<EventPlayerRole, PlayerId>,
    objects: Vec<ObjectRead>,
    amount: Option<AmountRead>,
}

impl BoundReads {
    pub(in crate::engine) fn new(
        players: BTreeMap<EventPlayerRole, PlayerId>,
        objects: Vec<ObjectRead>,
        amount: Option<AmountRead>,
    ) -> Option<Box<Self>> {
        (!players.is_empty() || !objects.is_empty() || amount.is_some()).then(|| {
            Box::new(Self {
                players,
                objects,
                amount,
            })
        })
    }

    /// CR 400.7, 406.3a: use only aliases already issued for the paid
    /// incarnation. Seeing a face-down card's back does not disclose its stat.
    pub(in crate::engine) fn payment(
        txn: &RulesTxn,
        object: ObjectId,
        action: ChosenCostAction,
        stat: Option<Quantity>,
    ) -> Option<Box<Self>> {
        // CR 400.7: a returned permanent has only its public receipt.
        // Never bind the new hand object, even for its owner or a copy.
        if action == ChosenCostAction::ReturnToHand {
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
            BTreeMap::new(),
            (action != ChosenCostAction::Sacrifice)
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

    pub(in crate::engine) fn validate(
        txn: &RulesTxn,
        saved: Option<&Self>,
        expected: Option<Box<Self>>,
    ) -> Result<(), String> {
        match (saved.cloned(), expected) {
            (None, None) => Ok(()),
            (Some(mut saved), Some(mut expected)) => {
                if saved.check_witness(txn) && expected.check_witness(txn) && saved == *expected {
                    return Ok(());
                }
                Err("snapshot bound read invariant".into())
            }
            _ => Err("snapshot missing or unexpected bound read".into()),
        }
    }

    pub(super) fn project<O: for<'a> From<&'a StoredObjectHandle>>(
        &self,
        txn: &RulesTxn,
        viewer: PlayerId,
        entry: &StackInstance,
    ) -> Option<VisibleBound<O>> {
        let players: Vec<_> = self
            .players
            .iter()
            .map(|(&role, &player)| VisibleBoundPlayer { role, player })
            .collect();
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
        // CR 601.2h: a trigger's objects are its event's, not a payment.
        let action = (!objects.is_empty() && !entry.chosen_payment.is_empty())
            .then(|| txn.paid_object_cost(entry).ok().flatten())
            .flatten()
            .map(|cost| cost.action.into());
        (!players.is_empty() || !objects.is_empty() || amount.is_some()).then_some(VisibleBound {
            players,
            objects,
            amount,
            action,
        })
    }
}
