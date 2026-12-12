//! CR 508.1c–d, 802.3a. Each slot uses one unit of capacity on one
//! candidate. A total limit caps the number of augmentations.
use crate::{JointRule, Slot, WeightedPick};
use std::collections::{BTreeMap, BTreeSet};

struct Arc {
    from: usize,
    to: usize,
    gain: i64,
    capacity: usize,
}

fn link(graph: &mut Vec<Arc>, from: usize, to: usize, capacity: usize, gain: i64) {
    graph.push(Arc {
        from,
        to,
        capacity,
        gain,
    });
    graph.push(Arc {
        from: to,
        to: from,
        capacity: 0,
        gain: -gain,
    });
}

/// The maximum achievable score with these edges, after reserving
/// capacity for the fixed picks. Their score is excluded.
pub fn maximum_weight<'a>(
    edges: impl Iterator<Item = &'a WeightedPick>,
    rules: &[JointRule],
    reserved: &[Vec<u32>],
) -> i64 {
    solve(edges, rules, reserved, None)
}

/// Return the same optimum and the free declaration that achieves it.
pub fn free_assignment(
    edges: &[WeightedPick],
    rules: &[JointRule],
    slots: usize,
) -> (i64, Vec<Vec<u32>>) {
    let mut picks = vec![vec![]; slots];
    let score = solve(
        edges.iter().filter(|e| e.free),
        rules,
        &vec![vec![]; slots],
        Some(&mut picks),
    );
    (score, picks)
}

fn solve<'a>(
    edges: impl Iterator<Item = &'a WeightedPick>,
    rules: &[JointRule],
    reserved: &[Vec<u32>],
    output: Option<&mut [Vec<u32>]>,
) -> i64 {
    let mut total = reserved.len();
    let mut caps = BTreeMap::new();
    for rule in rules {
        match rule {
            JointRule::Total { max, .. } => total = total.min(*max as usize),
            JointRule::PickedAtMost { candidates, count } => {
                for c in candidates {
                    let cap = caps.entry(*c).or_insert(total);
                    *cap = (*cap).min(*count as usize);
                }
            }
            _ => {}
        }
    }
    for c in reserved.iter().flatten() {
        total = total.saturating_sub(1);
        if let Some(cap) = caps.get_mut(c) {
            *cap = cap.saturating_sub(1);
        }
    }
    let source = reserved.len();
    let sink = source + 1;
    let mut targets = BTreeMap::new();
    let mut graph = vec![];
    let mut choices = vec![];
    for (slot, pick) in reserved.iter().enumerate() {
        if pick.is_empty() {
            link(&mut graph, source, slot, 1, 0);
        }
    }
    for edge in edges {
        let slot = edge.slot as usize;
        if edge.weight == 0 || !reserved.get(slot).is_some_and(Vec::is_empty) {
            continue;
        }
        let next = sink + 1 + targets.len();
        let target = *targets.entry(edge.candidate).or_insert_with(|| {
            link(
                &mut graph,
                next,
                sink,
                caps.get(&edge.candidate).copied().unwrap_or(total),
                0,
            );
            next
        });
        if output.is_some() {
            choices.push((graph.len(), edge));
        }
        link(&mut graph, slot, target, 1, i64::from(edge.weight));
    }
    let nodes = sink + 1 + targets.len();
    let mut score = 0;
    // Each longest residual path preserves optimality at this cardinality.
    // A reverse arc can displace a previously selected defender. Since the
    // prior flow is optimal, there are no positive residual cycles.
    for _ in 0..total {
        let mut best = vec![i64::MIN; nodes];
        let mut via = vec![0; nodes];
        best[source] = 0;
        for _ in 1..nodes {
            let mut improved = false;
            for (i, arc) in graph.iter().enumerate() {
                if arc.capacity == 0
                    || best[arc.from] == i64::MIN
                    || arc.from == sink
                    || arc.to == source
                {
                    continue;
                }
                let value = best[arc.from] + arc.gain;
                if value > best[arc.to] {
                    best[arc.to] = value;
                    via[arc.to] = i;
                    improved = true;
                }
            }
            if !improved {
                break;
            }
        }
        if best[sink] <= 0 {
            break;
        }
        score += best[sink];
        let mut node = sink;
        while node != source {
            let i = via[node];
            graph[i].capacity -= 1;
            graph[i ^ 1].capacity += 1;
            node = graph[i].from;
        }
    }
    if let Some(picks) = output {
        for (index, edge) in choices {
            if graph[index].capacity == 0 {
                picks[edge.slot as usize].push(edge.candidate);
            }
        }
    }
    score
}

/// CR 508.1d: the minimum score to beat includes only elected costs.
/// Future choices may elect additional costs, so count all open edges
/// in the upper bound. At the last slot this is the exact comparison.
pub(super) fn can_maximize(
    slots: &[Slot],
    rules: &[JointRule],
    edges: &[WeightedPick],
    picks: &[Vec<u32>],
    next: usize,
) -> bool {
    if slots.len() != picks.len()
        || slots.iter().any(|s| s.max > 1 || s.repeat)
        || rules
            .iter()
            .filter(|r| matches!(r, JointRule::Maximize { .. }))
            .count()
            != 1
        || rules.iter().any(|r| {
            !matches!(
                r,
                JointRule::Total { min: 0, .. }
                    | JointRule::PickedAtMost { .. }
                    | JointRule::Maximize { .. }
            )
        })
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    let mut selected = 0;
    let chosen = |e: &WeightedPick| picks[e.slot as usize].contains(&e.candidate);
    for e in edges {
        if !slots
            .get(e.slot as usize)
            .is_some_and(|s| s.allowed.contains(&e.candidate))
            || !seen.insert((e.slot, e.candidate))
        {
            return false;
        }
        if chosen(e) {
            selected += i64::from(e.weight);
        }
    }
    if edges.len() != slots.iter().map(|s| s.allowed.len()).sum::<usize>() {
        return false;
    }
    let empty = vec![vec![]; slots.len()];
    let required = maximum_weight(edges.iter().filter(|e| e.free || chosen(e)), rules, &empty);
    selected >= required
        || (next < slots.len()
            && selected
                + maximum_weight(
                    edges.iter().filter(|e| {
                        let i = e.slot as usize;
                        i >= next && slots[i].max > 0
                    }),
                    rules,
                    picks,
                )
                >= required)
}
