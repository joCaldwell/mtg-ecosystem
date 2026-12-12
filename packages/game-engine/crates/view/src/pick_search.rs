//! Prefix search over a `Shape::Pick`: whether a partial answer extends to
//! one the joint rules admit. Shared by observation masks and policies.
use crate::{JointRule, Slot};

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
