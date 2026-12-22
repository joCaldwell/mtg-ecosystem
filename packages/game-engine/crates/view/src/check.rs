//! Structural validation is shared by the two identity spaces.
use super::shape::*;
use crate::Space;
use mtg_contracts::Quantity;
use mtg_contracts::{Color, ManaCost};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

impl TapSymbol {
    /// CR 702.51a and 702.126a: one tap pays one generic or matching coloured symbol.
    pub fn deduct(self, cost: &mut ManaCost) -> Result<(), String> {
        match self {
            Self::Color(color) if color != Color::C => {
                let i = cost
                    .colored
                    .iter()
                    .position(|c| *c == color)
                    .ok_or("unmatched tap payment color")?;
                cost.colored.remove(i);
            }
            Self::Generic if cost.generic > Quantity::zero() => cost.generic.subtract(&1.into()),
            _ => return Err("invalid tap payment".into()),
        }
        Ok(())
    }
}

impl<S: Space> Shape<S> {
    pub fn check(&self, answer: &Answer) -> Result<(), String> {
        match (self, answer) {
            (Self::Pick { slots, rules }, Answer::Pick { picks }) => {
                check_picks(slots, rules, picks)
            }
            (Self::Declare(problem), Answer::Pick { picks }) => {
                crate::declare::check(problem, picks)
            }
            (Self::Order { items, min, max }, Answer::Order { order }) => {
                if within(order.len(), *min, *max)
                    && order.iter().all(|i| items.contains(i))
                    && distinct(order.iter())
                {
                    Ok(())
                } else {
                    Err("invalid ordered selection".into())
                }
            }
            (
                Self::Distribute {
                    total,
                    buckets,
                    gates,
                    ..
                },
                Answer::Distribute { amounts },
            ) => check_allocation(total, buckets, gates, amounts),
            (Self::CombatDistribute { groups, lethal, .. }, Answer::Distribute { amounts }) => {
                check_combat_allocation(groups, lethal, amounts)
            }
            (Self::Number { min, max }, Answer::Number { value })
                if value >= min && max.as_ref().is_none_or(|upper| value <= upper) =>
            {
                Ok(())
            }
            (
                _,
                Answer::Pay {
                    pay: PayAnswer::Tap { picks },
                },
            ) => self.assign_taps(picks).map(drop),
            (
                Self::Pay {
                    step: PayStep::Produce { sources, .. },
                    ..
                },
                Answer::Pay {
                    pay:
                        PayAnswer::Activate {
                            source,
                            option,
                            output,
                        },
                },
            ) => {
                let offered = sources
                    .iter()
                    .find(|s| s.candidate == *source)
                    .ok_or("mana source not offered")?;
                match (option, output) {
                    (None, None) => Ok(()),
                    (Some(option), output) => {
                        let option = offered
                            .options
                            .get(*option as usize)
                            .ok_or("mana option not offered")?;
                        match output {
                            Some(o) if *o as usize >= option.outputs.len() => {
                                Err("mana output not offered".into())
                            }
                            _ => Ok(()),
                        }
                    }
                    (None, Some(_)) => Err("mana output needs an option".into()),
                }
            }
            (
                Self::Pay {
                    step: PayStep::Produce { .. },
                    ..
                },
                Answer::Pay {
                    pay: PayAnswer::Finish { .. },
                },
            ) => Ok(()),
            (
                Self::Pay {
                    step: PayStep::Spend { .. },
                    cost,
                    pool,
                    ..
                },
                Answer::Pay { pay },
            ) => {
                let (unrestricted, restricted) =
                    pay.spending().ok_or("expected spend allocation")?;
                subtract_selected_mana(pool.unrestricted.clone(), unrestricted)?;
                let restricted_totals = subtract_restricted_spend(&pool.restricted, restricted)?;
                let mut total = unrestricted.clone();
                for (color, amount) in restricted_totals {
                    total.entry(color).or_default().add(&amount);
                }
                validate_selected_mana_cost(cost, &total)
            }
            _ => Err("answer outside decision shape".into()),
        }
    }
}

/// A draft's shortfall from the most attack requirements it could obey.
/// `joint` when the listed slots can all be added together, else they are
/// alternatives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unmet {
    pub shortfall: u32,
    pub slots: Vec<u32>,
    pub joint: bool,
}

fn check_combat_allocation(
    groups: &[CombatDistribution],
    lethal: &[CombatLethal],
    amounts: &[Quantity],
) -> Result<(), String> {
    if amounts.len() != groups.iter().map(|g| g.recipients.len()).sum::<usize>()
        || amounts.iter().any(Quantity::is_negative)
    {
        return Err("invalid combat allocation buckets".into());
    }
    let mut start = 0;
    for group in groups {
        let end = start + group.recipients.len();
        let mut total = Quantity::zero();
        for amount in &amounts[start..end] {
            total.add(amount);
        }
        if total != group.total {
            return Err("combat allocation does not assign each source's total".into());
        }
        start = end;
    }
    for gate in lethal {
        if amounts
            .get(gate.player_bucket as usize)
            .ok_or("unknown combat allocation bucket")?
            > &Quantity::zero()
            && !gate.met(amounts)
        {
            return Err("trample player damage before lethal to every blocker".into());
        }
    }
    Ok(())
}

impl Gate {
    fn met(&self, amounts: &[Quantity]) -> bool {
        self.requires
            .iter()
            .all(|(i, required)| amounts.get(*i as usize).is_some_and(|n| n >= required))
    }
}

impl CombatLethal {
    // CR 702.19b, 702.2c: simultaneous assignments to this blocker count together.
    fn owed(&self, amounts: &[Quantity]) -> Option<Quantity> {
        for &i in &self.deathtouch_buckets {
            if amounts.get(i as usize)? > &Quantity::zero() {
                return Some(Quantity::zero());
            }
        }
        let mut left = self.remaining.clone();
        for &i in &self.damage_buckets {
            left.subtract(amounts.get(i as usize)?);
        }
        Some(left.max(Quantity::zero()))
    }

    fn met(&self, amounts: &[Quantity]) -> bool {
        self.owed(amounts) == Some(Quantity::zero())
    }
}

impl<S: Space> Shape<S> {
    /// Thresholds in decision order, even when the draft assigns no excess.
    pub fn gates_met(&self, answer: &Answer) -> Vec<bool> {
        let Answer::Distribute { amounts } = answer else {
            return vec![];
        };
        match self {
            Self::Distribute { gates, .. } => gates.iter().map(|g| g.met(amounts)).collect(),
            Self::CombatDistribute { lethal, .. } => {
                lethal.iter().map(|g| g.met(amounts)).collect()
            }
            _ => vec![],
        }
    }

    /// CR 508.1d: `None` unless the draft obeys every rule but the attack
    /// requirement parts (`Maximize`, an attack slot's `min`, a `Filled`
    /// over attack slots) and breaks one of them. Then the shortfall from
    /// the most requirements obeyable, and the slots that could close it.
    pub fn unmet_requirements(&self, answer: &Answer) -> Option<Unmet> {
        let (Self::Pick { slots, rules }, Answer::Pick { picks }) = (self, answer) else {
            return None;
        };
        let attack = |i: u32| {
            slots
                .get(i as usize)
                .is_some_and(|s| s.role == SlotRole::AttackWith)
        };
        let relaxed: Vec<Slot> = slots
            .iter()
            .map(|s| Slot {
                min: if s.role == SlotRole::AttackWith {
                    0
                } else {
                    s.min
                },
                ..s.clone()
            })
            .collect();
        let others: Vec<JointRule> = rules
            .iter()
            .filter(|r| !matches!(r, JointRule::Maximize { .. }))
            .map(|r| match r {
                JointRule::Filled { slots, max, .. } if slots.iter().all(|s| attack(*s)) => {
                    JointRule::Filled {
                        slots: slots.clone(),
                        min: 0,
                        max: *max,
                    }
                }
                r => r.clone(),
            })
            .collect();
        if check_picks(slots, rules, picks).is_ok()
            || check_picks(&relaxed, &others, picks).is_err()
        {
            return None;
        }
        let with = |i: u32, candidate: u32| {
            let mut changed = picks.to_vec();
            changed[i as usize] = vec![candidate];
            changed
        };
        let fits = |p: &[Vec<u32>]| check_picks(&relaxed, &others, p).is_ok();
        // The optimum keeping the most draft picks; the slots it fills
        // differently from the draft (joint by construction).
        let optimum = |open: Vec<WeightedPick>| -> Vec<u32> {
            let n = slots.len() as u32 + 1;
            let kept: Vec<WeightedPick> = open
                .into_iter()
                .map(|e| WeightedPick {
                    weight: e.weight * n + u32::from(picks[e.slot as usize].contains(&e.candidate)),
                    free: true,
                    ..e
                })
                .collect();
            let (_, optimum) = crate::free_assignment(&kept, &others, slots.len());
            (0..slots.len() as u32)
                .filter(|&i| {
                    let at = &optimum[i as usize];
                    !at.is_empty() && *at != picks[i as usize]
                })
                .collect()
        };
        let mut unmet = Unmet::default();
        // Each rule's slots are joint on their own; the union is joint only
        // when every rule's is (a per-slot `min` always is).
        let mut joint = true;
        // A `Filled` over attack slots counts their requirements (weights).
        let weighed: BTreeSet<u32> = rules
            .iter()
            .flat_map(|r| match r {
                JointRule::Filled { slots, .. } if slots.iter().all(|s| attack(*s)) => {
                    slots.as_slice()
                }
                _ => &[],
            })
            .copied()
            .collect();
        for (i, (slot, picked)) in slots.iter().zip(picks).enumerate() {
            if slot.role == SlotRole::AttackWith
                && picked.len() < slot.min as usize
                && !weighed.contains(&(i as u32))
            {
                unmet.shortfall += slot.min - picked.len() as u32;
                unmet.slots.push(i as u32);
            }
        }
        for rule in rules {
            match rule {
                // Weights repeat a slot (`Filled` counts each listing).
                JointRule::Filled {
                    slots: listed, min, ..
                } if listed.iter().all(|s| attack(*s)) => {
                    let filled = listed.iter().filter(|s| !picks[**s as usize].is_empty());
                    let deficit = min.saturating_sub(filled.count() as u32);
                    unmet.shortfall += deficit;
                    let open: Vec<u32> = listed
                        .iter()
                        .copied()
                        .filter(|&s| {
                            picks[s as usize].is_empty()
                                && slots[s as usize].allowed.iter().any(|c| fits(&with(s, *c)))
                        })
                        .collect();
                    if open.len() < deficit as usize {
                        // Closing it needs a swap: list the joint optimum.
                        let distinct: BTreeSet<u32> = listed.iter().copied().collect();
                        let edges = distinct.into_iter().flat_map(|slot| {
                            let weight = listed.iter().filter(|l| **l == slot).count() as u32;
                            slots[slot as usize].allowed.iter().map(move |&candidate| {
                                WeightedPick {
                                    slot,
                                    candidate,
                                    weight,
                                    free: true,
                                }
                            })
                        });
                        unmet.slots.extend(optimum(edges.collect()));
                    } else {
                        joint &= open.len() <= deficit as usize;
                        unmet.slots.extend(open);
                    }
                }
                // One joint optimum under the other rules; a paid edge
                // counts only if the draft elected it, and is never proposed.
                JointRule::Maximize { edges, .. } => {
                    let chosen = |e: &WeightedPick| picks[e.slot as usize].contains(&e.candidate);
                    let weight = |p: &[Vec<u32>]| -> i64 {
                        edges
                            .iter()
                            .filter(|e| p[e.slot as usize].contains(&e.candidate))
                            .map(|e| i64::from(e.weight))
                            .sum()
                    };
                    let drafted = weight(picks);
                    let open = || edges.iter().filter(|e| e.free || chosen(e));
                    let best = crate::maximum_weight(open(), &others, &vec![vec![]; slots.len()]);
                    unmet.shortfall += u32::try_from(best - drafted).unwrap_or(0);
                    let single: Vec<&WeightedPick> = edges
                        .iter()
                        .filter(|e| e.free && !chosen(e))
                        .filter(|e| {
                            let p = with(e.slot, e.candidate);
                            weight(&p) > drafted && fits(&p)
                        })
                        .collect();
                    // Single edges are listed only when they apply together.
                    let mut seen = BTreeSet::new();
                    let distinct = single.iter().all(|e| seen.insert(e.slot));
                    let mut together = picks.to_vec();
                    for e in &single {
                        together[e.slot as usize] = vec![e.candidate];
                    }
                    if single.is_empty()
                        || !distinct
                        || !fits(&together)
                        || weight(&together) != best
                    {
                        unmet.slots.extend(optimum(open().copied().collect()));
                    } else {
                        unmet.slots.extend(single.iter().map(|e| e.slot));
                    }
                }
                _ => {}
            }
        }
        unmet.slots.sort_unstable();
        unmet.slots.dedup();
        unmet.joint = joint;
        (unmet.shortfall > 0).then_some(unmet)
    }

    /// Each bucket first takes its `min` (CR 601.2d: each divided target
    /// receives at least one). A single source then assigns lethal in bucket
    /// order and any excess to its defender; otherwise the rest fills buckets
    /// in order, each up to its `max`.
    pub fn distribution(total: Quantity, buckets: Vec<Bucket>, gates: Vec<Gate>) -> Self {
        let mut default_amounts: Vec<Quantity> = buckets.iter().map(|b| b.min.clone()).collect();
        let mut remaining = total.clone();
        for amount in &default_amounts {
            remaining.subtract(amount);
        }
        if let Some(gate) = gates.first() {
            for (index, required) in &gate.requires {
                let amount = required.clone().min(remaining.clone());
                remaining.subtract(&amount);
                default_amounts[*index as usize].add(&amount);
            }
            default_amounts[gate.bucket as usize].add(&remaining);
        } else {
            for (amount, bucket) in default_amounts.iter_mut().zip(&buckets) {
                let mut room = bucket.max.clone();
                room.subtract(amount);
                let take = room.min(remaining.clone());
                amount.add(&take);
                remaining.subtract(&take);
            }
        }
        Self::Distribute {
            total,
            buckets,
            gates,
            default_amounts,
        }
    }

    /// Each group credits earlier assignments on its shared blockers.
    pub fn combat_distribution(groups: Vec<CombatDistribution>, lethal: Vec<CombatLethal>) -> Self {
        let mut amounts = vec![Quantity::zero(); groups.iter().map(|g| g.recipients.len()).sum()];
        let mut start = 0;
        for group in &groups {
            let end = start + group.recipients.len();
            let mut left = group.total.clone();
            let mut rest = start;
            for i in start..end {
                let bucket = i as u32;
                if lethal.iter().any(|gate| gate.player_bucket == bucket) {
                    rest = i;
                    continue;
                }
                // Gates for the same blocker share its damage buckets and debt.
                if let Some(gate) = lethal
                    .iter()
                    .find(|gate| gate.damage_buckets.contains(&bucket))
                {
                    let mut need = gate.owed(&amounts).expect("constructed combat buckets");
                    if gate.deathtouch_buckets.contains(&bucket) {
                        need = need.min(Quantity::from(1));
                    }
                    amounts[i] = left.clone().min(need);
                    left.subtract(&amounts[i]);
                }
            }
            amounts[rest].add(&left);
            start = end;
        }
        Self::CombatDistribute {
            groups,
            lethal,
            default_amounts: amounts,
        }
    }
}

pub fn subtract_restricted_spend(
    pool: &[crate::VisibleRestrictedMana],
    selected: &[crate::RestrictedSpend],
) -> Result<BTreeMap<Color, Quantity>, String> {
    if selected
        .windows(2)
        .any(|pair| pair[0].bucket >= pair[1].bucket)
    {
        return Err("restricted allocation must use distinct ordered buckets".into());
    }
    let mut totals = BTreeMap::<Color, Quantity>::new();
    for unit in selected {
        let bucket = pool
            .get(unit.bucket as usize)
            .ok_or("restricted mana bucket unavailable")?;
        if unit.amount <= Quantity::zero() || unit.amount > bucket.amount {
            return Err("invalid restricted mana amount".into());
        }
        totals.entry(bucket.color).or_default().add(&unit.amount);
    }
    Ok(totals)
}

pub fn subtract_restricted_mana(
    mut pool: Vec<mtg_contracts::RestrictedMana>,
    selected: &[mtg_contracts::RestrictedMana],
) -> Result<Vec<mtg_contracts::RestrictedMana>, String> {
    if selected
        .windows(2)
        .any(|pair| pair[0].key() >= pair[1].key())
    {
        return Err("restricted allocation must use distinct ordered buckets".into());
    }
    for unit in selected {
        let index = pool
            .binary_search_by(|bucket| bucket.key().cmp(&unit.key()))
            .map_err(|_| "restricted mana bucket unavailable")?;
        if unit.amount <= Quantity::zero() || unit.amount > pool[index].amount {
            return Err("invalid restricted mana amount".into());
        }
        pool[index].amount.subtract(&unit.amount);
    }
    pool.retain(|unit| unit.amount > Quantity::zero());
    Ok(pool)
}

fn within(len: usize, min: u32, max: u32) -> bool {
    (min as usize..=max as usize).contains(&len)
}

fn distinct<'a>(mut indices: impl Iterator<Item = &'a u32>) -> bool {
    let mut seen = BTreeSet::new();
    indices.all(|i| seen.insert(*i))
}

fn check_picks(slots: &[Slot], rules: &[JointRule], picks: &[Vec<u32>]) -> Result<(), String> {
    if slots.len() != picks.len() {
        return Err("expected one selection per slot".into());
    }
    for (slot, picked) in slots.iter().zip(picks) {
        if !within(picked.len(), slot.min, slot.max)
            || !picked.iter().all(|i| slot.allowed.contains(i))
            || (!slot.repeat && !distinct(picked.iter()))
        {
            return Err("invalid slot selection".into());
        }
    }
    for rule in rules {
        let satisfied = match rule {
            JointRule::Maximize { edges, .. } => {
                crate::assignment::can_maximize(slots, rules, edges, picks, slots.len())
            }
            JointRule::Distinct { slots } => {
                let mut seen = BTreeSet::new();
                slots.iter().all(|slot| {
                    picks
                        .get(*slot as usize)
                        .is_some_and(|picked| picked.iter().all(|i| seen.insert(*i)))
                })
            }
            JointRule::PickedAtLeast { candidates, count } => candidates.iter().all(|candidate| {
                let occurrences = picks.iter().flatten().filter(|i| *i == candidate).count();
                occurrences == 0 || occurrences >= *count as usize
            }),
            JointRule::PickedAtMost { candidates, count } => candidates.iter().all(|candidate| {
                picks.iter().flatten().filter(|i| *i == candidate).count() <= *count as usize
            }),
            JointRule::WeightAtLeast { weights, min } => {
                crate::pick_search::picked_weight(weights, picks).is_some_and(|sum| sum >= *min)
            }
            JointRule::Total { min, max } => within(picks.iter().map(Vec::len).sum(), *min, *max),
            JointRule::Filled { slots, min, max } => within(
                slots
                    .iter()
                    .filter(|slot| picks.get(**slot as usize).is_some_and(|p| !p.is_empty()))
                    .count(),
                *min,
                *max,
            ),
        };
        if !satisfied {
            return Err("selection violates joint rule".into());
        }
    }
    Ok(())
}

fn check_allocation(
    total: &Quantity,
    buckets: &[Bucket],
    gates: &[Gate],
    amounts: &[Quantity],
) -> Result<(), String> {
    if buckets.len() != amounts.len() {
        return Err("expected one amount per bucket".into());
    }
    let mut sum = Quantity::zero();
    for (bucket, amount) in buckets.iter().zip(amounts) {
        if *amount < bucket.min || *amount > bucket.max {
            return Err("allocation outside bucket bounds".into());
        }
        sum.add(amount);
    }
    if sum != *total {
        return Err("allocation does not sum to total".into());
    }
    for gate in gates {
        let amount = amounts
            .get(gate.bucket as usize)
            .ok_or("invalid gated bucket")?;
        if *amount > Quantity::zero() && !gate.met(amounts) {
            return Err("allocation violates bucket requirements".into());
        }
    }
    Ok(())
}
pub fn subtract_selected_mana(
    mut remaining: BTreeMap<Color, Quantity>,
    spending: &BTreeMap<Color, Quantity>,
) -> Result<BTreeMap<Color, Quantity>, String> {
    for (color, amount) in spending {
        if *amount <= Quantity::zero() {
            return Err("mana spending entries must be positive".into());
        }
        let available = remaining.get_mut(color).ok_or("unavailable mana color")?;
        if *available < *amount {
            return Err("selected mana exceeds available pool".into());
        }
        available.subtract(amount);
    }
    Ok(remaining)
}

pub fn validate_selected_mana_cost(
    cost: &ManaCost,
    spending: &BTreeMap<Color, Quantity>,
) -> Result<(), String> {
    let mut total = Quantity::zero();
    for amount in spending.values() {
        total.add(amount);
    }
    let mut required = BTreeMap::<Color, Quantity>::new();
    let mut exact_total = cost.generic.clone();
    for color in &cost.colored {
        required.entry(*color).or_default().add(&Quantity::from(1));
        exact_total.add(&Quantity::from(1));
    }
    if total != exact_total
        || required
            .iter()
            .any(|(color, count)| spending.get(color).cloned().unwrap_or_default() < *count)
    {
        return Err("selected mana does not satisfy exact cost".into());
    }
    Ok(())
}
