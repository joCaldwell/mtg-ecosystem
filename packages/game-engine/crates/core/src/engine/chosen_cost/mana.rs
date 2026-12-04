//! CR 118.3, 601.2g-h, 602.2b: preflight the mana and chosen taps together.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

// A priority offer is a bounded query. A large set of alternative mana
// allocations can exhaust this proof, so only offer a payment we can prove.
const MAX_FUNDING_STATES: usize = 4096;

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct ManaShortfall {
    total: Quantity,
    colored: [Quantity; 6],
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
    pub(super) fn can_fund_chosen_cost(
        &self,
        player: PlayerId,
        source: ObjectId,
        cost: &ChosenObjectCost,
        reserve_source_tap: bool,
        mana: &ManaCost,
        eligible: &[ObjectId],
    ) -> Result<bool, String> {
        can_fund_chosen_cost(
            self,
            player,
            source,
            cost,
            reserve_source_tap,
            mana,
            eligible,
        )
    }

    #[inline]
    fn chosen_funding_options(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<Vec<(Color, Quantity)>>, String> {
        chosen_funding_options(self, player, source)
    }
}

fn can_fund_chosen_cost(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    cost: &ChosenObjectCost,
    reserve_source_tap: bool,
    mana: &ManaCost,
    eligible: &[ObjectId],
) -> Result<bool, String> {
    let use_on = txn.activation_mana_use(source, None)?;
    let initial = ManaShortfall::new(mana, &txn.mana_payment_pool(player, use_on)?.available());
    if initial.paid() {
        return Ok(true);
    }
    let can_spend = eligible.len() - cost.count as usize;
    let mut plans = BTreeMap::from([(initial, 0usize)]);
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield()
            || object.controller != player
            || object.tapped
            || (reserve_source_tap && object.id == source)
        {
            continue;
        }
        let takes_candidate =
            usize::from(cost.action == Tap && eligible.binary_search(&object.id).is_ok());
        if takes_candidate > can_spend {
            continue;
        }
        let production = txn.chosen_funding_options(player, object.id)?;
        if production.is_empty() {
            continue;
        }
        let mut next = plans.clone();
        for (shortfall, spent) in plans {
            let spent = spent + takes_candidate;
            if spent > can_spend {
                continue;
            }
            // This permanent can supply one of its mana abilities.
            // Identical shortfalls keep the plan using fewer tap candidates.
            for output in &production {
                let mut remaining = shortfall.clone();
                for (color, amount) in output {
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
) -> Result<Vec<Vec<(Color, Quantity)>>, String> {
    let Ok(choices) = txn.mixed_mana_choices(player, source) else {
        return Ok(vec![]);
    };
    let current = txn.current_mana_abilities(source)?;
    let one = Quantity::from(1);
    let mut options = vec![];
    for choice in choices {
        match choice {
            ManaAbilityIdentity::Intrinsic { color } => options.push(vec![(color, one.clone())]),
            ManaAbilityIdentity::Printed { .. } | ManaAbilityIdentity::Granted { .. } => {
                let Some((_, ability)) = current.iter().find(|(slot, _)| slot.identity() == choice)
                else {
                    return Err("missing mana ability choice".into());
                };
                // A conservative preflight can combine independent mana sources.
                // Inputs, life and riders would require simulating their order.
                if ability.spend_restriction.is_some()
                        || !ability.taps_source()
                        || ability.costs.chosen().is_some()
                        || ability.costs.mana().is_some()
                        // CR 107.4e: a hybrid input is a mana cost too.
                        || !ability.hybrid_mana.is_empty()
                        || ability.costs.life().is_some()
                        || !ability.riders.is_empty()
                        || ability.costs.removed_counters().is_some()
                {
                    continue;
                }
                match txn.active_mana_production(player, &ability.production)? {
                    ManaProduction::Fixed { symbols } => {
                        options.push(symbols.iter().map(|&color| (color, one.clone())).collect())
                    }
                    ManaProduction::Bundles { options: bundles } => options.extend(
                        bundles
                            .iter()
                            .map(|symbols| symbols.iter().map(|&c| (c, one.clone())).collect()),
                    ),
                    ManaProduction::Choose { colors, amount, .. } => {
                        options.extend(colors.iter().map(|&color| vec![(color, amount.clone())]))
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
                            let units =
                                txn.mana_production_units(player, production, None, |count| {
                                    txn.immediate_mana_count(player, Some(source), count)
                                })?;
                            if !units.is_empty() {
                                options.push(units);
                            }
                        }
                    }
                    production @ ManaProduction::ChooseDevotion {} => {
                        for color in txn.mana_colors(player, production, Some(source))? {
                            let amount = txn.devotion(player, &[color])?;
                            if amount > Quantity::zero() {
                                options.push(vec![(color, amount)]);
                            }
                        }
                    }
                    production => options.extend(
                        txn.mana_colors(player, production, Some(source))?
                            .into_iter()
                            .map(|color| vec![(color, one.clone())]),
                    ),
                }
            }
        }
    }
    Ok(options)
}
