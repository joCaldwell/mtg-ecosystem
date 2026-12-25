//! A scry's count, prevented damage, added mana, a permanent kept from
//! destruction and control changes for the table log, read from what core
//! settled. Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// One occurrence's prevention, kept-permanent and attachment beats.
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
    if let ProposedEvent::Attach { object, .. } = facts.proposed
        && let Some(AttachmentChange {
            previous,
            target: Some(host),
            ..
        }) = facts.actual.attachment
        && previous != Some(host)
    {
        beats.push(Beat::Attached(object, host));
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
                excess: Quantity::zero(),
            };
            beats.push(Beat::Prevented(Box::new(hit), group.kind));
        }
    }
    beats
}

/// CR 508.1h-j, 509.1d-f: what the declaration made from `before` cost.
pub(super) fn declaration_cost(before: &RulesTxn) -> Option<VisibleDeclarationCost> {
    let Frame::Paying { payment } = &before.state.rules.frame else {
        return None;
    };
    payment.declaration()?;
    let (mana, life) = (payment.due(), payment.life());
    (!mana.is_zero() || life > Quantity::zero()).then_some(VisibleDeclarationCost { mana, life })
}

/// CR 605.1b, 608.2: the mana a triggered mana ability or a resolving spell
/// or ability added, each color once. An activated mana ability always
/// credits its own under [`BatchCause::ManaActivation`], also inside a
/// resolution (CR 605.3b).
pub(super) fn mana(
    before: &RulesTxn,
    cause: &BatchCause,
    recipient: PlayerId,
    production: &ManaProductionFacts,
) -> Option<Beat> {
    let (BatchCause::TriggeredMana { controller, .. }
    | BatchCause::Instruction {
        player: controller, ..
    }) = *cause
    else {
        return None;
    };
    let mana: Vec<_> = (production.units.by_color().into_iter())
        .map(|(color, amount)| VisibleAddedMana { color, amount })
        .collect();
    let source = (production.source, before.zone(production.source));
    (!mana.is_empty()).then_some(Beat::Mana(recipient, controller, source, mana))
}

/// CR 400.2: a source that was in `zone` is named only from a public one, by
/// the handle the seat has now or had before. Its card is read from the state
/// that gave the handle, never for a face-down one (708.2).
pub(super) fn source_names(
    before: &RulesTxn,
    after: &RulesTxn,
    seat: PlayerId,
    id: ObjectId,
    zone: Zone,
) -> Option<(ObjectHandle, Option<String>)> {
    if matches!(zone, Zone::Hand { .. } | Zone::Library { .. }) {
        return None;
    }
    let (handle, txn) = [after, before]
        .into_iter()
        .find_map(|txn| Some((txn.handle_for(seat, id).ok()?, txn)))?;
    let oracle = txn.visible_ability_oracle_id(id).ok();
    let oracle = oracle.filter(|oracle| !oracle.is_empty());
    Some((handle, oracle.map(str::to_owned)))
}

/// CR 120.4b: a hit's source, as [`source_names`] names it, and recipient.
pub(super) fn hit_names(
    before: &RulesTxn,
    after: &RulesTxn,
    seat: PlayerId,
    hit: &ActualDamage,
) -> Option<(Option<ObjectHandle>, Option<String>, PlayerTargetEntity)> {
    let (source, oracle_id) =
        source_names(before, after, seat, hit.source.object, hit.source.zone).unzip();
    let recipient = match hit.recipient {
        DamageRecipient::Player { player } => PlayerTargetEntity::Player { player },
        DamageRecipient::Permanent { object } => PlayerTargetEntity::Object {
            object: after
                .handle_for(seat, object)
                .or_else(|_| before.handle_for(seat, object))
                .ok()?,
        },
    };
    Some((source, oracle_id.flatten(), recipient))
}

/// CR 400.2, 708.2: the kept permanent by this seat's handle alone, and what
/// kept it by handle when this seat has one.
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
            Undestroyed::Effect { source } => VisibleDestructionBy::Effect {
                source: handle(source),
            },
        },
    })
}

impl TableEvents {
    /// CR 702.12b, 704.5g-h: a creature damage would destroy stays only
    /// because it is indestructible. Told once, after the last hit on it.
    pub(super) fn settle_survivors(&mut self, after: &RulesTxn) {
        let mut hits = BTreeMap::new();
        for (at, queued) in self.pending.iter().enumerate() {
            if let Beat::Damage(hit, _) = &queued.beat
                && let DamageRecipient::Permanent { object } = hit.recipient
            {
                hits.insert(object, at);
            }
        }
        let mut stay: Vec<_> = (hits.into_iter())
            .filter(|(object, _)| after.outlives_damage(*object))
            .map(|(object, at)| (at, object))
            .collect();
        stay.sort();
        for (at, object) in stay.into_iter().rev() {
            let cause = self.pending[at].cause.clone();
            let beat = Beat::Kept(object, Undestroyed::Indestructible);
            self.pending.insert(at + 1, Queued { cause, beat });
        }
    }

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
