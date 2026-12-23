//! CR 601.2h, 602.2b: a paid stack entry's non-mana costs, as one viewer
//! may see them. Each row reads the fact's one owner (`payment_receipt`).
use super::*;
use state::PaidPermanent;

pub(super) fn project<O: for<'a> From<&'a HandleId<b'o'>>>(
    txn: &RulesTxn,
    viewer: PlayerId,
    entry: &StackInstance,
) -> Result<Option<VisiblePaidCosts<O>>, String> {
    // CR 707.10: a copy keeps the creatures that convoked the original, but
    // nothing was paid for it.
    if entry.payment.paid.is_none()
        || entry.copy_of.is_some()
        || txn.is_spell_copy(entry)
        || matches!(entry.kind, StackKind::Triggered { .. })
    {
        return Ok(None);
    }
    let handle = |handles: &[Option<StoredObjectHandle>; 4]| {
        handles[usize::from(viewer.0)].as_ref().map(O::from)
    };
    let permanent = |action, row: &PaidPermanent| VisiblePaidObject {
        action,
        source: false,
        handle: handle(&row.handles),
        name: row.name.clone(),
    };
    let receipt = entry.payment.receipt.as_deref();
    let terms = payment_receipt::locked_terms(txn, entry)?;
    let mut objects: Vec<_> = entry
        .declaration
        .convoked_by
        .iter()
        .map(|row| permanent(PaidAction::Convoke, row))
        .collect();
    // The stack entry names its own source.
    objects.extend(terms.iter().filter_map(|term| match term {
        CostTerm::Object {
            cost: ObjectCost::Source { action },
        } => Some(VisiblePaidObject {
            action: (*action).into(),
            source: true,
            handle: None,
            name: None,
        }),
        _ => None,
    }));
    for (cost, paid) in txn.chosen_paid_objects(entry)? {
        objects.extend(paid.iter().map(|paid| VisiblePaidObject {
            action: cost.action.into(),
            source: false,
            handle: handle(&paid.handles),
            name: paid.name.clone(),
        }));
    }
    objects.extend(
        receipt
            .iter()
            .flat_map(|costs| &costs.improvised)
            .map(|row| permanent(PaidAction::Improvise, row)),
    );
    objects.extend(
        receipt
            .iter()
            .flat_map(|costs| &costs.waterbent)
            .map(|row| permanent(PaidAction::Waterbend, row)),
    );
    let mut counters = vec![];
    for (index, term) in terms.iter().enumerate() {
        let row = receipt.and_then(|costs| {
            costs
                .counters
                .iter()
                .find(|row| usize::from(row.term) == index)
        });
        counters.extend(match (term, row) {
            // CR 107.1c: the announced count, owned by the announcement.
            (CostTerm::RemoveSourceCounters { cost }, None) if cost.amount.fixed().is_none() => {
                entry
                    .declaration
                    .counter_removal
                    .as_ref()
                    .filter(|removal| removal.count > Quantity::zero())
                    .map(|removal| VisiblePaidCounters::Source {
                        removed: true,
                        counter: mtg_view::counter_kind_label(&cost.kind),
                        count: removal.count.clone(),
                    })
            }
            (_, None) => None,
            (CostTerm::RemoveSourceCounters { cost }, Some(row)) => {
                Some(VisiblePaidCounters::Source {
                    removed: true,
                    counter: mtg_view::counter_kind_label(&cost.kind),
                    count: row.count.clone(),
                })
            }
            (
                CostTerm::PlaceCounters {
                    subject: CounterPlacementSubject::Source,
                    counter,
                    ..
                },
                Some(row),
            ) => Some(VisiblePaidCounters::Source {
                removed: false,
                counter: mtg_view::counter_kind_label(counter),
                count: row.count.clone(),
            }),
            (CostTerm::PlaceCounters { counter, .. }, Some(row)) => {
                Some(object_row(false, counter, row, handle)?)
            }
            (CostTerm::RemoveChosenCounters { counter, .. }, Some(row)) => {
                let counter = counter
                    .as_ref()
                    .or(row.kind.as_ref())
                    .ok_or("missing chosen counter kind")?;
                Some(object_row(true, counter, row, handle)?)
            }
            (CostTerm::RemovePlayerCounters { counter, .. }, Some(row)) => {
                Some(VisiblePaidCounters::Payer {
                    counter: mtg_view::player_counter_label(*counter),
                    count: row.count.clone(),
                })
            }
            _ => return Err("counter receipt names no counter term".into()),
        });
    }
    let life = txn.announcement_life_cost(entry)?;
    let costs = VisiblePaidCosts {
        objects,
        counters,
        // CR 606.4: the locked loyalty term.
        loyalty: terms.iter().find_map(|term| match term {
            CostTerm::Loyalty { change } => Some(change.clone()),
            _ => None,
        }),
        // CR 119.4, 601.2f: the locked life terms and Phyrexian life.
        life: (life > Quantity::zero()).then_some(life),
    };
    Ok((!costs.objects.is_empty()
        || !costs.counters.is_empty()
        || costs.loyalty.is_some()
        || costs.life.is_some())
    .then_some(costs))
}

fn object_row<O>(
    removed: bool,
    counter: &mtg_contracts::kir::CounterKind,
    row: &state::PaidCounters,
    handle: impl Fn(&[Option<StoredObjectHandle>; 4]) -> Option<O>,
) -> Result<VisiblePaidCounters<O>, String> {
    let on = row.on.as_ref().ok_or("missing counter cost subject")?;
    Ok(VisiblePaidCounters::Object {
        removed,
        counter: mtg_view::counter_kind_label(counter),
        count: row.count.clone(),
        handle: handle(&on.handles),
        name: on.name.clone(),
    })
}
