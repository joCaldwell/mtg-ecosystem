//! A scry's count, prevented damage, a permanent kept from destruction and
//! control changes for the table log, read from what core settled. Pinned
//! Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// One occurrence's prevention and kept-permanent beats.
pub(super) fn beats(facts: &OccurrenceResult) -> Vec<Beat> {
    let mut beats = prevented(facts);
    // CR 701.19a-b, 122.1c, 702.12b, 702.89a: the kind is set only with
    // `prevented`, on the permanent's own receipt.
    if let EventFacts {
        object: Some(object),
        prevented: true,
        undestroyed: Some(by),
        ..
    } = &facts.actual
    {
        beats.push(Beat::Kept(*object, *by));
    }
    beats
}

/// CR 701.22a, 701.22d: only a scry partitions a library top to its bottom
/// (a surveil goes to the graveyard and names its own action). It completes
/// even when the library was empty, and follows the placement it made, as
/// every keyword action follows its results.
pub(super) fn scry(facts: &OccurrenceResult) -> Option<Beat> {
    let ProposedEvent::PartitionLibraryTop {
        player,
        destination: mtg_contracts::kir::LibraryPartitionDestination::Bottom,
        ..
    } = &facts.proposed
    else {
        return None;
    };
    let change = facts.actual.library.as_ref()?;
    let looked = u32::try_from(change.top.len() + change.bottom.len()).unwrap_or(u32::MAX);
    let action = TableKeywordAction::Scry { looked };
    Some(Beat::KeywordAction(*player, action, vec![], None))
}

/// CR 615.1a, 120.8: each settled hit a prevention applied to, with the
/// summed prevented amount, to the recipient it applied to. A hit with no
/// recipient left (`cancelled`) is not dealt or prevented.
fn prevented(facts: &OccurrenceResult) -> Vec<Beat> {
    let (ProposedEvent::Damage { group }, Some(settled)) = (&facts.proposed, &facts.actual.damage)
    else {
        return vec![];
    };
    let mut beats = vec![];
    for entry in &group.entries {
        if settled.cancelled.contains(&entry.id) {
            continue;
        }
        let mut recipient = entry.original_recipient;
        let mut prevented: Vec<(DamageRecipient, Quantity)> = vec![];
        for application in group.applications.iter().filter(|a| a.damage == entry.id) {
            if application.prevented > Quantity::zero() {
                match prevented.iter_mut().find(|(to, _)| *to == recipient) {
                    Some((_, amount)) => amount.add(&application.prevented),
                    None => prevented.push((recipient, application.prevented.clone())),
                }
            }
            recipient = application.recipient_after.unwrap_or(recipient);
        }
        for (recipient, amount) in prevented {
            let hit = ActualDamage {
                id: entry.id,
                source: entry.source.clone(),
                controller: entry.controller,
                recipient,
                amount,
            };
            beats.push(Beat::Prevented(Box::new(hit), group.kind));
        }
    }
    beats
}

/// CR 120.4b, 400.2: a hit's source is named only from a public zone, by the
/// handle the seat has now or had before. Its card is read from the state
/// that gave the handle, never for a face-down one (708.2).
pub(super) fn hit_names(
    before: &RulesTxn,
    after: &RulesTxn,
    seat: PlayerId,
    hit: &ActualDamage,
) -> Option<(Option<ObjectHandle>, Option<String>, PlayerTargetEntity)> {
    let old = |id| before.handle_for(seat, id).ok();
    let new = |id| after.handle_for(seat, id).ok();
    let id = hit.source.object;
    let public = !matches!(hit.source.zone, Zone::Hand { .. } | Zone::Library { .. });
    let named = public
        .then(|| {
            new(id)
                .map(|h| (h, after))
                .or_else(|| old(id).map(|h| (h, before)))
        })
        .flatten();
    let oracle_id = named.as_ref().and_then(|(_, txn)| {
        let oracle = txn.visible_ability_oracle_id(id).ok()?;
        (!oracle.is_empty()).then(|| oracle.to_owned())
    });
    let recipient = match hit.recipient {
        DamageRecipient::Player { player } => PlayerTargetEntity::Player { player },
        DamageRecipient::Permanent { object } => PlayerTargetEntity::Object {
            object: new(object).or_else(|| old(object))?,
        },
    };
    Some((named.map(|(handle, _)| handle), oracle_id, recipient))
}

/// CR 400.2, 708.2: the kept permanent by this seat's handle alone; its
/// Aura by handle when this seat has one.
pub(super) fn kept(
    before: &RulesTxn,
    after: &RulesTxn,
    seat: PlayerId,
    object: ObjectId,
    by: Undestroyed,
) -> Option<Event> {
    let handle = |id| {
        after
            .handle_for(seat, id)
            .or_else(|_| before.handle_for(seat, id))
            .ok()
    };
    Some(Event::DestructionReplaced {
        object: handle(object)?,
        by: match by {
            Undestroyed::Regenerated => VisibleDestructionBy::Regenerated,
            Undestroyed::ShieldCounter => VisibleDestructionBy::ShieldCounter,
            Undestroyed::Indestructible => VisibleDestructionBy::Indestructible,
            Undestroyed::AuraDestroyed { aura } => {
                VisibleDestructionBy::AuraDestroyed { aura: handle(aura) }
            }
        },
    })
}

impl TableEvents {
    /// CR 110.2, 613.1b: control changes the batch made, after its other
    /// results. A reconciliation batch nested in another (an exile of what
    /// lost its controller) leaves them to the batch that caused them.
    pub(super) fn settle_batch_controls(&mut self, batch: &Arc<Settled>, cause: &BatchCause) {
        if matches!(cause, BatchCause::ControlReconciliation) {
            return;
        }
        self.settle_changes(batch);
    }

    /// CR 110.2, 723.3c: publish control changes and prepare copies after
    /// the results that made the permanents live.
    fn settle_changes(&mut self, batch: &Arc<Settled>) {
        for (object, previous, controller) in self.controls.drain(..) {
            self.pending.push(Queued {
                cause: Some(Arc::clone(batch)),
                beat: Beat::Control(object, previous, controller),
            });
        }
        for (creator, object, source) in self.prepare_copies.drain(..) {
            self.pending.push(Queued {
                cause: Some(Arc::clone(batch)),
                beat: Beat::PrepareCopy(creator, object, source),
            });
        }
    }

    /// CR 110.2, 800.4a, 800.4c: changes core made outside any
    /// batch (a departure's refresh, a reversal's restore, a designation
    /// granted between batches) settle as their own reconciliation batch,
    /// before the next batch and at projection.
    pub(super) fn settle_controls(&mut self) {
        if self.controls.is_empty() && self.prepare_copies.is_empty() {
            return;
        }
        self.settle_changes(&Arc::new(Settled {
            cause: BatchCause::ControlReconciliation,
            paid_for: None,
        }));
    }

    /// A batch starts applying. The outermost one first settles any
    /// change made since the last batch.
    pub(in crate::engine) fn open_batch(&mut self) {
        if self.open == 0 {
            self.settle_controls();
        }
        self.open += 1;
    }

    pub(in crate::engine) fn close_batch(&mut self) {
        self.open = self.open.saturating_sub(1);
    }
}
