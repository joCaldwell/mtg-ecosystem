//! A staged partial payment judged from the producing decision alone: what
//! the staged activations pay, what remains, the nested cost still owed,
//! core's suggested completion and the one output a click on each source
//! commits. CR 106.6, 601.2g-h, 602.2b, 605.3.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{Action, Candidate, Decision, ManaOption, ManaPool, PayAnswer, PayStep, Shape, Viewer};
use crate::{CreaturePayer, ManaEffect, ManaSource, ObjectHandle, TapPayer, TapPick, TapSymbol};
use mtg_contracts::mana_spend::{PAYMENT_ORDER, spend};
use mtg_contracts::{Color, HybridPayment, ManaCost, Quantity, mana_announcements};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaAmount {
    pub color: Color,
    pub amount: Quantity,
}

/// What a plan pays of the decision's cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentProgress {
    /// The pool after the plan pays the whole cost, and no source waits on funding.
    pub covered: bool,
    /// Per `cost.colored` symbol, in order: paid.
    pub colored: Vec<bool>,
    /// The generic part paid, by color in payment order.
    pub generic: Vec<ManaAmount>,
    pub remaining: ManaCost,
    /// The mana cost of the newest planned source its earlier mana can't fund yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub funding: Option<ManaCost>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StagedPayment {
    /// The staged activations alone.
    pub paid: PaymentProgress,
    /// Core's suggested activations after the staged ones: the advised plan
    /// minus staged sources, pruned to what the cost still needs.
    pub fill: Vec<PlannedMana>,
    /// Full replacement reservations for this fill, including existing taps.
    /// Empty leaves reservations unchanged.
    pub taps: Vec<TapPick>,
    /// The staged activations followed by the proposed fill and taps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected: Option<PaymentProgress>,
    /// Per offered source not yet staged: the one activation a click
    /// commits. None for a tie, a side effect, mana chosen on activation,
    /// or restricted mana this purchase can't spend.
    pub recommended: Vec<PlannedMana>,
}

/// What an activation surely makes where that isn't just its listed output,
/// by the source's candidate, the option and the output.
pub type MadeMana = BTreeMap<(u32, u32, u32), Vec<Color>>;

/// The staged plan's progress, fill and per-source recommendation for the
/// viewer's producing decision; none for another step or an unknown step.
/// `made` holds what core counts beyond the listed outputs.
pub fn staged_payment(
    decision: &Decision<Viewer>,
    staged: &[PlannedMana],
    advice: &[PlannedMana],
    advised_taps: &[TapPick],
    made: &MadeMana,
) -> Option<StagedPayment> {
    let Shape::Pay {
        cost,
        any_mana,
        pool,
        step:
            PayStep::Produce {
                sources,
                tap_payers,
                tapped,
                ..
            },
        ..
    } = &decision.shape
    else {
        return None;
    };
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
    let payment = Payment {
        cost,
        any_symbol: any_mana.is_some(),
        pool,
        offers,
        made,
        tap_payers,
    };
    let paid = payment.progress(staged, &[])?;
    // The decision cost already reflects the reserved prefix. A staged
    // activation takes precedence over using that same permanent to tap.
    let mut extra = advised_taps
        .strip_prefix(tapped.as_slice())
        .unwrap_or_default()
        .to_vec();
    extra.retain(|pick| {
        matches!(
            decision.candidates.get(pick.candidate as usize),
            Some(Candidate::Object { object }) if !staged.iter().any(|step| step.source == *object)
        )
    });
    let mut plan = staged.to_vec();
    if paid.covered {
        extra.clear();
    } else if let Some(kept) = payment.needed(staged, advice, &extra)? {
        (plan, extra) = kept;
    } else {
        plan = payment.fill(staged, advice, &extra)?;
        if payment.progress(&plan, &extra)?.covered {
            prune(
                &mut extra,
                0,
                |_| true,
                |taps| Some(payment.progress(&plan, taps)?.covered),
            )?;
        } else if !extra.is_empty() {
            // Never suggest a partial tap reservation with an unrelated fill.
            extra.clear();
            plan = payment.fill(staged, advice, &extra)?;
        }
    }
    let projected = match plan.len() > staged.len() || !extra.is_empty() {
        true => Some(payment.progress(&plan, &extra)?),
        false => None,
    };
    let taps = if advised_taps.starts_with(tapped) && projected.as_ref().unwrap_or(&paid).covered {
        [tapped.as_slice(), &extra].concat()
    } else {
        vec![]
    };
    let recommended = payment.recommended(staged, &paid);
    Some(StagedPayment {
        fill: plan.split_off(staged.len()),
        taps,
        paid,
        projected,
        recommended,
    })
}

/// CR 601.2h: the Spend answer when the unrestricted pool allows exactly
/// one: each colored symbol takes its color, and the generic part takes
/// the whole remainder or the only color left. None with restricted mana,
/// when the pool cannot pay, or when the generic part has a choice.
pub fn only_spend(cost: &ManaCost, pool: &ManaPool) -> Option<PayAnswer> {
    if !pool.restricted.is_empty() {
        return None;
    }
    let mut left = pool.unrestricted.clone();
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
    Some(PayAnswer::Spend {
        unrestricted: spent,
    })
}

/// CR 107.4e, 602.2b: `option`'s mana cost once `hybrid` announces each of
/// its hybrid symbols; None when it announces them otherwise or not at all,
/// so an unannounced filter is never free.
fn announced(option: &ManaOption, hybrid: &[HybridPayment]) -> Option<Option<ManaCost>> {
    mana_announcements(option.cost.as_ref(), &option.hybrid)
        .into_iter()
        .find_map(|(cost, chosen)| (chosen == hybrid).then_some(cost))
}

struct Payment<'a> {
    cost: &'a ManaCost,
    /// CR 609.4b: `cost` counts the symbols taps pay as generic.
    any_symbol: bool,
    pool: &'a ManaPool,
    offers: Vec<(&'a ObjectHandle, &'a ManaSource)>,
    made: &'a MadeMana,
    tap_payers: &'a [TapPayer],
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

/// One activation as offered: the option and the mana its output adds
/// (none when the color is chosen as the ability resolves).
struct Production<'a> {
    option: &'a ManaOption,
    mana: &'a [Color],
    /// The mana it surely makes while every other permanent stays.
    made: &'a [Color],
    /// The option's own mana cost with the step's hybrid announcement.
    cost: Option<ManaCost>,
}

impl Production<'_> {
    /// Damage, life, a sacrifice or other rider, or an irreversible activation.
    fn harmful(&self) -> bool {
        !self.option.effects.is_empty() || !self.option.reversible
    }

    /// Whether it may give up a permanent other than its source, and with it
    /// a multiplier or tap trigger.
    fn gives_up_another(&self) -> bool {
        (self.option.effects.iter()).any(|e| {
            matches!(
                e,
                ManaEffect::Sacrifice { source: false } | ManaEffect::Other
            )
        })
    }

    /// What the step costs beyond the tap, the dearest first: a counter, a
    /// sacrifice, other harm, nothing. The planner compares plans the same way.
    fn harm(&self) -> usize {
        let any = |test: fn(&ManaEffect) -> bool| self.option.effects.iter().any(test);
        if any(|effect| matches!(effect, ManaEffect::RemoveCounters)) {
            0
        } else if any(|effect| matches!(effect, ManaEffect::Sacrifice { .. })) {
            1
        } else {
            2 + usize::from(!self.harmful())
        }
    }
}

impl<'a> Payment<'a> {
    /// What the activation surely makes, else its listed `mana`.
    fn made(
        &self,
        offer: &ManaSource,
        option: u32,
        output: Option<u32>,
        mana: &'a [Color],
    ) -> &'a [Color] {
        output
            .and_then(|output| self.made.get(&(offer.candidate, option, output)))
            .map_or(mana, Vec::as_slice)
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
        Some(Production {
            option,
            mana,
            made: self.made(offer, step.option, step.output, mana),
            cost: announced(option, &step.hybrid)?,
        })
    }

    fn fill(
        &self,
        staged: &[PlannedMana],
        advice: &[PlannedMana],
        taps: &[TapPick],
    ) -> Option<Vec<PlannedMana>> {
        let mut plan = staged.to_vec();
        for step in advice {
            if self.progress(&plan, taps)?.covered {
                break;
            }
            if !plan.iter().any(|p| p.source == step.source) {
                plan.push(step.clone());
            }
        }
        prune(
            &mut plan,
            staged.len(),
            |_| true,
            |plan| Some(self.progress(plan, taps)?.covered),
        )?;
        Some(plan)
    }

    /// The staged steps, then the advised steps and `taps` the cost still
    /// needs. Steps that do harm drop out first, then creatures, those with
    /// mana of their own after the others. `None` inside when the whole advice
    /// doesn't cover the cost.
    #[allow(clippy::type_complexity)]
    fn needed(
        &self,
        staged: &[PlannedMana],
        advice: &[PlannedMana],
        taps: &[TapPick],
    ) -> Option<Option<(Vec<PlannedMana>, Vec<TapPick>)>> {
        let mut plan = staged.to_vec();
        let mut taps = taps.to_vec();
        let new = |step: &&PlannedMana| !staged.iter().any(|p| p.source == step.source);
        plan.extend(advice.iter().filter(new).cloned());
        if !self.progress(&plan, &taps)?.covered {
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
                    |taps| Some(self.progress(&plan, taps)?.covered),
                )?;
                prune(
                    &mut plan,
                    staged.len(),
                    |step| step_kind(step) == kind,
                    |plan| Some(self.progress(plan, &taps)?.covered),
                )?;
            }
            if plan.len() + taps.len() == before {
                return Some(Some((plan, taps)));
            }
        }
    }

    /// Runs the plan in order. A source whose own mana cost the pool can't
    /// pay waits, and later mana funds it first (CR 605.3a). Only
    /// unrestricted mana funds those nested costs; restricted mana pays the
    /// decision's cost when this purchase may spend it (CR 106.6).
    fn progress(&self, plan: &[PlannedMana], taps: &[TapPick]) -> Option<PaymentProgress> {
        let mut general = self.pool.unrestricted.clone();
        let mut scoped = BTreeMap::<Color, Quantity>::new();
        // CR 702.51a, 702.126a: taps pay only the outer cost. Credit
        // matching symbols in place to keep the original colored indices.
        let mut due = self.cost.generic.clone();
        for tap in taps {
            match tap.pay?.symbol {
                TapSymbol::Color(c) if !self.any_symbol => {
                    scoped.entry(c).or_default().add(&1.into())
                }
                _ => due.subtract(&1.into()),
            }
        }
        for bucket in &self.pool.restricted {
            scoped.entry(bucket.color).or_default().add(&bucket.amount);
        }
        let mut pending = Vec::new();
        let mut steady = true;
        for step in plan {
            let production = self.production(step)?;
            steady &= !production.gives_up_another();
            pending.push(production);
            while let Some(top) = pending.last() {
                if let Some(cost) = &top.cost {
                    let Some(used) = spend(cost, &general) else {
                        break;
                    };
                    for (color, amount) in used {
                        general.entry(color).or_default().subtract(&amount);
                    }
                }
                let into = match (top.option.restricted, top.option.eligible) {
                    (false, _) => Some(&mut general),
                    (true, true) => Some(&mut scoped),
                    (true, false) => None,
                };
                if let Some(into) = into {
                    for color in if steady { top.made } else { top.mana } {
                        into.entry(*color).or_default().add(&1.into());
                    }
                }
                pending.pop();
            }
        }
        for (color, amount) in scoped {
            general.entry(color).or_default().add(&amount);
        }
        let one = Quantity::from(1);
        let mut missing = vec![];
        let colored = (self.cost.colored.iter())
            .map(|color| {
                let have = general.entry(*color).or_default();
                let paid = *have >= one;
                if paid {
                    have.subtract(&one);
                } else {
                    missing.push(*color);
                }
                paid
            })
            .collect();
        let mut generic = vec![];
        for color in PAYMENT_ORDER {
            let amount = general
                .get(&color)
                .cloned()
                .unwrap_or_default()
                .min(due.clone());
            if amount > Quantity::zero() {
                due.subtract(&amount);
                generic.push(ManaAmount { color, amount });
            }
        }
        Some(PaymentProgress {
            covered: missing.is_empty() && due == Quantity::zero() && pending.is_empty(),
            colored,
            generic,
            remaining: ManaCost {
                generic: due,
                colored: missing,
            },
            funding: pending.last().and_then(|top| top.cost.clone()),
        })
    }

    /// Still-needed symbols first, then no side effect, then no cost or
    /// restriction. Restricted mana this purchase can't spend is never needed,
    /// and a nested cost is funded only from unrestricted mana.
    fn recommended(&self, staged: &[PlannedMana], paid: &PaymentProgress) -> Vec<PlannedMana> {
        let need = paid
            .funding
            .as_ref()
            .unwrap_or(&paid.remaining)
            .colored
            .as_slice();
        let spendable = |p: &Production<'_>| {
            !p.option.restricted || (p.option.eligible && paid.funding.is_none())
        };
        let rank = |p: &Production<'_>| {
            let useful = spendable(p) && p.made.iter().any(|color| need.contains(color));
            (if useful { 0 } else { 4 })
                + (if p.harmful() { 2 } else { 0 })
                + (if p.cost.is_some() || p.option.restricted {
                    1
                } else {
                    0
                })
        };
        let mut picks = vec![];
        for (object, offer) in &self.offers {
            if staged.iter().any(|step| step.source == **object) {
                continue;
            }
            let mut choices = (0u32..)
                .zip(&offer.options)
                .flat_map(|(option, ability)| {
                    let outputs = (0u32..)
                        .zip(&ability.outputs)
                        .map(move |(output, mana)| (Some(output), mana.as_slice()));
                    let unlisted = ability.outputs.is_empty().then_some((None, &[][..]));
                    let announced = mana_announcements(ability.cost.as_ref(), &ability.hybrid);
                    outputs.chain(unlisted).flat_map(move |(output, mana)| {
                        announced.clone().into_iter().map(move |(cost, hybrid)| {
                            let step = PlannedMana {
                                source: (*object).clone(),
                                option,
                                output,
                                hybrid,
                            };
                            let production = Production {
                                option: ability,
                                mana,
                                made: self.made(offer, option, output, mana),
                                cost,
                            };
                            (step, production)
                        })
                    })
                })
                .map(|(step, production)| (rank(&production), step, production))
                .collect::<Vec<_>>();
            choices.sort_by_key(|(rank, ..)| *rank);
            let Some((best, step, production)) = choices.first() else {
                continue;
            };
            let tie = choices.get(1).is_some_and(|(next, ..)| next <= best);
            if spendable(production) && !production.harmful() && !production.made.is_empty() && !tie
            {
                picks.push(step.clone());
            }
        }
        picks
    }
}
