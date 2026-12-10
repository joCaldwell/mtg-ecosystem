import type { Decision } from '@multiverse/game-server-sdk';

/** Grouped combat damage (CR 510.1c–d): attackers that share a blocker and
 * trample assign together. Buckets are flat, group after group, as core's
 * `combat_distribute` shape states them. */
type Shape = Extract<Decision['shape'], { shape: 'combat_distribute' }>;
type Lethal = Shape['lethal'][number];

/** Whether a gate lets its trample bucket take damage: core's lethal check,
 * shape only (CR 702.19c; deathtouch, CR 702.2c). */
function gateMet(gate: Lethal, amounts: readonly bigint[]): boolean {
  if (gate.deathtouch_buckets.some((b) => (amounts[b] ?? 0n) > 0n)) return true;
  return gate.damage_buckets.reduce((n, b) => n + (amounts[b] ?? 0n), 0n) >= BigInt(gate.remaining);
}

/** The first unmet trample gate, or null when every positive trample
 * assignment has lethal damage on its blockers first. */
export function lethalError(shape: Shape, amounts: readonly bigint[]): string | null {
  return shape.lethal.some((gate) => (amounts[gate.player_bucket] ?? 0n) > 0n && !gateMet(gate, amounts))
    ? 'Assign lethal damage to every blocker before trampling over.'
    : null;
}

/** A legal starting split: each attacker gives its blockers lethal damage
 * in order, then tramples the rest over once every blocker it needs has
 * lethal; otherwise the rest stays on its first blocker. */
export function lethalFirst(shape: Shape): readonly bigint[] {
  const amounts = shape.groups.flatMap((group) => group.recipients.map(() => 0n));
  const trample = new Set(shape.lethal.map((gate) => gate.player_bucket));
  let start = 0;
  for (const group of shape.groups) {
    const buckets = group.recipients.map((_, i) => start + i);
    start += buckets.length;
    let left = BigInt(group.total);
    for (const b of buckets) {
      if (trample.has(b)) continue;
      const need = shape.lethal.filter((gate) => gate.damage_buckets.includes(b) && !gateMet(gate, amounts))
        .reduce((most, gate) => {
          const owed = gate.deathtouch_buckets.includes(b) ? 1n
            : BigInt(gate.remaining) - gate.damage_buckets.reduce((n, d) => n + amounts[d]!, 0n);
          return owed > most ? owed : most;
        }, 0n);
      const give = need < left ? need : left;
      amounts[b] = give;
      left -= give;
    }
    const over = buckets.find((b) => trample.has(b));
    const rest = over !== undefined && shape.lethal.every((gate) => gate.player_bucket !== over || gateMet(gate, amounts))
      ? over : buckets[0]!;
    amounts[rest] = amounts[rest]! + left;
  }
  return amounts;
}
