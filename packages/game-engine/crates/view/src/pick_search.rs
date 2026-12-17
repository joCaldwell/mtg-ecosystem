//! Prefix search over a `Shape::Pick`: whether a partial answer extends to
//! one the joint rules admit. Shared by observation masks and policies.
use crate::{JointRule, Quantity, Slot};

pub(super) fn picked_weight(weights: &[Quantity], picks: &[Vec<u32>]) -> Option<Quantity> {
    picks
        .iter()
        .flatten()
        .try_fold(Quantity::zero(), |mut sum, &id| {
            sum.add(weights.get(id as usize)?);
            Some(sum)
        })
}

// Exact for a weight rule alone. Other rules can only reduce the bound.
// A repeat slot needs only one multiplication, even with no finite cap.
fn best_weight(
    weights: &[Quantity],
    slots: &[Slot],
    picks: &[Vec<u32>],
    i: usize,
) -> Option<Quantity> {
    let mut sum = picked_weight(weights, picks)?;
    for (slot, picked) in slots[i..].iter().zip(&picks[i..]) {
        let free = (slot.max as usize).checked_sub(picked.len())?;
        let need = (slot.min as usize).saturating_sub(picked.len());
        if free == 0 {
            continue;
        }
        let available = slot
            .allowed
            .iter()
            .filter(|id| slot.repeat || !picked.contains(id))
            .filter_map(|&id| weights.get(id as usize));
        if slot.repeat {
            if let Some(best) = available.max() {
                let copies = if best.is_negative() { need } else { free };
                let mut extra = Quantity::from_u64(copies as u64);
                extra.multiply(best);
                sum.add(&extra);
            } else if need > 0 {
                return None;
            }
        } else {
            let mut best: Vec<_> = available.collect();
            if best.len() < need {
                return None;
            }
            best.sort_unstable_by(|a, b| b.cmp(a));
            for (n, weight) in best.into_iter().take(free).enumerate() {
                if n >= need && weight.is_negative() {
                    break;
                }
                sum.add(weight);
            }
        }
    }
    Some(sum)
}

/// Complete one slot in candidate order, leaving later slots feasible.
pub fn first_legal_pick(
    slots: &[Slot],
    rules: &[JointRule],
    picks: &mut [Vec<u32>],
    i: usize,
) -> bool {
    let slot = &slots[i];
    while picks[i].len() < slot.min as usize || !pick_feasible(slots, rules, picks, i + 1) {
        if picks[i].len() >= slot.max as usize {
            return false;
        }
        let Some(&id) = slot.allowed.iter().find(|&&id| {
            if !pick_permits(rules, slot, picks, i, id) {
                return false;
            }
            if let [JointRule::WeightAtLeast { weights, min }] = rules
                && picked_weight(weights, picks).is_some_and(|sum| sum < *min)
                && weights
                    .get(id as usize)
                    .is_none_or(|w| *w <= Quantity::zero())
            {
                return false;
            }
            picks[i].push(id);
            let fits = pick_feasible(slots, rules, picks, i);
            picks[i].pop();
            fits
        }) else {
            return false;
        };
        picks[i].push(id);
    }
    true
}

/// Whether `id` may be added to slot `i` of `picks` without breaking a rule.
pub fn pick_permits(
    rules: &[JointRule],
    slot: &Slot,
    picks: &[Vec<u32>],
    i: usize,
    id: u32,
) -> bool {
    (slot.repeat || !picks[i].contains(&id))
        && rules.iter().all(|r| match r {
            JointRule::Distinct { slots } if slots.contains(&(i as u32)) => !slots
                .iter()
                .any(|&j| picks.get(j as usize).is_none_or(|p| p.contains(&id))),
            JointRule::Total { max, .. } => {
                picks.iter().map(Vec::len).sum::<usize>() < *max as usize
            }
            JointRule::PickedAtMost { candidates, count } => {
                !candidates.contains(&id)
                    || picks.iter().flatten().filter(|x| **x == id).count() < *count as usize
            }
            // A pick that fills slot `i` adds each listing of `i`.
            JointRule::Filled { slots, max, .. } => {
                !picks[i].is_empty()
                    || filled(slots, picks) + slots.iter().filter(|j| **j as usize == i).count()
                        <= *max as usize
            }
            _ => true,
        })
}
/// Whether `picks`, completed from slot `i`, can satisfy every rule.
// Stop-first completion search. Prune impossible cardinality/menace prefixes
// before branching; ordinary one-slot picks require no combinatorial enumeration.
pub fn pick_feasible(
    slots: &[Slot],
    rules: &[JointRule],
    picks: &mut [Vec<u32>],
    i: usize,
) -> bool {
    let total: usize = picks.iter().map(Vec::len).sum();
    for r in rules {
        match r {
            JointRule::WeightAtLeast { weights, min } => {
                if best_weight(weights, slots, picks, i).is_none_or(|sum| sum < *min) {
                    return false;
                }
                if rules.len() == 1 {
                    return true;
                }
            }
            JointRule::Maximize { edges, .. } => {
                if !crate::assignment::can_maximize(slots, rules, edges, picks, i) {
                    return false;
                }
            }
            JointRule::Total { min, max } => {
                let free: usize = slots[i..]
                    .iter()
                    .zip(&picks[i..])
                    .map(|(s, p)| s.max as usize - p.len())
                    .sum();
                if total > *max as usize || total + free < *min as usize {
                    return false;
                }
            }
            JointRule::PickedAtLeast { candidates, count } => {
                for id in candidates {
                    let n = picks.iter().flatten().filter(|x| *x == id).count();
                    if n == 0 || n >= *count as usize {
                        continue;
                    }
                    let possible: usize = slots[i..]
                        .iter()
                        .zip(&picks[i..])
                        .filter(|(s, _)| s.allowed.contains(id))
                        .map(|(s, p)| {
                            if s.repeat {
                                s.max as usize - p.len()
                            } else {
                                usize::from(!p.contains(id) && p.len() < s.max as usize)
                            }
                        })
                        .sum();
                    if n + possible < *count as usize {
                        return false;
                    }
                }
            }
            JointRule::Filled {
                slots: listed,
                min,
                max,
            } => {
                let open = listed
                    .iter()
                    .filter(|j| {
                        let j = **j as usize;
                        j >= i
                            && picks[j].is_empty()
                            && slots[j].max > 0
                            && !slots[j].allowed.is_empty()
                    })
                    .count();
                let n = filled(listed, picks);
                if n > *max as usize || n + open < *min as usize {
                    return false;
                }
            }
            _ => {}
        }
    }
    let Some(s) = slots.get(i) else { return true };
    if picks[i].len() >= s.min as usize && pick_feasible(slots, rules, picks, i + 1) {
        return true;
    }
    if picks[i].len() >= s.max as usize {
        return false;
    }
    for &id in &s.allowed {
        if pick_permits(rules, s, picks, i, id) {
            picks[i].push(id);
            let good = pick_feasible(slots, rules, picks, i);
            picks[i].pop();
            if good {
                return true;
            }
        }
    }
    false
}
/// The nonempty slots among `listed`, each listing counted.
fn filled(listed: &[u32], picks: &[Vec<u32>]) -> usize {
    listed
        .iter()
        .filter(|j| picks.get(**j as usize).is_some_and(|p| !p.is_empty()))
        .count()
}
