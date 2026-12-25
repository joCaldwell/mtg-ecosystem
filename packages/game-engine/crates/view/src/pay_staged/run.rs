//! Executing staged plans, naming asked mana, and planning around picks.
use super::fit::{Picks, source_use, unpicked};
use super::judge::{add_pick, add_row};
use super::{
    Around, AskedMana, Debt, FundedSource, ManaUse, Named, NamedColor, PlannedMana, ReservePick,
    Staging, asked_colors,
};
use crate::pay_reads::{Strict, strictest};
use crate::pay_split::{
    For, Lot, OwnCosts, Reach, SourceUse, Split, free_pool, fund, split, take_part,
};
use crate::{CostPart, ManaEffect, ObjectHandle, PayStep, Shape, TapPick};
use mtg_contracts::mana_spend::Kept;
use mtg_contracts::{Color, ManaCost, Quantity};
use std::collections::{BTreeMap, BTreeSet};

/// Names one of `asked` `color`, on an augmenting path of a matching: one that
/// has another name passes that on. `tried` holds those already on the path.
fn name_one(
    asked: &[((usize, usize), &AskedMana)],
    color: Color,
    named: &mut Named,
    tried: &mut BTreeSet<(usize, usize)>,
) -> bool {
    for (unit, _) in asked.iter().filter(|(_, a)| a.colors.contains(&color)) {
        if !tried.insert(*unit) {
            continue;
        }
        let free = match named.get(unit).copied() {
            Some(other) => name_one(asked, other, named, tried),
            None => true,
        };
        if free {
            named.insert(*unit, color);
            return true;
        }
    }
    false
}

/// Most ways to name the mana that staged steps ask for that are tried.
const MAX_WAYS: usize = 8;

/// A planned source whose own cost isn't paid yet.
pub(super) struct Waiting {
    pub(super) source: SourceUse,
    pub(super) cost: ManaCost,
    pub(super) lots: Vec<Lot>,
}

impl Waiting {
    /// Goes back over the mana the source makes, which a pick, or a
    /// restriction, may have for something else.
    fn undo_made(&self, kept: &mut Kept) {
        for lot in &self.lots {
            if !lot.ruled && lot.pick.is_none() {
                kept.make(lot.color, &lot.amount);
            }
        }
    }

    /// Goes back over the source's activation.
    fn undo(&self, kept: &mut Kept, picked: &[Lot]) {
        self.undo_made(kept);
        kept.owe(&unpicked(self, picked));
    }
}

/// The cost a run pays, and what its symbols ask besides.
#[derive(Clone, Copy)]
pub(super) struct Due<'c> {
    pub(super) cost: &'c ManaCost,
    pub(super) strict: &'c [Strict],
}

impl<'c> Due<'c> {
    fn plain(cost: &'c ManaCost) -> Self {
        Self { cost, strict: &[] }
    }
}

/// A plan run to its end.
pub(super) struct Run {
    /// The mana left after the sources' own costs, before the payment.
    pub(super) lots: Vec<Lot>,
    pub(super) split: Split,
    pub(super) taps: Vec<TapPick>,
    pub(super) funded: Vec<FundedSource>,
    /// The reserve and spare mana that own costs took unpicked, as picks.
    pub(super) drawn: Vec<ReservePick>,
    pub(super) waiting: Vec<Waiting>,
    pub(super) idle: Vec<ObjectHandle>,
    pub(super) owns: OwnCosts,
    /// An own cost took mana that the rest of the plan needs.
    pub(super) touched: bool,
    pub(super) named: Named,
    /// What the run made of its cost ([`Due::strict`]).
    pub(super) strict: Vec<Strict>,
}

impl Run {
    pub(super) fn covered(&self) -> bool {
        self.waiting.is_empty() && self.split.covered()
    }

    /// Covered, and as strictly as it was asked.
    pub(super) fn meets(&self) -> bool {
        self.covered() && self.split.strict
    }

    /// The colors it still lacks, those of a source's own cost first.
    fn short(&self) -> Vec<Color> {
        let own = self.waiting.iter().rev().map(|top| &top.cost);
        own.chain([&self.split.left])
            .flat_map(asked_colors)
            .collect()
    }

    /// Whether the payment leaves mana that it could have spent. The reserve
    /// of a seat that pays `by_hand` stays as it is.
    fn leaves(&self, by_hand: bool) -> bool {
        (self.lots.iter().enumerate()).any(|(at, lot)| {
            let mut left = lot.amount.clone();
            for share in self.split.shares.iter().filter(|share| share.lot == at) {
                left.subtract(&share.amount);
            }
            lot.spendable && !(by_hand && lot.reserve) && left.is_positive()
        })
    }
}

impl<'a> Staging<'a> {
    /// The first of `reaches` whose run covers. When none does and a source's
    /// own cost took mana the plan still needed, one more run has such a
    /// source wait for the later steps (CR 605.3a). Else the last of them.
    pub(super) fn run(
        &self,
        plan: &[PlannedMana],
        taps: &[TapPick],
        picks: &Picks,
        reaches: &[Reach],
        strict: Option<&[Strict]>,
    ) -> Option<Run> {
        let mut cost = self.cost.clone();
        let mut fitted = vec![];
        for tap in taps {
            let part = if self.any_symbol {
                CostPart::Generic
            } else {
                tap.pay?.symbol
            };
            if !take_part(&mut cost, part, &1.into()).is_zero() {
                fitted.push(*tap);
            }
        }
        let run = match strict {
            Some(strict) => {
                let due = Due {
                    cost: &cost,
                    strict,
                };
                self.run_cost(due, plan, picks, reaches)?
            }
            None => self.run_strict(&cost, plan, picks, reaches)?,
        };
        Some(Run {
            taps: fitted,
            ..run
        })
    }

    /// The run that serves those who read the mana as well as `plan` can.
    fn run_strict(
        &self,
        cost: &ManaCost,
        plan: &[PlannedMana],
        picks: &Picks,
        reaches: &[Reach],
    ) -> Option<Run> {
        let run = |strict: &[Strict]| {
            let mut run = self.run_cost(Due { cost, strict }, plan, picks, reaches)?;
            run.strict = strict.to_vec();
            Some(run)
        };
        let first = run(&[])?;
        if self.made.reads.is_empty() || !first.covered() {
            return Some(first);
        }
        let (picked, left) = first.split.picked(cost, &first.lots);
        let (strict, _) = strictest(&left, &picked, &self.made.reads, None, |strict, _, _| {
            run(strict).is_some_and(|run| run.meets())
        });
        if strict.is_empty() {
            Some(first)
        } else {
            run(&strict)
        }
    }

    /// Asked mana pays generic mana, and is named a color only where the plan
    /// covers no other way.
    fn run_cost(
        &self,
        due: Due<'_>,
        plan: &[PlannedMana],
        picks: &Picks,
        reaches: &[Reach],
    ) -> Option<Run> {
        let first = self.run_named(due, plan, picks, reaches, Named::new())?;
        if first.covered() {
            return Some(first);
        }
        let mut short = first.short();
        let mut named = Named::new();
        while self.name_first(plan, &short, &mut named)? {
            let run = self.run_named(due, plan, picks, reaches, named.clone())?;
            if run.covered() {
                return Some(run);
            }
            short = run.short();
        }
        Some(first)
    }

    /// The asked mana of each step of `plan`.
    fn asked(&self, plan: &[PlannedMana]) -> Option<Vec<((usize, usize), &'a AskedMana)>> {
        let mut all = vec![];
        for at in 0..plan.len() {
            let (_, asked) = self.units(plan, at, &self.production(&plan[at])?);
            all.extend((asked.iter().enumerate()).map(|(which, asked)| ((at, which), asked)));
        }
        Some(all)
    }

    /// Names one more asked mana so that the first of `colors` that can be is
    /// named once more, and what is named already stays so, if of other mana;
    /// false when none can be.
    fn name_first(
        &self,
        plan: &[PlannedMana],
        colors: &[Color],
        named: &mut Named,
    ) -> Option<bool> {
        if self.wanted.is_empty() {
            return Some(false);
        }
        let mut asked = self.asked(plan)?;
        asked.sort_by_key(|(_, asked)| asked.colors.len());
        let mut colors = colors.iter();
        Some(colors.any(|color| name_one(&asked, *color, named, &mut BTreeSet::new())))
    }

    /// The answers to the color questions of the staged plan that need no
    /// asking: those with one color that pays, or, when the payment leaves no
    /// mana and nothing reads its colors, any that does.
    pub(crate) fn named_colors(&self) -> Vec<NamedColor> {
        self.settled_colors().unwrap_or_default()
    }

    fn settled_colors(&self) -> Option<Vec<NamedColor>> {
        let asked = self.asked(self.staged)?;
        if asked.is_empty() {
            return None;
        }
        let reach = [self.shown_reach()];
        let due = Due::plain(&self.picks.whole);
        let run = self.run_cost(due, self.staged, &self.picks, &reach)?;
        if !run.covered() {
            return None;
        }
        let free = !self.made.colors_matter && !run.leaves(self.by_hand());
        let mut settled = vec![];
        for (unit, asked) in asked {
            let color =
                (run.named.get(&unit).copied()).unwrap_or_else(|| asked.plain(&self.wanted));
            let pays = |other: &Color| {
                let mut named = run.named.clone();
                named.insert(unit, *other);
                (self.run_named(due, self.staged, &self.picks, &reach, named))
                    .is_some_and(|run| run.covered())
            };
            let mut others = asked.colors.iter().filter(|other| **other != color);
            if free || !others.any(pays) {
                settled.push(NamedColor {
                    source: self.staged[unit.0].source.clone(),
                    by: asked.by.clone(),
                    color,
                });
            }
        }
        Some(settled)
    }

    fn run_named(
        &self,
        due: Due<'_>,
        plan: &[PlannedMana],
        picks: &Picks,
        reaches: &[Reach],
        named: Named,
    ) -> Option<Run> {
        let mut run = self.run_reaches(due, plan, picks, reaches, &named)?;
        run.named = named;
        Some(run)
    }

    fn run_reaches(
        &self,
        due: Due<'_>,
        plan: &[PlannedMana],
        picks: &Picks,
        reaches: &[Reach],
        named: &Named,
    ) -> Option<Run> {
        let mut touched = false;
        let mut last = None::<Run>;
        for reach in reaches {
            let run = self.pass(due, plan, picks, named, *reach, false)?;
            if run.meets() {
                return Some(run);
            }
            touched |= run.touched;
            last = last.filter(Run::covered).or(Some(run));
        }
        if touched {
            let run = self.pass(due, plan, picks, named, *reaches.first()?, true)?;
            if run.meets() || run.covered() && !last.as_ref().is_some_and(Run::covered) {
                return Some(run);
            }
        }
        last
    }

    /// How the run that the preview shows pays each source's own cost, and
    /// what it asks of the payment's symbols besides.
    pub(crate) fn own_costs(&self) -> (OwnCosts, Vec<Strict>) {
        let reach = [self.shown_reach()];
        (self.run_strict(&self.picks.whole, self.staged, &self.picks, &reach))
            .map(|run| (run.owns, run.strict))
            .unwrap_or_default()
    }

    /// The mana that a payment of just the seat's own picks may use.
    pub(super) fn shown_reach(&self) -> Reach {
        if self.by_hand() {
            Reach::Made
        } else {
            Reach::Pool
        }
    }

    /// Runs the plan in order, as auto-pay does. A source whose own cost the
    /// mana `reach` allows can't pay waits, and later mana funds it first
    /// (CR 605.3a); so does a `patient` one that would take mana the rest of
    /// the plan needs. Once no later step has a pick and the mana made pays
    /// with the picked reserve, the rest stays idle.
    fn pass(
        &self,
        due: Due<'_>,
        plan: &[PlannedMana],
        picks: &Picks,
        named: &Named,
        reach: Reach,
        patient: bool,
    ) -> Option<Run> {
        let mut steps: Vec<_> = (0..plan.len())
            .map(|at| {
                let (production, lots) = self.step_lots(plan, at, picks, named)?;
                Some(Waiting {
                    source: source_use(plan, at),
                    cost: production.cost.unwrap_or_default(),
                    lots,
                })
            })
            .collect();
        let made = steps.iter().flatten().flat_map(|step: &Waiting| &step.lots);
        let mut picked_lots = [&picks.reserve[..], &made.cloned().collect::<Vec<_>>()].concat();
        picked_lots.retain(|lot| lot.pick.is_some());
        // What the plan needs after each step, from its end.
        let mut later = vec![picks.kept(&due, &steps, reach); plan.len() + 1];
        for (at, step) in steps.iter().enumerate().rev() {
            later[at] = later[at + 1].clone();
            if let Some(step) = step {
                step.undo(&mut later[at], &picked_lots);
            }
        }
        let mut owns = OwnCosts {
            paid: vec![],
            patient,
        };
        let mut took = false;
        let mut lots = picks.reserve.clone();
        let mut funded = vec![];
        let mut drawn = vec![];
        let mut idle = vec![];
        let mut waiting: Vec<Waiting> = vec![];
        let picked = |at: usize| picks.steps.get(at).is_some_and(|taken| !taken.is_empty());
        let last_pick = (0..plan.len()).rev().find(|at| picked(*at));
        for at in 0..plan.len() {
            let own = |lot: &Lot| matches!(lot.pick, Some(For::Own(_))) && !lot.amount.is_zero();
            if waiting.is_empty()
                && last_pick.is_none_or(|last| last < at)
                && !lots.iter().any(own)
                && let split = split(due.cost, due.strict, &lots, false)
                && split.covered()
                && split.strict
            {
                idle = plan[at..].iter().map(|step| step.source.clone()).collect();
                break;
            }
            waiting.push(steps[at].take()?);
            while let Some((top, below)) = waiting.split_last() {
                if !top.cost.is_zero() {
                    // The sources below it are paid next, the newest first.
                    let mut kept = later[at + 1].clone();
                    for step in below {
                        step.undo(&mut kept, &picked_lots);
                    }
                    top.undo_made(&mut kept);
                    let paid = fund(&top.source, &top.cost, &lots, reach, &kept);
                    let Some((used, touched)) = paid else {
                        break;
                    };
                    if touched && patient && at + 1 < plan.len() {
                        break;
                    }
                    took |= touched;
                    owns.paid.push((top.source.clone(), at + 1, kept));
                    let mut paid = vec![];
                    for (at, amount) in used {
                        lots[at].amount.subtract(&amount);
                        if lots[at].pick.is_none()
                            && let Some(mana) = lots[at].picked_as()
                        {
                            let source = top.source.0.clone();
                            add_pick(&mut drawn, mana, ManaUse::Source { source }, &amount);
                        }
                        add_row(&mut paid, &lots[at], amount);
                    }
                    funded.push(FundedSource {
                        source: top.source.0.clone(),
                        paid,
                    });
                }
                lots.extend(waiting.pop()?.lots);
            }
        }
        let split = split(due.cost, due.strict, &lots, reach != Reach::Made);
        Some(Run {
            lots,
            split,
            taps: vec![],
            funded,
            drawn,
            waiting,
            idle,
            owns,
            touched: took,
            named: Named::new(),
            strict: vec![],
        })
    }

    /// How the reserve may pay own costs once all of it is free to use.
    fn auto_reaches(&self) -> &'static [Reach] {
        if self.by_hand() {
            &[Reach::MadeFirst, Reach::Pool]
        } else {
            &[Reach::Pool]
        }
    }

    /// The plan with the whole reserve free to use.
    pub(super) fn auto(&self, plan: &[PlannedMana], taps: &[TapPick]) -> Option<Run> {
        self.run(plan, taps, &self.picks, self.auto_reaches(), None)
    }

    /// Whether that still pays when its symbols ask what `strict` says.
    pub(super) fn still(
        &self,
        plan: &[PlannedMana],
        taps: &[TapPick],
        strict: &[Strict],
    ) -> Option<bool> {
        let run = self.run(plan, taps, &self.picks, self.auto_reaches(), Some(strict))?;
        Some(run.meets())
    }

    /// What is left to plan around the picks, by each way the staged sources'
    /// own costs may be paid. None when a staged step takes a permanent that
    /// the seat has yet to choose, or steps may spend one resource twice.
    pub fn around(&self) -> Option<Vec<Around>> {
        let chooses = |step: &PlannedMana| {
            self.production(step).is_none_or(|made| {
                step.takes.is_empty() && (made.gives_up_another() || made.taps_another())
                    || made.mana.is_empty()
                        && (made.option.effects.iter())
                            .any(|e| matches!(e, ManaEffect::Energy { .. } | ManaEffect::Other))
            })
        };
        if self.staged.iter().any(chooses) || self.others() > 1 {
            return None;
        }
        let ways = self.names()?;
        let ways = ways.iter().flat_map(|named| {
            let reaches = self.auto_reaches().iter();
            reaches.map(move |reach| (named.clone(), *reach))
        });
        ways.map(|(named, reach)| {
            let run = self.run_named(
                Due::plain(self.cost),
                self.staged,
                &self.picks,
                &[reach],
                named,
            )?;
            let mut decision = self.decision.clone();
            let Shape::Pay {
                cost,
                any_mana,
                pool,
                step,
                ..
            } = &mut decision.shape
            else {
                return None;
            };
            *cost = self.picks.cost.clone();
            if let Some(any) = any_mana {
                any.owed = self.picks.owed.clone();
            }
            *pool = free_pool(&run.lots);
            // CR 601.2h: what a step's cost takes pays nothing else.
            if let PayStep::Produce { tap_payers, .. } = step {
                tap_payers.retain(|payer| !self.taken.picked.contains(&payer.candidate));
            }
            let debts = (run.waiting.iter().rev())
                .map(|top| Debt {
                    cost: unpicked(top, &run.lots),
                    made: (top.lots.iter())
                        .filter(|lot| lot.pick.is_none() && lot.spendable)
                        .fold(BTreeMap::new(), |mut made, lot| {
                            let sum: &mut Quantity = made.entry(lot.color).or_default();
                            sum.add(&lot.amount);
                            made
                        }),
                    restricted: top.lots.iter().any(|lot| lot.ruled),
                })
                .collect();
            Some(Around { decision, debts })
        })
        .collect()
    }

    /// The ways to name what the staged steps ask for: none first, then the
    /// colors that they leave due.
    fn names(&self) -> Option<Vec<Named>> {
        let mut ways = vec![Named::new()];
        if self.asked(self.staged)?.is_empty() {
            return Some(ways);
        }
        let reach = [self.shown_reach()];
        let run = self.run_named(
            Due::plain(self.cost),
            self.staged,
            &self.picks,
            &reach,
            Named::new(),
        )?;
        for color in run.short() {
            for at in 0..ways.len() {
                let mut named = ways[at].clone();
                if ways.len() < MAX_WAYS
                    && self.name_first(self.staged, &[color], &mut named)?
                    && !ways.contains(&named)
                {
                    ways.push(named);
                }
            }
        }
        Some(ways)
    }
}
