//! The one split of a payment's mana: which mana pays which part of a cost.
//! The preview runs it over a staged plan, and auto-pay over the real pool.
//! CR 106.6, 601.2g-h, 605.3a, 609.4b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{
    Answer, Candidate, CostPart, Decision, GroupSpend, ManaFrom, ManaPool, ObjectHandle, PayAnswer,
    PickedMana, Shape, Staging, Viewer, VisibleMana, VisibleManaRule,
    pay_reads::{Strict, stricter},
    pay_staged::NamedColor,
};
use mtg_contracts::mana_spend::{Fund, Kept, PAYMENT_ORDER, pay_parts, spend_keeping};
use mtg_contracts::{Color, ManaCost, ManaPart, Quantity, SourceMarks};
use std::collections::BTreeMap;

/// What the seat picked some mana for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// `slot` is the part of the payment's `cost`; `label` the symbol the
    /// seat named. They differ when mana of any kind pays it (CR 609.4b).
    Part { slot: CostPart, label: CostPart },
    /// The own mana cost of one use of a staged source.
    Own(SourceUse),
}

/// A staged source, and which of its uses in the plan's order: one that turns
/// mana into other mana may be used again (CR 605.3a).
pub(crate) type SourceUse = (ObjectHandle, usize);

/// Mana of one color and kind from one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lot {
    /// It floated before the first activation.
    pub reserve: bool,
    /// The staged source that makes it, where that is known.
    pub source: Option<ObjectHandle>,
    /// Its entry in the decision's pool, once it is there.
    pub group: Option<u32>,
    /// The key its entry has or will have; empty when that isn't known.
    pub key: String,
    /// It can be spent on few things (CR 106.6).
    pub ruled: bool,
    /// This payment may spend it (CR 106.6).
    pub spendable: bool,
    pub color: Color,
    /// What this payment asks of a mana's source that its source is.
    pub from: SourceMarks,
    /// The seat is asked for its color as it is made (CR 605.4a), and any it
    /// may name pays as well as `color`.
    pub asked: bool,
    pub amount: Quantity,
    pub pick: Option<For>,
    /// The seat, paying by hand, picked other mana of the same activation for
    /// something: it asks before this pays a source's own cost.
    pub spare: bool,
}

impl Lot {
    /// The color, where it is known before the mana is made.
    pub fn known_color(&self) -> Option<Color> {
        (!self.asked).then_some(self.color)
    }

    fn same_kind(&self, key: &str) -> bool {
        self.key == key
    }

    /// Unrestricted reserve that the seat picked for nothing.
    fn free_reserve(&self) -> bool {
        self.reserve && self.pick.is_none() && !self.ruled
    }

    /// How the seat picks it, if it is mana that only a pick spends on a
    /// source's own cost.
    pub fn picked_as(&self) -> Option<PickedMana> {
        match (&self.source, self.group) {
            (Some(source), _) if self.spare => Some(PickedMana::Spare {
                source: source.clone(),
                color: self.color,
            }),
            (None, Some(group)) if self.reserve => Some(PickedMana::Pool { group }),
            _ => None,
        }
    }

    pub fn origin(&self) -> ManaFrom {
        match &self.source {
            Some(source) => ManaFrom::Step {
                source: source.clone(),
            },
            None => ManaFrom::Pool {
                group: self.group.unwrap_or_default(),
            },
        }
    }

    /// The pool's mana as unpicked reserve.
    pub fn reserve(pool: &ManaPool) -> Vec<Self> {
        (0u32..)
            .zip(&pool.0)
            .map(|(group, mana)| Self {
                reserve: true,
                source: None,
                group: Some(group),
                key: mana.key.clone(),
                ruled: mana.rule.is_some(),
                spendable: true,
                color: mana.color,
                from: mana.marks.iter().copied().collect(),
                asked: false,
                amount: mana.amount.clone(),
                pick: None,
                spare: false,
            })
            .collect()
    }

    /// Moves `amount` of one kind of unpicked reserve to `pick`; false when
    /// `lots` holds less.
    pub fn set_aside(lots: &mut Vec<Self>, key: &str, pick: &For, amount: &Quantity) -> bool {
        let free = |lot: &&mut Self| lot.pick.is_none() && lot.reserve && lot.same_kind(key);
        let Some(lot) = lots.iter_mut().find(free) else {
            return false;
        };
        if lot.amount < *amount {
            return false;
        }
        lot.amount.subtract(amount);
        let picked = Self {
            amount: amount.clone(),
            pick: Some(pick.clone()),
            ..lot.clone()
        };
        // One lot for each kind and pick: that is how a run finds it again.
        let same = |lot: &&mut Self| lot.pick == picked.pick && lot.same_kind(key);
        match lots.iter_mut().find(same) {
            Some(lot) => lot.amount.add(amount),
            None => lots.push(picked),
        }
        true
    }
}

/// Some of the lot at `lot` paying one part of the cost.
#[derive(Debug)]
pub(crate) struct Share {
    pub lot: usize,
    pub slot: CostPart,
    /// The symbol the seat picked it for.
    pub label: Option<CostPart>,
    pub amount: Quantity,
}

/// What the lots pay of a cost, covered or not.
#[derive(Debug)]
pub(crate) struct Split {
    pub shares: Vec<Share>,
    pub left: ManaCost,
    /// Every picked lot paid the part it was picked for.
    pub fits: bool,
    /// Every stricter symbol is paid as it asks.
    pub strict: bool,
}

impl Split {
    pub fn covered(&self) -> bool {
        self.fits && self.left.is_zero()
    }

    /// The mana that `lots`, which this splits, spend. The color of what the
    /// seat is still asked for isn't known, so that is left out.
    pub fn spent(&self, lots: &[Lot]) -> Vec<Fund> {
        let known = self.shares.iter().filter(|share| !lots[share.lot].asked);
        known.map(|share| share.fund(lots)).collect()
    }

    /// The part of it that the seat picked, and the cost that leaves.
    pub fn picked(&self, cost: &ManaCost, lots: &[Lot]) -> (Vec<Fund>, ManaCost) {
        let mut left = cost.clone();
        let mut funds = vec![];
        for share in self.shares.iter().filter(|share| share.label.is_some()) {
            take_part(&mut left, share.slot, &share.amount);
            funds.push(share.fund(lots));
        }
        (funds, left)
    }
}

impl Share {
    fn fund(&self, lots: &[Lot]) -> Fund {
        let lot = &lots[self.lot];
        Fund {
            color: lot.color,
            from: lot.from,
            amount: self.amount.clone(),
        }
    }
}

/// Splits `cost`: picks first, then its parts with a test, its colored symbols
/// in order, and its generic mana. Unpicked mana goes in one order: what the activations made
/// before the reserve, mana with a rule before the rest, then [`PAYMENT_ORDER`].
/// Without `reserve`, only picked reserve pays. The symbols that `strict` makes
/// stricter are paid as it asks when all of them can be, else like the others.
pub(crate) fn split(cost: &ManaCost, strict: &[Strict], lots: &[Lot], reserve: bool) -> Split {
    let mut left = cost.clone();
    let mut shares = vec![];
    let mut fits = true;
    for (at, lot) in lots.iter().enumerate().filter(|(_, lot)| lot.spendable) {
        let Some(For::Part { slot, label }) = &lot.pick else {
            continue;
        };
        let paid = take_part(&mut left, *slot, &lot.amount);
        fits &= paid == lot.amount;
        if !paid.is_zero() {
            shares.push(Share {
                lot: at,
                slot: *slot,
                label: Some(*label),
                amount: paid,
            });
        }
    }
    let mut free: Vec<_> = (lots.iter().enumerate())
        .filter(|(_, lot)| lot.pick.is_none() && lot.spendable && (reserve || !lot.reserve))
        .map(|(at, lot)| (at, lot, lot.amount.clone()))
        .collect();
    free.sort_by_key(|(_, lot, _)| {
        let color = PAYMENT_ORDER.iter().position(|color| *color == lot.color);
        (
            lot.reserve,
            !lot.ruled,
            lot.ruled.then_some(&lot.key),
            color,
        )
    });
    let picked = Split {
        shares,
        left,
        fits,
        strict: strict.is_empty(),
    };
    if !strict.is_empty()
        && let Some(cost) = stricter(&picked.left, strict)
    {
        let (mut paid, left) = pay_free(cost, free.clone());
        if left.is_zero() {
            // Told by the symbols of the cost itself.
            let mut asked = strict.to_vec();
            name_slots(&mut paid, &mut asked);
            return Split {
                shares: [picked.shares, paid].into_iter().flatten().collect(),
                left,
                strict: true,
                ..picked
            };
        }
    }
    let (paid, left) = pay_free(picked.left, free);
    Split {
        shares: [picked.shares, paid].into_iter().flatten().collect(),
        left,
        ..picked
    }
}

/// `shares` pay a stricter symbol: shares of the symbols it stands for.
fn name_slots(shares: &mut Vec<Share>, strict: &mut [Strict]) {
    let mut named = vec![];
    for share in shares.iter_mut() {
        for unit in strict.iter_mut().filter(|unit| unit.part() == share.slot) {
            let amount = unit.amount.clone().min(share.amount.clone());
            if !amount.is_zero() {
                unit.amount.subtract(&amount);
                share.amount.subtract(&amount);
                named.push(Share {
                    lot: share.lot,
                    slot: unit.slot,
                    label: None,
                    amount,
                });
            }
        }
    }
    shares.retain(|share| !share.amount.is_zero());
    shares.extend(named);
}

/// Pays `left` from unpicked mana, in its order: what each part takes, and
/// what stays unpaid.
fn pay_free(mut left: ManaCost, mut free: Vec<(usize, &Lot, Quantity)>) -> (Vec<Share>, ManaCost) {
    let mut shares = vec![];
    if !left.parts.is_empty() {
        let funds = free.iter().map(|(_, lot, spare)| Fund {
            color: lot.color,
            from: lot.from,
            amount: spare.clone(),
        });
        for (by, at, amount) in pay_parts(&mut left, &mut funds.collect::<Vec<_>>()) {
            free[at].2.subtract(&amount);
            shares.push(Share {
                lot: free[at].0,
                slot: CostPart::Only(by),
                label: None,
                amount,
            });
        }
    }
    let mut pay = |slot: CostPart, need: &mut Quantity| {
        for (at, lot, spare) in &mut free {
            if !slot.admits(lot.color, lot.from) {
                continue;
            }
            let amount = spare.clone().min(need.clone());
            if !amount.is_zero() {
                spare.subtract(&amount);
                need.subtract(&amount);
                shares.push(Share {
                    lot: *at,
                    slot,
                    label: None,
                    amount,
                });
            }
        }
    };
    left.colored.retain(|color| {
        let mut need = Quantity::from(1);
        pay(CostPart::Color(*color), &mut need);
        !need.is_zero()
    });
    pay(CostPart::Generic, &mut left.generic);
    (shares, left)
}

/// Takes up to `amount` of one part off `cost`; what was taken.
pub(crate) fn take_part(cost: &mut ManaCost, part: CostPart, amount: &Quantity) -> Quantity {
    let mut taken = Quantity::zero();
    match part {
        CostPart::Generic => {
            taken = cost.generic.clone().min(amount.clone());
            cost.generic.subtract(&taken);
        }
        CostPart::Color(color) => {
            while taken < *amount
                && let Some(at) = cost.colored.iter().position(|c| *c == color)
            {
                cost.colored.remove(at);
                taken.add(&1.into());
            }
        }
        CostPart::Only(by) => {
            for part in cost.parts.iter_mut().filter(|part| part.by == by) {
                let mut most = amount.clone();
                most.subtract(&taken);
                let most = most.min(part.amount.clone());
                part.amount.subtract(&most);
                taken.add(&most);
            }
            cost.parts.retain(|part| !part.amount.is_zero());
        }
    }
    taken
}

/// Puts one symbol, or one generic mana, back on `cost`.
pub(crate) fn give_part(cost: &mut ManaCost, part: CostPart) {
    match part {
        CostPart::Generic => cost.generic.add(&1.into()),
        CostPart::Color(color) => cost.colored.push(color),
        CostPart::Only(by) => cost.add_part(ManaPart {
            amount: 1.into(),
            by,
            reducible: false,
        }),
    }
}

/// Pays `amount` of `color` into a source's own cost, its symbol before the
/// generic mana; what didn't fit is left in `amount`.
pub(crate) fn pay_own(cost: &mut ManaCost, color: Color, amount: &mut Quantity) {
    for part in [CostPart::Color(color), CostPart::Generic] {
        let taken = take_part(cost, part, amount);
        amount.subtract(&taken);
    }
}

/// Which mana may pay a source's own cost besides what is picked for it. It is
/// never mana picked for something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// The unrestricted mana of the activations, but what is spare.
    Made,
    /// That if it is enough without mana that is kept, else the reserve too.
    MadeFirst,
    /// All unrestricted mana.
    Pool,
    /// Restricted mana too.
    Any,
}

/// How much of each lot, by index, a payment takes.
type Used = Vec<(usize, Quantity)>;

/// How much of each lot pays the own `cost` of `source`, `kept` mana last, and
/// whether it takes any of that; none when it can't be paid yet.
pub(crate) fn fund(
    source: &SourceUse,
    cost: &ManaCost,
    lots: &[Lot],
    reach: Reach,
    kept: &Kept,
) -> Option<(Used, bool)> {
    let mut due = cost.clone();
    let mut used = vec![];
    for (at, lot) in lots.iter().enumerate() {
        if matches!(&lot.pick, Some(For::Own(own)) if own == source) {
            let mut over = lot.amount.clone();
            pay_own(&mut due, lot.color, &mut over);
            if !over.is_zero() {
                return None;
            }
            used.push((at, lot.amount.clone()));
        }
    }
    let pay = |reserve: bool, scoped: bool| {
        let mut free: Vec<_> = (lots.iter().enumerate())
            .filter(|(_, lot)| {
                lot.pick.is_none()
                    && (reserve || !lot.reserve)
                    && (reach != Reach::Made || !lot.spare)
                    && (!lot.ruled || scoped && lot.spendable)
            })
            .collect();
        // Of one color, restricted mana goes first; then the reserve, unless
        // the activations' own mana is to be tried first.
        let late = reach == Reach::MadeFirst;
        free.sort_by_key(|(_, lot)| (!lot.ruled, lot.reserve == late));
        let mut have = BTreeMap::<Color, Quantity>::new();
        for (_, lot) in &free {
            have.entry(lot.color).or_default().add(&lot.amount);
        }
        let mut kept = kept.clone();
        if reach == Reach::MadeFirst && !reserve {
            // The payment may spend the reserve too.
            for lot in lots.iter().filter(|lot| lot.free_reserve()) {
                kept.make(lot.color, &lot.amount);
            }
        }
        let mut need = spend_keeping(&due, &have, &kept)?;
        let touched = kept.touched_by(&need, &have);
        let mut rows = vec![];
        for (at, lot) in free {
            if let Some(need) = need.get_mut(&lot.color) {
                let amount = lot.amount.clone().min(need.clone());
                if !amount.is_zero() {
                    need.subtract(&amount);
                    rows.push((at, amount));
                }
            }
        }
        Some((rows, touched))
    };
    let (rest, touched) = match reach {
        Reach::Made => pay(false, false),
        Reach::MadeFirst => {
            let spare = |reserve| pay(reserve, false).filter(|(_, touched)| !touched);
            (spare(false).or_else(|| spare(true)))
                .or_else(|| pay(false, false))
                .or_else(|| pay(true, false))
        }
        Reach::Pool => pay(true, false),
        Reach::Any => pay(true, false).or_else(|| pay(true, true)),
    }?;
    used.extend(rest);
    Some((used, touched))
}

/// The mana side of an auto-pay: what the seat's picks and the preview's
/// split leave to spend at each decision of the run.
pub struct ManaRun {
    /// No reserve mana is spent but what the seat picked.
    by_hand: bool,
    /// What still floats of the pool the run began with.
    reserve: Vec<Lot>,
    /// The picked and spare mana of each planned source that hasn't made it
    /// yet.
    planned: Vec<(SourceUse, Vec<Lot>)>,
    /// Such mana that the run has made.
    made: Vec<Lot>,
    /// The activated sources that may still wait for their own cost.
    waiting: Vec<SourceUse>,
    /// The sources the run has activated.
    activated: Vec<ObjectHandle>,
    /// How the preview's run paid each source's own cost.
    owns: OwnCosts,
    /// The answers to the color questions that need no asking.
    named: Vec<NamedColor>,
    /// What the payment's symbols ask besides, for those who read the mana.
    strict: Vec<Strict>,
}

/// How a run pays its sources' own costs.
#[derive(Clone, Debug, Default)]
pub(crate) struct OwnCosts {
    /// By source: how many steps had run when it was paid, and the mana that
    /// this left for the rest of the plan.
    pub paid: Vec<(SourceUse, usize, Kept)>,
    /// A source waits for later steps rather than take kept mana.
    pub patient: bool,
}

impl ManaRun {
    pub fn new(staging: &Staging<'_>) -> Self {
        let (reserve, planned) = staging.picked_lots();
        let (owns, strict) = staging.own_costs();
        Self {
            by_hand: staging.by_hand(),
            reserve,
            planned,
            owns,
            strict,
            named: staging.named_colors(),
            ..Self::unpicked(None)
        }
    }

    /// A run that starts with `pool` and has no picks.
    pub fn unpicked(pool: Option<&ManaPool>) -> Self {
        Self {
            by_hand: false,
            reserve: pool.map(Lot::reserve).unwrap_or_default(),
            planned: vec![],
            made: vec![],
            waiting: vec![],
            activated: vec![],
            owns: OwnCosts::default(),
            named: vec![],
            strict: vec![],
        }
    }

    /// The run activates `source` next.
    pub fn activated(&mut self, source: &ObjectHandle) {
        let nth = self.activated.iter().filter(|used| *used == source).count();
        self.waiting.push((source.clone(), nth));
        self.activated.push(source.clone());
    }

    /// CR 605.4a: the answer when `by` asks for the color of its mana as the
    /// source just activated is tapped; none when that is for the seat.
    pub fn name(&mut self, by: Option<&ObjectHandle>, asked: &Decision<Viewer>) -> Option<Answer> {
        let (source, _) = self.waiting.last()?;
        // CR 106.1a: a split names a color for each mana.
        let count = match &asked.shape {
            Shape::Distribute { total, .. } => total.to_usize()?,
            _ => 1,
        };
        let named: Vec<_> = (self.named.iter().enumerate())
            .filter(|(_, named)| named.source == *source && Some(&named.by) == by)
            .filter_map(|(at, named)| {
                Some((at, asked.index(&Candidate::Color { color: named.color })?))
            })
            .take(count)
            .collect();
        if named.len() < count {
            return None;
        }
        for (at, _) in named.iter().rev() {
            self.named.remove(*at);
        }
        Some(match &asked.shape {
            Shape::Distribute { buckets, .. } => Answer::Distribute {
                amounts: (buckets.iter())
                    .map(|bucket| {
                        let same = named.iter().filter(|(_, pick)| *pick == bucket.candidate);
                        Quantity::from(same.count() as i64)
                    })
                    .collect(),
            },
            _ => Answer::Pick {
                picks: vec![named.iter().map(|(_, pick)| *pick).collect()],
            },
        })
    }

    /// A decision is open for the payment itself, or for `source`'s own
    /// cost: every source activated since then has made its mana.
    pub fn reached(&mut self, source: Option<&ObjectHandle>) {
        let still = match source {
            None => 0,
            Some(source) => (self.waiting.iter())
                .rposition(|(waiting, _)| waiting == source)
                .map_or(self.waiting.len(), |at| at + 1),
        };
        for source in self.waiting.drain(still..) {
            if let Some(at) = self
                .planned
                .iter()
                .position(|(planned, _)| *planned == source)
            {
                self.made.extend(self.planned.remove(at).1);
            }
        }
    }

    /// The pool as lots; none when mana the seat picked isn't there. A pool
    /// for a source's own cost shows just the restricted mana it may spend.
    fn lots(&self, pool: &ManaPool, own: bool) -> Option<Vec<Lot>> {
        let mut lots = vec![];
        for mut made in Lot::reserve(pool) {
            made.reserve = false;
            for held in self.reserve.iter().chain(&self.made) {
                if held.same_kind(&made.key) {
                    let amount = held.amount.clone().min(made.amount.clone());
                    if amount != held.amount && held.pick.is_some() {
                        return None;
                    }
                    made.amount.subtract(&amount);
                    lots.push(Lot {
                        amount,
                        group: made.group,
                        ..held.clone()
                    });
                }
            }
            lots.push(made);
        }
        let shown = |held: &&Lot| lots.iter().any(|l| l.same_kind(&held.key));
        let mut picked = (self.reserve.iter().chain(&self.made))
            .filter(|held| held.pick.is_some() && !held.amount.is_zero());
        picked
            .all(|held| shown(&held) || own && held.ruled)
            .then_some(lots)
    }

    /// What pays the payment's cost, or `source`'s own, with `last` once the
    /// plan has no more activations; none when that isn't covered yet.
    fn pays(
        &self,
        source: Option<&ObjectHandle>,
        cost: &ManaCost,
        pool: &ManaPool,
        last: bool,
    ) -> Option<(Vec<Lot>, Used)> {
        let lots = self.lots(pool, source.is_some())?;
        let used = match source {
            Some(source) => {
                let reach = match (self.by_hand, last) {
                    (true, _) => Reach::Made,
                    (false, false) => Reach::Pool,
                    (false, true) => Reach::Any,
                };
                let source = (self.waiting.iter().rev())
                    .find(|(waiting, _)| waiting == source)
                    .cloned()
                    .unwrap_or_else(|| (source.clone(), 0));
                let paid = self.owns.paid.iter().find(|(own, ..)| *own == source);
                let waits = paid.is_none_or(|(_, steps, _)| self.activated.len() < *steps);
                if self.owns.patient && waits && !last {
                    return None;
                }
                let kept = paid.map(|(.., kept)| kept.clone()).unwrap_or_default();
                fund(&source, cost, &lots, reach, &kept)?.0
            }
            None => {
                let own = |lot: &Lot| matches!(lot.pick, Some(For::Own(_)));
                if !self.planned.is_empty() || lots.iter().any(own) {
                    return None;
                }
                let split = split(cost, &self.strict, &lots, last && !self.by_hand);
                let covered = split.covered() && (split.strict || last);
                let shares = split
                    .shares
                    .into_iter()
                    .map(|share| (share.lot, share.amount));
                covered.then(|| shares.collect())?
            }
        };
        Some((lots, used))
    }

    /// Whether to stop activating and pay.
    pub fn covers(
        &self,
        source: Option<&ObjectHandle>,
        cost: &ManaCost,
        pool: &ManaPool,
        last: bool,
    ) -> bool {
        self.pays(source, cost, pool, last).is_some()
    }

    /// The payment, taken off the mana the run keeps.
    pub fn spend(
        &mut self,
        source: Option<&ObjectHandle>,
        cost: &ManaCost,
        pool: &ManaPool,
    ) -> Option<PayAnswer> {
        let (lots, used) = self.pays(source, cost, pool, true)?;
        let mut spent = BTreeMap::<u32, Quantity>::new();
        for (at, amount) in used {
            let lot = &lots[at];
            let mut due = amount.clone();
            for kept in self
                .reserve
                .iter_mut()
                .chain(&mut self.made)
                .filter(|kept| {
                    (kept.reserve, &kept.pick, kept.spare) == (lot.reserve, &lot.pick, lot.spare)
                        && kept.same_kind(&lot.key)
                })
            {
                let taken = due.clone().min(kept.amount.clone());
                kept.amount.subtract(&taken);
                due.subtract(&taken);
            }
            spent.entry(lot.group?).or_default().add(&amount);
        }
        self.reserve.retain(|lot| !lot.amount.is_zero());
        self.made.retain(|lot| !lot.amount.is_zero());
        let units = (spent.into_iter())
            .map(|(group, amount)| GroupSpend { group, amount })
            .collect();
        Some(PayAnswer::Spend { units })
    }
}

/// The unpicked mana that this payment may spend, as a pool.
pub(crate) fn free_pool(lots: &[Lot]) -> ManaPool {
    let mut pool = BTreeMap::<(bool, &str, Color, SourceMarks), Quantity>::new();
    for lot in (lots.iter()).filter(|lot| lot.pick.is_none() && lot.spendable) {
        pool.entry((lot.ruled, &lot.key, lot.color, lot.from))
            .or_default()
            .add(&lot.amount);
    }
    (pool.into_iter())
        .filter(|(_, amount)| !amount.is_zero())
        .map(|((ruled, key, color, from), amount)| VisibleMana {
            key: key.to_owned(),
            marks: from.iter().collect(),
            rule: ruled.then(|| VisibleManaRule {
                key: key.to_owned(),
                label: String::new(),
                short_label: String::new(),
            }),
            ..VisibleMana::plain(color, amount)
        })
        .collect()
}
