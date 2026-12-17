//! CR 118.3, 601.2g-h, 602.2b: preflight the mana and chosen taps together.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::payments::ManaUse;

pub(in crate::engine) struct ChosenFunding<'a> {
    pub player: PlayerId,
    pub use_on: ManaUse,
    pub cost: &'a ChosenObjectCost,
    pub eligible: &'a [ObjectId],
    pub reserved_tap: Option<ObjectId>,
}

// A large set of alternative allocations can exhaust the proof. An
// unfinished search cannot establish a rules prohibition.
const MAX_FUNDING_STATES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::engine) enum FundingVerdict {
    Funded,
    Shortfall,
    Unproven,
}

impl FundingVerdict {
    pub(in crate::engine) fn allows_offer(self) -> bool {
        self != Self::Shortfall
    }
}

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
    pub(in crate::engine) fn chosen_cost_funding(
        &self,
        mana: &ManaCost,
        funding: ChosenFunding<'_>,
    ) -> Result<FundingVerdict, String> {
        chosen_cost_funding(self, mana, funding)
    }
}

fn chosen_cost_funding(
    txn: &RulesTxn,
    mana: &ManaCost,
    funding: ChosenFunding<'_>,
) -> Result<FundingVerdict, String> {
    search_chosen_funding(txn, mana, funding, MAX_FUNDING_STATES)
}

fn search_chosen_funding(
    txn: &RulesTxn,
    mana: &ManaCost,
    funding: ChosenFunding<'_>,
    max_states: usize,
) -> Result<FundingVerdict, String> {
    let ChosenFunding {
        player,
        use_on,
        cost,
        eligible,
        reserved_tap,
    } = funding;
    let Some(can_spend) = eligible.len().checked_sub(cost.least_count()) else {
        return Ok(FundingVerdict::Shortfall);
    };
    let initial = ManaShortfall::new(mana, &txn.mana_payment_pool(player, use_on)?.available());
    if initial.paid() {
        return Ok(FundingVerdict::Funded);
    }
    if funding_has_interference(txn)? {
        return Ok(FundingVerdict::Unproven);
    }
    // Optimistic pool for the first priced activation. Include mana of every
    // color already floating, even if restricted, and every option from an
    // independent producer. These units need not be simultaneously usable.
    let account = &txn.state.rules.players[usize::from(player.0)];
    let mut upper_pool = account.mana.clone();
    for unit in &account.restricted_mana {
        upper_pool.entry(unit.color).or_default().add(&unit.amount);
    }

    let mut priced = Vec::new();
    let mut plans = BTreeMap::from([(initial, 0usize)]);
    for object in txn.state.rules.objects.values() {
        if !object.present_on_battlefield() || object.controller != player {
            continue;
        }
        let Some(production) =
            chosen_funding_options(txn, player, object.id, reserved_tap, &mut priced)?
        else {
            return Ok(FundingVerdict::Unproven);
        };
        for output in &production {
            for (color, amount) in &output.units {
                upper_pool.entry(*color).or_default().add(amount);
            }
        }
        let is_candidate = eligible.binary_search(&object.id).is_ok();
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
                                // A tapped permanent can still be returned.
                                Sacrifice | ReturnToHand => output.sacrifices_source,
                                Discard | Exile { .. } | Reveal => false,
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
                    return Ok(FundingVerdict::Funded);
                }
                next.entry(remaining)
                    .and_modify(|n| *n = (*n).min(spent))
                    .or_insert(spent);
                if next.len() > max_states {
                    return Ok(FundingVerdict::Unproven);
                }
            }
        }
        plans = next;
    }
    // CR 605.3a: a chain of priced activations needs a first activation
    // funded without any of the priced outputs. If any price could be
    // funded from the optimistic pool, leave the actual chain to payment.
    let could_start = priced
        .iter()
        .any(|(price, ability): &(ManaCost, ManaAbility)| {
            mtg_contracts::mana_spend::payment(price, &upper_pool).is_some()
                && ability.hybrid_mana.iter().all(|symbol| {
                    symbol
                        .colors
                        .iter()
                        .filter_map(|payment| payment.color())
                        .any(|color| {
                            upper_pool
                                .get(&color)
                                .is_some_and(|amount| *amount > Quantity::zero())
                        })
                })
        });
    Ok(if could_start {
        FundingVerdict::Unproven
    } else {
        FundingVerdict::Shortfall
    })
}

fn funding_has_interference(txn: &RulesTxn) -> Result<bool, String> {
    use crate::query::production::static_interference;
    use mtg_contracts::{
        ManaReplacementCondition,
        kir::{StaticEffect, Until},
    };

    use effects::ResolvedEffectKind;

    // CR 611.2c: resolved characteristic and control changes already
    // have fixed recipients, but a condition can end the effect mid-payment.
    if txn
        .state
        .rules
        .effects
        .iter()
        .chain(&txn.state.rules.pending_effects)
        .any(|effect| match &effect.kind {
            ResolvedEffectKind::Continuous { targets, .. } => {
                matches!(effect.duration.until, Until::AsLongAs { .. })
                    && targets
                        .iter()
                        .any(|&target| txn.is_battlefield_object(target))
            }
            ResolvedEffectKind::MoveReplacement { .. } => true,
            _ => false,
        })
    {
        return Ok(true);
    }
    // Read the rules-visible battlefield. In particular a face-down object
    // has its copiable face-down definition, including for its controller.
    let mut reads_battlefield = false;
    let mut changes_counted_facts = false;
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield())
    {
        let definition = txn.copiable_definition(object.id)?;
        if definition
            .triggered
            .iter()
            .any(|ability| ability.immediate_mana_output().is_some())
            || txn
                .static_abilities_in(object, FunctioningZone::Battlefield)?
                .any(|effect| {
                    // Every source may be a producer in the unbounded ceiling.
                    static_interference(effect, true, |_| Some(())).unwrap_or(true)
                })
        {
            return Ok(true);
        }
        // The checked replacement reads battlefield membership, control,
        // type, subtype or power. Independent taps preserve these facts
        // unless power itself is defined by a changing game quantity.
        reads_battlefield |= definition.mana_abilities.iter().any(|ability| {
            matches!(
                ability.production,
                ManaProduction::EachColorAmong { .. }
                    | ManaProduction::Instead {
                        condition: ManaReplacementCondition::Controlled { .. },
                        ..
                    }
            )
        });
        changes_counted_facts |= definition
            .mana_abilities
            .iter()
            .any(|ability| ability.costs.has_source_object_cost(Sacrifice))
            || definition
                .static_abilities
                .iter()
                .any(|ability| matches!(ability.effect, StaticEffect::DefinePowerToughness { .. }));
    }
    Ok(reads_battlefield && changes_counted_facts)
}

fn chosen_funding_options(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    reserved_tap: Option<ObjectId>,
    priced: &mut Vec<(ManaCost, ManaAbility)>,
) -> Result<Option<Vec<FundingOption>>, String> {
    let one = Quantity::from(1);
    let reserved = reserved_tap == Some(source);
    let mut options = vec![];
    if !reserved {
        options.extend(
            txn.intrinsic_choice_colors(player, source)
                .unwrap_or_default()
                .into_iter()
                .map(|color| FundingOption {
                    units: vec![(color, one.clone())],
                    sacrifices_source: false,
                }),
        );
    }
    for (slot, ability) in txn.current_mana_abilities(source)? {
        let sacrifices_source = ability.costs.has_source_object_cost(Sacrifice);
        let consumes_source = ability.taps_source() || sacrifices_source;
        if reserved && consumes_source {
            continue;
        }

        // Test non-mana source terms before rejecting the proof for this
        // producer. An inactive independent source cannot become available
        // during this query. Chosen-object validation may reenter funding.
        if txn
            .check_activation_source_terms(player, source, &ability.costs)
            .is_err()
        {
            continue;
        }
        if !consumes_source
            || ability.condition.is_some()
            || ability.restriction.is_some()
            || ability.spend_restriction.is_some()
            || !ability.riders.is_empty()
            || ability.costs.0.iter().any(|term| {
                !matches!(
                    term,
                    CostTerm::Mana { .. }
                        | CostTerm::TapSource
                        | CostTerm::Object {
                            cost: ObjectCost::Source { action: Sacrifice }
                        }
                )
            })
        {
            return Ok(None);
        }
        if txn
            .validate_permanent_mana_costs(player, source, slot)
            .is_err()
        {
            continue;
        }
        if ability.costs.mana().is_some() || !ability.hybrid_mana.is_empty() {
            let price = txn
                .mana_ability_quote(player, source, &ability)?
                .unwrap_or_else(|| ability.costs.fixed_mana());
            priced.push((price, ability));
            continue;
        }

        let bundles = match txn
            .active_mana_production(player, Some(source), &ability.production)?
            .as_ref()
        {
            ManaProduction::Fixed { symbols } => vec![symbols.clone()],
            ManaProduction::Bundles { options } => options.clone(),
            ManaProduction::Combination { colors, count } => match count.as_fixed().and_then(|n| {
                ManaProduction::combinations(colors, n, mtg_contracts::MAX_MANA_BUNDLES)
            }) {
                Some(bundles) => bundles,
                None => return Ok(None),
            },
            ManaProduction::Choose {
                colors,
                amount,
                source_chosen: false,
            } => {
                let Some(amount) = amount.as_fixed() else {
                    return Ok(None);
                };
                options.extend(colors.iter().map(|&color| FundingOption {
                    units: vec![(color, amount.clone())],
                    sacrifices_source,
                }));
                continue;
            }
            ManaProduction::AnyColor => [Color::W, Color::U, Color::B, Color::R, Color::G]
                .into_iter()
                .map(|color| vec![color])
                .collect(),
            _ => return Ok(None),
        };
        options.extend(bundles.into_iter().map(|symbols| {
            FundingOption {
                units: symbols
                    .into_iter()
                    .map(|color| (color, one.clone()))
                    .collect(),
                sacrifices_source,
            }
        }));
    }
    Ok(Some(options))
}

type Bound = (usize, [usize; 6]);

pub(in crate::engine) struct ManaCeiling {
    pub all: Bound,
    sources: BTreeMap<ObjectId, Bound>,
}

impl ManaCeiling {
    // CR 602.2b, 601.2h: every option counted by chosen_funding_options
    // taps or sacrifices its source, so none can also pay this tap cost.
    pub(in crate::engine) fn reserving(&self, source: ObjectId) -> Bound {
        let (mut total, mut colors) = self.all;
        if let Some((count, units)) = self.sources.get(&source) {
            total -= count;
            for (available, n) in colors.iter_mut().zip(units) {
                *available -= n;
            }
        }
        (total, colors)
    }
}

/// Optimistic totals for display only. Count each source once toward the
/// total but give it every colour it could make. A priced chain or an
/// interfering effect leaves the hint unknown, just like chosen funding.
pub(in crate::engine) fn mana_ceiling(txn: &RulesTxn, player: PlayerId) -> Option<ManaCeiling> {
    if funding_has_interference(txn).ok()? {
        return None;
    }
    let account = &txn.state.rules.players[player.0 as usize];
    let mut total = 0usize;
    let mut colors = [0usize; 6];
    for (color, amount) in account.mana.iter().chain(
        account
            .restricted_mana
            .iter()
            .map(|u| (&u.color, &u.amount)),
    ) {
        total = total.checked_add(amount.to_usize()?)?;
        colors[*color as usize] += amount.to_usize()?;
    }
    let mut priced = Vec::new();
    let mut sources = BTreeMap::new();
    for object in txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| o.present_on_battlefield() && o.controller == player)
    {
        let options = chosen_funding_options(txn, player, object.id, None, &mut priced).ok()??;
        if !priced.is_empty() {
            return None;
        }
        let mut best = 0;
        let mut per_color = [0; 6];
        for option in options {
            let mut count = 0usize;
            let mut units = [0; 6];
            for (color, amount) in option.units {
                let amount = amount.to_usize()?;
                count = count.checked_add(amount)?;
                units[color as usize] += amount;
            }
            best = best.max(count);
            for (max, n) in per_color.iter_mut().zip(units) {
                *max = n.max(*max);
            }
        }
        if best > 0 {
            sources.insert(object.id, (best, per_color));
        }
        total = total.checked_add(best)?;
        for (available, n) in colors.iter_mut().zip(per_color) {
            *available += n;
        }
    }
    Some(ManaCeiling {
        all: (total, colors),
        sources,
    })
}
