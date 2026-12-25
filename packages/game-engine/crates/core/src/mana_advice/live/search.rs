//! Searching, scoring, and sparing mana plans from a prepared planner.
use super::plan::Offers;
use super::{MAX_STEPS, Payment, Picked};
use crate::mana_advice::{
    Flow, Makes, PlannedMana, Planner, Saved, Source, Work, add_mana, kept_for,
};
use mtg_contracts::mana_spend::{Kept, pay_parts, spend};
use mtg_contracts::{CardKind, Color, ManaCost, Quantity};
use mtg_view::{CostPart, CreaturePayer, Debt, ManaEffect, ObjectHandle, Shape, TapPick};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ACTIVATIONS: usize = 32;

/// How many of a plan's sources lose a counter, are sacrificed, do harm, are
/// creatures without mana of their own, are creatures with it, and are
/// neither creature nor land. The lower plan is the better one.
pub(super) type Score = [usize; 6];

pub(super) fn total<'a>(spent: impl Iterator<Item = &'a Score>) -> Score {
    spent.fold(Score::default(), |sum, spent| {
        std::array::from_fn(|at| sum[at] + spent[at])
    })
}

/// One activation or tap of a plan.
#[derive(Clone)]
pub(super) struct Use {
    /// The view index of its permanent.
    pub(super) index: usize,
    /// The offered option and output; none for a tap that pays by itself.
    pub(super) offer: Option<(u32, u32)>,
    /// What it taps besides itself.
    helpers: Vec<usize>,
    /// Its part of the score.
    pub(super) spent: Score,
}

/// A plan that passed every check.
pub(super) struct Found {
    score: Score,
    pub(super) uses: Vec<Use>,
    pub(super) plan: Vec<PlannedMana>,
    pub(super) taps: Vec<TapPick>,
}

/// One plan for the whole payment from `planner`'s present state. `None`
/// inside when it finds none that pays.
pub(super) fn attempt(
    planner: &mut Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    work: &mut Work,
) -> Option<Option<Found>> {
    let shape = &payment.decision.shape;
    let Shape::Pay { cost, .. } = shape else {
        return None;
    };
    let debts = payment.picked.map_or(&[][..], |picked| picked.debts);
    let start = planner.save();
    let mut paid = false;
    // The mana that pays a picked source's own cost is found first; else last,
    // from what the payment leaves.
    let orders: &[bool] = if debts.is_empty() {
        &[true]
    } else {
        &[true, false]
    };
    for debts_first in orders {
        planner.restore(start.clone());
        paid = if *debts_first {
            planner.pay_debts(debts, Some(cost), work)? && planner.plan_after(cost, work)?
        } else {
            planner.plan_before(debts, cost, work)?
        } && planner.plan.len() + offers.picked.len() <= MAX_ACTIVATIONS
            && !planner.chosen.is_empty()
            && follows_picks(planner, payment, offers, work)?;
        if paid {
            break;
        }
    }
    if !paid {
        return Some(None);
    }
    work.charge(planner.plan.len() + planner.taps.len())?;
    if !planner.taps.is_empty() && shape.assign_taps(&planner.taps).is_err() {
        return Some(None);
    }
    let mut uses = vec![];
    for &chosen in &planner.chosen {
        let source = &planner.sources[chosen];
        let index = source.object_index;
        let kind = |index: usize, creature: Option<&CreaturePayer>| {
            let land = (planner.view.objects[index].characteristics.as_ref())
                .is_some_and(|c| c.has_type(CardKind::Land));
            [
                creature == Some(&CreaturePayer::Other),
                creature == Some(&CreaturePayer::Own),
                creature.is_none() && !land,
            ]
        };
        let creature = (offers.creatures.get(&index)).filter(|_| source.converts.is_none());
        let [other, own, neither] = kind(index, creature);
        let costs = [source.removes_counters, source.sacrifices, source.harm];
        let [counters, gone, harm] = costs;
        let mut spent = [counters, gone, harm, other, own, neither].map(usize::from);
        for &helper in source.helpers.iter().filter(|helper| **helper != index) {
            let helper = kind(helper, offers.creatures.get(&helper));
            for (sum, more) in spent[3..].iter_mut().zip(helper) {
                *sum += usize::from(more);
            }
        }
        uses.push(Use {
            index,
            offer: source.offer,
            helpers: source.helpers.clone(),
            spent,
        });
    }
    Some(Some(Found {
        score: total(uses.iter().map(|used| &used.spent)),
        uses,
        plan: planner.plan.clone(),
        taps: planner.taps.clone(),
    }))
}

/// Whether the planner's activations and taps pay after what the seat picked.
fn follows_picks(
    planner: &Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    work: &mut Work,
) -> Option<bool> {
    let Some(Picked { staging, .. }) = payment.picked else {
        return Some(true);
    };
    let count = planner.plan.len() + offers.picked.len();
    work.charge(count * count)?;
    let steps = (planner.plan.iter())
        .map(|row| Some(offers.activation(row.clone())?.into()))
        .collect::<Option<Vec<_>>>()?;
    staging.covers(&steps, &planner.taps)
}

impl Planner<'_> {
    /// Plans `cost` after the activations already planned, which stay first.
    fn plan_after(&mut self, cost: &ManaCost, work: &mut Work) -> Option<bool> {
        let mut plan = std::mem::take(&mut self.plan);
        let mut flows = std::mem::take(&mut self.flows);
        let rest = self.plan_parts(cost, work)?;
        plan.append(&mut self.plan);
        flows.append(&mut self.flows);
        let pool = self.pool.clone();
        let paid = match &rest {
            Some(cost) => {
                self.plan_cost(cost, work)? && self.count_before_departures(&pool, cost, work)?
            }
            None => false,
        };
        let keeps_counts = !flows.iter().any(|flow| flow.sacrifices)
            || !(flows.iter().chain(&self.flows)).any(|flow| flow.counts_departing);
        plan.append(&mut self.plan);
        flows.append(&mut self.flows);
        (self.plan, self.flows) = (plan, flows);
        Some(paid && keeps_counts)
    }

    /// CR 107.4h: pays the parts of `cost` that only some mana pays, from what
    /// floats and then from sources, those whose mana the rest needs least
    /// first; one with a cost of its own comes last (first with
    /// `filters_first`), and only in the careful passes. What is left to plan;
    /// none when a part stays unpaid.
    fn plan_parts(&mut self, cost: &ManaCost, work: &mut Work) -> Option<Option<ManaCost>> {
        let mut rest = cost.clone();
        if rest.parts.is_empty() {
            return Some(Some(rest));
        }
        let mut funds: Vec<_> = self.floating.iter().map(|(_, fund)| fund.clone()).collect();
        for (_, at, amount) in pay_parts(&mut rest, &mut funds) {
            let (scoped, fund) = &self.floating[at];
            let pool = if *scoped {
                &mut self.scoped_mana
            } else {
                &mut self.pool
            };
            let left = pool.get_mut(&fund.color).filter(|left| **left >= amount);
            let Some(left) = left else {
                // A picked source's own cost took it.
                return Some(None);
            };
            left.subtract(&amount);
        }
        let mut skipped = vec![false; self.sources.len()];
        while let Some(part) = rest.parts.first() {
            work.charge(self.sources.len())?;
            let test = CostPart::Only(part.by);
            let most = &part.amount;
            // What a source gives this part and, of the rest, a colored symbol.
            let gives = |source: &Source<'_>| {
                let (mut open, mut symbols) = (most.clone(), rest.colored.clone());
                let mut given = Quantity::zero();
                for mut fund in source.funds() {
                    if test.admits(fund.color, fund.from) {
                        let taken = fund.amount.clone().min(open.clone());
                        open.subtract(&taken);
                        fund.amount.subtract(&taken);
                        given.add(&taken);
                    }
                    while !fund.amount.is_zero()
                        && let Some(at) = symbols.iter().position(|c| *c == fund.color)
                    {
                        symbols.swap_remove(at);
                        fund.amount.subtract(&Quantity::from_u64(1));
                        given.add(&Quantity::from_u64(1));
                    }
                }
                given
            };
            let chosen = (self.sources.iter().enumerate())
                .filter(|(index, source)| {
                    self.open(source)
                        && self.can_use(source)
                        && !skipped[*index]
                        && source.converts.is_none()
                        && source.payer.is_none()
                        && (source.cost.is_none() || self.careful)
                        && source.tap_other.is_none()
                        && source.energy <= self.energy
                        && source
                            .funds()
                            .iter()
                            .any(|fund| test.admits(fund.color, fund.from))
                })
                .min_by_key(|(index, source)| {
                    let needed = source.colors.iter().any(|c| rest.colored.contains(c));
                    (
                        (source.removes_counters, source.sacrifices, source.harm),
                        (
                            source.creature.is_some(),
                            source.creature == Some(CreaturePayer::Other),
                        ),
                        source.cost.is_some() != self.filters_first,
                        source.cost.as_ref().map(|_| Reverse(gives(source))),
                        (needed, source.flex),
                        *index,
                    )
                })
                .map(|(index, _)| index);
            let Some(chosen) = chosen else {
                return Some(None);
            };
            work.charge(self.used.len() + self.sources[chosen].own.len())?;
            let mut paid = None;
            if let Some(own) = self.sources[chosen].cost.clone() {
                work.charge(self.tapped.len() + self.departed.len())?;
                let saved = self.save();
                self.used[self.sources[chosen].object_index] = true;
                self.tap_helpers(chosen);
                let spent = self.pay_nested(&own, &Kept::default(), work)?;
                let Some(spent) = spent.filter(|_| self.can_use(&self.sources[chosen])) else {
                    self.restore(saved);
                    skipped[chosen] = true;
                    continue;
                };
                paid = Some((own, spent));
            }
            self.tap_helpers(chosen);
            let source = &self.sources[chosen];
            let mut funds = source.funds();
            pay_parts(&mut rest, &mut funds);
            let mut left = BTreeMap::<Color, Quantity>::new();
            for fund in funds.into_iter().filter(|fund| !fund.amount.is_zero()) {
                left.entry(fund.color).or_default().add(&fund.amount);
            }
            self.energy.subtract(&source.energy);
            self.used[source.object_index] = true;
            self.tapped[source.object_index] |= source.taps;
            if source.sacrifices {
                self.departed.insert(source.object_index);
            }
            self.counters_removed |= source.removes_counters;
            let pool = if source.scoped {
                &mut self.scoped_mana
            } else {
                &mut self.pool
            };
            add_mana(pool, &left);
            self.chosen.push(chosen);
            self.flows.push(Flow {
                paid,
                made: if source.scoped { BTreeMap::new() } else { left },
                colors: source.colors.clone(),
                movable: false,
                sacrifices: source.sacrifices,
                counts_departing: source.counts_departing,
            });
            self.plan.push(PlannedMana {
                source: source.handle.clone(),
                ability: source.ability.clone(),
                offer: source.offer,
                tap_other: None,
                color: None,
                bundle: None,
                hybrid: source.hybrid.clone(),
            });
        }
        Some(Some(rest))
    }

    /// Pays the own costs of picked sources, the newest first, each with what
    /// is made for it. When the `outer` cost is still to pay, also with what
    /// the ones before it make, less what the rest needs.
    fn pay_debts(
        &mut self,
        debts: &[Debt],
        outer: Option<&ManaCost>,
        work: &mut Work,
    ) -> Option<bool> {
        self.holds = false;
        let mut kept = vec![Kept::default(); debts.len()];
        if let Some(cost) = outer.filter(|_| !debts.is_empty()) {
            work.charge(debts.len())?;
            let none = BTreeMap::new();
            // Restricted mana pays only the outer cost.
            let steps = debts.iter().map(|debt| {
                let made = if debt.restricted { &none } else { &debt.made };
                (Some(&debt.cost), made)
            });
            let restricted = debts.iter().filter(|debt| debt.restricted);
            let scoped = [&self.scoped_mana].into_iter();
            kept = kept_for(steps, cost, scoped.chain(restricted.map(|debt| &debt.made)));
        }
        for (debt, kept) in debts.iter().zip(&kept) {
            if self.pay_nested(&debt.cost, kept, work)?.is_none() {
                return Some(false);
            }
            if outer.is_some() {
                self.credit(debt);
            }
        }
        Some(true)
    }

    fn credit(&mut self, debt: &Debt) {
        let pool = if debt.restricted {
            &mut self.scoped_mana
        } else {
            &mut self.pool
        };
        add_mana(pool, &debt.made);
    }

    /// Plans `cost` with the mana that `debts` will make, then pays their own
    /// costs with other mana, whose activations come first.
    fn plan_before(&mut self, debts: &[Debt], cost: &ManaCost, work: &mut Work) -> Option<bool> {
        debts.iter().for_each(|debt| self.credit(debt));
        if !self.plan_after(cost, work)? {
            return Some(false);
        }
        let mut whole = self.pool.clone();
        add_mana(&mut whole, &self.scoped_mana);
        let Some(mut spent) = spend(cost, &whole) else {
            return Some(false);
        };
        for (color, scoped) in &self.scoped_mana {
            if let Some(spent) = spent.get_mut(color) {
                spent.subtract(&scoped.clone().min(spent.clone()));
            }
        }
        let unmade = (debts.iter()).filter(|debt| !debt.restricted);
        for taken in [&spent].into_iter().chain(unmade.map(|debt| &debt.made)) {
            for (color, amount) in taken {
                if let Some(mana) = self.pool.get_mut(color) {
                    let amount = amount.clone().min(mana.clone());
                    mana.subtract(&amount);
                }
            }
        }
        let outer = self.plan.len();
        if !self.pay_debts(debts, None, work)? {
            return Some(false);
        }
        let mut flows = self.flows.iter();
        let counts = flows.any(|flow| flow.counts_departing);
        let leaves = self.flows[outer..].iter().any(|flow| flow.sacrifices);
        self.plan.rotate_left(outer);
        self.flows.rotate_left(outer);
        Some(!(counts && leaves))
    }
}

/// The best plan among `first` and others that leave creatures out. One pass
/// of the planner never drops a source it picked, so whole plans are compared.
/// With no plan that the viewer's life covers, the source that costs the most
/// life is left out until one is. The others are then tried again without the
/// options that cost life, and there may be no plan.
/// Every other plan shares one more allowance of work; when that runs out,
/// the best so far stands. A wide board uses it all up, so each pass first
/// makes one plan that takes sources by creature class. That plan has its own
/// allowance and is only compared at the end: the search goes on from its best
/// plan, and from this one it can end at a worse plan.
pub(super) fn spare(
    planner: &mut Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    start: &Saved,
    first: Option<Found>,
) -> Option<Found> {
    let mut best = first;
    let mut by_class = None::<Found>;
    // A source that gives more than one mana may stand for two others.
    let several = planner.sources.iter().any(Source::makes_several);
    let size = |found: &Found| if several { found.plan.len() } else { 0 };
    let rank = |found: &Found| (found.score, size(found));
    if (best.as_ref()).is_some_and(|best| best.score == Score::default() && size(best) < 2) {
        return best;
    }
    let mut work = Work {
        remaining: Some(MAX_STEPS),
    };
    planner.careful = true;
    let mut class_work = Work {
        remaining: Some(MAX_STEPS),
    };
    let without = |planner: &mut Planner<'_>, out: &BTreeSet<usize>, work: &mut Work| {
        work.charge(planner.used.len() + out.len())?;
        planner.restore(start.clone());
        for &index in out {
            planner.used[index] = true;
        }
        let Some(found) = attempt(planner, payment, offers, work)? else {
            planner.chosen.clear();
            return Some(None);
        };
        Some(life_covers(payment, offers, &found.plan)?.then_some(found))
    };
    // The source that costs the most life in the plan just made, if any does.
    // An amount that isn't fixed is the most.
    let dearest = |planner: &Planner<'_>| {
        let costs = planner.chosen.iter().filter_map(|&chosen| {
            let source = &planner.sources[chosen];
            let cost = life_cost(offers, source.handle, source.offer?.0);
            (cost != Some(Quantity::zero())).then_some((source.object_index, cost))
        });
        costs
            .min_by_key(|(index, cost)| (cost.is_some(), Reverse(cost.clone()), *index))
            .map(|(index, _)| index)
    };
    let creatures = &offers.creatures;
    let other = |index: &usize| creatures[index] == CreaturePayer::Other;
    let mut outs = vec![
        creatures.keys().copied().collect::<BTreeSet<_>>(),
        creatures.keys().copied().filter(other).collect(),
        BTreeSet::new(),
    ];
    outs.dedup();
    let mut left_out = BTreeSet::new();
    let passes: &[bool] = if best.is_some() {
        &[true]
    } else {
        &[true, false]
    };
    'search: for &life in passes {
        if !life {
            let free = |source: &Source<'_>| {
                (source.offer).is_none_or(|(option, _)| {
                    life_cost(offers, source.handle, option).is_some_and(|cost| cost.is_zero())
                })
            };
            // This moves the indexes in `chosen`, so `start` must hold none.
            planner.sources.retain(free);
        }
        if !creatures.is_empty() {
            planner.by_class = true;
            let found = without(planner, &BTreeSet::new(), &mut class_work);
            planner.by_class = false;
            by_class = (by_class.into_iter().chain(found.flatten())).min_by_key(rank);
        }
        for out in &outs {
            let Some(found) = without(planner, out, &mut work) else {
                break 'search;
            };
            let better = |found: &Found| best.as_ref().is_none_or(|best| rank(found) < rank(best));
            if let Some(found) = found.filter(better) {
                (best, left_out) = (Some(found), out.clone());
            }
        }
        let mut out = BTreeSet::new();
        while life
            && best.is_none()
            && let Some(index) = dearest(planner)
        {
            out.insert(index);
            let Some(found) = without(planner, &out, &mut work) else {
                break;
            };
            (best, left_out) = (found, out.clone());
        }
        let mut tried = BTreeSet::new();
        while let Some((least, next)) = best.as_ref().and_then(|best| {
            let next = (best.uses.iter().map(|used| used.index))
                .filter(|index| creatures.contains_key(index) && !tried.contains(index))
                .min_by_key(|index| (!other(index), *index))?;
            Some((rank(best), next))
        }) {
            tried.insert(next);
            let mut out = left_out.clone();
            out.insert(next);
            let Some(found) = without(planner, &out, &mut work) else {
                break 'search;
            };
            if let Some(found) = found.filter(|found| rank(found) <= least) {
                (best, left_out) = (Some(found), out);
            }
        }
    }
    let mut best = (best.into_iter().chain(by_class)).min_by_key(rank);
    // The planner takes one source at a time, so it can come to one that costs
    // more than mana, or to none, though others pay together.
    let costly = |found: &Found| found.score[..3].iter().any(|count| *count > 0);
    if best.as_ref().is_none_or(costly) {
        let shunned: [fn(&Source<'_>) -> bool; 2] =
            [|s| s.costly(), |s| s.sacrifices || s.removes_counters];
        // What a filter land needs may be what pays a part by itself.
        let shape = &payment.decision.shape;
        let in_parts = matches!(shape, Shape::Pay { cost, .. } if !cost.parts.is_empty());
        let orders: &[bool] = if in_parts { &[false, true] } else { &[false] };
        let passes = shunned
            .into_iter()
            .flat_map(|shuns| orders.iter().map(move |first| (shuns, *first)));
        for (shuns, filters_first) in passes {
            (planner.shuns, planner.filters_first) = (shuns, filters_first);
            // One that runs out of work says nothing about the next.
            let mut work = Work {
                remaining: Some(MAX_STEPS),
            };
            let found = without(planner, &BTreeSet::new(), &mut work);
            best = (best.into_iter().chain(found.flatten())).min_by_key(rank);
        }
    }
    best
}

/// CR 605.3a: `found`, or a plan that pays through sources with a cost of
/// their own, when `found` leaves such a source nothing to pay it with and the
/// other leaves more mana. It gives up nothing else that `found` keeps.
pub(super) fn feed_filters(
    planner: &mut Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    start: &Saved,
    found: Found,
) -> Found {
    // The mana that what `found` leaves can still make, and whether a source
    // stays that it can't pay for.
    let left = |planner: &Planner<'_>, found: &Found| {
        let mut used = start.used.clone();
        for row in &found.uses {
            used[row.index] = true;
            row.helpers.iter().for_each(|helper| used[*helper] = true);
        }
        let mut made = BTreeMap::<usize, (Quantity, Quantity)>::new();
        for source in &planner.sources {
            let Makes::Fixed { symbols } = &source.makes else {
                continue;
            };
            if used[source.object_index]
                || source.helpers.iter().any(|helper| used[*helper])
                || source.scoped
                || source.sacrifices
                || source.removes_counters
                || source.converts.is_some()
            {
                continue;
            }
            let own = (source.cost.as_ref()).map_or_else(Quantity::zero, ManaCost::total);
            let row = (own, Quantity::from(symbols.len() as i64));
            let best = made.entry(source.object_index).or_insert(row.clone());
            if (&row.0, Reverse(&row.1)) < (&best.0, Reverse(&best.1)) {
                *best = row;
            }
        }
        let mut made: Vec<_> = made.into_values().collect();
        made.sort_unstable();
        let mut sum = Quantity::zero();
        for (own, output) in made {
            if own > sum {
                return (sum, true);
            }
            sum.subtract(&own);
            sum.add(&output);
        }
        (sum, false)
    };
    let (kept, stranded) = left(planner, &found);
    if !stranded {
        return found;
    }
    planner.shuns = |_| false;
    planner.filters_first = false;
    (planner.careful, planner.by_class, planner.feeds) = (true, true, true);
    planner.restore(start.clone());
    let mut work = Work {
        remaining: Some(MAX_STEPS),
    };
    let fed = attempt(planner, payment, offers, &mut work).flatten();
    let better = |fed: &Found| {
        fed.score[..5] <= found.score[..5]
            && left(planner, fed).0 > kept
            && life_covers(payment, offers, &fed.plan) == Some(true)
    };
    fed.filter(better).unwrap_or(found)
}

/// The life and damage that one offered option of `source` costs. `None`
/// when that amount isn't fixed.
fn life_cost(offers: &Offers<'_>, source: &ObjectHandle, option: u32) -> Option<Quantity> {
    let mut cost = Quantity::zero();
    for effect in &offers
        .sources
        .get(&source.0)?
        .options
        .get(option as usize)?
        .effects
    {
        if let ManaEffect::Damage { amount } | ManaEffect::Life { amount } = effect {
            cost.add(amount.as_ref()?);
        }
    }
    Some(cost)
}

/// Whether the viewer's life covers all the life and damage that `plan` and
/// the payment itself cost, so that no order of them stops short (CR 119.4).
/// The seat chose the payment's own life, so that may be all of it; a source
/// that costs any must leave some (CR 704.5a), also after the damage that
/// earlier taps have coming.
pub(super) fn life_covers(
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    plan: &[PlannedMana],
) -> Option<bool> {
    let Shape::Pay {
        life, damage_due, ..
    } = &payment.decision.shape
    else {
        return None;
    };
    let mut due = life.clone().unwrap_or_default();
    // What the seat's own picks cost is its choice, as the payment's life is.
    let mut known = true;
    for (source, option) in &offers.picked {
        match life_cost(offers, source, *option) {
            Some(cost) => due.add(&cost),
            None => known = false,
        }
    }
    let mut sources = Quantity::zero();
    for row in plan {
        let Some(cost) = life_cost(offers, &row.source, row.offer?.0) else {
            return Some(false);
        };
        sources.add(&cost);
    }
    due.add(&sources);
    let view = payment.view;
    let you = (view.players.iter()).find(|player| player.player == view.viewer)?;
    if sources.is_zero() {
        return Some(due.is_zero() || you.life >= due);
    }
    match damage_due {
        None => {}
        Some(ManaEffect::Damage {
            amount: Some(amount),
        }) => due.add(amount),
        Some(_) => known = false,
    }
    Some(known && you.life > due)
}
