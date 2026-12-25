//! Fitting seat picks, tracking taken objects, and splitting staged step mana into lots.
use super::run::{Due, Waiting};
use super::{
    AskedMana, ManaUse, Named, PickedMana, PlannedMana, Production, ReservePick, Staging, made_by,
};
use crate::pay_reads::stricter;
use crate::pay_split::{For, Lot, Reach, SourceUse, give_part, pay_own, take_part};
use crate::{
    Candidate, CostPart, ManaEffect, ManaOption, ObjectHandle, TakeLimit, TapPick, VisibleMana,
};
use mtg_contracts::mana_spend::Kept;
use mtg_contracts::{Color, ManaCost, Quantity, SourceMarks};
use std::collections::BTreeSet;

/// What staged steps do to the objects picked for their costs, and to their
/// own sources.
#[derive(Default)]
pub(super) struct Taken<'a> {
    pub(super) gone: BTreeSet<&'a str>,
    pub(super) tapped: BTreeSet<&'a str>,
    /// The candidates picked for the steps' costs.
    pub(super) picked: BTreeSet<u32>,
    /// What the rest of the payment needs, if a step picked.
    pub(super) limit: Option<&'a TakeLimit>,
}

impl Taken<'_> {
    /// Whether activating `option` of `source` still has its source.
    pub(super) fn leaves(&self, source: &ObjectHandle, option: &ManaOption) -> bool {
        let source = source.0.as_str();
        !self.gone.contains(source) && !(option.taps && self.tapped.contains(source))
    }

    /// Whether `object` can no longer pay what `limit` keeps it for.
    fn uses_up(&self, limit: &TakeLimit, object: &str) -> bool {
        self.gone.contains(object) || limit.tapped && self.tapped.contains(object)
    }
}

/// The seat's picks, each fitted to the part it pays.
#[derive(Clone, Debug)]
pub(super) struct Picks {
    /// The reserve, with picked mana set aside.
    pub(super) reserve: Vec<Lot>,
    /// By planned step: the units picks take, as (color, use, count).
    pub(super) steps: Vec<Vec<(Color, For, Quantity)>>,
    /// The payment's cost that no tap pays.
    pub(super) whole: ManaCost,
    /// The payment's cost, and the owed symbols, that no pick or tap pays.
    pub(super) cost: ManaCost,
    pub(super) owed: ManaCost,
}

impl Picks {
    /// Leaves out of `units` what picks of step `at` take already.
    fn leave_out(&self, at: usize, units: &mut Vec<Color>) {
        for (color, _, amount) in &self.steps[at] {
            let mut due = amount.clone();
            units.retain(|unit| {
                let taken = unit == color && due.is_positive();
                if taken {
                    due.subtract(&1.into());
                }
                !taken
            });
        }
    }

    /// The mana to keep at the end of a plan that pays `cost`: its colored
    /// symbols that no pick pays, nor restricted `made` or reserve mana,
    /// which pays no source's own cost.
    pub(super) fn kept(&self, due: &Due<'_>, made: &[Option<Waiting>], reach: Reach) -> Kept {
        let Due { cost, strict } = *due;
        let mut due = cost.clone();
        let steps = (self.steps.iter().flatten()).map(|(_, pick, amount)| (pick, amount));
        let reserve =
            (self.reserve.iter()).filter_map(|lot| Some((lot.pick.as_ref()?, &lot.amount)));
        for (pick, amount) in steps.chain(reserve) {
            if let For::Part { slot, .. } = pick {
                take_part(&mut due, *slot, amount);
            }
        }
        let mut kept = Kept::default();
        kept.owe(&stricter(&due, strict).unwrap_or(due));
        let reserve = self.reserve.iter().filter(|_| reach != Reach::Made);
        let made = made.iter().flatten().flat_map(|step| &step.lots);
        for lot in reserve.chain(made) {
            if lot.ruled && lot.spendable && lot.pick.is_none() {
                kept.make(lot.color, &lot.amount);
            }
        }
        kept
    }

    /// Fits up to `amount` mana of `color` to the owed symbol `part`: the
    /// part of the cost it pays, and how much fits.
    fn place(
        &mut self,
        staging: &Staging<'_>,
        part: CostPart,
        (color, from): (Color, SourceMarks),
        amount: &Quantity,
    ) -> (For, Quantity) {
        let slot = staging.slot(part);
        let mut amount = amount.clone();
        if !slot.admits(color, from) {
            amount = Quantity::zero();
        }
        let amount = take_part(&mut self.owed, part, &amount);
        (
            For::Part { slot, label: part },
            take_part(&mut self.cost, slot, &amount),
        )
    }
}

impl<'a> Staging<'a> {
    /// CR 118.3, 601.2h: what the staged steps take, in order. None when a
    /// pick isn't offered, or an earlier step took what a later one needs.
    pub(super) fn all_taken(&self) -> Option<Taken<'a>> {
        let mut taken = Taken::default();
        let mut waiting = vec![];
        for step in self.staged {
            let made = self.production(step)?;
            if !taken.leaves(&step.source, made.option) {
                return None;
            }
            // A cost of its own is paid by later steps, before its pick.
            let waits = made.cost.as_ref().is_some_and(|cost| !cost.is_zero());
            if !waits {
                self.take(&mut taken, step, &made)?;
            }
            let source = step.source.0.as_str();
            if made.option.taps {
                taken.tapped.insert(source);
            }
            if made.option.effects.iter().any(ManaEffect::takes_source) {
                taken.gone.insert(source);
            }
            if waits {
                waiting.push((step, made));
            }
        }
        for (step, made) in waiting {
            self.take(&mut taken, step, &made)?;
        }
        let kept = |limit| self.room(&taken, limit, None).is_some();
        taken.limit.is_none_or(kept).then_some(taken)
    }

    /// Adds what `step` picked for its cost to `taken`, if it can still have it.
    fn take(
        &self,
        taken: &mut Taken<'a>,
        step: &'a PlannedMana,
        made: &Production<'a>,
    ) -> Option<()> {
        if step.takes.is_empty() {
            return Some(());
        }
        let offer = made.option.takes.as_ref()?;
        let picks = (step.takes.iter())
            .map(|object| self.object_row(object))
            .collect::<Option<Vec<_>>>()?;
        let objects = || step.takes.iter().map(|object| object.0.as_str());
        let used = |object| {
            taken.gone.contains(object) || made.taps_another() && taken.tapped.contains(object)
        };
        if !offer.admits(&picks) || objects().any(used) {
            return None;
        }
        taken.picked.extend(picks);
        taken.limit = taken.limit.or(offer.limit.as_ref());
        if made.gives_up_another() {
            taken.gone.extend(objects());
        } else if made.taps_another() {
            taken.tapped.extend(objects());
        }
        Some(())
    }

    /// The candidate that is `object` itself.
    fn object_row(&self, object: &ObjectHandle) -> Option<u32> {
        (0u32..)
            .zip(&self.decision.candidates)
            .find_map(|(at, row)| {
                matches!(row, Candidate::Object { object: other } if other == object).then_some(at)
            })
    }

    /// The object that candidate `at` is.
    fn object_at(&self, at: u32) -> Option<&'a str> {
        match self.decision.candidates.get(at as usize)? {
            Candidate::Object { object } => Some(object.0.as_str()),
            _ => None,
        }
    }

    /// How many more of its objects `limit` lets go after `taken` and
    /// `source`. None when those are too many already.
    fn room(&self, taken: &Taken<'_>, limit: &TakeLimit, source: Option<&str>) -> Option<usize> {
        let used = (limit.among.iter())
            .filter_map(|at| self.object_at(*at))
            .filter(|object| taken.uses_up(limit, object) || source == Some(*object));
        (limit.most as usize).checked_sub(used.count())
    }

    /// Whether the staged steps leave enough for the cost of `option` of `source`.
    pub(super) fn takes_left(&self, source: &ObjectHandle, option: &ManaOption) -> bool {
        let taken = &self.taken;
        let offer = option.takes.as_ref();
        let limit = (offer.and_then(|offer| offer.limit.as_ref())).or(taken.limit);
        let gives_up = option.effects.iter().any(ManaEffect::takes_source);
        let own = |limit: &TakeLimit| {
            (gives_up || limit.tapped && option.taps).then_some(source.0.as_str())
        };
        let room = match limit.map(|limit| self.room(taken, limit, own(limit))) {
            Some(None) => return false,
            Some(Some(room)) => room,
            None => usize::MAX,
        };
        let Some(offer) = offer else {
            return true;
        };
        let taps = option.effects.contains(&ManaEffect::TapOther);
        let free = |at: &&u32| {
            self.object_at(**at).is_some_and(|object| {
                !taken.gone.contains(object) && !(taps && taken.tapped.contains(object))
            })
        };
        // One used up before is no further loss to the rest of the payment.
        let counts = |at: &u32| {
            limit.is_some_and(|limit| {
                (limit.tapped || !taps)
                    && limit.among.contains(at)
                    && (self.object_at(*at)).is_some_and(|object| {
                        !taken.uses_up(limit, object) && own(limit) != Some(object)
                    })
            })
        };
        let (shared, own): (Vec<u32>, Vec<u32>) =
            offer.from.iter().filter(free).copied().partition(counts);
        own.len() + shared.len().min(room) >= offer.count as usize
    }

    /// Fits each pick to the cost left without the taps in `back` and with
    /// `taps`, or none when one doesn't fit: first the picks for a color,
    /// then those for generic mana.
    pub(super) fn fit(
        &self,
        plan: &[PlannedMana],
        back: &[TapPick],
        taps: &[TapPick],
        reserve: &[ReservePick],
    ) -> Option<Picks> {
        let mut picks = Picks {
            reserve: Lot::reserve(self.pool),
            steps: vec![vec![]; plan.len()],
            whole: self.cost.clone(),
            cost: self.cost.clone(),
            owed: self.owed.clone(),
        };
        let slot = |part| match part {
            _ if self.any_symbol => CostPart::Generic,
            part => part,
        };
        for tap in back {
            let part = tap.pay?.symbol;
            give_part(&mut picks.owed, part);
            give_part(&mut picks.cost, slot(part));
        }
        for tap in taps {
            let part = tap.pay?.symbol;
            take_part(&mut picks.owed, part, &1.into());
            take_part(&mut picks.cost, slot(part), &1.into());
        }
        picks.whole = picks.cost.clone();
        let mut own_costs = OwnDue::default();
        let sources = reserve.iter().map(|pick| Some(&pick.pays));
        if (sources.chain(plan.iter().map(|step| step.pays.as_ref())))
            .any(|pays| matches!(pays, Some(ManaUse::Source { .. })))
        {
            for (at, step) in plan.iter().enumerate() {
                if let Some(cost) = self.production(step)?.cost {
                    own_costs.0.push((at, source_use(plan, at), cost));
                }
            }
        }
        for generic in [false, true] {
            for pick in reserve {
                let PickedMana::Pool { group } = &pick.mana else {
                    continue;
                };
                let mana = self.pool.0.get(*group as usize)?;
                if !pick.amount.is_positive() {
                    return None;
                }
                let taken = match &pick.pays {
                    ManaUse::Part { part } if (*part == CostPart::Generic) == generic => {
                        let fund = mana.fund();
                        vec![picks.place(self, *part, (fund.color, fund.from), &pick.amount)]
                    }
                    ManaUse::Source { .. } if mana.rule.is_some() => return None,
                    ManaUse::Source { source } if !generic => {
                        own_costs.pay(source, None, mana.color, &pick.amount)
                    }
                    _ => continue,
                };
                let mut fits = Quantity::zero();
                for (pick_for, amount) in taken {
                    fits.add(&amount);
                    if !amount.is_zero()
                        && !Lot::set_aside(&mut picks.reserve, &mana.key, &pick_for, &amount)
                    {
                        return None;
                    }
                }
                if fits != pick.amount {
                    return None;
                }
            }
            // Before the steps: one picked since takes only what these leave.
            for pick in reserve.iter().filter(|p| p.pays.is_generic() == generic) {
                if let PickedMana::Spare { source, color } = &pick.mana {
                    self.fit_spare(plan, &mut picks, &mut own_costs, (source, *color), pick)?;
                }
            }
            for (at, step) in plan.iter().enumerate() {
                let Some(pays) = (step.pays.as_ref()).filter(|p| p.is_generic() == generic) else {
                    continue;
                };
                let production = self.production(step)?;
                let mut units = self.pickable(plan, at, &production)?;
                picks.leave_out(at, &mut units);
                let part = match pays {
                    ManaUse::Part { part } => *part,
                    ManaUse::Source { source } => {
                        if production.option.restricted {
                            return None;
                        }
                        // Its own symbols first, then what the payment's
                        // symbols don't need.
                        units.sort_by_key(|unit| {
                            let own = own_costs.asks(source, at, *unit);
                            (!own, picks.cost.colored.contains(unit))
                        });
                        let before = picks.steps[at].len();
                        for color in units {
                            let taken = own_costs.pay(source, Some(at), color, &1.into());
                            let taken = taken.into_iter().map(|(own, amount)| (color, own, amount));
                            picks.steps[at].extend(taken);
                        }
                        if picks.steps[at].len() == before {
                            return None;
                        }
                        continue;
                    }
                };
                match part {
                    CostPart::Color(_) => {
                        // Any unit may pay a symbol of any kind: its own color
                        // first, then one that no other symbol needs.
                        let strict = self.slot(part) == part;
                        units.sort_by_key(|unit| {
                            let own = CostPart::Color(*unit) == part;
                            (!own, picks.cost.colored.contains(unit))
                        });
                        units.truncate(1);
                        units.retain(|unit| !strict || CostPart::Color(*unit) == part);
                    }
                    CostPart::Generic | CostPart::Only(_) => {
                        if self.slot(part) != CostPart::Generic {
                            units = production.mana.to_vec();
                            picks.leave_out(at, &mut units);
                        }
                        units.sort_by_key(|unit| picks.cost.colored.contains(unit));
                    }
                }
                let mut taken = vec![];
                for color in units {
                    let unit = (color, production.from());
                    let (pick_for, fits) = picks.place(self, part, unit, &1.into());
                    if !fits.is_zero() {
                        taken.push((color, pick_for, fits));
                    }
                }
                if taken.is_empty() {
                    return None;
                }
                picks.steps[at].extend(taken);
            }
        }
        Some(picks)
    }

    /// Fits a pick of the mana that `source` makes beyond its own pick, which
    /// keeps a unit that can pay for it.
    fn fit_spare(
        &self,
        plan: &[PlannedMana],
        picks: &mut Picks,
        own_costs: &mut OwnDue,
        (source, color): (&ObjectHandle, Color),
        pick: &ReservePick,
    ) -> Option<()> {
        let mut due = pick.amount.clone();
        if !due.is_positive() {
            return None;
        }
        for (at, step) in plan.iter().enumerate() {
            if step.source != *source {
                continue;
            }
            let production = self.production(step)?;
            let mut units = self.pickable(plan, at, &production)?;
            picks.leave_out(at, &mut units);
            let mut spare = units.iter().filter(|unit| **unit == color).count();
            // Its own pick, if it has one, is fitted already only if it is for
            // a symbol and this one for generic mana.
            let own = step.pays.as_ref();
            if let Some(pays) = own.filter(|own| own.is_generic() || !pick.pays.is_generic()) {
                let only = matches!(pays, ManaUse::Part { part }
                    if self.slot(*part) == CostPart::Color(color));
                spare -= usize::from(spare > 0 && (only || spare == units.len()));
            }
            let amount = Quantity::from(i64::try_from(spare).ok()?).min(due.clone());
            if !amount.is_positive() {
                continue;
            }
            let taken = match &pick.pays {
                ManaUse::Part { part } => {
                    vec![picks.place(self, *part, (color, production.from()), &amount)]
                }
                ManaUse::Source { .. } if production.option.restricted => return None,
                ManaUse::Source { source } => own_costs.pay(source, Some(at), color, &amount),
            };
            for (pick_for, fits) in taken.into_iter().filter(|(_, fits)| !fits.is_zero()) {
                due.subtract(&fits);
                picks.steps[at].push((color, pick_for, fits));
            }
        }
        due.is_zero().then_some(())
    }

    /// The mana of `plan[at]` that a pick may take; none when this payment
    /// can't spend it.
    fn pickable(
        &self,
        plan: &[PlannedMana],
        at: usize,
        production: &Production<'a>,
    ) -> Option<Vec<Color>> {
        if !production.spendable() {
            return None;
        }
        // The kind of what is added to restricted mana isn't known.
        Some(if production.option.restricted {
            production.mana.to_vec()
        } else {
            self.units(plan, at, production).0.to_vec()
        })
    }

    /// The mana `plan[at]` surely makes, and what the seat is asked the color
    /// of: its listed output alone once the plan may have given up a
    /// permanent that adds to it.
    pub(super) fn units(
        &self,
        plan: &[PlannedMana],
        at: usize,
        production: &Production<'a>,
    ) -> (&'a [Color], &'a [AskedMana]) {
        // A source that may wait for its own cost can make its mana last.
        let before = if production.cost.is_some() {
            plan.len()
        } else {
            at + 1
        };
        let gives_up = |step| (self.production(step)).is_some_and(|made| made.gives_up_another());
        if plan[..before].iter().any(gives_up) {
            (production.mana, &[])
        } else {
            (production.made, production.asked)
        }
    }

    /// The mana `plan[at]` makes, split by what its pick takes.
    pub(super) fn step_lots(
        &self,
        plan: &[PlannedMana],
        at: usize,
        picks: &Picks,
        named: &Named,
    ) -> Option<(Production<'a>, Vec<Lot>)> {
        let production = self.production(&plan[at])?;
        let option = production.option;
        let mut lots: Vec<Lot> = vec![];
        let (symbols, asked) = self.units(plan, at, &production);
        for (color, from) in made_by(symbols, production.mana, production.from()) {
            let same = |lot: &&mut Lot| (lot.color, lot.from) == (color, from);
            if let Some(lot) = lots.iter_mut().find(same) {
                lot.amount.add(&1.into());
                continue;
            }
            lots.push(Lot {
                reserve: false,
                source: Some(plan[at].source.clone()),
                group: None,
                key: if from == production.from() {
                    option.key(color)
                } else {
                    VisibleMana::plain_key(color)
                },
                from,
                ruled: option.restricted,
                spendable: !option.restricted || option.eligible,
                color,
                asked: false,
                amount: 1.into(),
                pick: None,
                spare: false,
            });
        }
        for (color, pick, amount) in picks.steps.get(at).into_iter().flatten() {
            let fits = |lot: &Lot| match pick {
                For::Part { slot, .. } => slot.admits(lot.color, lot.from),
                For::Own(_) => true,
            };
            let free = |lot: &&mut Lot| lot.color == *color && lot.pick.is_none() && fits(lot);
            let Some(lot) = lots.iter_mut().find(free) else {
                continue;
            };
            // A later step may cut what the source surely makes.
            let amount = &lot.amount.clone().min(amount.clone());
            if amount.is_zero() {
                continue;
            }
            lot.amount.subtract(amount);
            let picked = Lot {
                amount: amount.clone(),
                pick: Some(pick.clone()),
                ..lot.clone()
            };
            let same = |lot: &&mut Lot| {
                (lot.color, lot.from) == (*color, picked.from) && lot.pick.as_ref() == Some(pick)
            };
            match lots.iter_mut().find(same) {
                Some(lot) => lot.amount.add(amount),
                None => lots.push(picked),
            }
        }
        if self.by_hand() && picks.steps.get(at).is_some_and(|taken| !taken.is_empty()) {
            for lot in lots.iter_mut().filter(|lot| lot.pick.is_none()) {
                lot.spare = true;
            }
        }
        // No pick takes mana before its color is known.
        lots.extend(asked.iter().enumerate().map(|(which, asked)| {
            let named = named.get(&(at, which));
            let color = *named.unwrap_or(&asked.plain(&self.wanted));
            Lot {
                reserve: false,
                source: Some(plan[at].source.clone()),
                group: None,
                key: VisibleMana::plain_key(color),
                ruled: false,
                spendable: true,
                color,
                from: SourceMarks::NONE,
                asked: named.is_none(),
                amount: 1.into(),
                pick: None,
                spare: false,
            }
        }));
        Some((production, lots))
    }
}

/// The source of `plan[at]`, and how often the plan used it before.
pub(super) fn source_use(plan: &[PlannedMana], at: usize) -> SourceUse {
    let source = &plan[at].source;
    let before = plan[..at].iter().filter(|step| step.source == *source);
    (source.clone(), before.count())
}

/// What picks leave of the own cost of each planned step that has one.
#[derive(Default)]
struct OwnDue(Vec<(usize, SourceUse, ManaCost)>);

impl OwnDue {
    fn of(
        &mut self,
        source: &ObjectHandle,
        by: Option<usize>,
    ) -> impl Iterator<Item = &mut (usize, SourceUse, ManaCost)> {
        // A use can't pay for itself.
        (self.0.iter_mut()).filter(move |(at, own, _)| own.0 == *source && Some(*at) != by)
    }

    fn asks(&mut self, source: &ObjectHandle, by: usize, color: Color) -> bool {
        self.of(source, Some(by))
            .any(|(_, _, cost)| cost.colored.contains(&color))
    }

    /// Pays up to `amount` of the mana that step `by` makes into the uses of
    /// `source`, the first first.
    fn pay(
        &mut self,
        source: &ObjectHandle,
        by: Option<usize>,
        color: Color,
        amount: &Quantity,
    ) -> Vec<(For, Quantity)> {
        let mut due = amount.clone();
        let mut taken = vec![];
        for (_, own, cost) in self.of(source, by) {
            let mut paid = due.clone();
            pay_own(cost, color, &mut due);
            paid.subtract(&due);
            if !paid.is_zero() {
                taken.push((For::Own(own.clone()), paid));
            }
        }
        taken
    }
}

/// The own cost of `waiting` less the mana picked for it.
pub(super) fn unpicked(waiting: &Waiting, lots: &[Lot]) -> ManaCost {
    let mut cost = waiting.cost.clone();
    for lot in lots {
        if matches!(&lot.pick, Some(For::Own(source)) if *source == waiting.source) {
            pay_own(&mut cost, lot.color, &mut lot.amount.clone());
        }
    }
    cost
}
