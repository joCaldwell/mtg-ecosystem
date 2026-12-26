/** Who is at the table: a seat is online while its browser asked for something less
 * than 30 seconds ago. It asks for the next event again within 20 seconds (`browser.ts`),
 * and after an error at the latest 4 seconds after the call ends. One that reaches nobody for 30 seconds is away.
 * How long a poll stays open says nothing: one whose connection is lost stays open too.
 * In memory only. */
const AWAY_MS = 30_000;

interface Seat { open: Set<AbortController>; asked: number }
export function createPresence(now: () => number) {
  const seats = new Map<string, Seat>();
  // Nobody has asked yet when a game or this process begins.
  const started = now();
  const key = (game: string, seat: number) => `${game}/${seat}`;
  const asked = (game: string, seat: number): Seat => {
    const at = key(game, seat), row = seats.get(at) ?? { open: new Set<AbortController>(), asked: 0 };
    seats.set(at, row); row.asked = now();
    return row;
  };
  return {
    /** The seat's browser asks for something. */
    seen(game: string, seat: number): void { asked(game, seat); },
    /** A poll begins. `cut` aborts when its person may no longer have an answer. */
    open(game: string, seat: number): { cut: AbortSignal; close(): void } {
      const poll = new AbortController(), row = asked(game, seat);
      row.open.add(poll);
      return { cut: poll.signal, close() { row.open.delete(poll); } };
    },
    /** How long the seat's browser has been gone, in ms; undefined while it is there. */
    away(game: { id: string; created_at: number; resumed_at?: number }, seat: number): number | undefined {
      const gone = now() - Math.max(seats.get(key(game.id, seat))?.asked ?? 0, started, game.created_at, game.resumed_at ?? 0);
      return gone < AWAY_MS ? undefined : gone;
    },
    /** Ends the polls a removed person still holds. */
    cut(game: string, seat: number) { for (const poll of seats.get(key(game, seat))?.open ?? []) poll.abort(); },
    /** Forgets the seats of games that are over. While one goes on, how long somebody is away counts from here. */
    prune(over: (game: string) => boolean) { for (const [at, row] of seats) if (!row.open.size && now() - row.asked >= AWAY_MS && over(at.split("/")[0]!)) seats.delete(at); },
  };
}
export type Presence = ReturnType<typeof createPresence>;
