//! Max-gain flow network, per-case routing, and kind grouping for declarations.
use std::collections::{BTreeMap, VecDeque};

use super::board::Board;
use super::work;

/// Feasibility first, then requirements obeyed, then draft picks kept.
pub(super) type Gain = [i64; 3];

fn plus(a: Gain, b: Gain) -> Gain {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

struct Arc {
    from: usize,
    to: usize,
    room: usize,
    gain: Gain,
}

#[derive(Default)]
struct Flow {
    arcs: Vec<Arc>,
    out: Vec<Vec<usize>>,
}

impl Flow {
    fn node(&mut self) -> usize {
        self.out.push(vec![]);
        self.out.len() - 1
    }

    fn arc(&mut self, from: usize, to: usize, room: usize, gain: Gain) -> usize {
        let id = self.arcs.len();
        let back = gain.map(|g| -g);
        for (from, to, room, gain) in [(from, to, room, gain), (to, from, 0, back)] {
            self.out[from].push(self.arcs.len());
            self.arcs.push(Arc {
                from,
                to,
                room,
                gain,
            });
        }
        id
    }

    /// The first unit obeys `wants`; the rest are free.
    fn first(&mut self, from: usize, to: usize, first: usize, room: usize, wants: i64) {
        let first = if wants > 0 { first.min(room) } else { 0 };
        if first > 0 {
            self.arc(from, to, first, [0, wants, 0]);
        }
        if room > first {
            self.arc(from, to, room - first, [0; 3]);
        }
    }

    fn used(&self, arc: usize) -> usize {
        self.arcs[arc ^ 1].room
    }

    /// Fill along best paths until none gains. Each best path keeps the flow
    /// the best of its size, so no cycle ever gains.
    fn fill(&mut self, source: usize, sink: usize) -> Gain {
        let mut total = [0; 3];
        let mut steps = 0;
        loop {
            let mut best: Vec<Option<Gain>> = vec![None; self.out.len()];
            let mut via = vec![0; self.out.len()];
            let mut waiting = vec![false; self.out.len()];
            let mut queue = VecDeque::from([source]);
            best[source] = Some([0; 3]);
            while let Some(node) = queue.pop_front() {
                waiting[node] = false;
                let Some(at) = best[node] else { continue };
                steps += self.out[node].len();
                for &id in &self.out[node] {
                    let arc = &self.arcs[id];
                    if arc.room == 0 || arc.to == source {
                        continue;
                    }
                    let gain = plus(at, arc.gain);
                    if best[arc.to].is_none_or(|b| gain > b) {
                        best[arc.to] = Some(gain);
                        via[arc.to] = id;
                        if arc.to != sink && !std::mem::replace(&mut waiting[arc.to], true) {
                            queue.push_back(arc.to);
                        }
                    }
                }
            }
            let Some(gain) = best[sink].filter(|g| *g > [0; 3]) else {
                work::add(1, steps);
                return total;
            };
            let mut path = vec![];
            let mut node = sink;
            while node != source {
                path.push(via[node]);
                node = self.arcs[via[node]].from;
            }
            let units = path.iter().map(|id| self.arcs[*id].room).min().unwrap_or(0);
            for id in path {
                self.arcs[id].room -= units;
                self.arcs[id ^ 1].room += units;
            }
            total = plus(total, gain.map(|g| g * units as i64));
        }
    }
}

/// Some alike creatures. Without `counted`, the case already reserved them
/// room under the limit on creatures.
pub(super) struct Supply {
    pub(super) count: usize,
    pub(super) most: usize,
    pub(super) wants: i64,
    pub(super) counted: bool,
}

/// Some alike candidates that a case holds between these counts. One that
/// must be chosen (`least` above 0) always earns `wants`.
#[derive(Clone)]
pub(super) struct Part {
    pub(super) count: usize,
    pub(super) least: usize,
    pub(super) most: usize,
    pub(super) wants: i64,
    pub(super) group: Option<usize>,
}

pub(super) struct Routed {
    pub(super) score: i64,
    /// By supply and part.
    pub(super) units: Vec<Vec<usize>>,
    /// Creatures counted as declared, by supply.
    pub(super) declared: Vec<usize>,
}

impl Board<'_> {
    /// The best flow for one case, or none when it can't hold.
    pub(super) fn route(
        &self,
        supplies: &[Supply],
        parts: &[Part],
        worth: impl Fn(usize, usize) -> Option<Gain>,
        company: usize,
        room: usize,
    ) -> Option<Routed> {
        let any: usize = supplies.iter().map(|s| s.count * s.most).sum();
        let mut flow = Flow::default();
        let [source, sink, all, counted, root] = std::array::from_fn(|_| flow.node());
        flow.arc(source, all, company, [1, 0, 0]);
        flow.arc(source, all, any, [0; 3]);
        flow.arc(all, counted, room, [0; 3]);
        flow.first(root, sink, 1, any, self.total_wants);
        let groups: Vec<usize> = self.groups.iter().map(|_| flow.node()).collect();
        for (group, &node) in self.groups.iter().zip(&groups) {
            let to = group.parent.map_or(root, |p| groups[p]);
            flow.first(node, to, 1, group.most, group.wants);
        }
        let mut needed = company as i64;
        let mut score = 0;
        let ends: Vec<usize> = (parts.iter())
            .map(|part| {
                let node = flow.node();
                let to = part.group.map_or(root, |g| groups[g]);
                let least = part.count * part.least;
                if least > 0 {
                    needed += least as i64;
                    score += part.count as i64 * part.wants;
                    flow.arc(node, to, least, [1, 0, 0]);
                    flow.arc(node, to, part.count * part.most - least, [0; 3]);
                } else {
                    flow.first(node, to, part.count, part.count * part.most, part.wants);
                }
                node
            })
            .collect();
        let mut declared = vec![];
        let mut pairs = vec![];
        for (i, s) in supplies.iter().enumerate() {
            let node = flow.node();
            let from = if s.counted { counted } else { all };
            declared.push(flow.arc(from, node, s.count, [0, s.wants, 0]));
            flow.arc(source, node, s.count * (s.most - 1), [0; 3]);
            pairs.push(
                (ends.iter().zip(parts).enumerate())
                    .map(|(j, (&end, part))| {
                        worth(i, j).map(|gain| flow.arc(node, end, s.count * part.count, gain))
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let gain = flow.fill(source, sink);
        (gain[0] == needed).then(|| Routed {
            score: score + gain[1],
            units: (pairs.iter())
                .map(|row| {
                    row.iter()
                        .map(|arc| arc.map_or(0, |a| flow.used(a)))
                        .collect()
                })
                .collect(),
            declared: declared.into_iter().map(|a| flow.used(a)).collect(),
        })
    }
}

/// Group positions by key, in order of first appearance.
pub(super) fn kinds<K: Ord>(
    items: impl Iterator<Item = usize>,
    key: impl Fn(usize) -> K,
) -> Vec<Vec<usize>> {
    let mut order = BTreeMap::new();
    let mut kinds: Vec<Vec<usize>> = vec![];
    for item in items {
        let at = *order.entry(key(item)).or_insert_with(|| {
            kinds.push(vec![]);
            kinds.len() - 1
        });
        kinds[at].push(item);
    }
    kinds
}
