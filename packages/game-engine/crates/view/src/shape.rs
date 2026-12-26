//! The public legality contract. Every index refers to this decision's ordered
//! candidate table, except for slot and bucket references within joint rules.
use crate::{GroupSpend, TapPayKind, VisibleMana};
use mtg_contracts::mana_spend::{self, Fund};
use mtg_contracts::{
    Color, ColorHybridSymbol, HybridPayment, ManaCost, Quantity,
    card_names::CardNameFilter,
    kir::{Declaration, SpendAs},
};
use mtg_contracts::{ManaTest, SourceMark, SourceMarks};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::{Space, Viewer};

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "shape",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
#[schemars(bound = "S: JsonSchema, S::Object: JsonSchema, S::Stack: JsonSchema")]
pub enum Shape<S: Space = Viewer> {
    Pick {
        slots: Vec<Slot>,
        rules: Vec<JointRule>,
    },
    /// Which creatures attack or block, and whom (CR 508.1, 509.1). The
    /// answer is one list of candidates per row.
    Declare(Declare),
    Order {
        items: Vec<u32>,
        min: u32,
        max: u32,
    },
    Distribute {
        total: Quantity,
        buckets: Vec<Bucket>,
        gates: Vec<Gate>,
        default_amounts: Vec<Quantity>,
    },
    CombatDistribute {
        groups: Vec<CombatDistribution>,
        lethal: Vec<CombatLethal>,
        default_amounts: Vec<Quantity>,
    },
    Number {
        min: Quantity,
        max: Option<Quantity>,
    },
    /// CR 201.4: the name of any card that fits `filter`, in this match or
    /// not. The host's card name search finds them.
    Name {
        filter: CardNameFilter,
        /// The fitting names of cards everyone can see, opponents' first.
        suggestions: Vec<NameSuggestion>,
        /// A name that fits, for a player who gives none.
        fallback: String,
    },
    Pay {
        /// What this payment is for, derived from the pending payment. Saved
        /// only inside a retained issued decision, which restore re-derives and
        /// compares. None only for a resolving entry that already left the stack.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<PaymentAnchor<S>>,
        cost: ManaCost,
        /// CR 609.4b, 118.14: set in both steps when mana of another kind may
        /// pay symbols this spell owes. `cost` counts those as generic.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        any_mana: Option<AnyMana>,
        /// Life still due when this payment completes (CR 119.4, 601.2h).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        life: Option<Quantity>,
        /// Damage the payer will be dealt by triggers of earlier taps, which
        /// still wait or are on the stack (CR 603.3). No amount when it isn't
        /// known. Only set while mana may be made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        damage_due: Option<ManaEffect>,
        pool: ManaPool,
        step: PayStep,
    },
}

/// One name of the card `candidate`.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NameSuggestion {
    pub candidate: u32,
    pub name: String,
}

/// The symbols a spell owes and which mana may pay them.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnyMana {
    /// What is left after delve and taps. `tap_payers` pay these symbols, and
    /// each tap takes one generic off the payment's `cost`.
    pub owed: ManaCost,
    /// CR 106.1b: under any color, {C} still needs colorless mana and stays in
    /// `cost`; under any type it doesn't.
    pub spend: SpendAs,
}

/// The one thing a mana payment belongs to, so advice and auto-pay apply
/// only to the payment they were made for.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "anchor",
    rename_all = "snake_case",
    deny_unknown_fields,
    bound = ""
)]
#[schemars(bound = "S: JsonSchema, S::Object: JsonSchema, S::Stack: JsonSchema")]
pub enum PaymentAnchor<S: Space = Viewer> {
    /// The spell or ability being put on the stack (CR 601.2g-h, 602.2b),
    /// or the entry resolving (CR 608.2d, 118.12).
    Stack { stack: S::Stack },
    /// A special action (CR 116.2b, 709.5e) or a mana ability's own cost
    /// (CR 605.3a): neither uses the stack.
    Object { object: S::Object },
    /// The cost to attack or block (CR 508.1h-j, 509.1d-f).
    Declaration,
}

impl<S: Space> Shape<S> {
    /// The same shape with its payment anchor moved to another space.
    pub fn map_anchor<T: Space, E>(
        self,
        f: impl FnOnce(PaymentAnchor<S>) -> Result<PaymentAnchor<T>, E>,
    ) -> Result<Shape<T>, E> {
        Ok(match self {
            Self::Pick { slots, rules } => Shape::Pick { slots, rules },
            Self::Declare(problem) => Shape::Declare(problem),
            Self::Order { items, min, max } => Shape::Order { items, min, max },
            Self::Distribute {
                total,
                buckets,
                gates,
                default_amounts,
            } => Shape::Distribute {
                total,
                buckets,
                gates,
                default_amounts,
            },
            Self::CombatDistribute {
                groups,
                lethal,
                default_amounts,
            } => Shape::CombatDistribute {
                groups,
                lethal,
                default_amounts,
            },
            Self::Number { min, max } => Shape::Number { min, max },
            Self::Name {
                filter,
                suggestions,
                fallback,
            } => Shape::Name {
                filter,
                suggestions,
                fallback,
            },
            Self::Pay {
                anchor,
                cost,
                any_mana,
                life,
                damage_due,
                pool,
                step,
            } => Shape::Pay {
                anchor: anchor.map(f).transpose()?,
                cost,
                any_mana,
                life,
                damage_due,
                pool,
                step,
            },
        })
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    pub role: SlotRole,
    pub subject: Option<u32>,
    pub allowed: Vec<u32>,
    pub min: u32,
    pub max: u32,
    pub repeat: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "role", rename_all = "snake_case", deny_unknown_fields)]
pub enum SlotRole {
    Choice,
    Target {
        spec: u32,
    },
    /// CR 601.2c: the player who chooses the targets of `spec`.
    Picker {
        spec: u32,
    },
}

/// Everything that decides whether an attack or block declaration is legal
/// (CR 508.1c-d, 509.1b-c). `wants` is how many requirements a thing obeys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Declare {
    pub act: Declaration,
    /// One creature each, in answer order.
    pub rows: Vec<DeclareRow>,
    /// The pairs with a requirement or a price.
    pub pairs: Vec<DeclarePair>,
    /// What each charge named in `pairs` costs (CR 508.1h, 509.1d).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prices: Vec<DeclarePrice>,
    /// The candidates with a requirement or a number of creatures of their own.
    pub ends: Vec<DeclareEnd>,
    /// For any two that name candidates, one holds the other or they are apart.
    pub limits: Vec<DeclareLimit>,
    /// A legal answer that pays nothing, when some requirement exists. Without
    /// one, declaring nothing is legal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Vec<Vec<u32>>>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclareRow {
    pub subject: u32,
    pub allowed: Vec<u32>,
    /// Candidates it may be declared at: one for an attack.
    pub most: u32,
    /// Obeyed by declaring it at all.
    pub wants: u32,
    /// Other creatures that must be declared with it.
    pub others: u32,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarePair {
    pub row: u32,
    pub candidate: u32,
    pub wants: u32,
    /// 0 when free. One payment covers a row's pairs that share a charge.
    pub charge: u32,
}

/// The price of a row's `charge` were its creature declared alone.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarePrice {
    pub row: u32,
    pub charge: u32,
    pub mana: ManaCost,
    /// Symbols paid with either color, or with life (CR 107.4e-f).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<mtg_contracts::ColorHybridSymbol>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclareEnd {
    pub candidate: u32,
    /// Creatures declared at it, when any are.
    pub least: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u32>,
    /// Obeyed when any creature is declared at it.
    pub wants: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exactly: Vec<DeclareExactly>,
}

/// Obeyed when exactly `count` creatures are declared at the candidate.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclareExactly {
    pub count: u32,
    pub wants: u32,
}

/// Counts the creatures declared at some candidates, each creature once.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclareLimit {
    /// CR 509.1c: one of these subjects must block the named attacker.
    /// Empty for a rule over the whole declaration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subjects: Vec<u32>,
    /// None for every candidate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u32>,
    /// Obeyed when any creature is declared at one of them.
    pub wants: u32,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointRule {
    Distinct {
        slots: Vec<u32>,
    },
    /// Each named candidate must be picked at most this many times.
    /// Part of the observation and saved-work decision formats.
    PickedAtMost {
        candidates: Vec<u32>,
        count: u32,
    },
    /// CR 601.2h: across all slots, the sum of the picked weights must
    /// reach min. One signed weight per candidate in table order.
    WeightAtLeast {
        weights: Vec<Quantity>,
        min: Quantity,
    },
    /// CR 601.2c: two or more picks of `slots` all share a key, or no two of
    /// them do. The keys of each candidate in table order: a thing of two card
    /// types has two.
    Keys {
        slots: Vec<u32>,
        keys: Vec<Vec<u32>>,
        same: bool,
    },
    /// The number of nonempty slots among `slots` lies in `[min, max]`; a
    /// slot listed n times counts n times. It counts subjects, not picks.
    Filled {
        slots: Vec<u32>,
        min: u32,
        max: u32,
    },
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bucket {
    pub candidate: u32,
    pub min: Quantity,
    pub max: Quantity,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    /// Bucket ordinal whose positive allocation depends on the requirements.
    pub bucket: u32,
    pub requires: Vec<(u32, Quantity)>,
}

/// All buckets of a source are contiguous in the answer, in group order.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombatDistribution {
    pub source: u32,
    pub total: Quantity,
    pub recipients: Vec<u32>,
}

/// A positive player allocation requires lethal damage on this blocker
/// from the combined assignments of all attacking creatures.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombatLethal {
    pub player_bucket: u32,
    pub damage_buckets: Vec<u32>,
    pub deathtouch_buckets: Vec<u32>,
    pub remaining: Quantity,
}

/// The mana a payment may spend, each entry a kind that can matter to it, in
/// canonical order: without a rule first (CR 106.6).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct ManaPool(pub Vec<VisibleMana>);

/// How much mana of each color `pool` holds.
pub(crate) fn by_color(pool: &[VisibleMana]) -> BTreeMap<Color, Quantity> {
    let mut total = BTreeMap::<Color, Quantity>::new();
    for mana in pool {
        total.entry(mana.color).or_default().add(&mana.amount);
    }
    total
}

impl ManaPool {
    /// A pool of mana that nothing sets apart.
    pub fn plain(colors: &BTreeMap<Color, Quantity>) -> Self {
        (colors.iter())
            .filter(|(_, amount)| !amount.is_zero())
            .map(|(color, amount)| VisibleMana::plain(*color, amount.clone()))
            .collect()
    }

    pub fn available(&self) -> BTreeMap<Color, Quantity> {
        by_color(&self.0)
    }

    /// Some of it can be spent on few things (CR 106.6).
    pub fn has_rules(&self) -> bool {
        self.0.iter().any(|mana| mana.rule.is_some())
    }

    /// The answer that spends `colors`, from mana with a rule first; none
    /// when the pool holds less.
    pub fn spend_colors(&self, colors: &BTreeMap<Color, Quantity>) -> Option<PayAnswer> {
        let mut need = colors.clone();
        let mut units = vec![];
        let ruled = |rule: bool| {
            (0u32..)
                .zip(&self.0)
                .filter(move |(_, mana)| mana.rule.is_some() == rule)
        };
        for (group, mana) in ruled(true).chain(ruled(false)) {
            let Some(need) = need.get_mut(&mana.color) else {
                continue;
            };
            let amount = mana.amount.clone().min(need.clone());
            if amount.is_positive() {
                need.subtract(&amount);
                units.push(GroupSpend { group, amount });
            }
        }
        units.sort_by_key(|unit| unit.group);
        (need.values().all(Quantity::is_zero)).then_some(PayAnswer::Spend { units })
    }

    /// Deterministic legal allocation for policies that do not choose kinds.
    pub fn spend(&self, cost: &ManaCost) -> Option<PayAnswer> {
        if cost.parts.is_empty() {
            return self.spend_colors(&mana_spend::spend(cost, &self.available())?);
        }
        let (mut cost, mut funds) = (cost.clone(), self.funds().collect::<Vec<_>>());
        let mut spent = BTreeMap::<u32, Quantity>::new();
        for (_, at, amount) in mana_spend::pay_parts(&mut cost, &mut funds) {
            spent.entry(at as u32).or_default().add(&amount);
        }
        let mut rest = self.clone();
        for (mana, fund) in rest.0.iter_mut().zip(funds) {
            mana.amount = fund.amount;
        }
        if !cost.parts.is_empty() {
            return None;
        }
        for unit in rest.spend(&cost)?.spending()? {
            spent.entry(unit.group).or_default().add(&unit.amount);
        }
        let units = (spent.into_iter()).map(|(group, amount)| GroupSpend { group, amount });
        Some(PayAnswer::Spend {
            units: units.collect(),
        })
    }

    pub fn funds(&self) -> impl Iterator<Item = Fund> {
        self.0.iter().map(VisibleMana::fund)
    }
}

impl FromIterator<VisibleMana> for ManaPool {
    fn from_iter<T: IntoIterator<Item = VisibleMana>>(pool: T) -> Self {
        Self(pool.into_iter().collect())
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "step", rename_all = "snake_case", deny_unknown_fields)]
pub enum PayStep {
    /// `equivalent`: every legal way to pay leaves the same board (design
    /// E): an empty pool, no tap payment, undo or delve, and sources whose
    /// options are one mana each, free of costs, side effects and spend
    /// restrictions, of which exactly one multiset pays.
    Produce {
        sources: Vec<ManaSource>,
        /// CR 601.2g–h: full-cost options including staged candidates at the
        /// same indices. A symbol is listed iff this payer can take it while
        /// all other staged payers can be matched with their symbols open.
        /// If dropping a staged payer would free a symbol, clear that payer
        /// first, then request the newly offered symbol explicitly. The live
        /// client leaves all picks open so the engine can reassign them together.
        tap_payers: Vec<TapPayer>,
        /// Reservations in answer order with assigned symbols. Nothing is tapped
        /// or exiled until payment.
        tapped: Vec<TapPick>,
        /// CR 701.67b: how many taps beyond `tapped` can still pay under
        /// waterbend: the generic mana of its cost that is left.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        waterbend: Option<u32>,
        /// CR 107.4e, 601.2b, 602.2b: the hybrid symbols of the spell or
        /// ability being paid for, in the order of its announcement, while
        /// `PayAnswer::Announce` may still change how they are paid: until
        /// a mana ability is activated for it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hybrid: Vec<OpenHybrid>,
        equivalent: bool,
    },
    Spend {
        /// CR 601.2h: the only legal allocation, when the pool allows
        /// exactly one (`only_spend`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        forced: Option<PayAnswer>,
    },
}

/// A hybrid symbol, and the way it is announced to be paid.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenHybrid {
    pub symbol: ColorHybridSymbol,
    pub half: HybridPayment,
}

impl OpenHybrid {
    /// Whether it may be announced as `half` now. What life pays was asked of
    /// the player, and stays as it was answered.
    pub fn admits(&self, half: HybridPayment) -> bool {
        let life = |half| half == HybridPayment::PayTwoLife;
        self.symbol.colors.contains(&half) && (half == self.half || !life(half) && !life(self.half))
    }
}

/// A payer that is a creature, a land creature too. Automatic payments spare
/// creatures while anything else pays, and `Other` ones the longest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CreaturePayer {
    /// It has a mana ability of its own, usable now or not: one of its
    /// copiable values, or a basic land type's (CR 305.6).
    Own,
    /// Any other creature: only a grant or a tap payment lets it pay.
    Other,
}

/// A permanent that may tap to pay one of the listed ways (CR 701.67a,
/// 702.51a, 702.126a), or a card in the payer's graveyard that delve may exile
/// for generic mana (CR 702.66a).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TapPayer {
    /// Index of an object candidate, independent of its mana abilities.
    pub candidate: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature: Option<CreaturePayer>,
    pub pays: Vec<TapPay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TapPick {
    pub candidate: u32,
    /// Omit to let the engine assign this pick jointly with the other open picks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pay: Option<TapPay>,
}

/// One way a tap pays: the keyword it pays under (CR 702.51a convoke: a
/// creature, for generic or one of its colours; CR 702.126a improvise: an
/// artifact, for generic; CR 701.67a waterbend: either, for the generic of the
/// waterbend cost; CR 702.66a delve: a graveyard card, exiled for generic)
/// and the symbol it pays. Only a convoke tap convokes the
/// spell (CR 702.51c).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TapPay {
    pub via: TapPayKind,
    pub symbol: CostPart,
}

/// A part of a mana cost: a symbol of one color, the generic mana, or mana that
/// only some mana pays ([`mtg_contracts::ManaPart`]).
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostPart {
    Color(Color),
    Generic,
    Only(ManaTest),
}

impl CostPart {
    /// Whether `color` mana from a source with these marks pays it.
    pub fn admits(self, color: Color, from: SourceMarks) -> bool {
        match self {
            Self::Color(own) => own == color,
            Self::Generic => true,
            Self::Only(by) => by.admits_from(color, from),
        }
    }
}

/// One offered source: its candidate (`Action::ActivateMana`) and the mana
/// abilities `PayAnswer::Activate.option` may name. Option order is the
/// source's ability pick order, deterministic for a source in one state.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaSource {
    pub candidate: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature: Option<CreaturePayer>,
    pub options: Vec<ManaOption>,
}

/// One mana ability of a source, as it would act now (CR 605.3).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaOption {
    /// The mana each choosable production adds, one entry per choice;
    /// `PayAnswer::Activate.output` names one. Empty when the choices are
    /// too many to list (the color is then asked as the ability resolves).
    pub outputs: Vec<Vec<Color>>,
    /// The mana carries a spend restriction (CR 106.6).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restricted: bool,
    /// With `restricted`: what the mana may be spent on or does when spent, as
    /// the pool says it ([`VisibleManaRule::label`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rule: String,
    /// With `restricted`: this payment may spend the mana (CR 106.6).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub eligible: bool,
    /// By color, the [`VisibleMana::key`] its mana will have in this payment,
    /// where that isn't just its color.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<Color, String>,
    /// CR 106.3: what this payment's cost, or a card the payer may look at,
    /// asks of a mana's source that this source is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<SourceMark>,
    /// The mana the ability's own cost needs, paid in a nested payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<ManaCost>,
    /// CR 107.4e, 602.2b: the cost's printed hybrid symbols, announced as
    /// the ability is activated and paid with `cost`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<mtg_contracts::ColorHybridSymbol>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<ManaEffect>,
    /// CR 734.1: a cancelled payment reverses this activation; false when
    /// it is kept whole (life paid, a further step such as damage).
    pub reversible: bool,
    /// CR 106.12: activating it taps its source for mana.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taps: bool,
    /// CR 602.5b: how often it can still be activated, where a limit on each
    /// turn, its source's counters or, without a tap, its source leaving says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<u32>,
    /// What its steps after the mana mean to its controller; `effects` lists
    /// them.
    #[serde(default, skip_serializing_if = "ManaSteps::is_none")]
    pub then: ManaSteps,
    /// CR 118.3, 601.2h: the objects its cost may take, where the seat
    /// chooses them; `effects` say what happens to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takes: Option<ManaTakes>,
}

/// The pick `PayAnswer::Activate.takes` makes for a mana ability's cost.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaTakes {
    /// How many it takes, each another.
    pub count: u32,
    /// Indices of object candidates.
    pub from: Vec<u32>,
    /// What the rest of the payment needs of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<TakeLimit>,
}

/// CR 601.2h: all mana abilities of a payment together, their own sources
/// counted, may use up at most `most` of the candidates `among`; its other
/// costs need the rest. The same for every option of a decision.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TakeLimit {
    pub among: Vec<u32>,
    pub most: u32,
    /// Whether tapping one uses it up, as giving it up does.
    pub tapped: bool,
}

impl ManaTakes {
    /// Whether `picks` pays the cost, `limit` aside.
    pub fn admits(&self, picks: &[u32]) -> bool {
        picks.len() == self.count as usize
            && (picks.iter().enumerate())
                .all(|(at, pick)| self.from.contains(pick) && !picks[..at].contains(pick))
    }
}

/// What the steps of a mana ability after its mana mean to the player who
/// activates it, the best first.
#[mtg_de::via_value]
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ManaSteps {
    #[default]
    None,
    Harmless,
    /// They cost the player something.
    Costly,
    /// Only the player can judge them.
    Unknown,
}

impl ManaSteps {
    fn is_none(&self) -> bool {
        *self == Self::None
    }
}

impl ManaOption {
    /// The [`VisibleMana::key`] of its `color` mana; empty when that isn't
    /// known.
    pub fn key(&self, color: Color) -> String {
        match self.kinds.get(&color) {
            Some(key) => key.clone(),
            None if self.restricted => String::new(),
            None => VisibleMana::plain_key(color),
        }
    }

    /// CR 605.3a: it only turns mana into other mana. Its source neither taps
    /// nor leaves, so one payment may activate it again.
    pub fn converts(&self) -> bool {
        let paid = self
            .cost
            .as_ref()
            .is_some_and(|cost| cost.generic > Quantity::zero() || !cost.colored.is_empty());
        !self.taps
            && self.then <= ManaSteps::Harmless
            && (paid || !self.hybrid.is_empty())
            && (self.effects.iter())
                .all(|effect| matches!(effect, ManaEffect::Step { .. } | ManaEffect::LastUse))
    }
}

/// A side effect of a mana ability beyond adding mana.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaEffect {
    /// Damage to its controller; amount when fixed.
    Damage {
        amount: Option<Quantity>,
    },
    /// Life paid or lost; amount when fixed.
    Life {
        amount: Option<Quantity>,
    },
    /// Sacrifices the source itself, or (false) a chosen permanent.
    Sacrifice {
        source: bool,
    },
    /// Exiles the source itself, or (false) a chosen permanent or card.
    Exile {
        source: bool,
    },
    /// Returns the source itself, or (false) a chosen permanent, to its
    /// owner's hand.
    ReturnToHand {
        source: bool,
    },
    /// Discards cards.
    Discard,
    /// CR 702.177a: uses up an ability that may be activated only once.
    LastUse,
    /// Taps or otherwise uses another chosen object.
    TapOther,
    /// CR 118.3, 122.1: removes a fixed number of counters from the source
    /// itself.
    RemoveCounters,
    /// CR 107.14: pays energy counters.
    Energy {
        amount: Quantity,
    },
    /// A step after the mana that no other effect here names, in words.
    Step {
        text: String,
    },
    Other,
}

impl ManaEffect {
    /// Whether the source itself leaves.
    pub fn takes_source(&self) -> bool {
        matches!(
            self,
            Self::Sacrifice { source: true }
                | Self::Exile { source: true }
                | Self::ReturnToHand { source: true }
        )
    }

    /// Whether it gives up a permanent or card other than the source.
    pub fn takes_another(&self) -> bool {
        matches!(
            self,
            Self::Sacrifice { source: false }
                | Self::Exile { source: false }
                | Self::ReturnToHand { source: false }
                | Self::Discard
        )
    }
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum Answer {
    Pick {
        picks: Vec<Vec<u32>>,
    },
    Order {
        order: Vec<u32>,
    },
    Distribute {
        amounts: Vec<Quantity>,
    },
    Number {
        value: Quantity,
    },
    Name {
        name: String,
    },
    Pay {
        pay: PayAnswer,
    },
    /// CR 734.1: abandon the spell or ability being put on the stack (or the
    /// mana ability being activated) and reverse every reversible activation.
    /// Legal only when the decision's `cancel` is set.
    Cancel,
    /// CR 601.2b: return to the hybrid announcement of the spell or ability
    /// being put on the stack. Legal only when the decision's `back` is set.
    Back,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "step", rename_all = "snake_case", deny_unknown_fields)]
pub enum PayAnswer {
    /// `source` is a `ManaSource.candidate`. With `option`, that ability
    /// starts at once; with `output` too, its production is chosen up front,
    /// and with `takes` the objects its cost takes ([`ManaTakes`]). Without
    /// either, the engine asks.
    Activate {
        source: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        takes: Vec<u32>,
    },
    /// Replace all staged tap payments, clearing them with an empty list.
    Tap {
        picks: Vec<TapPick>,
    },
    /// CR 601.2b: announce the hybrid symbols anew, one way for each of the
    /// step's `hybrid`; none changes to or from life. Everything else announced stays. The cost is set
    /// again, and a staged tap payment that can pay none of it is dropped.
    Announce {
        halves: Vec<HybridPayment>,
    },
    Finish {
        undo_on_failure: bool,
    },
    /// In the pool's order, each entry once.
    Spend {
        units: Vec<GroupSpend>,
    },
}

impl PayAnswer {
    /// Activate a source and let the engine ask for its ability and output.
    pub fn activate(source: u32) -> Self {
        Self::Activate {
            source,
            option: None,
            output: None,
            takes: vec![],
        }
    }
    pub fn spending(&self) -> Option<&[GroupSpend]> {
        match self {
            Self::Spend { units } => Some(units),
            _ => None,
        }
    }
}
