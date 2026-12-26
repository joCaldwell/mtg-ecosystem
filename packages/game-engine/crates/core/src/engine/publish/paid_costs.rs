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
    let handle =
        |handles: &Seats<Option<StoredObjectHandle>>| handles[viewer].as_ref().map(O::from);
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
    // The stack entry names its own source, which paid from where the ability
    // functions.
    let own_zone = match txn
        .entry_activated(entry)
        .map(|ability| ability.functioning_zone)
    {
        Ok(FunctioningZone::Hand) => CostCardZone::Hand,
        Ok(FunctioningZone::Graveyard) => CostCardZone::Graveyard,
        _ => CostCardZone::Battlefield,
    };
    objects.extend(terms.iter().filter_map(|term| match term {
        // CR 113.7a: the permanent that granted the ability, as announced.
        CostTerm::The {
            act,
            what: mtg_contracts::kir::Ref::Grantor,
        } => match entry.kind.grantor_facts() {
            Some(actions::GrantorFacts::Object { handles, .. }) => Some(VisiblePaidObject {
                action: PaidAction::new(*act, own_zone),
                source: false,
                handle: handles.get(usize::from(viewer.0)).map(O::from),
                name: None,
            }),
            _ => None,
        },
        CostTerm::The { act, .. } => Some(VisiblePaidObject {
            action: PaidAction::new(*act, own_zone),
            source: true,
            handle: None,
            name: None,
        }),
        _ => None,
    }));
    for (cost, paid) in txn.chosen_paid_objects(entry)? {
        let from = (cost.any_of.first()).map_or(CostCardZone::Battlefield, |part| part.zone);
        objects.extend(paid.iter().map(|paid| VisiblePaidObject {
            action: PaidAction::new(cost.act, from),
            source: false,
            handle: paid.handles.as_ref().and_then(handle),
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
        let mut rows = (receipt.iter())
            .flat_map(|costs| &costs.counters)
            .filter(|row| usize::from(row.term) == index);
        if term.counters_on_chosen().is_some() {
            for row in rows {
                counters.push(object_row(term, row, handle)?);
            }
            continue;
        }
        counters.extend(match (term, rows.next()) {
            // CR 107.1c: the announced count, owned by the announcement.
            (
                CostTerm::Counters {
                    put: false,
                    on: On::The(_),
                    kind: mtg_contracts::kir::CounterPick::Named(kind),
                    n,
                },
                None,
            ) if n.fixed().is_none() => (entry.declaration.counter_removal.as_ref())
                .filter(|removal| removal.count > Quantity::zero())
                .map(|removal| VisiblePaidCounters::Source {
                    removed: true,
                    counter: kind.name(),
                    count: removal.count.clone(),
                }),
            (_, None) => None,
            (CostTerm::Counters { put, kind, .. }, Some(row)) => {
                Some(VisiblePaidCounters::Source {
                    removed: !put,
                    counter: kind.named().ok_or("source counters of no kind")?.name(),
                    count: row.count.clone(),
                })
            }
            (CostTerm::Player { kind: counter, .. }, Some(row)) => {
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
        loyalty: terms.iter().find_map(CostTerm::loyalty),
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
    term: &LockedTerm,
    row: &state::PaidCounters,
    handle: impl Fn(&Seats<Option<StoredObjectHandle>>) -> Option<O>,
) -> Result<VisiblePaidCounters<O>, String> {
    let CostTerm::Counters { put, kind, .. } = term else {
        return Err("counter receipt names no counter term".into());
    };
    let kind = (kind.named().or(row.kind.as_ref())).ok_or("missing chosen counter kind")?;
    let on = row.on.as_ref().ok_or("missing counter cost subject")?;
    Ok(VisiblePaidCounters::Object {
        removed: !put,
        counter: kind.name(),
        count: row.count.clone(),
        handle: handle(&on.handles),
        name: on.name.clone(),
    })
}
