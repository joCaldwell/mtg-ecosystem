//! CR 118.3, 601.2g-h, 602.2b: preflight the mana and chosen taps together.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::payments::ManaUse;

pub(in crate::engine) struct ChosenFunding<'a> {
    pub player: PlayerId,
    pub use_on: ManaUse,
    pub cost: &'a ChosenObjectCost,
    pub eligible: &'a [ObjectId],
    pub reserved_tap: Option<ObjectId>,
}

// A priority offer is a bounded query. A large set of alternative mana
// allocations can exhaust this proof, so only offer a payment we can prove.
const MAX_FUNDING_STATES: usize = 4096;

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct ManaShortfall {
    total: Quantity,
    colored: [Quantity; 6],
}

struct FundingOption {
    units: Vec<(Color, Quantity)>,
    sacrifices_source: bool,
}

impl ManaShortfall {
    fn new(cost: &ManaCost, pool: &BTreeMap<Color, Quantity>) -> Self {
        let one = Quantity::from(1);
        let mut shortfall = Self {
            total: cost.generic.clone(),
            colored: std::array::from_fn(|_| Quantity::zero()),
        };
        for &color in &cost.colored {
            shortfall.total.add(&one);
            shortfall.colored[color as usize].add(&one);
        }
        for (&color, amount) in pool {
            shortfall.credit(color, amount);
        }
        shortfall
    }

    fn credit(&mut self, color: Color, amount: &Quantity) {
        let colored = &mut self.colored[color as usize];
        self.total
            .subtract(&std::cmp::min(self.total.clone(), amount.clone()));
        colored.subtract(&std::cmp::min(colored.clone(), amount.clone()));
    }

    fn paid(&self) -> bool {
        self.total == Quantity::zero() && self.colored.iter().all(|n| *n == Quantity::zero())
    }
}

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn can_fund_chosen_cost(
        &self,
        mana: &ManaCost,
        funding: ChosenFunding<'_>,
    ) -> Result<bool, String> {
        can_fund_chosen_cost(self, mana, funding)
    }

    #[inline]
    fn chosen_funding_options(
        &self,
        player: PlayerId,
        source: ObjectId,
        use_on: &ManaUse,
    ) -> Result<Vec<FundingOption>, String> {
        chosen_funding_options(self, player, source, use_on)
    }
}

fn can_fund_chosen_cost(
    txn: &RulesTxn,
    mana: &ManaCost,
    funding: ChosenFunding<'_>,
) -> Result<bool, String> {
    let ChosenFunding {
        player,
        use_on,
        cost,
        eligible,
        reserved_tap,
    } = funding;
    let Some(can_spend) = eligible.len().checked_sub(cost.count as usize) else {
        return Ok(false);
    };
    let initial = ManaShortfall::new(
        mana,
        &txn.mana_payment_pool(player, use_on.clone())?.available(),
    );
    if initial.paid() {
        return Ok(true);
    }
    let mut plans = BTreeMap::from([(initial, 0usize)]);
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield()
            || object.controller != player
            || reserved_tap == Some(object.id)
        {
            continue;
        }
        let is_candidate = eligible.binary_search(&object.id).is_ok();
        let production = txn.chosen_funding_options(player, object.id, &use_on)?;
        if production.is_empty() {
            continue;
        }
        let mut next = plans.clone();
        for (shortfall, spent) in plans {
            // This permanent can supply one of its mana abilities.
            // Identical shortfalls keep the plan using fewer cost candidates.
            for output in &production {
                let spent = spent
                    + usize::from(
                        is_candidate
                            && match cost.action {
                                Tap => true,
                                Sacrifice => output.sacrifices_source,
                                Discard | ExileFromGraveyard => false,
                            },
                    );
                if spent > can_spend {
                    continue;
                }
                let mut remaining = shortfall.clone();
                for (color, amount) in &output.units {
                    remaining.credit(*color, amount);
                }
                if remaining.paid() {
                    return Ok(true);
                }
                next.entry(remaining)
                    .and_modify(|n| *n = (*n).min(spent))
                    .or_insert(spent);
                if next.len() > MAX_FUNDING_STATES {
                    return Ok(false);
                }
            }
        }
        plans = next;
    }
    Ok(false)
}
fn chosen_funding_options(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    use_on: &ManaUse,
) -> Result<Vec<FundingOption>, String> {
    let one = Quantity::from(1);
    let mut options = txn
        .intrinsic_choice_colors(player, source)
        .unwrap_or_default()
        .into_iter()
        .map(|color| FundingOption {
            units: vec![(color, one.clone())],
            sacrifices_source: false,
        })
        .collect::<Vec<_>>();
    for (slot, ability) in txn.current_mana_abilities(source)? {
        let sacrifices_source = ability.costs.has_source_object_cost(Sacrifice);
        // Only independent sources belong in this bounded proof. Check the
        // shape before validating so an ability with its own funding query
        // cannot reenter the proof.
        if !(ability.taps_source() || sacrifices_source)
            || ability.costs.0.iter().any(|term| {
                !matches!(
                    term,
                    CostTerm::TapSource
                        | CostTerm::Object {
                            cost: ObjectCost::Source { action: Sacrifice }
                        }
                )
            })
            || !ability.hybrid_mana.is_empty()
            || !ability.riders.is_empty()
            || ability
                .spend_restriction
                .as_ref()
                .is_some_and(|rule| !use_on.permits(rule))
            || txn
                .validate_permanent_mana_costs(player, source, slot)
                .is_err()
        {
            continue;
        }
        let mut bundles = vec![];
        match txn.active_mana_production(player, &ability.production)? {
            ManaProduction::Fixed { symbols } => {
                bundles.push(symbols.iter().map(|&color| (color, one.clone())).collect())
            }
            ManaProduction::Bundles { options } => bundles.extend(
                options
                    .iter()
                    .map(|symbols| symbols.iter().map(|&c| (c, one.clone())).collect()),
            ),
            ManaProduction::Choose { colors, amount, .. } => {
                bundles.extend(colors.iter().map(|&color| vec![(color, amount.clone())]))
            }
            // This solver uses independent static source bundles. A
            // counted activation needs the board after earlier taps.
            production @ ManaProduction::Repeated { count, .. } => {
                use mtg_contracts::kir::{Amount, Ref};
                let operand = match count.as_ref() {
                    Amount::Times { of, .. } => of.as_ref(),
                    count => count,
                };
                if matches!(
                    operand,
                    Amount::CountersOn {
                        object: Ref::Source,
                        ..
                    }
                ) {
                    let units = txn.mana_production_units(player, production, None, |count| {
                        txn.immediate_mana_count(player, Some(source), count)
                    })?;
                    if !units.is_empty() {
                        bundles.push(units);
                    }
                }
            }
            production @ ManaProduction::ChooseDevotion {} => {
                for color in txn.mana_colors(player, production, Some(source))? {
                    let amount = txn.devotion(player, &[color])?;
                    if amount > Quantity::zero() {
                        bundles.push(vec![(color, amount)]);
                    }
                }
            }
            production => bundles.extend(
                txn.mana_colors(player, production, Some(source))?
                    .into_iter()
                    .map(|color| vec![(color, one.clone())]),
            ),
        }
        options.extend(bundles.into_iter().map(|units| FundingOption {
            units,
            sacrifices_source,
        }));
    }
    Ok(options)
}
