//! Judging staged payments, pruning advice, serving spent-mana reads, and progress output.
use super::fit::unpicked;
use super::run::Run;
use super::{
    ManaFrom, ManaUse, PaidMana, PaymentProgress, PickedMana, PlannedMana, ReservePick,
    StagedPayment, Staging, WaitingSource, made_by,
};
use crate::pay_reads::{COLORS, Offered, Offers, SpentWish, serves, stricter, strictest};
use crate::pay_split::{For, Lot, Reach, take_part};
use crate::{Candidate, CostPart, CreaturePayer, ManaOption, TapPick};
use mtg_contracts::mana_spend::Fund;
use mtg_contracts::{Color, ManaCost, ManaPart, Quantity, SourceMarks, SpentGoal};

/// Drops each of `items` from `keep` on, the last first, that is `spare` and
/// that `covered` holds without.
fn prune<T>(
    items: &mut Vec<T>,
    keep: usize,
    spare: impl Fn(&T) -> bool,
    covered: impl Fn(&[T]) -> Option<bool>,
) -> Option<()> {
    for i in (keep..items.len()).rev() {
        if spare(&items[i]) {
            let item = items.remove(i);
            if !covered(items)? {
                items.insert(i, item);
            }
        }
    }
    Some(())
}

impl<'a> Staging<'a> {
    /// The run told in the owed symbols (CR 609.4b): mana fills the symbol it
    /// was picked for, else one of its own color, generic, any other. With
    /// it, by lot, the parts that the reserve pays unpicked.
    fn tell(&self, run: &Run) -> (PaymentProgress, Vec<(usize, CostPart, Quantity)>) {
        let mut told = Told {
            open: self.owed.colored.iter().map(|color| Err(*color)).collect(),
            generic: vec![],
            room: self.owed.generic.clone(),
            asked: (self.owed.parts.iter())
                .map(|part| (part.clone(), vec![]))
                .collect(),
            parts: vec![],
        };
        for tap in &run.taps {
            let Some(pay) = tap.pay else { continue };
            let from = ManaFrom::Tap {
                candidate: tap.candidate,
            };
            told.put(None, None, from, pay.symbol, &mut 1.into());
        }
        let mut due: Vec<_> = (run.split.shares.iter())
            .map(|share| (share, share.amount.clone()))
            .collect();
        let mut left: Vec<_> = run.lots.iter().map(|lot| lot.amount.clone()).collect();
        for share in &run.split.shares {
            left[share.lot].subtract(&share.amount);
        }
        let any: Vec<_> = (self.owed.colored.iter())
            .map(|color| CostPart::Color(*color))
            .chain(self.owed.parts.iter().map(|part| CostPart::Only(part.by)))
            .filter(|part| self.slot(*part) == CostPart::Generic)
            .collect();
        for pass in 0..4 {
            for (share, amount) in &mut due {
                let lot = &run.lots[share.lot];
                let own = CostPart::Color(lot.color);
                let parts = match (pass, share.label, share.slot) {
                    (0, Some(label), _) => vec![label],
                    (0, None, slot @ CostPart::Color(_)) => vec![slot],
                    (0, None, slot @ CostPart::Only(_)) => (self.owed.parts.iter())
                        .map(|part| CostPart::Only(part.by))
                        .filter(|part| self.slot(*part) == slot)
                        .collect(),
                    (1, ..) if any.contains(&own) => vec![own],
                    (2, ..) => vec![CostPart::Generic],
                    (3, ..) => any.clone(),
                    _ => continue,
                };
                for part in parts {
                    told.put(
                        Some(share.lot),
                        lot.known_color(),
                        lot.origin(),
                        part,
                        amount,
                    );
                }
            }
        }
        told.parts.retain(|(at, ..)| {
            let lot = &run.lots[*at];
            lot.reserve && lot.pick.is_none()
        });
        let funding = run.waiting.last().map(|top| {
            let mut paid = vec![];
            for lot in &run.lots {
                if matches!(&lot.pick, Some(For::Own(own)) if *own == top.source) {
                    add_row(&mut paid, lot, lot.amount.clone());
                }
            }
            WaitingSource {
                source: top.source.0.clone(),
                cost: unpicked(top, &run.lots),
                paid,
            }
        });
        let mut floating = vec![];
        for (lot, left) in run.lots.iter().zip(left) {
            // What is still picked for an own cost is for a waiting source.
            if !matches!(lot.pick, Some(For::Own(_))) {
                add_row(&mut floating, lot, left);
            }
        }
        let open = told.open.iter().filter_map(|paid| paid.as_ref().err());
        let mut remaining = ManaCost::new(told.room, open.copied().collect());
        for (part, _) in &told.asked {
            remaining.add_part(part.clone());
        }
        let progress = PaymentProgress {
            covered: run.covered(),
            remaining,
            parts: told.asked.into_iter().map(|(_, paid)| paid).collect(),
            colored: told.open.into_iter().map(Result::ok).collect(),
            generic: told.generic,
            funding,
            funded: run.funded.clone(),
            left: floating,
            idle: run.idle.clone(),
        };
        (progress, told.parts)
    }

    /// The unpicked reserve that `run` spends, and the spare mana its sources'
    /// own costs take, as picks.
    fn drawn(run: &Run, parts: Vec<(usize, CostPart, Quantity)>) -> Vec<ReservePick> {
        let mut picks = vec![];
        for (at, part, amount) in parts {
            if let Some(mana) = run.lots[at].picked_as() {
                add_pick(&mut picks, mana, ManaUse::Part { part }, &amount);
            }
        }
        picks.extend(run.drawn.iter().cloned());
        picks
    }

    /// What of `advice` and `taps`, a full list of reservations, the payment
    /// needs beside the staged steps; `None` when all of it doesn't pay.
    pub fn least(
        &self,
        advice: &[PlannedMana],
        taps: &[TapPick],
    ) -> Option<(Vec<PlannedMana>, Vec<TapPick>)> {
        let (plan, extra) = self.needed(advice, &self.extra(taps))??;
        Some((plan, [self.tapped, &extra].concat()))
    }

    /// Whether the staged steps, then `fill` and `taps`, pay, with the
    /// reserve free to use.
    pub fn covers(&self, fill: &[PlannedMana], taps: &[TapPick]) -> Option<bool> {
        let plan = [self.staged, fill].concat();
        Some(self.auto(&plan, &self.extra(taps))?.covered())
    }

    /// How well the staged steps, then `fill` and `taps`, serve each read of
    /// the mana spent, and how much of the reserve they leave; none when they
    /// don't pay.
    pub fn serves(&self, fill: &[PlannedMana], taps: &[TapPick]) -> Option<(Vec<u32>, Quantity)> {
        let run = self.auto(&[self.staged, fill].concat(), &self.extra(taps))?;
        if !run.covered() {
            return None;
        }
        let mut left = Quantity::zero();
        for lot in run.lots.iter().filter(|lot| lot.reserve && lot.spendable) {
            left.add(&lot.amount);
        }
        for share in &run.split.shares {
            if run.lots[share.lot].reserve {
                left.subtract(&share.amount);
            }
        }
        Some((self.served(&run), left))
    }

    fn served(&self, run: &Run) -> Vec<u32> {
        serves(&self.made.reads, &run.split.spent(&run.lots))
    }

    /// The most that the offered mana may serve each read, those that matter
    /// more first. Little that the sources ask for is counted, so a payment
    /// may give less, but never more.
    pub fn most_served(&self) -> Vec<u32> {
        let reads = &self.made.reads;
        if reads.is_empty() {
            return vec![];
        }
        let mut offers = Offers {
            mana: (Lot::reserve(self.pool).iter())
                .filter(|lot| lot.spendable)
                .map(|lot| Offered {
                    kinds: vec![(lot.color, lot.from)],
                    amount: lot.amount.to_u32().unwrap_or(u32::MAX),
                    costs: false,
                })
                .collect(),
            fee: u32::MAX,
            taps: !self.tap_payers.is_empty(),
        };
        for (_, offer) in &self.offers {
            let usable = |option: &ManaOption| {
                (!option.restricted || option.eligible) && option.left != Some(0)
            };
            let options = (0u32..).zip(&offer.options);
            let options: Vec<_> = options.filter(|(_, option)| usable(option)).collect();
            let fee = |option: &ManaOption| {
                let cost = option.cost.as_ref().and_then(|cost| cost.total().to_u32());
                cost.unwrap_or(0) + option.hybrid.len() as u32
            };
            let fee = (options.iter().map(|(_, option)| fee(option)).min()).unwrap_or(0);
            if fee > 0 {
                offers.fee = offers.fee.min(fee);
            }
            let mut source = Offered {
                kinds: vec![],
                amount: 0,
                costs: fee > 0,
            };
            for (at, option) in options.iter().copied() {
                let from: SourceMarks = option.marks.iter().copied().collect();
                if option.outputs.is_empty() {
                    // Its choices are too many to list.
                    let colors = COLORS.into_iter().chain([Color::C]);
                    source.kinds.extend(colors.map(|color| (color, from)));
                    source.amount = u32::MAX;
                }
                for (output, mana) in (0u32..).zip(&option.outputs) {
                    let (made, asked) = self.made(offer, at, Some(output), mana);
                    let made = made_by(made, mana, from);
                    let amount = (made.len() + asked.len()) as u32;
                    let asked = asked.iter().flat_map(|asked| &asked.colors);
                    let kinds = asked.map(|color| (*color, SourceMarks::NONE));
                    source.kinds.extend(made.into_iter().chain(kinds));
                    source.amount = source
                        .amount
                        .max(if option.taps { amount } else { u32::MAX });
                }
            }
            // All that it makes, where it leaves no choice, comes together.
            let fixed =
                matches!(options[..], [(_, option)] if option.taps && option.outputs.len() == 1);
            if fixed && source.kinds.len() == source.amount as usize {
                offers.mana.extend(source.kinds.iter().map(|kind| Offered {
                    kinds: vec![*kind],
                    amount: 1,
                    costs: source.costs,
                }));
            } else {
                offers.mana.push(source);
            }
        }
        let (_, most) = strictest(self.cost, &[], reads, None, |strict, _, _| {
            stricter(self.cost, strict).is_some_and(|cost| offers.could_pay(&cost))
        });
        most
    }

    /// Tries stricter forms of what the picks leave of the cost: each that
    /// `pays` allows, which is told how well it is to serve each read and
    /// which of them is new, stays as the next is tried. What `taps` pay is
    /// no mana spent (CR 702.51a).
    pub fn try_stricter(
        &self,
        taps: &[TapPick],
        mut pays: impl FnMut(&ManaCost, &[u32], usize) -> bool,
    ) {
        let Some(run) = self.run(
            self.staged,
            &[],
            &self.picks,
            &[self.shown_reach()],
            Some(&[]),
        ) else {
            return;
        };
        let lots = run
            .lots
            .iter()
            .chain(run.waiting.iter().flat_map(|top| &top.lots));
        let picked: Vec<_> = lots
            .filter(|lot| matches!(lot.pick, Some(For::Part { .. })))
            .map(|lot| Fund {
                color: lot.color,
                from: lot.from,
                amount: lot.amount.clone(),
            })
            .collect();
        let (left, most) = (&self.picks.cost, self.most_served());
        let mut mana = left.clone();
        for pay in self.extra(taps).iter().filter_map(|tap| tap.pay) {
            take_part(&mut mana, self.slot(pay.symbol), &1.into());
        }
        strictest(
            &mana,
            &picked,
            &self.made.reads,
            Some(&most),
            |strict, reached, new| {
                stricter(left, strict).is_some_and(|cost| pays(&cost, reached, new))
            },
        );
    }

    /// Who reads the mana that `run` spends and gets less than may be had.
    fn left_out(&self, run: &Run) -> Vec<SpentWish> {
        if self.made.reads.is_empty() || !run.covered() {
            return vec![];
        }
        let (served, most) = (self.served(run), self.most_served());
        (self.made.reads.iter().zip(served.iter().zip(&most)))
            .filter(|(wish, (served, most))| match wish.read.goal {
                SpentGoal::AtMost { .. } => **served == 0,
                _ => served < most,
            })
            .map(|(wish, _)| wish.clone())
            .collect()
    }

    /// The reservations `taps` adds. The decision's cost already reflects the
    /// reserved prefix. A staged activation takes precedence over using that
    /// same permanent to tap.
    fn extra(&self, taps: &[TapPick]) -> Vec<TapPick> {
        let mut extra = taps.strip_prefix(self.tapped).unwrap_or_default().to_vec();
        extra.retain(|pick| {
            matches!(
                self.decision.candidates.get(pick.candidate as usize),
                Some(Candidate::Object { object })
                    if !(self.staged.iter())
                        .any(|step| step.source == *object && !self.converts(step))
                        && !self.taken.picked.contains(&pick.candidate)
            )
        });
        extra
    }

    /// The staged plan judged, with the part of `advice` it still needs.
    pub fn judge(&self, advice: &[PlannedMana], advised_taps: &[TapPick]) -> Option<StagedPayment> {
        let staged = self.staged;
        let reach = self.shown_reach();
        let run = self.run(staged, &[], &self.picks, &[reach], None)?;
        let (paid, _) = self.tell(&run);
        let mut extra = self.extra(advised_taps);
        let mut plan = staged.to_vec();
        if paid.covered {
            extra.clear();
        } else if let Some(kept) = self.needed(advice, &extra)? {
            (plan, extra) = kept;
        } else {
            plan = self.fill(advice, &extra)?;
            let whole = self.auto(&plan, &extra)?;
            if whole.covered() {
                prune(
                    &mut extra,
                    0,
                    |_| true,
                    |taps| self.still(&plan, taps, &whole.strict),
                )?;
            } else if !extra.is_empty() {
                // Never suggest a partial tap reservation with an unrelated fill.
                extra.clear();
                plan = self.fill(advice, &extra)?;
            }
        }
        let mut fill_reserve = vec![];
        let mut projected = None;
        let mut left_out = self.left_out(&run);
        if !paid.covered {
            let after = self.auto(&plan, &extra)?;
            let (progress, parts) = self.tell(&after);
            if !self.by_hand() {
                projected = Some(progress);
                left_out = self.left_out(&after);
            } else if after.covered() {
                // The seat pays by hand, so what is proposed is judged as
                // more picks.
                let more = Self::drawn(&after, parts);
                let all = [self.reserve.unwrap_or_default(), &more].concat();
                let by_hand = (self.fit(&plan, &[], &extra, &all))
                    .and_then(|picks| self.run(&plan, &extra, &picks, &[Reach::Made], None))
                    .filter(Run::covered);
                if let Some(run) = by_hand {
                    left_out = self.left_out(&run);
                    projected = Some(self.tell(&run).0);
                    fill_reserve = more;
                } else {
                    plan.truncate(staged.len());
                    extra.clear();
                }
            } else {
                projected = Some(
                    self.tell(&self.run(&plan, &extra, &self.picks, &[reach], None)?)
                        .0,
                );
            }
        }
        let projected = projected.filter(|after| *after != paid);
        let covered = projected.as_ref().unwrap_or(&paid).covered;
        let taps = if advised_taps.starts_with(self.tapped) && covered {
            [self.tapped, &extra].concat()
        } else {
            vec![]
        };
        let funding = paid.funding.as_ref().map(|waiting| &waiting.cost);
        Some(StagedPayment {
            fill: plan.split_off(staged.len()),
            fill_reserve,
            taps,
            projected,
            recommended: self.recommended(funding, &run.split.left),
            uses: self.uses(funding, &run.lots),
            left_out,
            paid,
        })
    }

    fn fill(&self, advice: &[PlannedMana], taps: &[TapPick]) -> Option<Vec<PlannedMana>> {
        let mut plan = self.staged.to_vec();
        for step in advice {
            if self.auto(&plan, taps)?.covered() {
                break;
            }
            if !self.clashes(&plan, step) {
                plan.push(step.clone());
            }
        }
        let whole = self.auto(&plan, taps)?;
        if whole.covered() {
            prune(
                &mut plan,
                self.staged.len(),
                |_| true,
                |plan| self.still(plan, taps, &whole.strict),
            )?;
        }
        Some(plan)
    }

    /// The staged steps, then the advised steps and `taps` the cost still
    /// needs. Steps that do harm drop out first, then creatures, those with
    /// mana of their own after the others. `None` inside when the whole advice
    /// doesn't cover the cost.
    #[allow(clippy::type_complexity)]
    fn needed(
        &self,
        advice: &[PlannedMana],
        taps: &[TapPick],
    ) -> Option<Option<(Vec<PlannedMana>, Vec<TapPick>)>> {
        let staged = self.staged;
        let mut plan = staged.to_vec();
        let mut taps = taps.to_vec();
        let new = |step: &&PlannedMana| !self.clashes(staged, step);
        plan.extend(advice.iter().filter(new).cloned());
        let whole = self.auto(&plan, &taps)?;
        if !whole.covered() {
            return Some(None);
        }
        let step_kind = |step: &PlannedMana| {
            let offer = self.offers.iter().find(|(o, _)| **o == step.source);
            let harm = self.production(step).map_or(3, |made| made.harm());
            (harm, offer.and_then(|(_, offer)| offer.creature))
        };
        let tap_kind = |pick: &TapPick| {
            let payer = (self.tap_payers.iter()).find(|p| p.candidate == pick.candidate);
            (3, payer.and_then(|payer| payer.creature))
        };
        let creatures = [Some(CreaturePayer::Other), Some(CreaturePayer::Own), None];
        // A creature may fund a filter that only a later turn drops.
        loop {
            let before = plan.len() + taps.len();
            for kind in (0..4).flat_map(|harm| creatures.map(|creature| (harm, creature))) {
                prune(
                    &mut taps,
                    0,
                    |pick| tap_kind(pick) == kind,
                    |taps| self.still(&plan, taps, &whole.strict),
                )?;
                prune(
                    &mut plan,
                    staged.len(),
                    |step| step_kind(step) == kind,
                    |plan| self.still(plan, &taps, &whole.strict),
                )?;
            }
            if plan.len() + taps.len() == before {
                return Some(Some((plan, taps)));
            }
        }
    }
}

/// The owed symbols as they are paid: what pays each, or its color.
struct Told {
    open: Vec<Result<PaidMana, Color>>,
    generic: Vec<PaidMana>,
    room: Quantity,
    /// What is still due of each part with a test, and what pays it.
    asked: Vec<(ManaPart, Vec<PaidMana>)>,
    /// What each lot pays.
    parts: Vec<(usize, CostPart, Quantity)>,
}

impl Told {
    /// Pays `part` with as much of `amount` as fits.
    fn put(
        &mut self,
        lot: Option<usize>,
        color: Option<Color>,
        from: ManaFrom,
        part: CostPart,
        amount: &mut Quantity,
    ) {
        let mut paid = Quantity::zero();
        match part {
            CostPart::Generic => {
                paid = self.room.clone().min(amount.clone());
                self.room.subtract(&paid);
                merge(&mut self.generic, color, from, paid.clone());
            }
            CostPart::Only(by) => {
                for (part, rows) in self.asked.iter_mut().filter(|(part, _)| part.by == by) {
                    let mut most = amount.clone();
                    most.subtract(&paid);
                    let most = most.min(part.amount.clone());
                    part.amount.subtract(&most);
                    paid.add(&most);
                    merge(rows, color, from.clone(), most);
                }
            }
            CostPart::Color(symbol) => {
                let open = self.open.iter_mut().filter(|open| **open == Err(symbol));
                for open in open {
                    if paid < *amount {
                        paid.add(&1.into());
                        *open = Ok(PaidMana {
                            color,
                            amount: 1.into(),
                            from: from.clone(),
                        });
                    }
                }
            }
        }
        amount.subtract(&paid);
        if let (Some(lot), false) = (lot, paid.is_zero()) {
            self.parts.push((lot, part, paid));
        }
    }
}

fn merge(rows: &mut Vec<PaidMana>, color: Option<Color>, from: ManaFrom, amount: Quantity) {
    if amount.is_zero() {
        return;
    }
    match rows
        .iter_mut()
        .find(|row| row.color == color && row.from == from)
    {
        Some(row) => row.amount.add(&amount),
        None => rows.push(PaidMana {
            color,
            amount,
            from,
        }),
    }
}

pub(super) fn add_row(rows: &mut Vec<PaidMana>, lot: &Lot, amount: Quantity) {
    merge(rows, lot.known_color(), lot.origin(), amount);
}

pub(super) fn add_pick(
    picks: &mut Vec<ReservePick>,
    mana: PickedMana,
    pays: ManaUse,
    amount: &Quantity,
) {
    let same = |pick: &&mut ReservePick| (&pick.mana, &pick.pays) == (&mana, &pays);
    match picks.iter_mut().find(same) {
        Some(pick) => pick.amount.add(amount),
        None => picks.push(ReservePick {
            mana,
            pays,
            amount: amount.clone(),
        }),
    }
}
