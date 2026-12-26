//! CR 118, 601.2f, 608.2h: what a price comes to for one payer, locked as it
//! is offered, and whether they can pay it.
use super::*;
use crate::engine::kir::Task;
use mtg_contracts::kir::{Act, Amount, Cost, PlayerCounterKind, Ref};

/// An amount as the step `task` reads it; a cost no step asks for holds only
/// numbers.
pub(super) fn number(
    txn: &RulesTxn,
    task: Option<&Task>,
    amount: &Amount,
) -> Result<Quantity, String> {
    match (task, amount) {
        (Some(task), amount) => txn.amount(task, amount),
        (None, Amount::Fixed { value }) => Ok(value.clone()),
        _ => Err("a counted number in a cost no effect asks for".into()),
    }
}

/// CR 107.3f, 702.24a: `cost` with `x` for its X (0 until it is known), paid
/// `times` over. `None`: no one can pay so much (CR 118.3).
pub(super) fn lock(
    txn: &RulesTxn,
    task: Option<&Task>,
    cost: &Cost,
    x: Option<&Quantity>,
    times: Option<&Quantity>,
) -> Result<Option<LockedCost>, String> {
    let zero = Quantity::zero();
    let x = x.unwrap_or(&zero);
    let mut locked = LockedCost::default();
    if let Some(price) = &cost.mana {
        let symbols = price.base.colored.len() + price.hybrid.len();
        let most = ManaCost::MAX_REPEATED_COLORED.checked_div(symbols);
        if let (Some(times), Some(most)) = (times, most)
            && times.to_usize().is_none_or(|n| n > most)
        {
            return Ok(None);
        }
        let mut mana = price.base.clone();
        (0..price.xs).for_each(|_| mana.generic.add(x));
        if let Some(plus) = &price.plus {
            mana.generic.add(&number(txn, task, plus)?);
        }
        locked.mana = Some(match times {
            Some(times) => mana.times(times)?,
            None => mana,
        });
    }
    for term in cost.terms.iter() {
        // A total says how much, and the payer how many (CR 701.59a); "all"
        // is as many as there are.
        if term
            .things()
            .is_some_and(|things| things.together.is_some() || things.takes_all())
        {
            locked.terms.push(term.map(|_| Quantity::zero()));
            continue;
        }
        let n = match (term.number(), term.things().map(|things| &things.n)) {
            (Some(n), _) | (_, Some(n)) => {
                let mut value = match n {
                    CostN::X => x.clone(),
                    CostN::Is(amount) => number(txn, task, amount)?,
                    _ => return Err("unsupported number in a price".into()),
                };
                if let Some(times) = times {
                    value.multiply(times);
                }
                value
            }
            _ => Quantity::zero(),
        };
        locked.terms.push(match term {
            CostTerm::Things(things) => CostTerm::Things(things.clone().number(CostN::of(n))),
            term => term.numbered(|_| CostN::Is(n)),
        });
    }
    Ok(Some(locked))
}

/// CR 116.2, 118.3: whether `player` can take a special action with `object`
/// that costs `cost`; its mana may still be made.
pub(in crate::engine) fn can_do(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    cost: &Cost,
) -> Result<bool, String> {
    let Some(locked) = lock(txn, None, cost, None, None)? else {
        return Ok(false);
    };
    // CR 400.2: only the player is told what they can do with their hand.
    for things in locked.terms.iter().filter_map(CostTerm::things) {
        let found = txn.eligible_cost_objects(player, object, things, false)?;
        if found.len() < things.least_count() {
            return Ok(false);
        }
    }
    can_pay(txn, player, Some(object), cost, &locked)
}

/// CR 118.3, 118.12: whether `payer` may be asked for `cost`. Mana says "no"
/// only when nothing could make it. A cost paid from a hand that holds a card
/// is always asked, since only its payer knows whether one fits (CR 402.3).
pub(super) fn can_pay(
    txn: &RulesTxn,
    payer: PlayerId,
    source: Option<ObjectId>,
    cost: &Cost,
    locked: &LockedCost,
) -> Result<bool, String> {
    if let (Some(price), Some(mana)) = (&cost.mana, &locked.mana)
        && !(price.base.colored.is_empty() && price.base.parts.is_empty())
        && !txn.can_pay_for(payer, mana, for_step(txn, payer, mana, cost.prints_x())?)?
        && !(txn.state.rules.objects.values())
            .any(|object| txn.validate_mana_activation(payer, object.id).is_ok())
    {
        return Ok(false);
    }
    for term in locked.terms.iter() {
        let payable = match term {
            CostTerm::Life(CostN::Is(life)) => txn.can_pay_life(payer, life)?,
            CostTerm::Player {
                kind: kind @ PlayerCounterKind::Energy,
                n: CostN::Is(n),
            } => txn.can_pay_counters(payer, *kind, n),
            CostTerm::The {
                act,
                what: Ref::Source,
            } => source.is_some_and(|source| match act {
                Act::Sacrifice => txn.sacrificeable(payer, source),
                Act::Exile => txn.is_battlefield_object(source),
                _ => false,
            }),
            CostTerm::Counters {
                put: false,
                on: On::The(Ref::Source),
                ..
            } => {
                source.is_some_and(|source| txn.check_cost_term(payer, source, None, term).is_ok())
            }
            term if term.takes_counters() => {
                chosen_cost::counters::payable(txn, (payer, source), term)?
            }
            CostTerm::Things(cost) if cost.takes_hand_cards() => {
                let held = (txn.state.rules.objects.values())
                    .filter(|object| object.zone == (Zone::Hand { owner: payer }));
                held.count() >= cost.least_count()
            }
            CostTerm::Things(cost) if let Some(total) = cost.total() => {
                let eligible = txn.eligible_cost_objects(payer, source, cost, false)?;
                !chosen_cost::total_choices(txn, &eligible, total, None)?.is_empty()
            }
            // CR 118.10: no thing pays for two of them.
            CostTerm::Things(cost) => {
                let mut groups = vec![];
                for rival in locked.terms.iter().filter_map(CostTerm::things) {
                    if rival == cost
                        || chosen_cost::rivals(cost, rival) && !rival.takes_hand_cards()
                    {
                        let eligible = txn.eligible_cost_objects(payer, source, rival, false)?;
                        groups.push((eligible, rival.least_count()));
                    }
                }
                chosen_cost::coverable(&groups)
            }
            CostTerm::Top {
                n: CostN::Is(n), ..
            } => super::has_cards_on_top(txn, payer, n),
            _ => return Err("unsupported term in a resolution price".into()),
        };
        if !payable {
            return Ok(false);
        }
    }
    Ok(true)
}

/// CR 106.6, 107.3: mana spent as an effect resolves, for neither a spell nor
/// an ability; `x` when the printed cost has an {X}.
pub(super) fn for_step(
    txn: &RulesTxn,
    payer: PlayerId,
    mana: &ManaCost,
    x: bool,
) -> Result<payments::ManaUse, String> {
    payments::ManaUse::other(txn, payer, payments::CostMarks::of(mana).with_x(x))
}
