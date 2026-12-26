//! CR 118.3, 122.1, 601.2h: counters that chosen permanents pay with: which
//! permanents, how many off each, and of which kinds.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::On;

/// Counters that come off one permanent for a cost, all of one kind; without
/// a kind, its payer still has to say which.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Taken {
    pub(in crate::engine) object: ObjectId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) kind: Option<CounterKind>,
    pub(in crate::engine) count: Quantity,
}

/// Who pays a counter cost, and the object it is a cost of.
type Payer = (PlayerId, Option<ObjectId>);

/// What a removal asks next.
pub(in crate::engine) enum Taking {
    Unpayable,
    /// [`request`] has the question.
    Ask(Vec<Taken>),
    Settled(Vec<Taken>),
}

fn sum<'a>(counts: impl Iterator<Item = &'a Quantity>) -> Quantity {
    let mut sum = Quantity::zero();
    counts.for_each(|count| sum.add(count));
    sum
}

/// The permanents that can pay `term`, each with how many counters it could
/// give up; for counters put on one, how many it gets.
fn holders<A: CostNumber>(
    txn: &RulesTxn,
    payer: Payer,
    term: &CostTerm<A>,
) -> Result<Vec<(ObjectId, Quantity)>, String> {
    let (CostTerm::Counters { put, kind, n, .. }, Some(filter)) = (term, term.counters_on_chosen())
    else {
        return Ok(vec![]);
    };
    let (player, source) = payer;
    let Resolved::Present(is) = described::Binder::sourced(player, source).bind(txn, filter)?
    else {
        return Ok(vec![]);
    };
    let least = match among(term) {
        true => Quantity::from(1),
        false => n.least(),
    };
    let mut found = vec![];
    for row in txn.state.rules.objects.values() {
        let held = match put {
            true => least.clone(),
            false => row.counters_of(kind.named()),
        };
        if row.present_on_battlefield()
            && row.controller == player
            && held >= least
            && is.holds(txn, &txn.object_facts(row), row.into())?
        {
            found.push((row.id, held));
        }
    }
    Ok(found)
}

/// Several permanents may share the number.
fn among<A>(term: &CostTerm<A>) -> bool {
    matches!(
        term,
        CostTerm::Counters {
            on: On::Among(_),
            ..
        }
    )
}

/// CR 118.3: whether `payer` can pay `term` now.
pub(in crate::engine) fn payable<A: CostNumber>(
    txn: &RulesTxn,
    payer: Payer,
    term: &CostTerm<A>,
) -> Result<bool, String> {
    let holders = holders(txn, payer, term)?;
    Ok(match term.number() {
        Some(n) if among(term) => sum(holders.iter().map(|(_, held)| held)) >= n.least(),
        _ => !holders.is_empty(),
    })
}

/// CR 107.3a, 118.3: the most counters `term` can take now.
pub(in crate::engine) fn most<A: CostNumber>(
    txn: &RulesTxn,
    payer: Payer,
    term: &CostTerm<A>,
) -> Result<Quantity, String> {
    let holders = holders(txn, payer, term)?;
    Ok(sum(holders.iter().map(|(_, held)| held)))
}

/// Whether `object` can still get the counters of `term`.
pub(in crate::engine) fn placeable(
    txn: &RulesTxn,
    payer: Payer,
    term: &LockedTerm,
    object: ObjectId,
) -> Result<bool, String> {
    let mut holders = holders(txn, payer, term)?.into_iter();
    Ok(term.places_on_one() && holders.any(|(id, _)| id == object))
}

/// CR 601.2h: whether `taken` is an answer to `term` that its permanents can
/// still give, but for the kinds not chosen yet.
pub(in crate::engine) fn stands(
    txn: &RulesTxn,
    payer: Payer,
    term: &LockedTerm,
    taken: &[Taken],
) -> Result<bool, String> {
    let CostTerm::Counters { kind, n, .. } = term else {
        return Ok(false);
    };
    let holders = holders(txn, payer, term)?;
    let one = among(term) || taken.iter().all(|row| row.object == taken[0].object);
    Ok(term.takes_counters()
        && one
        && n.fixed() == Some(&sum(taken.iter().map(|row| &row.count)))
        && taken.iter().enumerate().all(|(at, row)| {
            let off = taken.iter().filter(|other| other.object == row.object);
            let off = sum(off.map(|row| &row.count));
            row.count.is_positive()
                && (kind.named().is_none() || kind.named() == row.kind.as_ref())
                && !(taken[..at].iter())
                    .any(|other| (other.object, &other.kind) == (row.object, &row.kind))
                && (holders.iter()).any(|(object, held)| *object == row.object && off <= *held)
                && left(txn, row.object, taken).is_some()
        }))
}

/// Whether `taken` pays `term` in full.
pub(in crate::engine) fn pays(
    txn: &RulesTxn,
    payer: Payer,
    term: &LockedTerm,
    taken: &[Taken],
) -> Result<bool, String> {
    Ok(taken.iter().all(|row| row.kind.is_some()) && stands(txn, payer, term, taken)?)
}

/// What `object` keeps of each kind once the chosen ones of `taken` are off
/// it; none when it has too few.
fn left(txn: &RulesTxn, object: ObjectId, taken: &[Taken]) -> Option<Vec<(CounterKind, Quantity)>> {
    let row = txn.current(object).ok()?;
    let chosen = |kind: &CounterKind| {
        let off =
            (taken.iter()).filter(|row| row.object == object && row.kind.as_ref() == Some(kind));
        sum(off.map(|row| &row.count))
    };
    if (taken.iter().filter(|row| row.object == object))
        .filter_map(|row| row.kind.as_ref())
        .any(|kind| chosen(kind) > row.counter_count(kind))
    {
        return None;
    }
    let kinds = row.counter_kinds().map(|kind| {
        let mut held = row.counter_count(&kind);
        held.subtract(&chosen(&kind));
        (kind, held)
    });
    Some(kinds.filter(|(_, held)| held.is_positive()).collect())
}

/// Gives `count` counters of `kind` on `object` to `taken`.
fn take(taken: &mut Vec<Taken>, object: ObjectId, kind: CounterKind, count: Quantity) {
    let same = |row: &&mut Taken| row.object == object && row.kind.as_ref() == Some(&kind);
    match taken.iter_mut().find(same) {
        Some(row) => row.count.add(&count),
        None => taken.push(Taken {
            object,
            kind: Some(kind),
            count,
        }),
    }
}

/// The removal of `term` as far as `taken` answers it, with everything only
/// one answer is left for.
pub(in crate::engine) fn next(
    txn: &RulesTxn,
    payer: Payer,
    term: &LockedTerm,
    mut taken: Vec<Taken>,
) -> Result<Taking, String> {
    let CostTerm::Counters { kind, n, .. } = term else {
        return Err("no counters to remove".into());
    };
    let n = n.fixed().ok_or("an open number of counters")?;
    if taken.is_empty() {
        if !payable(txn, payer, term)? {
            return Ok(Taking::Unpayable);
        }
        let holders = holders(txn, payer, term)?;
        let all = sum(holders.iter().map(|(_, held)| held)) == *n;
        // Its source is what the cost names, or no other permanent has any.
        let forced = match among(term) {
            true => all || holders.len() == 1,
            false => term.counters_on_source(),
        };
        if !forced {
            return Ok(Taking::Ask(taken));
        }
        taken = (holders.into_iter())
            .map(|(object, held)| Taken {
                object,
                kind: kind.named().cloned(),
                count: held.min(n.clone()),
            })
            .collect();
    }
    if !stands(txn, payer, term, &taken)? {
        return Ok(Taking::Unpayable);
    }
    while let Some(at) = taken.iter().position(|row| row.kind.is_none()) {
        let kinds = left(txn, taken[at].object, &taken).ok_or("missing counters")?;
        let all = sum(kinds.iter().map(|(_, held)| held)) == taken[at].count;
        if !all && kinds.len() > 1 {
            return Ok(Taking::Ask(taken));
        }
        let open = taken.remove(at);
        for (kind, held) in kinds {
            take(&mut taken, open.object, kind, held.min(open.count.clone()));
        }
    }
    Ok(Taking::Settled(taken))
}

/// CR 601.2h, 122.1: the question [`next`] stopped at: the permanents, then a
/// kind for each counter off one that has several. None when no answer pays.
pub(in crate::engine) fn request(
    txn: &RulesTxn,
    payer: Payer,
    term: &LockedTerm,
    taken: &[Taken],
) -> Result<Option<Decision<Rules>>, String> {
    let (player, _) = payer;
    if let Some(open) = taken.iter().find(|row| row.kind.is_none()) {
        if !stands(txn, payer, term, taken)? {
            return Ok(None);
        }
        let kinds = left(txn, open.object, taken).ok_or("missing counters")?;
        let candidates: Vec<_> = (kinds.into_iter())
            .map(|(counter, _)| Candidate::CounterKind { counter })
            .collect();
        let reason = Reason::ChooseValue {
            kind: mtg_view::ChooseValueKind::CounterKind,
        };
        return Ok((candidates.len() > 1).then(|| txn.pick(player, reason, candidates, 1, 1)));
    }
    let CostTerm::Counters { put, kind, n, .. } = term else {
        return Err("counter cost term".into());
    };
    if !taken.is_empty() || !payable(txn, payer, term)? {
        return Ok(None);
    }
    let amount = n.fixed().ok_or("an open number of counters")?.clone();
    let action = match put {
        true => CostChoiceAction::PlaceCounters {
            counter: kind.named().cloned().ok_or("counters of no kind")?,
            amount: amount.clone(),
        },
        false => CostChoiceAction::RemoveCounters {
            counter: kind.named().cloned(),
            amount: amount.clone(),
        },
    };
    let (reason, holders) = (
        Reason::ChosenObjectCost { action },
        holders(txn, payer, term)?,
    );
    if !among(term) {
        let eligible = holders.into_iter().map(|(object, _)| object).collect();
        return Ok(Some(txn.pick_objects(player, reason, eligible, 1)));
    }
    let rooms = (holders.into_iter())
        .map(|(object, held)| (Candidate::Object { object }, held.min(amount.clone())));
    Ok(Some(txn.divide_within(
        player,
        reason,
        rooms.collect(),
        amount,
    )))
}

/// `taken` with the answer to [`request`].
pub(in crate::engine) fn answer(
    input: &PendingInput,
    term: &LockedTerm,
    mut taken: Vec<Taken>,
) -> Result<Vec<Taken>, String> {
    let CostTerm::Counters { kind, n, .. } = term else {
        return Err("counter cost term".into());
    };
    if let Some(at) = taken.iter().position(|row| row.kind.is_none()) {
        let Candidate::CounterKind { counter } = input.one()? else {
            return Err("unexpected counter cost selection".into());
        };
        let one = Quantity::from(1);
        let object = taken[at].object;
        taken[at].count.subtract(&one);
        if taken[at].count.is_zero() {
            taken.remove(at);
        }
        take(&mut taken, object, counter.clone(), one);
        return Ok(taken);
    }
    let shares = match among(term) {
        true => input.allocations()?,
        false => vec![(input.one()?, n.fixed().ok_or("an open number")?.clone())],
    };
    (shares.into_iter())
        .filter(|(_, count)| count.is_positive())
        .map(|(candidate, count)| match candidate {
            Candidate::Object { object } => Ok(Taken {
                object: *object,
                kind: kind.named().cloned(),
                count,
            }),
            _ => Err("unexpected counter cost selection".into()),
        })
        .collect()
}

/// The permanents of `taken`, each once, ascending.
pub(in crate::engine) fn objects(taken: &[Taken]) -> Vec<ObjectId> {
    let objects: BTreeSet<_> = taken.iter().map(|row| row.object).collect();
    objects.into_iter().collect()
}
