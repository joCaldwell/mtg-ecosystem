/** Who is at the table: a seat is online while its browser holds a poll for the
 * next event, or did less than 30 seconds ago. In memory only. */
const AWAY_MS = 30_000;

interface Seat { open: Set<AbortController>; ended: number }
export function createPresence(now: () => number) {
  const seats = new Map<string, Seat>();
  // Nobody has asked yet when a game or this process begins.
  const started = now();
  const key = (game: string, seat: number) => `${game}/${seat}`;
  return {
    /** A poll begins. `cut` aborts when its person may no longer have an answer. */
    open(game: string, seat: number): { cut: AbortSignal; close(): void } {
      const at = key(game, seat), poll = new AbortController();
      const row = seats.get(at) ?? { open: new Set<AbortController>(), ended: 0 };
      seats.set(at, row); row.open.add(poll);
      return { cut: poll.signal, close() { row.open.delete(poll); row.ended = now(); } };
    },
    online(game: { id: string; created_at: number; resumed_at?: number }, seat: number): boolean {
      const row = seats.get(key(game.id, seat));
      return !!row?.open.size || now() - Math.max(row?.ended ?? 0, started, game.created_at, game.resumed_at ?? 0) < AWAY_MS;
    },
    /** Ends the polls a removed person still holds. */
    cut(game: string, seat: number) { for (const poll of seats.get(key(game, seat))?.open ?? []) poll.abort(); },
    /** Forgets who is away anyway. */
    prune() { for (const [at, row] of seats) if (!row.open.size && now() - row.ended >= AWAY_MS) seats.delete(at); },
  };
}
export type Presence = ReturnType<typeof createPresence>;
