//! CR 601.2h, 602.2b: what a stack entry's non-mana costs did, each fact
//! kept by one owner. Chosen objects stay in `chosen_payment`, convoke in
//! `convoked_by`, an announced source removal in `counter_removal`; the
//! receipt keeps improvise taps and each counter term's moved count. Life and
//! loyalty are read from the locked terms.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use actuals::CounterHolder;
use payment::BoundCostTerm;
use state::{PaidCounters, PaidPermanent};

/// The terms `entry` paid, as BoundPayment read them (CR 601.2f, 602.2b).
pub(super) fn locked_terms(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<LockedTerm>, String> {
    if entry.kind.is_spell() {
        txn.spell_cost_terms(entry)
    } else {
        Ok(txn.locked_activation_terms(entry)?.0)
    }
}

/// An announced source removal (CR 107.1c) is owned by `counter_removal`.
fn announced_removal(term: &LockedTerm) -> bool {
    matches!(
        term,
        CostTerm::Counters { put: false, on: On::The(_), n, .. } if n.fixed().is_none()
    )
}

/// CR 400.7, 708.2a: a permanent with the handles and public name it had
/// before the payment. A face-down permanent has no public name.
pub(super) fn paid_permanent(pre: &RulesTxn, object: ObjectId) -> Result<PaidPermanent, String> {
    Ok(PaidPermanent {
        object,
        handles: pre.issued_object_handles(object),
        name: joined(pre.object_names(pre.current(object)?)?),
    })
}

fn joined(names: Vec<&str>) -> Option<String> {
    (!names.is_empty()).then(|| names.join(" // "))
}

/// The name of `object`, if every live seat sees its identity.
fn seen_by_all(txn: &RulesTxn, object: ObjectId) -> Result<Option<String>, String> {
    let Ok(current) = txn.current(object) else {
        return Ok(None);
    };
    if txn
        .live_players()
        .into_iter()
        .all(|seat| txn.visible_to(seat, current) && txn.object_identity_visible(seat, current))
    {
        Ok(joined(txn.object_names(current)?))
    } else {
        Ok(None)
    }
}

/// CR 400.2, 701.20a, 708.9: the name a chosen payment made public. Every
/// seat knew it before, it was revealed, or every seat sees what it became
/// (`after`; none for a reveal). Otherwise no seat learns it here.
pub(super) fn public_name(
    pre: &RulesTxn,
    txn: &RulesTxn,
    object: ObjectId,
    after: Option<ObjectId>,
) -> Result<Option<String>, String> {
    if let Some(name) = seen_by_all(pre, object)? {
        return Ok(Some(name));
    }
    match after {
        None => Ok(joined(pre.object_names(pre.current(object)?)?)),
        Some(after) => seen_by_all(txn, after),
    }
}

/// CR 118.3, 614.1: each counter term's moved count, in term order. A
/// replacement may change the count; a term that moved none keeps no row.
pub(super) fn counter_rows(
    pre: &RulesTxn,
    entry: &StackInstance,
    player: PlayerId,
    bound: &[BoundCostTerm],
    occurrences: &[OccurrenceResult],
) -> Result<Vec<PaidCounters>, String> {
    let locked = locked_terms(pre, entry)?;
    let mut next = 0;
    let mut rows = vec![];
    for term in bound {
        let holder = match &term.term {
            CostTerm::Counters { on: On::The(_), .. } => Some(term.subject()?),
            CostTerm::Counters { on: On::One(_), .. } => Some(
                *term
                    .selected
                    .first()
                    .ok_or("missing counter cost subject")?,
            ),
            CostTerm::Player { .. } => None,
            _ => continue,
        };
        // Bound terms keep the locked order; an announced removal of 0 was
        // dropped and its receipt is `counter_removal`.
        let index = (next..locked.len())
            .find(|&i| {
                locked[i] == term.term
                    || announced_removal(&locked[i])
                        && matches!(
                            term.term,
                            CostTerm::Counters {
                                put: false,
                                on: On::The(_),
                                ..
                            }
                        )
            })
            .ok_or("counter cost term outside the locked terms")?;
        next = index + 1;
        if announced_removal(&locked[index]) {
            continue;
        }
        let proposed = term.proposed(pre)?;
        let paid = occurrences
            .iter()
            .find(|o| o.proposed == proposed)
            .ok_or("missing counter cost occurrence")?;
        let mut count = Quantity::zero();
        for change in &paid.counter_changes {
            let held = match (holder, &change.holder) {
                (Some(id), CounterHolder::Object { object, .. }) => *object == id,
                (None, CounterHolder::Player { player: p }) => *p == player,
                _ => false,
            };
            if held {
                let mut moved = change.delta();
                if moved.is_negative() {
                    let mut flipped = Quantity::zero();
                    flipped.subtract(&moved);
                    moved = flipped;
                }
                count.add(&moved);
            }
        }
        if count == Quantity::zero() {
            continue;
        }
        let chosen = term.term.counters_on_one().is_some();
        rows.push(PaidCounters {
            term: u8::try_from(index).map_err(|_| "cost term index out of range")?,
            count,
            kind: matches!(
                term.term,
                CostTerm::Counters {
                    kind: mtg_contracts::kir::CounterPick::Any,
                    ..
                }
            )
            .then(|| term.counter.clone())
            .flatten(),
            on: holder
                .filter(|_| chosen)
                .map(|id| paid_permanent(pre, id))
                .transpose()?,
        });
    }
    Ok(rows)
}

/// The receipt's shape against the locked terms, never its amounts.
pub(super) fn validate(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    // CR 702.51c, 707.10: only a spell is convoked, and its copy keeps the
    // creatures. Its convoke may be gone by now (a grantor left); the 601.2h
    // payment checked it.
    if !entry.declaration.convoked_by.is_empty() && !entry.kind.is_spell() {
        return Err("only a spell is convoked".into());
    }
    last_known::validate_paid(txn, &entry.declaration.convoked_by)?;
    // CR 707.10. Copies can retain announced choices, but paid nothing.
    let Some(costs) = &entry.payment.receipt else {
        return Ok(());
    };
    if costs.is_empty()
        || entry.payment.paid.is_none()
        || entry.copy_of.is_some()
        || txn.is_spell_copy(entry)
        || matches!(entry.kind, StackKind::Triggered { .. })
    {
        return Err("unexpected stack payment receipt".into());
    }
    if !costs.exiles.is_empty() {
        let mut seen = std::collections::BTreeSet::new();
        if !entry.kind.is_spell()
            || txn.stack_definition(entry)?.payment_link.is_none()
            || costs.exiles.iter().any(|(id, moved)| {
                id.incarnation == 0
                    || !seen.insert(*id)
                    || !txn.state.rules.cards.contains_key(&id.card)
                    || moved.batch >= txn.state.rules.next_batch_id
            })
        {
            return Err("invalid linked payment".into());
        }
    }
    // CR 702.126a: only a spell improvises, never with a convoking creature.
    if !costs.improvised.is_empty()
        && (!entry.kind.is_spell()
            || costs.improvised.iter().any(|row| {
                entry
                    .declaration
                    .convoked_by
                    .iter()
                    .any(|convoker| convoker.object == row.object)
            }))
    {
        return Err("invalid improvise payment".into());
    }
    last_known::validate_paid(txn, &costs.improvised)?;
    let taps = u32::try_from(costs.waterbent.len()).map_err(|_| "waterbend taps")?;
    if taps > payments::entry_tap_keywords(txn, entry)?.waterbend {
        return Err("invalid waterbend payment".into());
    }
    last_known::validate_paid(txn, &costs.waterbent)?;
    let locked = locked_terms(txn, entry)?;
    let mut prior = None;
    for row in &costs.counters {
        let term = locked
            .get(usize::from(row.term))
            .filter(|term| !announced_removal(term));
        let shape = match term {
            Some(CostTerm::Counters { on, kind, .. }) => {
                Some((kind.named().is_none(), matches!(on, On::One(_))))
            }
            Some(CostTerm::Player { .. }) => Some((false, false)),
            _ => None,
        };
        if prior.is_some_and(|prior| prior >= row.term)
            || row.count <= Quantity::zero()
            || shape != Some((row.kind.is_some(), row.on.is_some()))
        {
            return Err("invalid counter cost receipt".into());
        }
        prior = Some(row.term);
        if let Some(on) = &row.on {
            last_known::validate_paid(txn, std::slice::from_ref(on))?;
        }
    }
    Ok(())
}
