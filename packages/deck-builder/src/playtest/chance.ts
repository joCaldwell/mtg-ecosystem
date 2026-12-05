// The table's randomness: shuffles and new object ids. Web Crypto runs in
// Node and browsers alike, so the reducer has no server-only import. A
// prediction runs without chance: an action that needs it waits for the
// server, so a browser never guesses an outcome only the server draws.
let allowed = true;

export class Unpredictable extends Error {}

/** A uniform integer in [0, max), by rejection sampling. */
export function randomInt(max: number): number {
  if (!allowed) throw new Unpredictable("This action draws on chance");
  const range = 2 ** 32, limit = range - (range % max), word = new Uint32Array(1);
  do crypto.getRandomValues(word);
  while (word[0]! >= limit);
  return word[0]! % max;
}

export function randomUUID(): string {
  if (!allowed) throw new Unpredictable("This action creates an object");
  return crypto.randomUUID();
}

/** Runs `work` with chance refused. */
export function withoutChance<T>(work: () => T): T {
  const was = allowed;
  allowed = false;
  try {
    return work();
  } finally {
    allowed = was;
  }
}
