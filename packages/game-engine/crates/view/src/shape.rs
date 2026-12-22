//! The public legality contract. Every index refers to this decision's ordered
//! candidate table, except for slot and bucket references within joint rules.
use crate::{RestrictedSpend, TapPayKind, VisibleRestrictedMana};
use mtg_contracts::{
    Color, ManaCost, Quantity,
    kir::{Declaration, SpendAs},
};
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
        pool: ManaPool,
        step: PayStep,
    },
}

/// The symbols a spell owes and which mana may pay them.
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
            Self::Pay {
                anchor,
                cost,
                any_mana,
                life,
                pool,
                step,
            } => Shape::Pay {
                anchor: anchor.map(f).transpose()?,
                cost,
                any_mana,
                life,
                pool,
                step,
            },
        })
    }
}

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
    Target { spec: u32 },
    AttackWith,
    BlockWith,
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
    /// The candidates with a requirement or a number of creatures of their own.
    pub ends: Vec<DeclareEnd>,
    /// For any two that name candidates, one holds the other or they are apart.
    pub limits: Vec<DeclareLimit>,
    /// A legal answer that pays nothing, when some requirement exists. Without
    /// one, declaring nothing is legal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Vec<Vec<u32>>>,
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclarePair {
    pub row: u32,
    pub candidate: u32,
    pub wants: u32,
    /// 0 when free. One payment covers a row's pairs that share a charge.
    pub charge: u32,
}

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclareExactly {
    pub count: u32,
    pub wants: u32,
}

/// Counts the creatures declared at some candidates, each creature once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeclareLimit {
    /// None for every candidate. Only attacks name some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u32>,
    /// Obeyed when any creature is declared at one of them.
    pub wants: u32,
}

/// One allowed edge in a one-pick-per-slot assignment (CR 508.1d).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeightedPick {
    pub slot: u32,
    pub candidate: u32,
    pub weight: u32,
    pub free: bool,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointRule {
    /// CR 508.1c–d: maximize the sum over a capacity-constrained assignment.
    /// A paid edge competes only if the submitted answer elected to pay it.
    Maximize {
        edges: Vec<WeightedPick>,
        default_picks: Vec<Vec<u32>>,
    },
    Distinct {
        slots: Vec<u32>,
    },
    /// Each named candidate must be unpicked or picked at least this many times.
    PickedAtLeast {
        candidates: Vec<u32>,
        count: u32,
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
    Total {
        min: u32,
        max: u32,
    },
    /// The number of nonempty slots among `slots` lies in `[min, max]`; a
    /// slot listed n times counts n times. It counts subjects, not picks.
    Filled {
        slots: Vec<u32>,
        min: u32,
        max: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bucket {
    pub candidate: u32,
    pub min: Quantity,
    pub max: Quantity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Gate {
    /// Bucket ordinal whose positive allocation depends on the requirements.
    pub bucket: u32,
    pub requires: Vec<(u32, Quantity)>,
}

/// All buckets of a source are contiguous in the answer, in group order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombatDistribution {
    pub source: u32,
    pub total: Quantity,
    pub recipients: Vec<u32>,
}

/// A positive player allocation requires lethal damage on this blocker
/// from the combined assignments of all attacking creatures.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombatLethal {
    pub player_bucket: u32,
    pub damage_buckets: Vec<u32>,
    pub deathtouch_buckets: Vec<u32>,
    pub remaining: Quantity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaPool {
    pub unrestricted: BTreeMap<Color, Quantity>,
    /// Eligible buckets in canonical rule and color order (CR 106.6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub restricted: Vec<VisibleRestrictedMana>,
}

impl ManaPool {
    pub fn available(&self) -> BTreeMap<Color, Quantity> {
        let mut total = self.unrestricted.clone();
        for unit in &self.restricted {
            total.entry(unit.color).or_default().add(&unit.amount);
        }
        total
    }

    /// Deterministic legal allocation for policies that do not choose buckets.
    pub fn spend(&self, cost: &ManaCost) -> Option<PayAnswer> {
        let mut remaining = mtg_contracts::mana_spend::spend(cost, &self.available())?;
        let mut restricted = vec![];
        for (i, bucket) in self.restricted.iter().enumerate() {
            let Some(needed) = remaining.get_mut(&bucket.color) else {
                continue;
            };
            let amount = bucket.amount.clone().min(needed.clone());
            if amount > Quantity::zero() {
                needed.subtract(&amount);
                restricted.push(RestrictedSpend {
                    bucket: i as u32,
                    amount,
                });
            }
        }
        remaining.retain(|_, amount| *amount > Quantity::zero());
        Some(spend_answer(remaining, restricted))
    }

    /// The mana in this pool that `before` did not hold, unit by unit.
    pub fn since(&self, before: &ManaPool) -> ManaPool {
        let less = |amount: &Quantity, held: Option<&Quantity>| {
            let mut left = amount.clone();
            left.subtract(&held.cloned().unwrap_or_default().min(amount.clone()));
            (left > Quantity::zero()).then_some(left)
        };
        ManaPool {
            unrestricted: (self.unrestricted.iter())
                .filter_map(|(color, amount)| {
                    Some((*color, less(amount, before.unrestricted.get(color))?))
                })
                .collect(),
            restricted: (self.restricted.iter())
                .filter_map(|bucket| {
                    let held = before.restricted.iter().find(|b| b.key == bucket.key);
                    Some(VisibleRestrictedMana {
                        amount: less(&bucket.amount, held.map(|b| &b.amount))?,
                        ..bucket.clone()
                    })
                })
                .collect(),
        }
    }

    /// [`Self::spend`] for a payment that began with `kept` in the pool: the
    /// mana it produced since pays first, restricted units before the rest,
    /// so a plan's on-spend mana pays (CR 106.6) and floating mana stays.
    pub fn spend_keeping(&self, cost: &ManaCost, kept: &ManaPool) -> Option<PayAnswer> {
        let produced = self.since(kept);
        let mut units = vec![];
        for tier in [&produced, &self.since(&produced)] {
            for bucket in &tier.restricted {
                let index = self.restricted.iter().position(|b| b.key == bucket.key)?;
                units.push((Some(index), bucket.color, bucket.amount.clone()));
            }
            for color in mtg_contracts::mana_spend::PAYMENT_ORDER {
                if let Some(amount) = tier.unrestricted.get(&color) {
                    units.push((None, color, amount.clone()));
                }
            }
        }
        let mut used = vec![Quantity::zero(); units.len()];
        let mut take = |color: Option<Color>, need: &mut Quantity| {
            for ((_, unit, left), used) in units.iter_mut().zip(&mut used) {
                if color.is_none_or(|color| color == *unit) {
                    let amount = left.clone().min(need.clone());
                    left.subtract(&amount);
                    used.add(&amount);
                    need.subtract(&amount);
                }
            }
            *need == Quantity::zero()
        };
        for color in &cost.colored {
            if !take(Some(*color), &mut Quantity::from(1)) {
                return None;
            }
        }
        if !take(None, &mut cost.generic.clone()) {
            return None;
        }
        let mut unrestricted = BTreeMap::<Color, Quantity>::new();
        let mut restricted = vec![Quantity::zero(); self.restricted.len()];
        for ((index, color, _), used) in units.iter().zip(used) {
            match index {
                Some(index) => restricted[*index].add(&used),
                None => unrestricted.entry(*color).or_default().add(&used),
            }
        }
        unrestricted.retain(|_, amount| *amount > Quantity::zero());
        let restricted = (restricted.into_iter().enumerate())
            .filter(|(_, amount)| *amount > Quantity::zero())
            .map(|(bucket, amount)| RestrictedSpend {
                bucket: bucket as u32,
                amount,
            })
            .collect();
        Some(spend_answer(unrestricted, restricted))
    }
}

fn spend_answer(
    unrestricted: BTreeMap<Color, Quantity>,
    restricted: Vec<RestrictedSpend>,
) -> PayAnswer {
    if restricted.is_empty() {
        PayAnswer::Spend { unrestricted }
    } else {
        PayAnswer::SpendRestricted {
            unrestricted,
            restricted,
        }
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
        /// Reservations in answer order with assigned symbols. No tap occurs until payment.
        tapped: Vec<TapPick>,
        equivalent: bool,
    },
    Spend {
        /// CR 601.2h: the only legal allocation, when the pool allows
        /// exactly one (`only_spend`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        forced: Option<PayAnswer>,
    },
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

/// A permanent that may tap to pay one of the listed ways (CR 702.51a, 702.126a).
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
/// artifact, for generic) and the symbol it pays. Only a convoke tap
/// convokes the spell (CR 702.51c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TapPay {
    pub via: TapPayKind,
    pub symbol: TapSymbol,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TapSymbol {
    Color(Color),
    Generic,
}

/// One offered source: its candidate (`Action::ActivateMana`) and the mana
/// abilities `PayAnswer::Activate.option` may name. Option order is the
/// source's ability pick order, deterministic for a source in one state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaSource {
    pub candidate: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creature: Option<CreaturePayer>,
    pub options: Vec<ManaOption>,
}

/// One mana ability of a source, as it would act now (CR 605.3).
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
    /// With `restricted`: this payment may spend the mana (CR 106.6).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub eligible: bool,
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
    /// it is kept whole (life paid, a rider such as damage).
    pub reversible: bool,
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
    /// Taps or otherwise uses another chosen object.
    TapOther,
    /// CR 118.3, 122.1: removes a fixed number of counters from the source
    /// itself.
    RemoveCounters,
    Other,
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
    /// starts at once; with `output` too, its production is chosen up front.
    Activate {
        source: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<u32>,
    },
    /// Replace all staged tap payments, clearing them with an empty list.
    Tap {
        picks: Vec<TapPick>,
    },
    Finish {
        undo_on_failure: bool,
    },
    Spend {
        unrestricted: BTreeMap<Color, Quantity>,
    },
    SpendRestricted {
        unrestricted: BTreeMap<Color, Quantity>,
        restricted: Vec<RestrictedSpend>,
    },
}

impl PayAnswer {
    /// Activate a source and let the engine ask for its ability and output.
    pub fn activate(source: u32) -> Self {
        Self::Activate {
            source,
            option: None,
            output: None,
        }
    }
    pub fn spending(&self) -> Option<(&BTreeMap<Color, Quantity>, &[RestrictedSpend])> {
        match self {
            Self::Spend { unrestricted } => Some((unrestricted, &[])),
            Self::SpendRestricted {
                unrestricted,
                restricted,
            } if !restricted.is_empty() => Some((unrestricted, restricted)),
            _ => None,
        }
    }
}
