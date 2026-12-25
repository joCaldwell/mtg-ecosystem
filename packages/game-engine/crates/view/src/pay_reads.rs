//! What a spell's payment gives those who read the mana spent on it, and the
//! stricter cost whose payment gives the most. CR 601.2h, 702.44a.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::pay_split::take_part;
use crate::{CostPart, ManaPool, ObjectHandle, PayAnswer};
use mtg_contracts::mana_spend::Fund;
use mtg_contracts::{
    Color, ManaCost, ManaPart, ManaTest, ManaTypes, Quantity, SourceMarks, SpentGoal, SpentMeasure,
    SpentRead,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeSet;

pub(crate) const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

/// Rules text that reads the mana spent on the spell being paid for.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpentWish {
    /// The spell itself, or the permanent that reads it.
    pub by: ObjectHandle,
    pub read: SpentRead,
}

/// `amount` of the symbols `slot` of a cost, which only mana that passes
/// `test` may pay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Strict {
    pub slot: CostPart,
    pub test: ManaTest,
    pub amount: Quantity,
}

impl Strict {
    pub fn part(&self) -> CostPart {
        part_of(self.test)
    }
}

fn part_of(test: ManaTest) -> CostPart {
    match Vec::from(test.colors)[..] {
        _ if test == ManaTest::ANY => CostPart::Generic,
        [color] if test.from.is_none() => CostPart::Color(color),
        _ => CostPart::Only(test),
    }
}

fn test_of(part: CostPart) -> ManaTest {
    match part {
        CostPart::Generic => ManaTest::ANY,
        CostPart::Color(color) => ManaTest::color(color),
        CostPart::Only(test) => test,
    }
}

/// `cost` with the symbols of `strict` made stricter; none when it doesn't
/// have them all.
pub(crate) fn stricter(cost: &ManaCost, strict: &[Strict]) -> Option<ManaCost> {
    let mut cost = cost.clone();
    for unit in strict {
        if take_part(&mut cost, unit.slot, &unit.amount) != unit.amount {
            return None;
        }
    }
    for unit in strict {
        match unit.part() {
            CostPart::Color(color) => {
                let amount = unit.amount.to_usize()?;
                cost.colored.extend(std::iter::repeat_n(color, amount));
            }
            _ => cost.add_part(ManaPart {
                amount: unit.amount.clone(),
                by: unit.test,
                reducible: false,
            }),
        }
    }
    Some(cost)
}

/// Whether all mana that passes `test` passes `wanted` too.
fn implies(test: &ManaTest, wanted: &ManaTest) -> bool {
    let colors = Vec::from(test.colors);
    (wanted.colors.is_empty()
        || !colors.is_empty() && colors.iter().all(|c| wanted.colors.contains(*c)))
        && (wanted.from.is_none() || wanted.from == test.from)
}

/// The test for mana that passes both; none when no mana may, or no one test
/// says it.
fn both(a: &ManaTest, b: &ManaTest) -> Option<ManaTest> {
    let colors = match (a.colors.is_empty(), b.colors.is_empty()) {
        (true, _) => b.colors,
        (_, true) => a.colors,
        _ => {
            let shared: ManaTypes = a.colors.iter().filter(|c| b.colors.contains(*c)).collect();
            if shared.is_empty() {
                return None;
            }
            shared
        }
    };
    let from = match (a.from, b.from) {
        (Some(a), Some(b)) if a != b => return None,
        (a, b) => a.or(b),
    };
    Some(ManaTest { colors, from })
}

fn count(amount: &Quantity) -> u32 {
    amount.to_u32().unwrap_or(u32::MAX)
}

/// What `spent` measures.
fn measured(measure: SpentMeasure, spent: &[Fund]) -> u32 {
    let sum = |test: ManaTest| {
        let paid = spent.iter().filter(|fund| fund.pays(&test));
        paid.fold(0_u32, |sum, fund| sum.saturating_add(count(&fund.amount)))
    };
    let colors = COLORS.map(|color| sum(ManaTest::color(color)));
    match measure {
        SpentMeasure::Mana { test } => sum(test),
        SpentMeasure::Colors {} => colors.iter().filter(|sum| **sum > 0).count() as u32,
        SpentMeasure::SameColor {} => colors.into_iter().max().unwrap_or_default(),
    }
}

/// How well `spent` serves `read`: 1 or 0 for a condition, else how much.
fn served(read: &SpentRead, spent: &[Fund]) -> u32 {
    let measured = measured(read.measure, spent);
    match read.goal {
        SpentGoal::AtLeast { amount } => u32::from(measured >= amount),
        SpentGoal::AtMost { amount } => u32::from(measured <= amount),
        SpentGoal::More {} => measured,
    }
}

/// [`served`] for each read.
pub(crate) fn serves(reads: &[SpentWish], spent: &[Fund]) -> Vec<u32> {
    reads.iter().map(|wish| served(&wish.read, spent)).collect()
}

#[derive(Clone)]
struct Unit {
    slot: CostPart,
    test: ManaTest,
    amount: u32,
}

/// The symbols of a cost, some already made stricter.
struct Units<'a, P> {
    units: Vec<Unit>,
    /// What the seat's picks spend besides.
    picked: &'a [Fund],
    /// How well each read is served so far.
    reached: Vec<u32>,
    /// No read is served better than this.
    most: Option<&'a [u32]>,
    /// Whether a payment that makes these symbols this strict, and serves the
    /// reads at least this well, can be made. Last: the read that is new.
    pays: P,
}

fn strict(units: &[Unit]) -> Vec<Strict> {
    (units.iter())
        .filter(|unit| unit.amount > 0 && test_of(unit.slot) != unit.test)
        .map(|unit| Strict {
            slot: unit.slot,
            test: unit.test,
            amount: Quantity::from_u64(unit.amount.into()),
        })
        .collect()
}

/// The strictest form of `cost` that `pays` allows: first what saves the
/// spell, then each other condition, then what counts each mana. `picked` is
/// spent besides, and `most` is the best that each read can be served.
pub(crate) fn strictest(
    cost: &ManaCost,
    picked: &[Fund],
    reads: &[SpentWish],
    most: Option<&[u32]>,
    pays: impl FnMut(&[Strict], &[u32], usize) -> bool,
) -> (Vec<Strict>, Vec<u32>) {
    let generic = (CostPart::Generic, count(&cost.generic));
    let colored: BTreeSet<Color> = cost.colored.iter().copied().collect();
    let colored = colored.into_iter().map(|color| {
        let amount = cost.colored.iter().filter(|c| **c == color).count();
        (CostPart::Color(color), amount as u32)
    });
    let parts = (cost.parts.iter()).map(|part| (CostPart::Only(part.by), count(&part.amount)));
    let mut units = Units {
        units: (std::iter::once(generic).chain(parts).chain(colored))
            .map(|(slot, amount)| Unit {
                slot,
                test: test_of(slot),
                amount,
            })
            .collect(),
        picked,
        reached: vec![0; reads.len()],
        most,
        pays,
    };
    let mut order: Vec<_> = (0..reads.len()).collect();
    order.sort_by_key(|&at| {
        let read = &reads[at].read;
        (!read.saves, read.goal == SpentGoal::More {})
    });
    for at in order {
        units.serve(at, &reads[at].read);
    }
    (strict(&units.units), units.reached)
}

impl<P: FnMut(&[Strict], &[u32], usize) -> bool> Units<'_, P> {
    /// How much of the payment surely passes `test`.
    fn sure(&self, test: &ManaTest) -> u32 {
        let units = self.units.iter().filter(|unit| implies(&unit.test, test));
        let units = units.map(|unit| unit.amount);
        let picked = self.picked.iter().filter(|fund| fund.pays(test));
        units
            .chain(picked.map(|fund| count(&fund.amount)))
            .fold(0, u32::saturating_add)
    }

    /// Makes `more` symbols pass `test` too, if that can be paid.
    fn tighten(&mut self, test: &ManaTest, more: u32, at: usize, value: u32) -> bool {
        let mut reached = self.reached.clone();
        reached[at] = value;
        let mut tried = vec![];
        // Generic mana first, else the symbols of a color first.
        for back in [false, true] {
            let mut units = self.units.clone();
            let mut order: Vec<_> = (0..units.len()).collect();
            if back {
                order.reverse();
            }
            let mut left = more;
            for index in order {
                let unit = &units[index];
                let Some(shared) = both(&unit.test, test).filter(|_| !implies(&unit.test, test))
                else {
                    continue;
                };
                let amount = unit.amount.min(left);
                left -= amount;
                let stricter = Unit {
                    slot: unit.slot,
                    test: shared,
                    amount,
                };
                units[index].amount -= amount;
                units.push(stricter);
            }
            units.retain(|unit| unit.amount > 0);
            if left > 0 {
                return false;
            }
            let strict = strict(&units);
            if tried == strict {
                return false;
            }
            if (self.pays)(&strict, &reached, at) {
                (self.units, self.reached) = (units, reached);
                return true;
            }
            tried = strict;
        }
        false
    }

    /// The most symbols that can be made to pass `test`, up to `cap` with
    /// those that do. A payment for more of them is one for fewer too.
    fn most_of(&mut self, test: &ManaTest, cap: u32, at: usize) {
        let sure = self.sure(test);
        let room = (self.units.iter())
            .filter(|unit| !implies(&unit.test, test) && both(&unit.test, test).is_some())
            .fold(0, |sum: u32, unit| sum.saturating_add(unit.amount));
        self.reached[at] = self.reached[at].max(sure);
        let (mut low, mut high) = (0, room.min(cap.saturating_sub(sure)));
        let start = self.units.clone();
        // All of them first: `cap` is seldom out of reach.
        let mut more = high;
        while low < high {
            let best = std::mem::replace(&mut self.units, start.clone());
            if self.tighten(test, more, at, sure + more) {
                low = more;
            } else {
                self.units = best;
                high = more - 1;
            }
            more = high - (high - low) / 2;
        }
    }

    fn serve(&mut self, at: usize, read: &SpentRead) {
        let cap = self.most.map_or(u32::MAX, |most| most[at]);
        if cap == 0 {
            return;
        }
        let least = match read.goal {
            SpentGoal::AtLeast { amount } => Some(amount),
            SpentGoal::More {} => None,
            SpentGoal::AtMost { .. } => return,
        };
        let colors = COLORS.map(ManaTest::color);
        match (read.measure, least) {
            (SpentMeasure::Mana { test }, None) => self.most_of(&test, cap, at),
            (SpentMeasure::Mana { test }, Some(least)) => {
                self.at_least(&test, least, at);
            }
            (SpentMeasure::SameColor {}, Some(least)) => {
                // The color that the cost already asks for the most comes first.
                let mut colors = colors.to_vec();
                colors.sort_by_key(|test| std::cmp::Reverse(self.sure(test)));
                let _ = colors.iter().any(|test| self.at_least(test, least, at));
            }
            (SpentMeasure::SameColor {}, None) => {
                let start = (self.units.clone(), self.reached.clone());
                let mut best = start.clone();
                for test in &colors {
                    (self.units, self.reached) = start.clone();
                    self.most_of(test, cap, at);
                    if self.reached[at] > best.1[at] {
                        best = (self.units.clone(), self.reached.clone());
                    }
                }
                (self.units, self.reached) = best;
            }
            (SpentMeasure::Colors {}, least) => {
                let start = (self.units.clone(), self.reached.clone());
                let (missing, sure): (Vec<_>, Vec<_>) =
                    (colors.into_iter()).partition(|test| self.sure(test) == 0);
                let mut have = sure.len() as u32;
                // A step on the way to a condition serves nothing yet.
                let value = |have| least.map_or(have, |least| u32::from(have >= least));
                self.reached[at] = value(have);
                for test in &missing {
                    if have >= least.unwrap_or(cap) {
                        break;
                    }
                    if self.tighten(test, 1, at, value(have + 1)) {
                        have += 1;
                    }
                }
                if least.is_some_and(|least| have < least) {
                    (self.units, self.reached) = start;
                }
            }
        }
    }

    fn at_least(&mut self, test: &ManaTest, least: u32, at: usize) -> bool {
        let more = least.saturating_sub(self.sure(test));
        if more == 0 {
            self.reached[at] = 1;
            return true;
        }
        let colors = Vec::from(test.colors);
        let one = |color: &Color| ManaTest {
            colors: std::iter::once(*color).collect(),
            ..*test
        };
        // A source with a cost of its own is planned for one color at a time.
        self.tighten(test, more, at, 1)
            || colors.len() > 1 && (colors.iter()).any(|c| self.tighten(&one(c), more, at, 1))
    }
}

impl ManaPool {
    /// [`Self::spend`], with the mana that serves `reads` best.
    pub fn spend_for(&self, cost: &ManaCost, reads: &[SpentWish]) -> Option<PayAnswer> {
        let spend = |strict: &[Strict]| self.spend(&stricter(cost, strict)?);
        let (strict, _) = strictest(cost, &[], reads, None, |strict, _, _| {
            spend(strict).is_some()
        });
        spend(&strict)
    }
}

/// Mana that one source may add: up to `amount`, each of any of `kinds`.
pub(crate) struct Offered {
    pub kinds: Vec<(Color, SourceMarks)>,
    pub amount: u32,
    /// The source asks for mana itself.
    pub costs: bool,
}

/// What a payment may be made of.
pub(crate) struct Offers {
    pub mana: Vec<Offered>,
    /// The least that one of the sources that cost mana asks for.
    pub fee: u32,
    /// Something other than mana may pay too.
    pub taps: bool,
}

/// One symbol to pay, and whether only mana that costs none may.
type Asked = (ManaTest, bool);

impl Offers {
    /// Whether different mana could pay each symbol of `cost`. Of what the
    /// sources ask for only the first one's is counted, so this may hold
    /// where nothing pays, and never the other way round.
    pub fn could_pay(&self, cost: &ManaCost) -> bool {
        // CR 605.3a: the first of them is paid with mana from elsewhere.
        [None, Some(self.fee)].into_iter().any(|fee| {
            let generic = count(&cost.generic);
            let asked = (fee.map(|fee| ((ManaTest::ANY, true), fee)).into_iter())
                .chain((cost.colored.iter()).map(|color| ((ManaTest::color(*color), false), 1)))
                .chain((cost.parts.iter()).map(|part| ((part.by, false), count(&part.amount))))
                .chain((!self.taps).then_some(((ManaTest::ANY, false), generic)));
            let offered: Vec<_> = (self.mana.iter())
                .filter(|offered| fee.is_some() || !offered.costs)
                .collect();
            // By source: what its mana pays now.
            let mut paying: Vec<Vec<(Asked, u32)>> = offered.iter().map(|_| vec![]).collect();
            for (asked, mut amount) in asked {
                while amount > 0 {
                    let mut tried = vec![false; offered.len()];
                    let paid = place(asked, amount, &offered, &mut paying, &mut tried);
                    if paid == 0 {
                        return false;
                    }
                    amount -= paid;
                }
            }
            true
        })
    }
}

/// Finds mana for up to `amount` symbols, moving others to other sources for
/// them. How many it found some for.
fn place(
    asked: Asked,
    amount: u32,
    offered: &[&Offered],
    paying: &mut [Vec<(Asked, u32)>],
    tried: &mut [bool],
) -> u32 {
    let (test, free) = asked;
    for (at, source) in offered.iter().enumerate() {
        let pays = |(color, from): &(Color, SourceMarks)| test.admits_from(*color, *from);
        if tried[at] || free && source.costs || !source.kinds.iter().any(pays) {
            continue;
        }
        tried[at] = true;
        let used = (paying[at].iter()).fold(0, |sum: u32, (_, held)| sum.saturating_add(*held));
        let mut paid = amount.min(source.amount.saturating_sub(used));
        if paid == 0 {
            for held in 0..paying[at].len() {
                let (moved, units) = paying[at][held];
                paid = place(moved, units.min(amount), offered, paying, tried);
                if paid > 0 {
                    paying[at][held].1 -= paid;
                    paying[at].retain(|(_, held)| *held > 0);
                    break;
                }
            }
        }
        if paid > 0 {
            match paying[at].iter_mut().find(|(held, _)| *held == asked) {
                Some((_, held)) => *held += paid,
                None => paying[at].push((asked, paid)),
            }
            return paid;
        }
    }
    0
}
