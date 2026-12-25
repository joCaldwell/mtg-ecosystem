//! Plan ordering and color-switch backtracking for the mana planner.
use super::Work;
use super::planner::{Flow, Makes, Planner, add_mana};
use mtg_contracts::mana_spend::{Kept, spend, spend_keeping};
use mtg_contracts::{Color, ManaCost, Quantity};
use std::collections::{BTreeMap, VecDeque};

/// By the color a pick makes: its places in `chosen` and `plan`, a source of
/// its object that makes another color, and that color.
type Switches = BTreeMap<Color, ((usize, usize), usize, Color)>;

impl Planner<'_> {
    /// CR 605.3a: whoever follows a plan pays each source from all the mana
    /// then floating, by the fixed rule of [`spend`] or, with `keeps`, by that
    /// of [`spend_keeping`]. Where that spends mana set aside, it has to be
    /// made later. Orders the plan that way; false when no order tried still
    /// pays `cost`.
    pub(super) fn settle_order(
        &mut self,
        start: &BTreeMap<Color, Quantity>,
        cost: &ManaCost,
        work: &mut Work,
    ) -> Option<bool> {
        let count = self.flows.len();
        work.charge(count)?;
        if self.follows((0..count).collect(), start, cost, work)? {
            return Some(true);
        }
        if !self.flows.iter().all(|flow| flow.movable) {
            return Some(false);
        }
        work.charge(count * count)?;
        // Each paid source comes as early as it can: after just the free
        // sources whose mana was planned for it.
        let mut order = Vec::with_capacity(count);
        let mut pool = start.clone();
        for (index, flow) in self.flows.iter().enumerate() {
            let Some((_, planned)) = &flow.paid else {
                continue;
            };
            for (color, amount) in planned {
                for prior in (0..index).rev() {
                    if pool.get(color).is_some_and(|mana| mana >= amount) {
                        break;
                    }
                    let made = &self.flows[prior].made;
                    if made.contains_key(color) && !order.contains(&prior) {
                        add_mana(&mut pool, made);
                        order.push(prior);
                    }
                }
                if let Some(mana) = pool.get_mut(color) {
                    mana.subtract(amount);
                }
            }
            add_mana(&mut pool, &flow.made);
            order.push(index);
        }
        let rest: Vec<_> = (0..count).filter(|i| !order.contains(i)).collect();
        order.extend(rest);
        work.charge(count)?;
        self.follows(order, start, cost, work)
    }

    /// CR 605.3b, 608.2h: a count is read as its mana ability resolves, so
    /// each source that counts a departing object moves ahead of every other
    /// sacrifice. False when no order tried still pays `cost`.
    pub(super) fn count_before_departures(
        &mut self,
        start: &BTreeMap<Color, Quantity>,
        cost: &ManaCost,
        work: &mut Work,
    ) -> Option<bool> {
        work.charge(self.flows.len())?;
        let counts = |flow: &Flow| flow.counts_departing;
        let Some(last) = self.flows.iter().rposition(counts) else {
            return Some(true);
        };
        let early = &self.flows[..last];
        if !early.iter().any(|flow| flow.sacrifices) {
            return Some(true);
        }
        // Two that both count and depart would each shrink the other's count.
        if (self.flows.iter())
            .filter(|flow| flow.sacrifices && counts(flow))
            .count()
            > 1
        {
            return Some(false);
        }
        let mut order: Vec<_> = (0..self.flows.len()).collect();
        order[..=last].sort_by_key(|&index| {
            let flow = &self.flows[index];
            (flow.sacrifices, !counts(flow))
        });
        work.charge(order.len())?;
        self.follows(order, start, cost, work)
    }

    /// Whether activating the plan in `order` pays every source's cost and
    /// then `cost`; if so, the plan takes that order.
    fn follows(
        &mut self,
        order: Vec<usize>,
        start: &BTreeMap<Color, Quantity>,
        cost: &ManaCost,
        work: &mut Work,
    ) -> Option<bool> {
        let kept = if self.keeps {
            work.charge(order.len())?;
            let steps = order.iter().map(|&index| {
                let flow = &self.flows[index];
                (flow.paid.as_ref().map(|(cost, _)| cost), &flow.made)
            });
            kept_for(steps, cost, [&self.scoped_mana])
        } else {
            vec![Kept::default(); order.len()]
        };
        let mut pool = start.clone();
        for (&index, kept) in order.iter().zip(&kept) {
            let flow = &self.flows[index];
            if let Some((cost, _)) = &flow.paid {
                let Some(spent) = spend_keeping(cost, &pool, kept) else {
                    return Some(false);
                };
                for (color, amount) in &spent {
                    if let Some(mana) = pool.get_mut(color) {
                        mana.subtract(amount);
                    }
                }
            }
            add_mana(&mut pool, &flow.made);
        }
        add_mana(&mut pool, &self.scoped_mana);
        if spend(cost, &pool).is_none() {
            return Some(false);
        }
        self.plan = order
            .iter()
            .map(|&index| self.plan[index].clone())
            .collect();
        Some(true)
    }

    /// Switches among the picks since `picks` that make the `missing` color, an
    /// augmenting path of a matching, and the color where it ends. `end`: is
    /// one mana less of a color costly (the last resort), `None` if impossible.
    pub(super) fn recolor(
        &self,
        missing: Color,
        picks: usize,
        end: impl Fn(Color) -> Option<bool>,
        mut work: Work,
    ) -> Option<(Switches, Color)> {
        work.charge(self.chosen.len() - picks)?;
        // CR 605.3a: a source's own cost was paid from what came before it,
        // so only the picks after the last such source can change.
        let free: BTreeMap<_, _> = (self.chosen.iter().enumerate().skip(picks).rev())
            .filter(|&(_, &index)| self.sources[index].payer.is_none())
            .zip(self.flows.iter().enumerate().rev())
            .take_while(|(_, (_, flow))| flow.paid.is_none())
            .filter(|&((_, &index), _)| self.sources[index].switchable())
            .map(|((at, &index), (row, _))| (self.sources[index].object_index, (at, row)))
            .collect();
        let (mut found, mut last_resort) = (Switches::new(), None);
        let mut open = VecDeque::from([missing]);
        while let Some(to) = open.pop_front() {
            work.charge(self.sources.len())?;
            for (index, source) in self.sources.iter().enumerate() {
                let Some(&at) = free.get(&source.object_index) else {
                    continue;
                };
                let (picked, flow) = (self.chosen[at.0], &self.flows[at.1]);
                let old = &self.sources[picked];
                // What lands could produce is read as a source is picked.
                let read = matches!(source.makes, Makes::Lands { .. });
                let colors = if read { &flow.colors } else { &source.colors };
                let from = match &old.makes {
                    Makes::Fixed { symbols } => symbols[0],
                    _ => self.plan[at.1].color?,
                };
                if from == missing
                    || found.contains_key(&from)
                    || !colors.contains(&to)
                    || !source.switchable()
                    || (old.taps, old.sacrifices, old.harm, old.scoped)
                        != (source.taps, source.sacrifices, source.harm, source.scoped)
                    || old.helpers != source.helpers
                    || !(picked == index || !read && self.can_use(source))
                {
                    continue;
                }
                found.insert(from, (at, index, to));
                open.push_back(from);
                work.charge(self.sources.len())?;
                match end(from) {
                    Some(false) => return Some((found, from)),
                    Some(true) => last_resort = last_resort.or(Some(from)),
                    None => {}
                }
            }
        }
        last_resort.map(|color| (found, color))
    }

    /// Makes the switches in `found` that lead from `color` to the first.
    pub(super) fn switch(&mut self, found: &Switches, mut color: Color) {
        while let Some(&((chosen, row), index, to)) = found.get(&color) {
            let source = &self.sources[index];
            let fixed = matches!(source.makes, Makes::Fixed { .. });
            let (flow, row) = (&mut self.flows[row], &mut self.plan[row]);
            // CR 106.6: a step's own mana keeps to its pool.
            let pool = if source.scoped {
                &mut self.scoped_mana
            } else {
                flow.made = BTreeMap::from([(to, 1.into())]);
                &mut self.pool
            };
            flow.movable = fixed && !source.sacrifices;
            flow.counts_departing = source.counts_departing;
            row.ability.clone_from(&source.ability);
            row.offer = source.offer;
            row.color = (!fixed).then_some(to);
            row.bundle = source.choose_bundle.then(|| vec![to]);
            self.chosen[chosen] = index;
            pool.entry(color).or_default().subtract(&1.into());
            pool.entry(to).or_default().add(&1.into());
            color = to;
        }
    }
}

/// CR 601.2g-h, 605.3a: the mana to keep while each step's own cost is paid,
/// worked out from the end. `steps` are activations in order, each with that
/// cost and what it makes; `cost` is paid last, by the `scoped` mana too.
pub(super) fn kept_for<'c>(
    steps: impl DoubleEndedIterator<Item = (Option<&'c ManaCost>, &'c BTreeMap<Color, Quantity>)>,
    cost: &ManaCost,
    scoped: impl IntoIterator<Item = &'c BTreeMap<Color, Quantity>>,
) -> Vec<Kept> {
    let make = |later: &mut Kept, made: &BTreeMap<Color, Quantity>| {
        (made.iter()).for_each(|(color, amount)| later.make(*color, amount));
    };
    let mut later = Kept::default();
    later.owe(cost);
    (scoped.into_iter()).for_each(|made| make(&mut later, made));
    let mut kept: Vec<_> = (steps.rev())
        .map(|(own, made)| {
            make(&mut later, made);
            let kept = later.clone();
            own.into_iter().for_each(|own| later.owe(own));
            kept
        })
        .collect();
    kept.reverse();
    kept
}
