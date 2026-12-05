/** Dice pools for the playtester's dice tray. Like random numbers, rolls are
 * table aids outside game state: never saved with the session and never
 * reversed by game undo. Outcomes come from `rollInRange` (crypto, unbiased)
 * before any animation starts. */
import { randomUint32, rollInRange } from "./random.ts";

export const DIE_SIDES = [2, 4, 6, 8, 10, 12, 20, 100] as const;
export type DieSides = (typeof DIE_SIDES)[number];
/** Dice count per type. Missing or zero means none of that type. */
export type DicePool = Partial<Record<DieSides, number>>;
/** The tray's capacity: enough for any table roll, few enough to read. */
export const POOL_LIMIT = 30;

export interface Die {
  sides: DieSides;
  value: number;
}

export interface DiceRoll {
  pool: DicePool;
  dice: Die[];
  total: number;
}

export function isDieSides(n: unknown): n is DieSides {
  return DIE_SIDES.includes(n as DieSides);
}

export function poolSize(pool: DicePool): number {
  return DIE_SIDES.reduce((sum, sides) => sum + (pool[sides] ?? 0), 0);
}

/** One more die of a type, unless the tray is full. */
export function addDie(pool: DicePool, sides: DieSides): DicePool {
  if (poolSize(pool) >= POOL_LIMIT) return pool;
  return { ...pool, [sides]: (pool[sides] ?? 0) + 1 };
}

/** One fewer die of a type; a type with none left leaves the pool. */
export function removeDie(pool: DicePool, sides: DieSides): DicePool {
  const count = pool[sides] ?? 0;
  if (count === 0) return pool;
  const next = { ...pool };
  if (count === 1) delete next[sides];
  else next[sides] = count - 1;
  return next;
}

/** Standard dice notation, smallest die first: "3d6+1d20". Empty pools read "". */
export function poolNotation(pool: DicePool): string {
  return DIE_SIDES.filter((sides) => (pool[sides] ?? 0) > 0)
    .map((sides) => `${pool[sides]}d${sides}`)
    .join("+");
}

/** Each die in tray order, smallest type first. */
export function poolDice(pool: DicePool): DieSides[] {
  return DIE_SIDES.flatMap((sides) => Array.from({ length: pool[sides] ?? 0 }, () => sides));
}

/** Roll every die in the pool at once. `next` supplies uniform 32-bit draws. */
export function rollPool(pool: DicePool, next: () => number = randomUint32): DiceRoll {
  const dice = poolDice(pool).map((sides) => ({ sides, value: rollInRange({ min: 1, max: sides }, next) }));
  return { pool: { ...pool }, dice, total: dice.reduce((sum, d) => sum + d.value, 0) };
}

/** Totals per die type, in tray order, for pools of more than one type. */
export function subtotals(dice: readonly Die[]): { sides: DieSides; count: number; total: number }[] {
  return DIE_SIDES.flatMap((sides) => {
    const of = dice.filter((d) => d.sides === sides);
    return of.length ? [{ sides, count: of.length, total: of.reduce((sum, d) => sum + d.value, 0) }] : [];
  });
}

/** A stored pool, dropping anything that is not a known die with a whole count. */
export function decodePool(raw: unknown): DicePool {
  const pool: DicePool = {};
  if (!raw || typeof raw !== "object") return pool;
  let size = 0;
  for (const sides of DIE_SIDES) {
    const count = (raw as Record<string, unknown>)[sides];
    if (typeof count !== "number" || !Number.isInteger(count) || count <= 0) continue;
    const kept = Math.min(count, POOL_LIMIT - size);
    if (kept <= 0) break;
    pool[sides] = kept;
    size += kept;
  }
  return pool;
}
