import type { Shape } from './client.ts';

type PickShape = Extract<Shape, { shape: 'pick' }>;
type Edge = Extract<PickShape['rules'][number], { rule: 'maximize' }>['edges'][number];
type Picks = readonly (readonly number[])[];
interface Arc { from: number; to: number; gain: number; capacity: number }

/** CR 508.1c–d, 802.3a. As in view/src/assignment.rs, each augmenting
 * path may reassign previous picks through reverse arcs. Only supplied
 * weights and capacities enter the calculation. */
function best(shape: PickShape, edges: Edge[], fixed: Picks) {
  const cap = new Map<number, number>();
  let total = fixed.length;
  for (const rule of shape.rules) {
    if (rule.rule === 'total') total = Math.min(total, rule.max);
    if (rule.rule === 'picked_at_most') {
      for (const c of rule.candidates) cap.set(c, Math.min(cap.get(c) ?? total, rule.count));
    }
  }
  for (const c of fixed.flat()) {
    if (cap.has(c)) cap.set(c, cap.get(c)! - 1);
    total--;
  }
  if (total < 0 || [...cap.values()].some(n => n < 0)) return null;
  const picks = fixed.map(row => [...row]);
  const source = fixed.length;
  const sink = source + 1;
  const nodes = new Map<number, number>();
  const graph: Arc[] = [];
  function link(from: number, to: number, capacity: number, gain: number) {
    const arc = { from, to, capacity, gain };
    graph.push(arc, { from: to, to: from, capacity: 0, gain: -gain });
    return arc;
  }
  fixed.forEach((row, slot) => { if (!row.length) link(source, slot, 1, 0); });
  const options = new Map<Arc, Edge>();
  let score = 0;
  for (const edge of edges) {
    const { slot, candidate, weight } = edge;
    if (fixed[slot]!.length) {
      if (fixed[slot]![0] === candidate) score += weight;
      continue;
    }
    if (!weight) continue;
    if (!nodes.has(candidate)) {
      const index = sink + 1 + nodes.size;
      nodes.set(candidate, index);
      link(index, sink, cap.get(candidate) ?? total, 0);
    }
    options.set(link(slot, nodes.get(candidate)!, 1, weight), edge);
  }
  const size = sink + 1 + nodes.size;
  for (let unit = 0; unit < total; unit++) {
    const gain = Array<number>(size).fill(-Infinity);
    const via = Array<number>(size);
    gain[source] = 0;
    for (let pass = 1; pass < size; pass++) {
      let changed = false;
      graph.forEach((arc, i) => {
        const value = gain[arc.from]! + arc.gain;
        if (arc.capacity && arc.from !== sink && arc.to !== source && value > gain[arc.to]!) {
          gain[arc.to] = value;
          via[arc.to] = i;
          changed = true;
        }
      });
      if (!changed) break;
    }
    if (gain[sink]! <= 0) break;
    score += gain[sink]!;
    for (let node = sink; node !== source;) {
      const at = via[node]!;
      graph[at]!.capacity--;
      graph[at ^ 1]!.capacity++;
      node = graph[at]!.from;
    }
  }
  for (const [arc, edge] of options) if (!arc.capacity) picks[edge.slot]!.push(edge.candidate);
  return { score, picks };
}

/** Validate a complete weighted pick or return a legal extension of a
 * partial one. Future paid choices are optional (CR 508.1d). */
export function weightedPicks(shape: PickShape, picks: Picks, partial = false): number[][] | null {
  const rule = shape.rules.find(r => r.rule === 'maximize');
  if (!rule || picks.length !== shape.slots.length || shape.rules.some(r =>
    r !== rule && r.rule !== 'picked_at_most' && !(r.rule === 'total' && r.min === 0))) return null;
  const edges = rule.edges;
  const seen = new Set<string>();
  for (const { slot, candidate } of edges) {
    const key = slot + '/' + candidate;
    if (seen.has(key) || !shape.slots[slot]?.allowed.includes(candidate)) return null;
    seen.add(key);
  }
  if (seen.size !== shape.slots.reduce((n, s) => n + s.allowed.length, 0)
    || shape.slots.some((s, i) => s.min !== 0 || s.max !== 1 || s.repeat || picks[i]!.length > 1
      || picks[i]!.some(c => !s.allowed.includes(c)))) return null;
  const empty = shape.slots.map(() => [] as number[]);

  return complete(picks, 0);

  function complete(picks: Picks, start: number): number[][] | null {
    const chosen = (edge: Edge) => picks[edge.slot]![0] === edge.candidate;
    const elected = edges.filter(e => e.free || chosen(e));
    const required = best(shape, elected, empty)?.score;
    if (required === undefined) return null;
    const fixed = best(shape, partial ? elected : edges.filter(chosen), picks);
    if (!fixed) return null;
    if (fixed.score >= required) return fixed.picks;
    if (!partial || (best(shape, edges, picks)?.score ?? -1) < required) return null;
    // Enumerate only additional paid edges. Free edges are optimally
    // assigned together, including any displaced earlier assignments.
    for (let i = start; i < edges.length; i++) {
      const edge = edges[i]!;
      if (edge.free || picks[edge.slot]!.length) continue;
      const next = picks.map((row, slot) => slot === edge.slot ? [edge.candidate] : row);
      const result = complete(next, i + 1);
      if (result) return result;
    }
    return null;
  }
}
