//! A staged partial payment judged from the producing decision alone: what
//! pays each part of the cost, what remains, the nested cost still owed,
//! core's suggested completion, and what each source or floating mana can
//! still pay. CR 106.6, 601.2g-h, 602.2b, 605.3, 609.4b.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Children: `fit` (fitting picks, taken objects and step lots), `run` (plan
//! execution, asked-mana naming and planning around picks), `judge` (judging
//! payments, pruning advice, reads and progress formatting), `uses` (open
//! choices, one-click recommendations and `ManaUses`).
mod fit;
mod judge;
mod run;
mod uses;

use self::fit::{Picks, Taken, source_use};
use crate::pay_reads::SpentWish;
use crate::pay_split::{Lot, SourceUse};
use crate::{Action, Candidate, Decision, ManaOption, ManaPool, PayAnswer, PayStep, Shape, Viewer};
use crate::{CostPart, ManaEffect, ManaSource, ObjectHandle, TapPayKind, TapPayer, TapPick};
use mtg_contracts::{
    Color, HybridPayment, ManaCost, ManaTest, Quantity, SourceMarks, mana_announcements,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// One planned activation: `option` and `output` index the source's
/// `ManaSource.options` and that option's `outputs` as last offered.
#[mtg_de::via_value]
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
#[mtg_de::via_value]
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

#[mtg_de::via_value]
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
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FundedSource {
    pub source: ObjectHandle,
    pub paid: Vec<PaidMana>,
}

/// A planned source whose own mana cost isn't paid yet.
#[mtg_de::via_value]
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
#[mtg_de::via_value]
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
#[mtg_de::via_value]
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
    /// may cost something, as its option says, where all the source makes costs
    /// the same.
    pub click: Vec<CostPart>,
}

#[mtg_de::via_value]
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

    /// What using it does besides, apart from a mana cost.
    fn costs(&self) -> (&[ManaEffect], bool) {
        (&self.option.effects, self.option.reversible)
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

    /// Whether the seat picked what some of the mana pays, or what a source's
    /// cost takes.
    pub fn picked(&self) -> bool {
        (self.staged.iter()).any(|step| step.pays.is_some() || !step.takes.is_empty())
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
        let gone = |object: &ObjectHandle| {
            let object = object.0.as_str();
            self.taken.gone.contains(object) || self.taken.tapped.contains(object)
        };
        let lost = |made: Production<'_>| {
            !self.taken.leaves(&step.source, made.option) || step.takes.iter().any(gone)
        };
        self.production(step).is_some_and(lost)
            || !self.converts(step)
                && (plan.iter()).any(|other| other.source == step.source && !self.converts(other))
    }
}
