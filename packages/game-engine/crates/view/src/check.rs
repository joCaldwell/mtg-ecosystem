//! Structural validation is shared by the two identity spaces.
use super::shape::*;
use crate::Space;
use mtg_contracts::Quantity;
use mtg_contracts::mana_spend::{Fund, past_parts};
use mtg_contracts::{Color, ManaCost};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

impl CostPart {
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
            // Whether it is a card's name, the match says.
            (Self::Name { .. }, Answer::Name { name }) if !name.is_empty() => Ok(()),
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
                            takes,
                        },
                },
            ) => {
                let offered = sources
                    .iter()
                    .find(|s| s.candidate == *source)
                    .ok_or("mana source not offered")?;
                match (option, output) {
                    (None, _) if !takes.is_empty() => Err("mana cost pick needs an option".into()),
                    (None, None) => Ok(()),
                    (Some(option), output) => {
                        let option = offered
                            .options
                            .get(*option as usize)
                            .ok_or("mana option not offered")?;
                        let offer = option.takes.as_ref();
                        if !takes.is_empty() && !offer.is_some_and(|offer| offer.admits(takes)) {
                            return Err("mana cost pick not offered".into());
                        }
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
                    step: PayStep::Produce { hybrid, .. },
                    ..
                },
                Answer::Pay {
                    pay: PayAnswer::Announce { halves },
                },
            ) if !halves.is_empty()
                && halves.len() == hybrid.len()
                && (hybrid.iter().zip(halves)).all(|(open, half)| open.admits(*half)) =>
            {
                Ok(())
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
                let units = pay.spending().ok_or("expected spend allocation")?;
                validate_selected_mana_cost(cost, spent_mana(&pool.0, units)?)
            }
            _ => Err("answer outside decision shape".into()),
        }
    }
}

/// A requirement of a declaration, by the question's own rows, candidates and
/// limits (CR 508.1d, 509.1c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Requirement {
    /// The row's own: to be declared, or at a candidate. All that an attack
    /// obeys is one, without a candidate.
    Own(u32, Option<u32>),
    /// The candidate must be blocked, or by exactly so many.
    End(u32, Option<u32>),
    /// Some creature must be declared at the limit's candidates.
    Limit(u32),
}

/// A draft's shortfall from the most requirements it could obey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmet {
    pub shortfall: u32,
    pub closing: Closing,
}

/// Requirements that would close a shortfall. Except for `All`, others not
/// listed may close it too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closing {
    /// Each one is needed: every requirement can be obeyed at once.
    All(Vec<Requirement>),
    /// One creature's change obeys all of any one of these, giving up some.
    One {
        ways: Vec<Vec<Requirement>>,
        given_up: i64,
    },
    /// Several creatures' changes obey all of `gained`, giving up some.
    /// Single changes that give up nothing obey the others.
    Several {
        gained: Vec<Requirement>,
        others: Vec<Requirement>,
        given_up: i64,
    },
}

/// CR 508.1c, 509.1b: a restriction a declaration breaks. Rows and candidates
/// are the question's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Broken {
    /// One creature is declared at more than `most` candidates.
    Row {
        row: u32,
        most: u32,
    },
    /// The creature is declared with fewer than this many others.
    Alone {
        row: u32,
        others: u32,
    },
    Fewer {
        candidate: u32,
        least: u32,
    },
    /// More than `most` creatures are declared at these candidates together,
    /// or at all.
    Together {
        candidates: Option<Vec<u32>>,
        most: u32,
    },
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

    /// CR 508.1c, 509.1b: the first restriction a declaration breaks, in row
    /// order.
    pub fn broken_restriction(&self, answer: &Answer) -> Option<Broken> {
        match (self, answer) {
            (Self::Declare(problem), Answer::Pick { picks }) => {
                crate::declare::broken(problem, picks)
            }
            _ => None,
        }
    }

    /// CR 508.1d, 509.1c: for a declaration that breaks no restriction but
    /// obeys too few requirements, how far it is from the most it could obey
    /// and requirements that would close the gap.
    pub fn unmet_requirements(&self, answer: &Answer) -> Option<Unmet> {
        match (self, answer) {
            (Self::Declare(problem), Answer::Pick { picks }) => {
                crate::declare::unmet(problem, picks)
            }
            _ => None,
        }
    }

    /// Each bucket first takes its `min` (CR 601.2d: each divided target
    /// receives at least one). The rest fills buckets in order, each up to its
    /// `lethal` amount or, without one, its `max`. What is left goes on the
    /// last bucket the rest reached.
    pub fn distribution(
        total: Quantity,
        buckets: Vec<Bucket>,
        gates: Vec<Gate>,
        lethal: &[Quantity],
    ) -> Self {
        let mut default_amounts: Vec<Quantity> = buckets.iter().map(|b| b.min.clone()).collect();
        let mut remaining = total.clone();
        for amount in &default_amounts {
            remaining.subtract(amount);
        }
        let mut last = buckets.len().saturating_sub(1);
        for (i, bucket) in buckets.iter().enumerate() {
            let mut room = lethal.get(i).unwrap_or(&bucket.max).clone();
            room.subtract(&default_amounts[i]);
            let take = room.min(remaining.clone());
            if take > Quantity::zero() {
                default_amounts[i].add(&take);
                remaining.subtract(&take);
                last = i;
            }
        }
        if let Some(amount) = default_amounts.get_mut(last) {
            amount.add(&remaining);
        }
        Self::Distribute {
            total,
            buckets,
            gates,
            default_amounts,
        }
    }

    /// Each group credits earlier assignments on its shared blockers. What is
    /// left goes to a trampler's defender, or else on the last blocker it
    /// reached. `others` are the debts of blockers that no trampler has: they
    /// guard no bucket and only the defaults read them.
    pub fn combat_distribution(
        groups: Vec<CombatDistribution>,
        lethal: Vec<CombatLethal>,
        others: &[CombatLethal],
    ) -> Self {
        let mut amounts = vec![Quantity::zero(); groups.iter().map(|g| g.recipients.len()).sum()];
        let mut start = 0;
        for group in &groups {
            let end = start + group.recipients.len();
            let mut left = group.total.clone();
            // A defender is its group's last bucket.
            let mut rest = end - 1;
            let tramples = lethal.iter().any(|gate| gate.player_bucket == rest as u32);
            for i in start..end - usize::from(tramples) {
                let bucket = i as u32;
                // Gates for the same blocker share its damage buckets and debt.
                if let Some(gate) =
                    (lethal.iter().chain(others)).find(|gate| gate.damage_buckets.contains(&bucket))
                {
                    let mut need = gate.owed(&amounts).expect("constructed combat buckets");
                    if gate.deathtouch_buckets.contains(&bucket) {
                        need = need.min(Quantity::from(1));
                    }
                    amounts[i] = left.clone().min(need);
                    left.subtract(&amounts[i]);
                    if !tramples && amounts[i] > Quantity::zero() {
                        rest = i;
                    }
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

/// The colors of `units`, which `pool` must hold.
fn spent_mana(
    pool: &[crate::VisibleMana],
    units: &[crate::GroupSpend],
) -> Result<Vec<Fund>, String> {
    if units.windows(2).any(|pair| pair[0].group >= pair[1].group) {
        return Err("mana allocation must use distinct ordered groups".into());
    }
    let mut spent = vec![];
    for unit in units {
        let mana = pool
            .get(unit.group as usize)
            .ok_or("mana group unavailable")?;
        if !unit.amount.is_positive() || unit.amount > mana.amount {
            return Err("invalid mana amount".into());
        }
        spent.push(Fund {
            amount: unit.amount.clone(),
            ..mana.fund()
        });
    }
    Ok(spent)
}

fn within(len: usize, min: u32, max: u32) -> bool {
    (min as usize..=max as usize).contains(&len)
}

fn distinct<'a>(mut indices: impl Iterator<Item = &'a u32>) -> bool {
    let mut seen = BTreeSet::new();
    indices.all(|i| seen.insert(*i))
}

impl JointRule {
    /// No more than this many of `allowed` could be in one slot beside `picks`
    /// while the picks share a key, or none do (CR 601.2c); all of them under
    /// any other rule.
    pub(crate) fn most(&self, allowed: &[u32], picks: &[Vec<u32>]) -> usize {
        let Self::Keys { slots, keys, same } = self else {
            return allowed.len();
        };
        let own = |pick: &u32| keys.get(*pick as usize).map_or(&[][..], Vec::as_slice);
        let picked: Vec<_> = (slots.iter())
            .filter_map(|slot| picks.get(*slot as usize))
            .flatten()
            .collect();
        let mut counts = BTreeMap::new();
        let mut keyless = 0;
        for pick in allowed {
            keyless += usize::from(own(pick).is_empty());
            for key in own(pick) {
                *counts.entry(key).or_insert(0) += 1;
            }
        }
        if !same {
            return keyless + counts.len();
        }
        counts.retain(|key, _| picked.iter().all(|pick| own(pick).contains(key)));
        let alone = usize::from(picked.len() <= 1).min(allowed.len());
        counts.into_values().max().unwrap_or(0).max(alone)
    }

    /// Whether these picks, one list per slot, satisfy the rule.
    pub fn holds(&self, picks: &[Vec<u32>]) -> bool {
        match self {
            Self::Distinct { slots } => {
                let mut seen = BTreeSet::new();
                slots.iter().all(|slot| {
                    picks
                        .get(*slot as usize)
                        .is_some_and(|picked| picked.iter().all(|i| seen.insert(*i)))
                })
            }
            Self::PickedAtMost { candidates, count } => candidates.iter().all(|candidate| {
                picks.iter().flatten().filter(|i| *i == candidate).count() <= *count as usize
            }),
            Self::WeightAtLeast { weights, min } => {
                crate::pick_search::picked_weight(weights, picks).is_some_and(|sum| sum >= *min)
            }
            Self::Filled { slots, min, max } => within(
                slots
                    .iter()
                    .filter(|slot| picks.get(**slot as usize).is_some_and(|p| !p.is_empty()))
                    .count(),
                *min,
                *max,
            ),
            Self::Keys { slots, keys, same } => {
                let picked = (slots.iter())
                    .filter_map(|slot| picks.get(*slot as usize))
                    .flatten();
                keys_hold(keys, picked, *same)
            }
        }
    }
}

/// Whether `picked` all share one of their `keys`, or no two of them do.
pub(crate) fn keys_hold<'a>(
    keys: &[Vec<u32>],
    picked: impl Iterator<Item = &'a u32>,
    same: bool,
) -> bool {
    let mut picked = picked.map(|pick| keys.get(*pick as usize).map_or(&[][..], Vec::as_slice));
    if !same {
        return distinct(picked.flatten());
    }
    let Some(first) = picked.next() else {
        return true;
    };
    let others: Vec<_> = picked.collect();
    others.is_empty() || (first.iter()).any(|key| others.iter().all(|other| other.contains(key)))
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
        if !rule.holds(picks) {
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
pub fn validate_selected_mana_cost(
    cost: &ManaCost,
    spending: impl IntoIterator<Item = Fund>,
) -> Result<(), String> {
    let (cost, spending) = past_parts(cost.clone(), spending);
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
    if !cost.parts.is_empty()
        || total != exact_total
        || required
            .iter()
            .any(|(color, count)| spending.get(color).cloned().unwrap_or_default() < *count)
    {
        return Err("selected mana does not satisfy exact cost".into());
    }
    Ok(())
}
