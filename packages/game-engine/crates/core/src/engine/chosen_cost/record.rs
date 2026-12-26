//! Recording paid chosen-object costs, attack facts, disclosure reads, and untapped tracking.
use super::{CostOutcome, PaidAttack, PaidObject};
use crate::engine::{
    Act, AttackDefender, CompletedAction, EventFacts, ObjectBefore, ObjectId, OccurrenceResult,
    ProposedEvent, Quantity, RulesTxn, SpellProgram, StackInstance, StackKind, Things, Zone,
    ZoneAction, actuals, payment_receipt, publish,
};
use mtg_contracts::CostTerm;

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn record_chosen_payment(
        &mut self,
        before: &RulesTxn,
        occurrences: Vec<(u8, OccurrenceResult)>,
        tap_facts: Vec<ObjectBefore>,
        attacks: &[(ObjectId, PaidAttack)],
    ) -> Result<(), String> {
        record_chosen_payment(self, before, occurrences, tap_facts, attacks)
    }

    /// CR 506.4: each selected attacking creature's record before payment.
    #[inline]
    pub(in crate::engine) fn chosen_cost_attacks(
        &self,
        selected: &[ObjectId],
    ) -> Vec<(ObjectId, PaidAttack)> {
        chosen_cost_attacks(self, selected)
    }

    /// CR 702.49c, 506.4c, 508.4a: the defender the one paid creature was
    /// attacking, unless its planeswalker had left combat.
    #[inline]
    pub(in crate::engine) fn paid_cost_attack(
        &self,
        entry: &StackInstance,
    ) -> Option<AttackDefender> {
        paid_cost_attack(self, entry)
    }

    /// CR 701.20a: a card revealed to pay a cost stays revealed from
    /// announcement until its spell or ability leaves the stack.
    #[inline]
    pub(in crate::engine) fn cost_revealed(&self, object: ObjectId) -> bool {
        cost_revealed(self, object)
    }

    /// CR 118.8, 707.10: the one object paid for a chosen-object cost,
    /// beside any reserved source tap; a spell copy holds the original's.
    #[inline]
    pub(in crate::engine) fn paid_cost_object<'e>(
        &self,
        entry: &'e StackInstance,
        term: Option<u8>,
    ) -> Option<&'e ObjectBefore> {
        paid_object(self, entry, term).map(|(_, paid)| &paid.before)
    }

    /// CR 608.2h: measure a permanent left in play when the effect
    /// applies. A sacrifice already supplied its final appearance.
    pub(in crate::engine) fn measured_payment(
        &self,
        entry: &StackInstance,
        term: Option<u8>,
    ) -> Result<ObjectBefore, String> {
        let (_, paid) = paid_object(self, entry, term).ok_or("missing paid cost result")?;
        match paid.stayed() {
            Some(id) => crate::engine::last_known::known(self, id)
                .ok_or_else(|| "missing paid permanent facts".into()),
            None => Ok(paid.before.clone()),
        }
    }

    /// CR 118.8, 608.2h: every object paid for one chosen-object cost.
    pub(in crate::engine) fn paid_cost_objects<'e>(
        &self,
        entry: &'e StackInstance,
        term: Option<u8>,
    ) -> Result<impl Iterator<Item = &'e ObjectBefore> + use<'e>, String> {
        let paid = self.chosen_paid_objects(entry)?;
        // CR 107.3a: an announced 0 takes nothing.
        let term = usize::from(term.unwrap_or(0));
        let paid = paid.get(term).map_or(&[][..], |(_, paid)| *paid);
        Ok(paid.iter().map(|paid| &paid.before))
    }

    /// CR 118.8: the amount a resolution reads from its paid cost.
    #[inline]
    pub(in crate::engine) fn paid_cost_amount(
        &self,
        entry: &StackInstance,
    ) -> Result<Quantity, String> {
        paid_cost_amount(self, entry)
    }

    #[inline]
    pub(in crate::engine) fn mark_chosen_cost_untapped(&mut self, object: ObjectId) {
        mark_chosen_cost_untapped(self, object)
    }

    #[inline]
    pub(in crate::engine) fn copied_payment(
        &self,
        entry: &StackInstance,
    ) -> Result<Vec<PaidObject>, String> {
        copied_payment(self, entry)
    }

    /// CR 601.2h: `entry`'s chosen-object costs with what paid each; a
    /// reserved source tap is the source's own term.
    #[inline]
    pub(in crate::engine) fn chosen_paid_objects<'e>(
        &self,
        entry: &'e StackInstance,
    ) -> Result<Vec<(Things, &'e [PaidObject])>, String> {
        chosen_paid_objects(self, entry)
    }

    /// The first of them, which a scalar read and a spell copy take: the
    /// printed one whenever the spell has one.
    #[inline]
    pub(in crate::engine) fn paid_object_cost(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<Things>, String> {
        paid_object_cost(self, entry)
    }
}

fn chosen_paid_objects<'e>(
    txn: &RulesTxn,
    entry: &'e StackInstance,
) -> Result<Vec<(Things, &'e [PaidObject])>, String> {
    let costs = paid_object_costs(txn, entry)?;
    if costs.is_empty() {
        return Ok(vec![]);
    }
    let mut rest = chosen_payment(txn, entry)?;
    let mut paid = vec![];
    for (group, cost) in (0..).zip(costs) {
        let (mine, later) = rest.split_at(rest.partition_point(|row| row.group <= group));
        if mine.iter().any(|row| row.group != group) {
            return Err("snapshot chosen-object cost group invariant".into());
        }
        paid.push((cost, mine));
        rest = later;
    }
    if !rest.is_empty() {
        return Err("snapshot unexpected chosen-object cost payment".into());
    }
    Ok(paid)
}

/// What the payer picked, without a reserved source tap.
fn chosen_payment<'e>(
    txn: &RulesTxn,
    entry: &'e StackInstance,
) -> Result<&'e [PaidObject], String> {
    let reserved = entry.copy_of.is_none() && txn.chosen_tap_reservation(entry);
    (entry.declaration.paid.get(usize::from(reserved)..))
        .ok_or_else(|| "missing reserved tap".into())
}

fn chosen_cost_attacks(txn: &RulesTxn, selected: &[ObjectId]) -> Vec<(ObjectId, PaidAttack)> {
    txn.state
        .rules
        .combat
        .iter()
        .filter(|attack| selected.contains(&attack.attacker))
        .map(|attack| {
            let defender = AttackDefender {
                player: attack.defender,
                planeswalker: attack.planeswalker,
            };
            let defender_removed = attack.defender_removed;
            (
                attack.attacker,
                PaidAttack {
                    defender,
                    defender_removed,
                },
            )
        })
        .collect()
}

fn paid_cost_attack(txn: &RulesTxn, entry: &StackInstance) -> Option<AttackDefender> {
    let paid = txn.chosen_paid_objects(entry).ok()?;
    let returned = (paid.iter()).find(|(cost, _)| cost.act == Act::Return)?;
    (returned.1.first()?.attack.as_ref())
        .filter(|attack| !attack.defender_removed)
        .map(|attack| attack.defender)
}

fn record_chosen_payment(
    txn: &mut RulesTxn,
    pre: &RulesTxn,
    occurrences: Vec<(u8, OccurrenceResult)>,
    mut tap_facts: Vec<ObjectBefore>,
    attacks: &[(ObjectId, PaidAttack)],
) -> Result<(), String> {
    let mut visible = Vec::new();
    let paid = occurrences
        .into_iter()
        .map(|(group, event)| {
            let (id, outcome) = match event.actual {
                // CR 701.20b: the revealed card stays where it is.
                EventFacts { objects, .. }
                    if matches!(event.proposed, ProposedEvent::RevealFromHand { .. }) =>
                {
                    let [object] = objects.try_into().map_err(|_| "missing revealed card")?;
                    (object, CostOutcome::Revealed)
                }
                EventFacts {
                    movements,
                    action: Some(ZoneAction::Discard { .. } | ZoneAction::Sacrifice { .. }),
                    ..
                } => {
                    let [movement] = movements.try_into().map_err(|_| "missing paid card")?;
                    (movement.previous, CostOutcome::Moved(movement))
                }
                EventFacts {
                    movement: Some(movement),
                    ..
                } => (movement.previous, CostOutcome::Moved(movement)),
                EventFacts {
                    object: Some(object),
                    tapped: Some(true),
                    contribution,
                    ..
                } => (
                    object,
                    CostOutcome::Tapped {
                        later_untapped: false,
                        contribution,
                    },
                ),
                // CR 122.1d, 118.11: untapping may have removed a stun counter.
                _ if let ProposedEvent::Untap { object } = event.proposed => {
                    (object, CostOutcome::Stayed)
                }
                EventFacts {
                    completion: Some(ref done),
                    ..
                } if let CompletedAction::Paid { object, .. } = &**done => {
                    (object.object, CostOutcome::Stayed)
                }
                _ => return Err("unexpected chosen-object payment outcome"),
            };
            let after = match &outcome {
                CostOutcome::Moved(movement) => Some(movement.successor),
                CostOutcome::Revealed => None,
                CostOutcome::Tapped { .. } | CostOutcome::Stayed => Some(id),
            };
            let name = payment_receipt::public_name(pre, txn, id, after)
                .map_err(|_| "unreadable chosen-object payment")?;
            // CR 406.3, 701.20a: reserve aliases before binding reads.
            // A sacrifice or return redirected to exile is still paid
            // with the old permanent, never with its successor.
            match (&event.proposed, &outcome) {
                (_, CostOutcome::Revealed) => visible.push(id),
                (
                    ProposedEvent::Move {
                        destination: Zone::Exile,
                        ..
                    },
                    CostOutcome::Moved(movement),
                ) if movement.destination == Zone::Exile => visible.extend(movement.landed()),
                _ => {}
            }
            let before = tap_facts
                .iter()
                .position(|facts| facts.object == id)
                .map(|index| tap_facts.swap_remove(index))
                .or_else(|| {
                    event
                        .before
                        .objects
                        .iter()
                        .find(|o| o.object == id)
                        .cloned()
                })
                .or_else(|| match &event.proposed {
                    ProposedEvent::CompleteAction { completion } => match &**completion {
                        CompletedAction::Paid { object, .. } => Some(object.clone()),
                        _ => None,
                    },
                    _ => None,
                })
                .ok_or("missing chosen-object payment facts")?;
            let attack = attacks
                .iter()
                .find(|(attacker, _)| *attacker == id)
                .map(|(_, attack)| *attack);
            Ok(PaidObject {
                before,
                outcome,
                attack,
                handles: Some(pre.issued_object_handles(id))
                    .filter(|handles| handles.iter().any(Option::is_some)),
                name,
                group,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing chosen-cost activation")?
        .declaration
        .paid = paid;
    // The reveal must already be recorded for visible_to. Reserve in
    // public order so an unordered cost cannot disclose selection order.
    for object in actuals::unordered_visibility_order(txn, visible.into_iter())? {
        for viewer in txn.seating().all() {
            if txn
                .current(object)
                .is_ok_and(|o| txn.visible_to(viewer, o) && txn.object_identity_visible(viewer, o))
            {
                txn.reserve_object_handle(viewer, object)?;
            }
        }
    }
    Ok(())
}

fn cost_revealed(txn: &RulesTxn, object: ObjectId) -> bool {
    let rules = &txn.state.rules;
    rules.stack.iter().chain(rules.detached.values()).any(|e| {
        !txn.is_spell_copy(e)
            && e.declaration
                .paid
                .iter()
                .any(|p| p.before.object == object && p.outcome == CostOutcome::Revealed)
    })
}

/// Scalar reads exclude total-power costs, even if one object paid.
fn paid_object<'e>(
    txn: &RulesTxn,
    entry: &'e StackInstance,
    term: Option<u8>,
) -> Option<(Things, &'e PaidObject)> {
    let paid = txn.chosen_paid_objects(entry).ok()?;
    match paid.into_iter().nth(usize::from(term.unwrap_or(0)))? {
        (cost, [object]) if cost.single() => Some((cost, object)),
        _ => None,
    }
}

/// CR 707.10: a copy has what was paid for the original, by the terms the
/// text can name: a spell's printed ones, an ability's all. Never a source
/// tap.
fn copied_payment(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<PaidObject>, String> {
    let paid = chosen_paid_objects(txn, entry)?;
    let named = match entry.kind {
        StackKind::Spell => txn.stack_definition(entry)?.required_objects().count(),
        StackKind::Activated { .. } => paid.len(),
        _ => 0,
    };
    Ok((paid.into_iter().take(named))
        .flat_map(|(_, paid)| paid.to_vec())
        .collect())
}

fn paid_cost_amount(txn: &RulesTxn, entry: &StackInstance) -> Result<Quantity, String> {
    match (
        &entry.declaration.counter_removal,
        txn.paid_cost_object(entry, None),
    ) {
        (Some(removal), _) if entry.payment.paid.is_some() => Ok(removal.count.clone()),
        (None, Some(_)) => Ok(Quantity::from(1)),
        _ => Err("invocation has no single paid cost amount".into()),
    }
}

fn paid_object_cost(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<Things>, String> {
    Ok(paid_object_costs(txn, entry)?.into_iter().next())
}

/// The chosen-object costs an invocation's payment pays. CR 707.10: a spell
/// copy holds its original's printed ones.
fn paid_object_costs(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<Things>, String> {
    if txn.is_spell_copy(entry) {
        return Ok(txn
            .stack_definition(entry)?
            .required_objects()
            .cloned()
            .collect());
    }
    Ok((txn.choosing_terms(entry)?.into_iter())
        .filter_map(|term| match term {
            CostTerm::Things(cost) => Some(cost),
            _ => None,
        })
        .collect())
}

fn mark_chosen_cost_untapped(txn: &mut RulesTxn, object: ObjectId) {
    let matches = |p: &PaidObject| {
        p.before.object == object
            && matches!(
                p.outcome,
                CostOutcome::Tapped {
                    later_untapped: false,
                    ..
                }
            )
    };
    let rules = &txn.state.rules;
    if rules
        .stack
        .iter()
        .chain(rules.detached.values())
        .any(|e| e.declaration.paid.iter().any(matches))
    {
        let rules = txn.rules_mut();
        for receipt in rules
            .stack
            .iter_mut()
            .chain(rules.cold.detached.values_mut())
            .flat_map(|e| &mut e.declaration.paid)
        {
            if receipt.before.object == object
                && let CostOutcome::Tapped { later_untapped, .. } = &mut receipt.outcome
            {
                *later_untapped = true;
            }
        }
    }
}

/// CR 601.2h, 608.2h, 701.20a: disclose a single paid object. A moved or
/// revealed object's stat is the payment-time value resolution reads; a
/// tapped object's stat is not final.
impl PaidObject {
    pub(in crate::engine) fn bound_reads(
        &self,
        txn: &RulesTxn,
        program: &SpellProgram,
        context: mtg_contracts::kir::Context,
        action: Act,
        term: Option<u8>,
    ) -> Result<Option<Box<publish::PaymentReads>>, String> {
        use mtg_contracts::kir::{CostRead, cost_reads};
        let (object, stat_final) = match &self.outcome {
            CostOutcome::Moved(movement) => (movement.successor, true),
            CostOutcome::Revealed => (self.before.object, true),
            CostOutcome::Tapped { .. } | CostOutcome::Stayed => (self.before.object, false),
        };
        let reads = if stat_final {
            Some(cost_reads(program, context, false).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let stat = match reads {
            Some(Some(CostRead::Stat { term: of, stat })) if of == term => {
                Some(txn.stat_of(&self.before, stat))
            }
            _ => None,
        };
        Ok(publish::PaymentReads::payment(txn, object, action, stat))
    }
}

/// CR 118.10: with several terms, the text says which one's object it reads.
pub(in crate::engine) fn read_term(
    program: &SpellProgram,
    context: mtg_contracts::kir::Context,
) -> Result<Option<u8>, String> {
    use mtg_contracts::kir::{CostRead, cost_reads};
    Ok(
        match cost_reads(program, context, false).map_err(|e| e.to_string())? {
            Some(CostRead::Stat { term, .. }) => term,
            _ => None,
        },
    )
}

pub(in crate::engine) fn payment_reads(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Box<publish::PaymentReads>>, String> {
    use mtg_contracts::kir::{Context, CostRead, cost_reads};
    use publish::{AmountRead, PaymentReads};
    if entry.declaration.counter_removal.is_some() && entry.payment.paid.is_some() {
        let read = cost_reads(txn.program_for(entry)?, Context::Activated, true)
            .map_err(|e| e.to_string())?;
        if matches!(read, Some(CostRead::Amount)) {
            let value = txn.paid_cost_amount(entry)?;
            return Ok(PaymentReads::new(
                vec![],
                Some(AmountRead {
                    value,
                    objects: vec![],
                }),
            ));
        }
    }
    if entry.declaration.paid.is_empty() {
        return Ok(None);
    }
    let context = if entry.kind.is_spell() {
        Context::Spell
    } else {
        Context::Activated
    };
    let program = txn.program_for(entry)?;
    let term = read_term(program, context)?;
    let Some((cost, paid)) = paid_object(txn, entry, term) else {
        return Ok(None);
    };
    paid.bound_reads(txn, program, context, cost.act, term)
}
