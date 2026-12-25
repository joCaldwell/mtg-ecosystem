//! A staged partial payment judged from the producing decision alone: what
//! pays each part of the cost, what remains, the nested cost still owed,
//! core's suggested completion, and what each source or floating mana can
//! still pay. CR 106.6, 601.2g-h, 602.2b, 605.3, 609.4b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::pay_reads::{COLORS, Offered, Offers, SpentWish, Strict, serves, stricter, strictest};
use crate::pay_split::{
    For, Lot, OwnCosts, Reach, SourceUse, Split, free_pool, fund, give_part, pay_own, split,
    take_part,
};
use crate::{Action, Candidate, Decision, ManaOption, ManaPool, PayAnswer, PayStep, Shape, Viewer};
use crate::{
    CostPart, CreaturePayer, ManaEffect, ManaSource, ObjectHandle, TakeLimit, TapPayKind, TapPayer,
    TapPick, VisibleMana,
};
use mtg_contracts::mana_spend::{Fund, Kept};
use mtg_contracts::{
    Color, HybridPayment, ManaCost, ManaPart, ManaTest, Quantity, SourceMarks, SpentGoal,
    mana_announcements,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One planned activation: `option` and `output` index the source's
/// `ManaSource.options` and that option's `outputs` as last offered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlannedMana {
    pub source: ObjectHandle,
    pub option: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<u32>,
    /// CR 107.4e: the announced half of each of the option's `hybrid`
    /// symbols; empty leaves the announcement to the seat.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<HybridPayment>,
    /// What the seat picked its mana for: one unit for a color, as many as fit
    /// for generic or a source's own cost. Mana left over pays any part, and
    /// by hand another source's own cost only as a [`ReservePick`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pays: Option<ManaUse>,
    /// The objects the seat picked for the option's `takes`; empty leaves the
    /// pick to the seat when the source is activated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<ObjectHandle>,
}

/// Mana already floating that the seat picked for one part of the payment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReservePick {
    pub mana: PickedMana,
    pub pays: ManaUse,
    pub amount: Quantity,
}

/// Mana that is picked by itself, not with the activation that makes it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum PickedMana {
    /// Mana already floating, by its index in the decision's `ManaPool`.
    Pool { group: u32 },
    /// Mana that a staged source makes beyond what its own pick takes.
    Spare { source: ObjectHandle, color: Color },
}

/// What picked mana pays.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "use", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaUse {
    Part {
        part: CostPart,
    },
    /// The own mana cost of a staged source, of its first use not yet paid.
    Source {
        source: ObjectHandle,
    },
}

impl ManaUse {
    fn is_generic(&self) -> bool {
        matches!(
            self,
            Self::Part {
                part: CostPart::Generic
            }
        )
    }
}

/// Where the mana that pays comes from.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaFrom {
    /// A planned activation.
    Step { source: ObjectHandle },
    /// Mana already floating, by its index in the decision's `ManaPool`.
    Pool { group: u32 },
    /// CR 702.51a, 702.126a: a tapped permanent, which makes no mana.
    Tap { candidate: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaidMana {
    /// Absent for a tapped permanent, and for mana whose color the seat is
    /// asked for as it is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    pub amount: Quantity,
    pub from: ManaFrom,
}

/// The mana that paid a planned source's own cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FundedSource {
    pub source: ObjectHandle,
    pub paid: Vec<PaidMana>,
}

/// A planned source whose own mana cost isn't paid yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitingSource {
    pub source: ObjectHandle,
    /// What is still owed once `paid` pays.
    pub cost: ManaCost,
    /// The mana picked for it, which is in no `left`.
    pub paid: Vec<PaidMana>,
}

/// What a plan pays, exactly as auto-pay spends it, told in the symbols the
/// seat owes: `any_mana.owed` when mana of any kind pays (CR 609.4b), else
/// the decision's cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentProgress {
    /// The plan pays the whole cost, and no source waits on funding.
    pub covered: bool,
    /// Per owed colored symbol, in order: what pays it.
    pub colored: Vec<Option<PaidMana>>,
    /// What pays the generic part.
    pub generic: Vec<PaidMana>,
    /// Per owed part that only some mana pays, in order: what pays it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Vec<PaidMana>>,
    pub remaining: ManaCost,
    /// The newest planned source that can't be paid for yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funding: Option<WaitingSource>,
    /// Each planned source whose own mana cost is paid.
    pub funded: Vec<FundedSource>,
    /// The mana still floating once the plan has paid, except what is picked
    /// for a source that still waits: such a source isn't in `funded`.
    pub left: Vec<PaidMana>,
    /// Planned sources never activated, because the rest pays without them.
    pub idle: Vec<ObjectHandle>,
}

/// One activation, or one kind of mana already floating.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum UsableMana {
    /// Named as in [`PlannedMana`].
    Step {
        source: ObjectHandle,
        option: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid: Vec<HybridPayment>,
    },
    /// Named as in [`PickedMana`].
    Pool { group: u32 },
    /// Named as in [`PickedMana`].
    Spare { source: ObjectHandle, color: Color },
}

/// What the seat can still pick some mana for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaUses {
    pub mana: UsableMana,
    /// The owed parts it can pay that no pick pays yet.
    pub pays: Vec<CostPart>,
    /// It can pay into the own cost now waiting (`paid.funding`).
    pub funds: bool,
    /// The parts of `pays` for which one click picks it, as nothing its source
    /// does instead is better for the rest of the payment. Mana chosen on
    /// activation or a tie needs the menu, but where any mana pays, a tie that
    /// nothing visible can tell apart goes to a color not otherwise owed. It
    /// may cost something, as its option says; that picks between no colors.
    pub click: Vec<CostPart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StagedPayment {
    /// The staged activations and picks alone.
    pub paid: PaymentProgress,
    /// Core's suggested activations after the staged ones: the advised plan
    /// minus staged sources, pruned to what the cost still needs.
    pub fill: Vec<PlannedMana>,
    /// When the seat pays by hand: the reserve mana, and the spare mana for a
    /// source's own cost, that `projected` uses beyond the seat's own picks.
    pub fill_reserve: Vec<ReservePick>,
    /// Full replacement reservations for this fill, including existing taps.
    /// Empty leaves reservations unchanged.
    pub taps: Vec<TapPick>,
    /// The staged activations followed by the proposed fill, reserve and
    /// taps; absent when that is no different from `paid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected: Option<PaymentProgress>,
    /// Per offered source not yet staged: the one activation a click
    /// commits. None for a tie, a side effect, mana chosen on activation,
    /// or restricted mana this purchase can't spend.
    pub recommended: Vec<PlannedMana>,
    /// Each activation of an unstaged source, and each kind of reserve and
    /// spare mana.
    pub uses: Vec<ManaUses>,
    /// Who reads the mana spent and gets less from this payment, proposed
    /// part included, than the offered mana may give.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<SpentWish>,
}

/// The mana that an activation surely makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SureMana {
    pub symbols: Vec<Color>,
    /// CR 605.4a: the mana it makes besides, whose color a trigger asks the
    /// seat for: one entry for each mana.
    pub asked: Vec<AskedMana>,
}

/// One mana that a trigger adds in a color the seat names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedMana {
    /// The permanent whose ability asks.
    pub by: ObjectHandle,
    /// What it may name; never empty.
    pub colors: Vec<Color>,
}

impl AskedMana {
    /// CR 107.4b: what it is named while it need only pay generic mana: a
    /// color that isn't `wanted`, if there is one.
    fn plain(&self, wanted: &BTreeSet<Color>) -> Color {
        let plain = self.colors.iter().find(|color| !wanted.contains(color));
        *plain.unwrap_or(&self.colors[0])
    }

    /// The colors that can pay differently, the plain one first.
    pub fn choices(&self, wanted: &BTreeSet<Color>) -> Vec<Color> {
        let plain = self.plain(wanted);
        let wanted = |color: &Color| *color != plain && wanted.contains(color);
        let rest = self.colors.iter().copied().filter(wanted);
        [plain].into_iter().chain(rest).collect()
    }
}

/// The colors that `cost`, or the own cost of a source, asks for.
pub fn wanted_colors(cost: &ManaCost, sources: &[ManaSource]) -> BTreeSet<Color> {
    let options = sources.iter().flat_map(|source| &source.options);
    let own = options.flat_map(|o| mana_announcements(o.cost.as_ref(), &o.hybrid));
    let own = own
        .filter_map(|(cost, _)| cost)
        .flat_map(|cost| asked_colors(&cost));
    asked_colors(cost).into_iter().chain(own).collect()
}

/// The colors that `cost` asks for.
fn asked_colors(cost: &ManaCost) -> Vec<Color> {
    let tests = cost.parts.iter().flat_map(|part| Vec::from(part.by.colors));
    cost.colored.iter().copied().chain(tests).collect()
}

/// The colors given to asked mana, by the planned step and which of the mana
/// it is asked for.
type Named = BTreeMap<(usize, usize), Color>;

/// The answer to a color question that a planned source's tap brings.
#[derive(Clone, Debug)]
pub(crate) struct NamedColor {
    pub source: ObjectHandle,
    pub by: ObjectHandle,
    pub color: Color,
}

/// What core tells of the offered activations.
#[derive(Clone, Debug, Default)]
pub struct MadeMana {
    /// What an activation surely makes where that isn't just its listed
    /// output, by the source's candidate, the option and the output.
    pub counted: BTreeMap<(u32, u32, u32), SureMana>,
    /// The candidates of sources whose choice of output nothing visible
    /// reads, but for the symbols that its colors pay.
    pub alike: BTreeSet<u32>,
    /// The colors spent on this payment may matter beyond paying for it, or
    /// that can't be told. Read only where some mana is asked for.
    pub colors_matter: bool,
    /// Who reads the mana spent on this payment, and what for.
    pub reads: Vec<SpentWish>,
}

/// CR 601.2h: the Spend answer when a pool with one kind of each color, none
/// with a rule, allows exactly one: each colored symbol takes its color, and the generic part takes
/// the whole remainder or the only color left. None for any other pool,
/// when the pool cannot pay, or when the generic part has a choice.
pub fn only_spend(cost: &ManaCost, pool: &ManaPool) -> Option<PayAnswer> {
    let mut left = pool.available();
    if pool.has_rules() || !cost.parts.is_empty() || left.len() != pool.0.len() {
        return None;
    }
    let mut spent = BTreeMap::<Color, Quantity>::new();
    let one = Quantity::from(1);
    for color in &cost.colored {
        let have = left.get_mut(color).filter(|have| **have >= one)?;
        have.subtract(&one);
        spent.entry(*color).or_default().add(&one);
    }
    left.retain(|_, amount| *amount > Quantity::zero());
    let mut total = Quantity::zero();
    left.values().for_each(|amount| total.add(amount));
    let generic = &cost.generic;
    if total < *generic || (*generic > Quantity::zero() && total != *generic && left.len() > 1) {
        return None;
    }
    for (color, amount) in left {
        let take = if total == *generic {
            amount
        } else {
            generic.clone()
        };
        if take > Quantity::zero() {
            spent.entry(color).or_default().add(&take);
        }
    }
    pool.spend_colors(&spent)
}

/// CR 107.4e, 602.2b: `option`'s mana cost once `hybrid` announces each of
/// its hybrid symbols; None when it announces them otherwise or not at all,
/// so an unannounced filter is never free.
fn announced(option: &ManaOption, hybrid: &[HybridPayment]) -> Option<Option<ManaCost>> {
    mana_announcements(option.cost.as_ref(), &option.hybrid)
        .into_iter()
        .find_map(|(cost, chosen)| (chosen == hybrid).then_some(cost))
}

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

/// Each of the `made` mana with the marks of its source: `from` for the `own`
/// mana of the ability, none for what others add to it.
pub fn made_by(made: &[Color], own: &[Color], from: SourceMarks) -> Vec<(Color, SourceMarks)> {
    let mut own = own.to_vec();
    let marked = |color: &Color| match own.iter().position(|own| own == color) {
        Some(at) => {
            own.swap_remove(at);
            (*color, from)
        }
        None => (*color, SourceMarks::NONE),
    };
    made.iter().map(marked).collect()
}

/// One activation as offered: the option and the mana its output adds
/// (none when the color is chosen as the ability resolves).
struct Production<'a> {
    option: &'a ManaOption,
    mana: &'a [Color],
    /// The mana it surely makes while every other permanent stays.
    made: &'a [Color],
    /// As [`SureMana::asked`].
    asked: &'a [AskedMana],
    /// The option's own mana cost with the step's hybrid announcement.
    cost: Option<ManaCost>,
}

impl Production<'_> {
    /// Damage, life, a sacrifice or other step, or an irreversible activation.
    fn harmful(&self) -> bool {
        !self.option.effects.is_empty() || !self.option.reversible
    }

    /// Whether it may give up a permanent other than its source, and with it
    /// a multiplier or tap trigger.
    fn gives_up_another(&self) -> bool {
        self.option.effects.iter().any(ManaEffect::takes_another)
    }

    /// Whether it taps another permanent.
    fn taps_another(&self) -> bool {
        self.option.effects.contains(&ManaEffect::TapOther)
    }

    /// What this payment asks of a mana's source that its source is.
    fn from(&self) -> SourceMarks {
        self.option.marks.iter().copied().collect()
    }

    /// Whether some of its mana pays the part `slot` of the cost. What others
    /// add to it isn't of its source.
    fn pays(&self, slot: CostPart) -> bool {
        let any = |mana: &[Color], from| mana.iter().any(|color| slot.admits(*color, from));
        any(self.made, SourceMarks::NONE) || any(self.mana, self.from())
    }

    /// This payment may spend its mana (CR 106.6).
    fn spendable(&self) -> bool {
        !self.option.restricted || self.option.eligible
    }

    /// What the step costs beyond the tap, the dearest first: a counter, a
    /// permanent or card given up, other harm, nothing. The planner compares plans the same way.
    fn harm(&self) -> usize {
        let any = |test: fn(&ManaEffect) -> bool| self.option.effects.iter().any(test);
        if any(|effect| matches!(effect, ManaEffect::RemoveCounters)) {
            0
        } else if any(|effect| effect.takes_source() || effect.takes_another()) {
            1
        } else {
            2 + usize::from(!self.harmful())
        }
    }
}

/// What staged steps do to the objects picked for their costs, and to their
/// own sources.
#[derive(Default)]
struct Taken<'a> {
    gone: BTreeSet<&'a str>,
    tapped: BTreeSet<&'a str>,
    /// The candidates picked for the steps' costs.
    picked: BTreeSet<u32>,
    /// What the rest of the payment needs, if a step picked.
    limit: Option<&'a TakeLimit>,
}

impl Taken<'_> {
    /// Whether activating `option` of `source` still has its source.
    fn leaves(&self, source: &ObjectHandle, option: &ManaOption) -> bool {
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
struct Picks {
    /// The reserve, with picked mana set aside.
    reserve: Vec<Lot>,
    /// By planned step: the units picks take, as (color, use, count).
    steps: Vec<Vec<(Color, For, Quantity)>>,
    /// The payment's cost that no tap pays.
    whole: ManaCost,
    /// The payment's cost, and the owed symbols, that no pick or tap pays.
    cost: ManaCost,
    owed: ManaCost,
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
    fn kept(&self, due: &Due<'_>, made: &[Option<Waiting>], reach: Reach) -> Kept {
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

/// A planned source whose own cost isn't paid yet.
struct Waiting {
    source: SourceUse,
    cost: ManaCost,
    lots: Vec<Lot>,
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
struct Due<'c> {
    cost: &'c ManaCost,
    strict: &'c [Strict],
}

impl<'c> Due<'c> {
    fn plain(cost: &'c ManaCost) -> Self {
        Self { cost, strict: &[] }
    }
}

/// A plan run to its end.
struct Run {
    /// The mana left after the sources' own costs, before the payment.
    lots: Vec<Lot>,
    split: Split,
    taps: Vec<TapPick>,
    funded: Vec<FundedSource>,
    /// The reserve and spare mana that own costs took unpicked, as picks.
    drawn: Vec<ReservePick>,
    waiting: Vec<Waiting>,
    idle: Vec<ObjectHandle>,
    owns: OwnCosts,
    /// An own cost took mana that the rest of the plan needs.
    touched: bool,
    named: Named,
    /// What the run made of its cost ([`Due::strict`]).
    strict: Vec<Strict>,
}

impl Run {
    fn covered(&self) -> bool {
        self.waiting.is_empty() && self.split.covered()
    }

    /// Covered, and as strictly as it was asked.
    fn meets(&self) -> bool {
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

/// What the staged steps and picks leave to plan.
pub struct Around {
    /// The decision with only what no pick pays still due, and the mana that
    /// no pick takes in its pool.
    pub decision: Decision<Viewer>,
    /// Staged sources whose own cost is still due, the newest first.
    pub debts: Vec<Debt>,
}

pub struct Debt {
    pub cost: ManaCost,
    /// The mana the source then makes that no pick takes.
    pub made: BTreeMap<Color, Quantity>,
    pub restricted: bool,
}

/// A seat's staged activations and picks, for one producing decision.
pub struct Staging<'a> {
    decision: &'a Decision<Viewer>,
    cost: &'a ManaCost,
    /// The symbols the seat owes; `cost` itself unless mana of any kind pays.
    owed: &'a ManaCost,
    /// CR 609.4b: `cost` counts the symbols any mana pays as generic.
    any_symbol: bool,
    pool: &'a ManaPool,
    offers: Vec<(&'a ObjectHandle, &'a ManaSource)>,
    made: &'a MadeMana,
    /// The [`wanted_colors`], where some mana is asked for.
    wanted: BTreeSet<Color>,
    tap_payers: &'a [TapPayer],
    tapped: &'a [TapPick],
    staged: &'a [PlannedMana],
    /// Present when the seat pays by hand: no other reserve mana is spent.
    reserve: Option<&'a [ReservePick]>,
    picks: Picks,
    /// Empty where no step names what its cost takes.
    taken: Taken<'a>,
}

impl<'a> Staging<'a> {
    /// None when the decision produces no mana, a step isn't offered, or a
    /// pick doesn't fit the cost that `taps`, a full list of reservations,
    /// leaves. `made` holds what core counts beyond the listed outputs.
    pub fn new(
        decision: &'a Decision<Viewer>,
        staged: &'a [PlannedMana],
        taps: &[TapPick],
        reserve: Option<&'a [ReservePick]>,
        made: &'a MadeMana,
    ) -> Option<Self> {
        let Shape::Pay {
            cost,
            any_mana,
            pool,
            step:
                PayStep::Produce {
                    sources,
                    tap_payers,
                    tapped,
                    waterbend,
                    ..
                },
            ..
        } = &decision.shape
        else {
            return None;
        };
        // CR 701.67b: no more taps than the waterbend cost has mana for.
        let bent = |taps: &[TapPick]| {
            let via = |tap: &&TapPick| tap.pay.is_some_and(|pay| pay.via == TapPayKind::Waterbend);
            taps.iter().filter(via).count()
        };
        if bent(taps) > bent(tapped).saturating_add(waterbend.unwrap_or(0) as usize) {
            return None;
        }
        let offers = sources
            .iter()
            .filter_map(
                |offer| match decision.candidates.get(offer.candidate as usize)? {
                    Candidate::Action {
                        action: Action::ActivateMana { object },
                    } => Some((object, offer)),
                    _ => None,
                },
            )
            .collect::<Vec<_>>();
        let owed = any_mana.as_ref().map_or(cost, |any| &any.owed);
        let asks = made.counted.values().any(|made| !made.asked.is_empty());
        let mut staging = Self {
            decision,
            wanted: if asks {
                wanted_colors(cost, sources)
            } else {
                BTreeSet::new()
            },
            cost,
            owed,
            any_symbol: any_mana.is_some(),
            pool,
            offers,
            made,
            tap_payers,
            tapped,
            staged,
            reserve,
            picks: Picks {
                reserve: vec![],
                steps: vec![],
                whole: cost.clone(),
                cost: cost.clone(),
                owed: owed.clone(),
            },
            taken: Taken::default(),
        };
        // The decision's cost already reflects `tapped`; taps that replace
        // those give their parts back first.
        let extra = taps.strip_prefix(tapped.as_slice());
        let (back, extra) = match extra {
            Some(extra) => (&[][..], extra),
            None if taps.is_empty() => (&[][..], taps),
            None => (tapped.as_slice(), taps),
        };
        staging.picks = staging.fit(staged, back, extra, reserve.unwrap_or_default())?;
        let taken = staging.all_taken();
        if staged.iter().all(|step| step.takes.is_empty()) {
            // The engine asks for what such steps take.
            staging.taken = taken.unwrap_or_default();
        } else {
            staging.taken = taken?;
            // CR 601.2h: a reserved payer pays nothing else.
            let reserved = if taps.is_empty() { tapped } else { taps };
            if (reserved.iter()).any(|tap| staging.taken.picked.contains(&tap.candidate)) {
                return None;
            }
        }
        Some(staging)
    }

    /// CR 118.3, 601.2h: what the staged steps take, in order. None when a
    /// pick isn't offered, or an earlier step took what a later one needs.
    fn all_taken(&self) -> Option<Taken<'a>> {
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
    fn takes_left(&self, source: &ObjectHandle, option: &ManaOption) -> bool {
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

    pub fn steps(&self) -> &'a [PlannedMana] {
        self.staged
    }

    /// How many staged steps may spend something the view doesn't name.
    pub fn others(&self) -> usize {
        let made = self.staged.iter().filter_map(|step| self.production(step));
        made.filter(|made| made.option.effects.contains(&ManaEffect::Other))
            .count()
    }

    /// CR 107.14: the energy that the staged steps spend.
    pub fn energy(&self) -> Quantity {
        let mut spent = Quantity::zero();
        let made = self.staged.iter().filter_map(|step| self.production(step));
        for effect in made.flat_map(|made| &made.option.effects) {
            if let ManaEffect::Energy { amount } = effect {
                spent.add(amount);
            }
        }
        spent
    }

    pub fn by_hand(&self) -> bool {
        self.reserve.is_some()
    }

    /// Whether the seat picked what some of the mana pays.
    pub fn picked(&self) -> bool {
        self.staged.iter().any(|step| step.pays.is_some())
            || self.reserve.is_some_and(|picks| !picks.is_empty())
    }

    /// The reserve, and by source the mana that picks take once it is made,
    /// and what they leave spare.
    pub(crate) fn picked_lots(&self) -> (Vec<Lot>, Vec<(SourceUse, Vec<Lot>)>) {
        let steps = (0..self.staged.len()).filter_map(|at| {
            let (_, lots) = self.step_lots(self.staged, at, &self.picks, &Named::new())?;
            let held = |lot: &Lot| lot.pick.is_some() || lot.spare && !lot.amount.is_zero();
            let picked: Vec<_> = lots.into_iter().filter(held).collect();
            (!picked.is_empty()).then(|| (source_use(self.staged, at), picked))
        });
        (self.picks.reserve.clone(), steps.collect())
    }

    /// The part of `cost` that pays the owed symbol `part`.
    fn slot(&self, part: CostPart) -> CostPart {
        match part {
            CostPart::Color(color) if self.cost.colored.contains(&color) => part,
            // CR 609.4b: what its source was is no type or color.
            CostPart::Only(by) if self.any_symbol => {
                let sources = ManaTest {
                    from: by.from,
                    ..ManaTest::ANY
                };
                let kept = |by: &ManaTest| self.cost.parts.iter().any(|part| part.by == *by);
                let slot = [by, sources].into_iter().find(kept);
                slot.map_or(CostPart::Generic, CostPart::Only)
            }
            _ if self.any_symbol => CostPart::Generic,
            _ => part,
        }
    }

    /// Fits each pick to the cost left without the taps in `back` and with
    /// `taps`, or none when one doesn't fit: first the picks for a color,
    /// then those for generic mana.
    fn fit(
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
    fn units(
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
    fn step_lots(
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

    /// The first of `reaches` whose run covers. When none does and a source's
    /// own cost took mana the plan still needed, one more run has such a
    /// source wait for the later steps (CR 605.3a). Else the last of them.
    fn run(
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
    fn shown_reach(&self) -> Reach {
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
    fn auto(&self, plan: &[PlannedMana], taps: &[TapPick]) -> Option<Run> {
        self.run(plan, taps, &self.picks, self.auto_reaches(), None)
    }

    /// Whether that still pays when its symbols ask what `strict` says.
    fn still(&self, plan: &[PlannedMana], taps: &[TapPick], strict: &[Strict]) -> Option<bool> {
        let run = self.run(plan, taps, &self.picks, self.auto_reaches(), Some(strict))?;
        Some(run.meets())
    }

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

    /// What is left to plan around the picks, by each way the staged sources'
    /// own costs may be paid. None when a staged step takes a permanent that
    /// the seat has yet to choose, or steps may spend one resource twice.
    pub fn around(&self) -> Option<Vec<Around>> {
        let chooses = |step: &PlannedMana| {
            self.production(step).is_none_or(|made| {
                made.gives_up_another()
                    || made.option.effects.contains(&ManaEffect::TapOther)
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

    /// What the activation surely makes, else its listed `mana`; and as
    /// [`SureMana::asked`].
    fn made(
        &self,
        offer: &ManaSource,
        option: u32,
        output: Option<u32>,
        mana: &'a [Color],
    ) -> (&'a [Color], &'a [AskedMana]) {
        output
            .and_then(|output| self.made.counted.get(&(offer.candidate, option, output)))
            .map_or((mana, &[]), |made| (&made.symbols, &made.asked))
    }

    fn production(&self, step: &PlannedMana) -> Option<Production<'a>> {
        let (_, offer) = self
            .offers
            .iter()
            .find(|(object, _)| **object == step.source)?;
        let option = offer.options.get(step.option as usize)?;
        let mana = match step.output {
            Some(output) => option.outputs.get(output as usize)?.as_slice(),
            None => &[],
        };
        let (made, asked) = self.made(offer, step.option, step.output, mana);
        Some(Production {
            option,
            mana,
            made,
            asked,
            cost: announced(option, &step.hybrid)?,
        })
    }

    /// CR 605.3a: activating it leaves its source as it was.
    fn converts(&self, step: &PlannedMana) -> bool {
        (self.production(step)).is_some_and(|made| made.option.converts())
    }

    /// Whether `plan` already uses up what `step` needs of its source.
    fn clashes(&self, plan: &[PlannedMana], step: &PlannedMana) -> bool {
        let lost = |made: Production<'_>| !self.taken.leaves(&step.source, made.option);
        self.production(step).is_some_and(lost)
            || !self.converts(step)
                && (plan.iter()).any(|other| other.source == step.source && !self.converts(other))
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

    /// The candidate of each source, and its every activation the staged steps
    /// leave.
    fn choices(&self) -> impl Iterator<Item = (u32, Vec<(PlannedMana, Production<'a>)>)> {
        (self.offers.iter())
            .map(|(object, offer)| {
                let staged = self.staged.iter().filter(|step| step.source == **object);
                let mut choices = vec![];
                for (option, ability) in (0u32..).zip(&offer.options) {
                    // CR 605.3a: an ability works again while its source stays,
                    // untapped if it taps, and its limit lasts.
                    let used = staged.clone().filter(|step| step.option == option).count();
                    let over = ability.left.is_some_and(|left| used >= left as usize);
                    if used > 0 && over
                        || staged.clone().any(|step| self.spends(step, ability))
                        || !self.taken.leaves(object, ability)
                        || !self.takes_left(object, ability)
                    {
                        continue;
                    }
                    let outputs = (0u32..)
                        .zip(&ability.outputs)
                        .map(|(output, mana)| (Some(output), mana.as_slice()));
                    let unlisted = ability.outputs.is_empty().then_some((None, &[][..]));
                    let announced = mana_announcements(ability.cost.as_ref(), &ability.hybrid);
                    for (output, mana) in outputs.chain(unlisted) {
                        let (made, asked) = self.made(offer, option, output, mana);
                        choices.extend(announced.iter().cloned().map(|(cost, hybrid)| {
                            let step = PlannedMana {
                                source: (*object).clone(),
                                option,
                                output,
                                hybrid,
                                pays: None,
                                takes: vec![],
                            };
                            let production = Production {
                                option: ability,
                                mana,
                                made,
                                asked,
                                cost,
                            };
                            (step, production)
                        }));
                    }
                }
                (offer.candidate, choices)
            })
            .filter(|(_, choices)| !choices.is_empty())
    }

    /// Whether `step` uses up what `ability` of the same source needs.
    fn spends(&self, step: &PlannedMana, ability: &ManaOption) -> bool {
        self.production(step).is_none_or(|made| {
            made.option.taps && ability.taps
                || (made.option.effects.iter())
                    .any(|effect| effect.takes_source() || *effect == ManaEffect::Other)
        })
    }

    /// Still-needed symbols first, then no side effect, then no cost or
    /// restriction. Restricted mana this purchase can't spend is never needed,
    /// and a nested cost is funded only from unrestricted mana.
    fn recommended(&self, funding: Option<&ManaCost>, left: &ManaCost) -> Vec<PlannedMana> {
        let due = funding.unwrap_or(left);
        let tests = due.parts.iter().map(|part| CostPart::Only(part.by));
        let need = due.colored.iter().map(|color| CostPart::Color(*color));
        let need: Vec<_> = need.chain(tests).collect();
        let spendable =
            |p: &Production<'_>| p.spendable() && (funding.is_none() || !p.option.restricted);
        let useful = |p: &Production<'_>| need.iter().any(|slot| p.pays(*slot));
        (self.choices())
            .filter_map(|(_, choices)| match best(&choices, spendable, useful)[..] {
                [at] if !choices[at].1.harmful() => Some(choices[at].0.clone()),
                _ => None,
            })
            .collect()
    }

    /// CR 107.4b: which of the tied activations of the source `candidate`
    /// pays `part`, that any mana pays, when none can matter more than
    /// another: the first whose colors aren't owed, else the first.
    fn either(
        &self,
        candidate: u32,
        choices: &[(PlannedMana, Production<'_>)],
        tied: &[usize],
        part: CostPart,
    ) -> Option<usize> {
        let made = |at: &usize| choices[*at].1.made;
        let plain = |p: &Production<'_>| p.cost.is_none() && !p.option.restricted;
        let first = tied.first()?;
        let costs = |at: &usize| {
            let option = choices[*at].1.option;
            (&option.effects, option.reversible)
        };
        let amount = Quantity::from(i64::try_from(made(first).len()).ok()?);
        // A symbol takes one mana, and none may be left over.
        let room = match part {
            CostPart::Generic => {
                (self.picks.cost.generic.clone()).min(self.picks.owed.generic.clone())
            }
            CostPart::Color(_) | CostPart::Only(_) => 1.into(),
        };
        if self.slot(part) != CostPart::Generic
            || !self.made.alike.contains(&candidate)
            || amount > room
            || !(tied.iter())
                .all(|at| {
                    plain(&choices[*at].1)
                        && made(at).len() == made(first).len()
                        && costs(at) == costs(first)
                })
        {
            return None;
        }
        let owed = &self.picks.cost.colored;
        let spare = |at: &&usize| !made(at).iter().any(|color| owed.contains(color));
        Some(*tied.iter().find(spare).unwrap_or(first))
    }

    /// What each activation still open, and each kind of reserve and spare
    /// mana among `lots`, can still be picked for.
    fn uses(&self, funding: Option<&ManaCost>, lots: &[Lot]) -> Vec<ManaUses> {
        let mut parts = vec![];
        for part in (self.picks.owed.colored.iter())
            .map(|color| CostPart::Color(*color))
            .chain((self.picks.owed.parts.iter()).map(|part| CostPart::Only(part.by)))
            .chain((!self.picks.owed.generic.is_zero()).then_some(CostPart::Generic))
        {
            if !parts.contains(&part) {
                parts.push(part);
            }
        }
        let funds = |color: &Color| {
            funding.is_some_and(|due| !due.generic.is_zero() || due.colored.contains(color))
        };
        let mut uses = vec![];
        for (candidate, choices) in self.choices() {
            let mut click = vec![vec![]; choices.len()];
            for part in &parts {
                let useful = |p: &Production<'_>| p.pays(self.slot(*part));
                let tied = best(&choices, |p| p.spendable(), useful);
                let at = match tied[..] {
                    [at] => Some(at),
                    _ => self.either(candidate, &choices, &tied, *part),
                };
                if let Some(at) = at
                    && useful(&choices[at].1)
                {
                    click[at].push(*part);
                }
            }
            for ((step, made), click) in choices.into_iter().zip(click) {
                let any = |test: &dyn Fn(&Color) -> bool| made.made.iter().any(test);
                uses.push(ManaUses {
                    pays: (parts.iter().copied())
                        .filter(|part| made.spendable() && made.pays(self.slot(*part)))
                        .collect(),
                    funds: !made.option.restricted && any(&funds),
                    click,
                    mana: UsableMana::Step {
                        source: step.source,
                        option: step.option,
                        output: step.output,
                        hybrid: step.hybrid,
                    },
                });
            }
        }
        let spare = lots.iter().filter(|lot| lot.spare);
        for lot in self.picks.reserve.iter().chain(spare) {
            if lot.pick.is_some() || lot.amount.is_zero() {
                continue;
            }
            let Some(mana) = lot.picked_as() else {
                continue;
            };
            let mana = match mana {
                PickedMana::Pool { group } => UsableMana::Pool { group },
                PickedMana::Spare { source, color } => UsableMana::Spare { source, color },
            };
            let pays: Vec<_> = (parts.iter().copied())
                .filter(|part| lot.spendable && self.slot(*part).admits(lot.color, lot.from))
                .collect();
            uses.push(ManaUses {
                mana,
                funds: !lot.ruled && funds(&lot.color),
                click: pays.clone(),
                pays,
            });
        }
        uses
    }
}

/// The best of a source's choices, when they are spendable: useful first, then without side effects, then without a cost or
/// restriction. One click needs just one, or a tie that nothing breaks.
fn best(
    choices: &[(PlannedMana, Production<'_>)],
    spendable: impl Fn(&Production<'_>) -> bool,
    useful: impl Fn(&Production<'_>) -> bool,
) -> Vec<usize> {
    let rank = |p: &Production<'_>| {
        let useful = spendable(p) && useful(p);
        let plain = p.cost.is_none() && !p.option.restricted;
        (!useful, p.harmful(), !plain)
    };
    let least = choices.iter().map(|(_, p)| rank(p)).min();
    let tied = (choices.iter().enumerate()).filter(|(_, (_, p))| Some(rank(p)) == least);
    let fits = |p: &Production<'_>| spendable(p) && !p.made.is_empty();
    let tied: Vec<_> = tied.map(|(at, (_, p))| (at, fits(p))).collect();
    if tied.iter().all(|(_, fits)| *fits) {
        tied.into_iter().map(|(at, _)| at).collect()
    } else {
        vec![]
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

fn add_row(rows: &mut Vec<PaidMana>, lot: &Lot, amount: Quantity) {
    merge(rows, lot.known_color(), lot.origin(), amount);
}

fn add_pick(picks: &mut Vec<ReservePick>, mana: PickedMana, pays: ManaUse, amount: &Quantity) {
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

/// The source of `plan[at]`, and how often the plan used it before.
fn source_use(plan: &[PlannedMana], at: usize) -> SourceUse {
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
fn unpicked(waiting: &Waiting, lots: &[Lot]) -> ManaCost {
    let mut cost = waiting.cost.clone();
    for lot in lots {
        if matches!(&lot.pick, Some(For::Own(source)) if *source == waiting.source) {
            pay_own(&mut cost, lot.color, &mut lot.amount.clone());
        }
    }
    cost
}
