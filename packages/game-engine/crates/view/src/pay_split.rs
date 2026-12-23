//! The one split of a payment's mana: which mana pays which part of a cost.
//! The preview runs it over a staged plan, and auto-pay over the real pool.
//! CR 106.6, 601.2g-h, 605.3a, 609.4b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{
    Answer, Candidate, CostPart, Decision, ManaFrom, ManaPool, ObjectHandle, PayAnswer,
    RestrictedSpend, Staging, Viewer, VisibleRestrictedMana, pay_staged::NamedColor,
    shape::spend_answer,
};
use mtg_contracts::mana_spend::{Kept, PAYMENT_ORDER, spend_keeping};
use mtg_contracts::{Color, ManaCost, Quantity};
use std::collections::BTreeMap;

/// What the seat picked some mana for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// `slot` is the part of the payment's `cost`; `label` the symbol the
    /// seat named. They differ when mana of any kind pays it (CR 609.4b).
    Part { slot: CostPart, label: CostPart },
    /// The own mana cost of a staged source.
    Own(ObjectHandle),
}

/// Mana of one color and kind from one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lot {
    /// It floated before the first activation.
    pub reserve: bool,
    /// The staged source that makes it, where that is known.
    pub source: Option<ObjectHandle>,
    /// The bucket of restricted mana in the decision's pool.
    pub bucket: Option<u32>,
    /// The key of restricted mana.
    pub key: Option<String>,
    /// This payment may spend it (CR 106.6).
    pub spendable: bool,
    pub color: Color,
    /// The seat is asked for its color as it is made (CR 605.4a), and any it
    /// may name pays as well as `color`.
    pub asked: bool,
    pub amount: Quantity,
    pub pick: Option<For>,
}

impl Lot {
    /// The color, where it is known before the mana is made.
    pub fn known_color(&self) -> Option<Color> {
        (!self.asked).then_some(self.color)
    }

    fn same_kind(&self, key: Option<&str>, color: Color) -> bool {
        self.key.as_deref() == key && self.color == color
    }

    /// Unrestricted reserve that the seat picked for nothing.
    fn free_reserve(&self) -> bool {
        self.reserve && self.pick.is_none() && self.key.is_none()
    }

    pub fn from(&self) -> ManaFrom {
        match &self.source {
            Some(source) => ManaFrom::Step {
                source: source.clone(),
            },
            None => ManaFrom::Pool {
                bucket: self.bucket,
            },
        }
    }

    /// The pool's mana as unpicked reserve.
    pub fn reserve(pool: &ManaPool) -> Vec<Self> {
        let lot = |bucket, key, color, amount: &Quantity| Self {
            reserve: true,
            source: None,
            bucket,
            key,
            spendable: true,
            color,
            asked: false,
            amount: amount.clone(),
            pick: None,
        };
        let open =
            (pool.unrestricted.iter()).map(|(color, amount)| lot(None, None, *color, amount));
        let scoped = (0u32..).zip(&pool.restricted);
        open.chain(scoped.map(|(i, b)| lot(Some(i), Some(b.key.clone()), b.color, &b.amount)))
            .filter(|lot| !lot.amount.is_zero())
            .collect()
    }

    /// Moves `amount` of one kind of unpicked reserve to `pick`; false when
    /// `lots` holds less.
    pub fn set_aside(
        lots: &mut Vec<Self>,
        key: Option<&str>,
        color: Color,
        pick: &For,
        amount: &Quantity,
    ) -> bool {
        let free = |lot: &&mut Self| lot.pick.is_none() && lot.reserve && lot.same_kind(key, color);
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
        let same = |lot: &&mut Self| lot.pick == picked.pick && lot.same_kind(key, color);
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
}

impl Split {
    pub fn covered(&self) -> bool {
        self.fits && self.left.colored.is_empty() && self.left.generic.is_zero()
    }
}

/// Splits `cost`: picks first, then its colored symbols in order, then its
/// generic mana. Unpicked mana goes in one order: what the activations made
/// before the reserve, restricted before the rest, then [`PAYMENT_ORDER`].
/// Without `reserve`, only picked reserve pays.
pub(crate) fn split(cost: &ManaCost, lots: &[Lot], reserve: bool) -> Split {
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
        (lot.reserve, lot.key.is_none(), lot.key.as_deref(), color)
    });
    let mut pay = |slot, need: &mut Quantity| {
        for (at, lot, spare) in &mut free {
            if let CostPart::Color(color) = slot
                && color != lot.color
            {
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
    Split { shares, left, fits }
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
    }
    taken
}

/// Puts one symbol, or one generic mana, back on `cost`.
pub(crate) fn give_part(cost: &mut ManaCost, part: CostPart) {
    match part {
        CostPart::Generic => cost.generic.add(&1.into()),
        CostPart::Color(color) => cost.colored.push(color),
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

/// Which mana may pay a source's own cost besides the reserve picked for it.
/// It is never mana picked for something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// The unrestricted mana of the activations.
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

/// How much of each lot pays `source`'s own `cost`, `kept` mana last, and
/// whether it takes any of that; none when it can't be paid yet.
pub(crate) fn fund(
    source: &ObjectHandle,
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
                    && (lot.key.is_none() || scoped && lot.spendable)
            })
            .collect();
        // Of one color, restricted mana goes first; then the reserve, unless
        // the activations' own mana is to be tried first.
        let late = reach == Reach::MadeFirst;
        free.sort_by_key(|(_, lot)| (lot.key.is_none(), lot.reserve == late));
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
    /// The picked mana of each planned source that hasn't made it yet.
    planned: Vec<(ObjectHandle, Vec<Lot>)>,
    /// Picked mana the run has made.
    made: Vec<Lot>,
    /// The activated sources that may still wait for their own cost.
    waiting: Vec<ObjectHandle>,
    /// How many sources the run has activated.
    activated: usize,
    /// How the preview's run paid each source's own cost.
    owns: OwnCosts,
    /// The answers to the color questions that need no asking.
    named: Vec<NamedColor>,
}

/// How a run pays its sources' own costs.
#[derive(Clone, Debug, Default)]
pub(crate) struct OwnCosts {
    /// By source: how many steps had run when it was paid, and the mana that
    /// this left for the rest of the plan.
    pub paid: Vec<(ObjectHandle, usize, Kept)>,
    /// A source waits for later steps rather than take kept mana.
    pub patient: bool,
}

impl ManaRun {
    pub fn new(staging: &Staging<'_>) -> Self {
        let (reserve, planned) = staging.picked_lots();
        Self {
            by_hand: staging.by_hand(),
            reserve,
            planned,
            owns: staging.own_costs(),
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
            activated: 0,
            owns: OwnCosts::default(),
            named: vec![],
        }
    }

    /// The run activates `source` next.
    pub fn activated(&mut self, source: &ObjectHandle) {
        self.waiting.push(source.clone());
        self.activated += 1;
    }

    /// CR 605.4a: the answer when `by` asks for a color as the source just
    /// activated is tapped; none when that is for the seat.
    pub fn name(&mut self, by: Option<&ObjectHandle>, asked: &Decision<Viewer>) -> Option<Answer> {
        let source = self.waiting.last()?;
        let (at, pick) = self.named.iter().enumerate().find_map(|(at, named)| {
            let color = Candidate::Color { color: named.color };
            let pick = asked.index(&color)?;
            (named.source == *source && Some(&named.by) == by).then_some((at, pick))
        })?;
        self.named.remove(at);
        Some(Answer::Pick {
            picks: vec![vec![pick]],
        })
    }

    /// A decision is open for the payment itself, or for `source`'s own
    /// cost: every source activated since then has made its mana.
    pub fn reached(&mut self, source: Option<&ObjectHandle>) {
        let still = match source {
            None => 0,
            Some(source) => (self.waiting.iter())
                .rposition(|waiting| waiting == source)
                .map_or(self.waiting.len(), |at| at + 1),
        };
        for source in self.waiting.drain(still..) {
            if let Some(at) = self
                .planned
                .iter()
                .position(|(object, _)| *object == source)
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
                if held.same_kind(made.key.as_deref(), made.color) {
                    let amount = held.amount.clone().min(made.amount.clone());
                    if amount != held.amount && held.pick.is_some() {
                        return None;
                    }
                    made.amount.subtract(&amount);
                    lots.push(Lot {
                        amount,
                        bucket: made.bucket,
                        ..held.clone()
                    });
                }
            }
            lots.push(made);
        }
        let shown = |held: &&Lot| {
            lots.iter()
                .any(|l| l.same_kind(held.key.as_deref(), held.color))
        };
        let mut picked = (self.reserve.iter().chain(&self.made))
            .filter(|held| held.pick.is_some() && !held.amount.is_zero());
        picked
            .all(|held| shown(&held) || own && held.key.is_some())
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
                let paid = self.owns.paid.iter().find(|(own, ..)| own == source);
                let waits = paid.is_none_or(|(_, steps, _)| self.activated < *steps);
                if self.owns.patient && waits && !last {
                    return None;
                }
                let kept = paid.map(|(.., kept)| kept.clone()).unwrap_or_default();
                fund(source, cost, &lots, reach, &kept)?.0
            }
            None => {
                let own = |lot: &Lot| matches!(lot.pick, Some(For::Own(_)));
                if !self.planned.is_empty() || lots.iter().any(own) {
                    return None;
                }
                let split = split(cost, &lots, last && !self.by_hand);
                let covered = split.covered();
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
        let mut unrestricted = BTreeMap::<Color, Quantity>::new();
        let mut restricted = BTreeMap::<u32, Quantity>::new();
        for (at, amount) in used {
            let lot = &lots[at];
            let kept = (self.reserve.iter_mut()).find(|kept| {
                lot.reserve
                    && kept.pick == lot.pick
                    && kept.same_kind(lot.key.as_deref(), lot.color)
            });
            if let Some(kept) = kept {
                kept.amount.subtract(&amount);
            }
            match lot.bucket {
                Some(bucket) => restricted.entry(bucket).or_default().add(&amount),
                None => unrestricted.entry(lot.color).or_default().add(&amount),
            }
        }
        self.reserve.retain(|lot| !lot.amount.is_zero());
        let restricted = (restricted.into_iter())
            .map(|(bucket, amount)| RestrictedSpend { bucket, amount })
            .collect();
        Some(spend_answer(unrestricted, restricted))
    }
}

/// The unpicked mana that this payment may spend, as a pool.
pub(crate) fn free_pool(lots: &[Lot]) -> ManaPool {
    let mut pool = ManaPool {
        unrestricted: BTreeMap::new(),
        restricted: vec![],
    };
    for lot in lots
        .iter()
        .filter(|lot| lot.pick.is_none() && lot.spendable)
    {
        match &lot.key {
            None => pool
                .unrestricted
                .entry(lot.color)
                .or_default()
                .add(&lot.amount),
            Some(key) => pool.restricted.push(VisibleRestrictedMana {
                key: key.clone(),
                color: lot.color,
                amount: lot.amount.clone(),
                label: String::new(),
                short_label: String::new(),
            }),
        }
    }
    pool
}
