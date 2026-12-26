//! Assembling, stepping, ordering, and completing stack activation and spell payments.
use super::order::{BoundCostTerm, BoundPayment, refresh_order, validate_order_representative};
use super::{PaymentBinding, PaymentOrder, bind_counter_removal_terms, paid_counter_removal};
use crate::engine::payments::{AnnouncementCompleted, AnnouncementPayment};
use crate::engine::{
    Act, BatchCause, Candidate, Casting, Decision, Frame, ObjectBefore, ObjectId, OccurrenceResult,
    ProposedEvent, Quantity, Rules, RulesTxn, StackInstance, StackKind, StackPaymentReceipt, Terms,
    Things, chosen_cost, last_known, payment_receipt, payments, publish, zero_mana_cost,
};
use mtg_contracts::CostTerm;
use std::collections::BTreeSet;

impl RulesTxn {
    #[inline]
    fn stack_activation_payment(
        &self,
        cast: &Casting,
        binding: &PaymentBinding,
    ) -> Result<Option<BoundPayment>, String> {
        stack_activation_payment(self, cast, binding)
    }

    #[inline]
    fn complete_stack_payment(
        &mut self,
        cast: &Casting,
        payment: &BoundPayment,
        order: &[u8],
    ) -> Result<AnnouncementPayment, String> {
        complete_stack_payment(self, cast, payment, order)
    }

    #[cfg(any(test, feature = "testkit"))]
    #[inline]
    pub(crate) fn pay_announcement_costs(
        &mut self,
        cast: &Casting,
        binding: &PaymentBinding,
    ) -> Result<AnnouncementPayment, String> {
        pay_announcement_costs(self, cast, binding)
    }

    #[inline]
    pub(in crate::engine) fn start_stack_payment(
        &mut self,
        cast: Casting,
        binding: &PaymentBinding,
    ) -> Result<(), String> {
        start_stack_payment(self, cast, binding)
    }

    #[inline]
    pub(super) fn stack_payment(
        &self,
        cast: &Casting,
        binding: &PaymentBinding,
    ) -> Result<Option<BoundPayment>, String> {
        stack_payment(self, cast, binding)
    }

    #[inline]
    pub(in crate::engine) fn payment_order_decision(
        &self,
        cast: &Casting,
        order: &PaymentOrder,
    ) -> Result<Option<Decision<Rules>>, String> {
        payment_order_decision(self, cast, order)
    }

    #[inline]
    pub(in crate::engine) fn validate_payment_order(
        &self,
        cast: &Casting,
        selection: &PaymentOrder,
    ) -> Result<(), String> {
        validate_payment_order(self, cast, selection)
    }

    /// CR 800.4a: a departure can remove a bound subject or a continuous
    /// effect that made two payment orders distinct.
    #[inline]
    pub(in crate::engine) fn revalidate_payment_order_departure(&mut self) -> Result<(), String> {
        revalidate_payment_order_departure(self)
    }

    #[inline]
    pub(in crate::engine) fn payment_order_step(
        &mut self,
        cast: Casting,
        selection: PaymentOrder,
    ) -> Result<(), String> {
        payment_order_step(self, cast, selection)
    }
}

fn stack_activation_payment(
    txn: &RulesTxn,
    cast: &Casting,
    binding: &PaymentBinding,
) -> Result<Option<BoundPayment>, String> {
    let stack = txn.top()?;
    let StackKind::Activated { ability, .. } = stack.kind else {
        return Err("activation payment requires a stack ability".into());
    };
    // CR 601.2f, 602.2b: an X count pays the announced X.
    let terms = txn.locked_activation_terms(stack)?;
    let player = stack.controller;
    let source = stack.source_id()?;
    if stack.id != cast.stack_id || stack.payment.paid.is_some() || cast.origin.is_spell() {
        return Err("activation payment binding invariant".into());
    }
    txn.validate_cost_lock(stack)?;
    let announcement = stack.declaration.counter_removal.as_ref();
    if terms.picked_removal().is_some() != announcement.is_some()
        || announcement.is_some_and(|removal| removal.paid.is_some())
    {
        return Err("counter removal payment binding invariant".into());
    }
    let Ok(terms) = bind_counter_removal_terms(
        txn,
        source,
        &terms,
        announcement.map(|removal| &removal.count),
    ) else {
        return Ok(None);
    };
    let cost = txn.mana_due(stack, cast)?;
    let life = payments::phyrexian_life(&stack.declaration.hybrid);
    if !txn.can_pay_life(player, &life)?
        || !txn.can_pay_announced(stack, &cost)?
        || txn
            .check_activation_source_terms(player, source, super::grantor_of(&ability), &terms)
            .is_err()
    {
        return Ok(None);
    }
    let counter_term = (terms.iter()).find(|term| term.counters_on_one().is_some());
    if binding.counter.is_some()
        != matches!(
            counter_term,
            Some(CostTerm::Counters {
                kind: mtg_contracts::kir::CounterPick::Any,
                ..
            })
        )
    {
        return Err("activation payment counter kind invariant".into());
    }
    let choosing = txn.choosing_terms(stack)?;
    let twice = |(term, subjects): (&CostTerm<Quantity>, &Vec<ObjectId>)| {
        term.things().is_some_and(|chosen| chosen.act == Act::Tap) && subjects.contains(&source)
    };
    if terms.taps_source() && choosing.iter().zip(&binding.selected).any(twice) {
        // Reserve the source for its symbol even if the written tap
        // would otherwise accept it before the symbol is attempted.
        return Err("activation's source cannot pay two tap costs".into());
    }
    let counter = binding.counter.as_ref();
    if !chosen_cost::picks_payable(txn, stack, &choosing, &binding.selected, counter)? {
        return Ok(None);
    }
    let spending = cast
        .spending
        .clone()
        .ok_or("missing explicit activation mana allocation")?;
    txn.validate_announced_allocation(stack, &cost, &spending)?;
    let mana = (cost != zero_mana_cost()).then_some(ProposedEvent::PayManaSelected {
        player,
        cost,
        spending,
    });
    // CR 701.67a: what taps for the waterbend cost pays with the mana.
    let mut fixed: Vec<_> = mana.into_iter().collect();
    fixed.extend(
        (cast.tap_payment.iter().flatten()).map(|&(object, _)| ProposedEvent::Tap { object }),
    );
    Ok(Some(BoundPayment::new(
        &terms.0,
        source,
        player,
        BatchCause::AbilityActivation {
            stack_id: stack.id,
            player,
            source,
            decision_id: txn.state.rules.revision,
            ability,
        },
        fixed,
        life,
        binding.clone(),
    )))
}

fn complete_stack_payment(
    txn: &mut RulesTxn,
    cast: &Casting,
    payment: &BoundPayment,
    order: &[u8],
) -> Result<AnnouncementPayment, String> {
    if payment.answered_unpayable(txn, order) {
        return Ok(AnnouncementPayment::Unpayable);
    }
    let stack = txn.top()?.clone();
    let riders = txn.cast_spending_riders(&stack, cast)?;
    let payment = &payment.bound_in(txn, order)?;
    let chosen: Vec<_> = (0_u8..)
        .zip((payment.terms.iter()).filter_map(|term| Some((term, term.term.things()?))))
        .collect();
    // Capture the same layered facts used to bind the cohort, before
    // a source tap can affect them. Departures retain positional facts.
    let mut tap_facts = vec![];
    let mut attacks = vec![];
    for (_, (term, cost)) in &chosen {
        if cost.act == Act::Tap && cost.together.is_none() {
            for &id in &term.selected {
                tap_facts.push(txn.object_before(id)?);
            }
        }
        attacks.extend(txn.chosen_cost_attacks(&term.selected));
    }
    // CR 601.2h, 602.2b, 701.67a, 702.51c, 702.126a. Retain the battlefield
    // incarnation of each permanent tapped for the mana.
    let tapped_via = |keyword| {
        cast.tap_payment
            .iter()
            .flatten()
            .filter(move |(_, pay)| pay.via == keyword)
            .map(|&(object, _)| object)
            .collect::<BTreeSet<_>>()
    };
    let convokers = tapped_via(mtg_view::TapPayKind::Convoke);
    let improvisers = tapped_via(mtg_view::TapPayKind::Improvise);
    let waterbenders = tapped_via(mtg_view::TapPayKind::Waterbend);
    let before = (!convokers.is_empty()
        || !improvisers.is_empty()
        || !waterbenders.is_empty()
        || payment.terms.iter().any(|bound| {
            matches!(bound.term, CostTerm::The { .. } | CostTerm::Things(_))
                || bound.term.counters_on_one().is_some()
        }))
    .then(|| txn.pre_event());
    let occurrences =
        (payment.settle(txn, order)?).map_or_else(Vec::new, |batch| batch.occurrences);
    record_tap_payment_receipt(
        txn,
        &stack,
        payment,
        before.as_deref(),
        &occurrences,
        &convokers,
        &improvisers,
        &waterbenders,
    )?;
    if let Some(removal) = &stack.declaration.counter_removal
        && removal.count > Quantity::zero()
    {
        let (kind, _) = txn
            .stack_cost_terms(&stack)
            .and_then(Terms::picked_removal)
            .ok_or("missing checked counter removal")?;
        let (_, fact) = paid_counter_removal(
            stack.source_id()?,
            stack.controller,
            kind,
            &removal.count,
            &occurrences,
        )?;
        txn.rules_mut()
            .stack
            .last_mut()
            .and_then(|entry| entry.declaration.counter_removal.as_mut())
            .ok_or("missing counter removal announcement")?
            .paid = Some(fact.clone());
    }
    if !chosen.is_empty() {
        record_chosen_receipts(
            txn,
            &stack,
            payment,
            before.as_deref(),
            &occurrences,
            &chosen,
            tap_facts,
            &attacks,
        )?;
    }
    // CR 601.2h, 608.2h: a permanent tapped for one term (including
    // convoke or a source tap) may leave for another before the receipt
    // names it. Retain the movement's facts, not the earlier tap's.
    let departed = txn
        .top()?
        .declaration
        .paid_permanents()
        .filter(|&id| txn.current(id).is_err())
        .map(|id| {
            occurrences
                .iter()
                .rev()
                .flat_map(|event| &event.before.objects)
                .find(|fact| fact.object == id)
                .cloned()
                .ok_or("missing departing payment facts")
        })
        .collect::<Result<Vec<_>, _>>()?;
    for fact in departed {
        last_known::remember(txn.rules_mut(), fact);
    }
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing paid invocation")?
        .payment
        .paid = Some(stack.payment.total.clone());
    let bound = chosen_cost::payment_reads(txn, txn.top()?)?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing paid invocation")?
        .declaration
        .bound = bound.map(|reads| Box::new(publish::StackBound::Payment(*reads)));
    match stack.kind {
        StackKind::Activated { ability, .. } => {
            txn.record_ability_activated(stack.id, stack.source_id()?, stack.controller, ability)?;
        }
        StackKind::Spell => txn.finish_paid_cast(&stack, cast, riders)?,
        _ => return Err("stack payment completion invariant".into()),
    }
    Ok(AnnouncementPayment::Completed(AnnouncementCompleted {
        stack_id: stack.id,
        controller: stack.controller,
    }))
}

#[allow(clippy::too_many_arguments)]
fn record_tap_payment_receipt(
    txn: &mut RulesTxn,
    stack: &StackInstance,
    payment: &BoundPayment,
    before: Option<&RulesTxn>,
    occurrences: &[OccurrenceResult],
    convokers: &BTreeSet<ObjectId>,
    improvisers: &BTreeSet<ObjectId>,
    waterbenders: &BTreeSet<ObjectId>,
) -> Result<(), String> {
    let mut receipt = StackPaymentReceipt {
        counters: payment_receipt::counter_rows(
            before.unwrap_or(txn),
            stack,
            stack.controller,
            &payment.terms,
            occurrences,
        )?,
        ..Default::default()
    };
    if stack.kind.is_spell() && txn.stack_definition(stack)?.payment_link.is_some() {
        for paid in occurrences {
            if let ProposedEvent::Move {
                destination: crate::engine::Zone::Exile,
                ..
            } = paid.proposed
                && let Some(movement) = &paid.actual.movement
                && movement.destination == crate::engine::Zone::Exile
            {
                receipt
                    .exiles
                    .extend(movement.landed().map(|id| (id, paid.id.clone())));
            }
        }
    }
    let mut convoked_by = vec![];
    if let Some(before) = before {
        for paid in occurrences {
            let ProposedEvent::Tap { object } = paid.proposed else {
                continue;
            };
            let rows = if paid.actual.tapped != Some(true) {
                continue;
            } else if convokers.contains(&object) {
                &mut convoked_by
            } else if improvisers.contains(&object) {
                &mut receipt.improvised
            } else if waterbenders.contains(&object) {
                &mut receipt.waterbent
            } else {
                continue;
            };
            rows.push(payment_receipt::paid_permanent(before, object)?);
        }
    }
    if !receipt.is_empty() || !convoked_by.is_empty() {
        let entry = txn
            .rules_mut()
            .stack
            .last_mut()
            .ok_or("missing paid invocation")?;
        entry.declaration.convoked_by = convoked_by;
        entry.payment.receipt = (!receipt.is_empty()).then(|| Box::new(receipt));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_chosen_receipts(
    txn: &mut RulesTxn,
    stack: &StackInstance,
    payment: &BoundPayment,
    before: Option<&RulesTxn>,
    occurrences: &[OccurrenceResult],
    chosen: &[(u8, (&BoundCostTerm, &Things))],
    tap_facts: Vec<ObjectBefore>,
    attacks: &[(ObjectId, chosen_cost::PaidAttack)],
) -> Result<(), String> {
    let mut receipts = vec![];
    if payment.terms.iter().any(|t| t.term == CostTerm::Tap) {
        let source = stack.source_id()?;
        receipts.extend(
            occurrences
                .iter()
                .filter(|o| matches!(o.proposed, ProposedEvent::Tap { object } if object == source))
                .map(|paid| (0, paid.clone())),
        );
    }
    // CR 601.2h, 602.2b: a source or convoke tap may name the same
    // permanent as a later sacrifice or return. Match the proposal,
    // not the destination after replacement.
    for (group, (term, cost)) in chosen {
        for proposed in term.chosen_events(before.unwrap_or(txn), cost.act) {
            let proposed = proposed?;
            let paid = occurrences
                .iter()
                .find(|o| o.proposed == proposed)
                .ok_or("missing chosen-object payment occurrence")?;
            receipts.push((*group, paid.clone()));
        }
    }
    let pre = before.ok_or("missing pre-payment facts")?;
    txn.record_chosen_payment(pre, receipts, tap_facts, attacks)
}

#[cfg(any(test, feature = "testkit"))]
fn pay_announcement_costs(
    txn: &mut RulesTxn,
    cast: &Casting,
    binding: &PaymentBinding,
) -> Result<AnnouncementPayment, String> {
    let Some(payment) = txn.stack_payment(cast, binding)? else {
        return Ok(AnnouncementPayment::Unpayable);
    };
    let orders = payment.orders(txn);
    let [order] = orders.as_slice() else {
        return Err("payment requires one legal cost order".into());
    };
    txn.complete_stack_payment(cast, &payment, order)
}

fn start_stack_payment(
    txn: &mut RulesTxn,
    cast: Casting,
    binding: &PaymentBinding,
) -> Result<(), String> {
    let result = if let Some(payment) = txn.stack_payment(&cast, binding)? {
        let orders = payment.orders(txn);
        match orders.as_slice() {
            [] => AnnouncementPayment::Unpayable,
            [order] if undrawn(txn, binding)?.is_some() => {
                txn.rules_mut().frame = Frame::Payment {
                    cast,
                    order: Some(PaymentOrder {
                        binding: binding.clone(),
                        order: Some(order.clone()),
                        draw: None,
                    }),
                };
                return Ok(());
            }
            [order] => txn.complete_stack_payment(&cast, &payment, order)?,
            _ => {
                txn.rules_mut().frame = Frame::Payment {
                    cast,
                    order: Some(PaymentOrder {
                        binding: binding.clone(),
                        order: None,
                        draw: None,
                    }),
                };
                return Ok(());
            }
        }
    } else {
        AnnouncementPayment::Unpayable
    };
    txn.finish_announcement_payment(cast, result)
}

/// The random cost of the payment under way that has no objects yet, by its
/// group, with what it is drawn from and how many it takes.
fn undrawn(
    txn: &RulesTxn,
    binding: &PaymentBinding,
) -> Result<Option<(usize, Vec<ObjectId>, Quantity)>, String> {
    let entry = txn.top()?;
    let terms = txn.choosing_terms(entry)?;
    for (index, (term, picked)) in terms.iter().zip(&binding.selected).enumerate() {
        if let Some(cost) = term.things()
            && cost.random
            && picked.len() < cost.locked_count()? as usize
        {
            let pool = {
                let payer = (entry.controller, entry.source_id()?);
                chosen_cost::left_for(txn, payer, &terms, &binding.selected, index)?
            };
            let count = Quantity::from(i64::from(cost.locked_count()?));
            return Ok(Some((index, pool, count)));
        }
    }
    Ok(None)
}

fn stack_payment(
    txn: &RulesTxn,
    cast: &Casting,
    binding: &PaymentBinding,
) -> Result<Option<BoundPayment>, String> {
    if cast.origin.is_spell() {
        if binding.counter.is_some() {
            return Err("unexpected counter kind in spell payment".into());
        }
        txn.stack_spell_payment(cast, &binding.selected)
    } else {
        txn.stack_activation_payment(cast, binding)
    }
}

fn payment_order_decision(
    txn: &RulesTxn,
    cast: &Casting,
    order: &PaymentOrder,
) -> Result<Option<Decision<Rules>>, String> {
    if order.order.is_some() {
        return Ok(None);
    }
    let payment = txn
        .stack_payment(cast, &order.binding)?
        .ok_or("unpayable ordered payment")?;
    Ok(Some(payment.decision(txn, payment.orders(txn))))
}

fn validate_payment_order(
    txn: &RulesTxn,
    cast: &Casting,
    selection: &PaymentOrder,
) -> Result<(), String> {
    let payment = txn
        .stack_payment(cast, &selection.binding)?
        .ok_or("unpayable snapshot payment order")?;
    let open = undrawn(txn, &selection.binding)?;
    match (&selection.draw, open) {
        (None, _) => {}
        (Some(draw), Some((_, pool, count))) if selection.order.is_some() => {
            txn.validate_seat_sample(txn.top()?.controller, &pool, &count, draw)?;
        }
        _ => return Err("random cost draw invariant".into()),
    }
    validate_order_representative(&payment.orders(txn), selection.order.as_deref())
}

fn revalidate_payment_order_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::Payment {
        cast,
        order: Some(selection),
    } = &txn.state.rules.frame
    else {
        return Ok(());
    };
    // CR 601.2h, 800.4a: "all" is what is there now.
    let mut binding = selection.binding.clone();
    chosen_cost::take_all(txn, txn.top()?, &mut binding.selected)?;
    let orders = txn
        .stack_payment(cast, &binding)
        .ok()
        .flatten()
        .map_or_else(Vec::new, |payment| payment.orders(txn));
    let cast = cast.clone();
    if orders.is_empty() {
        if selection.draw.is_some()
            && let Some(state) = &mut txn.rules_mut().match_state
        {
            state.random.open = None;
        }
        let undo = cast.undo_mana;
        return txn.reverse_cast(cast, "departure made costs unpayable", undo);
    }
    let mut selection = selection.clone();
    let retaken = binding != selection.binding;
    selection.binding = binding;
    if refresh_order(&orders, &mut selection.order) || retaken {
        let rules = txn.rules_mut();
        rules.pending = None;
        rules.frame = Frame::Payment {
            cast,
            order: Some(selection),
        };
    }
    Ok(())
}

fn payment_order_step(
    txn: &mut RulesTxn,
    cast: Casting,
    mut selection: PaymentOrder,
) -> Result<(), String> {
    let payment = txn
        .stack_payment(&cast, &selection.binding)?
        .ok_or("unpayable ordered payment")?;
    if selection.order.is_some()
        && let Some((index, pool, count)) = undrawn(txn, &selection.binding)?
    {
        // CR 701.9b: one word a step. The cards are saved before they are
        // discarded, so a replacement choice repeats the same payment.
        let player = txn.top()?.controller;
        if let Some(drawn) = txn.advance_seat_sample(player, pool, &count, &mut selection.draw)? {
            selection.binding.selected[index] = drawn;
        }
        txn.rules_mut().frame = Frame::Payment {
            cast,
            order: Some(selection),
        };
        return Ok(());
    }
    if let Some(order) = &selection.order {
        let completed = txn.complete_stack_payment(&cast, &payment, order)?;
        return txn.finish_announcement_payment(cast, completed);
    }
    let input = txn.rules_mut().pending.take().ok_or("missing cost order")?;
    let Candidate::CostTerm { order } = input.one()? else {
        return Err("expected cost order".into());
    };
    validate_order_representative(&payment.orders(txn), Some(order))?;
    selection.order = Some(order.clone());
    txn.rules_mut().frame = Frame::Payment {
        cast,
        order: Some(selection),
    };
    Ok(())
}
