import type { SeatResume, StreamPage } from "@multiverse/game-server-sdk";
import type { StoredGame } from "../shared/contracts.ts";

/** A finished game's host still answers this long once every page has the end, for retries and the replay's gaps. */
const RETRIES_MS = 30_000;
/** And never longer than this, so a closed page keeps no host running. */
const UNREAD_MS = 10 * 60_000;

/** How far each person's page has read a game that ended. A page that has the outcome asks once more
 * from there (`controller.ts`): an answer on its way to a lost connection counts for nothing.
 * In memory only: after a restart of the site the longest time alone holds. */
export function createFinalReads(now: () => number) {
  const games = new Map<string, Map<number, { next: string; read_at?: number }>>();
  return {
    /** The seat's page asks for events from `path`'s cursor on, so it has all before it. */
    asked(game: string, seat: number, path: string): void {
      const end = games.get(game)?.get(seat);
      if (end && path.includes("/events?") && new URLSearchParams(path.split("?")[1]).get("after") === end.next) end.read_at = now();
    },
    /** The host's answer to a seat's `resume` or `events`. */
    answered(game: string, seat: number, body: string): void {
      let read: Partial<SeatResume & StreamPage>;
      try { read = JSON.parse(body); } catch { return; }
      if (typeof read?.next !== "string" || !read.outcome && !read.entries?.some(entry => entry.publication.kind === "outcome")) return;
      const seats = games.get(game) ?? new Map<number, { next: string; read_at?: number }>();
      games.set(game, seats);
      seats.set(seat, { ...seats.get(seat), next: read.next });
    },
    /** Whether a finished game waits for one of `seats`, the people who may still read it. */
    waits(game: StoredGame, seats: readonly number[]): boolean {
      const ended = game.completed_at ?? 0, read = seats.map(seat => games.get(game.id)?.get(seat)?.read_at);
      return now() - ended < UNREAD_MS && (read.includes(undefined) || now() - Math.max(ended, ...read as number[]) < RETRIES_MS);
    },
    prune(over: (game: string) => boolean): void { for (const id of games.keys()) if (over(id)) games.delete(id); },
  };
}
export type FinalReads = ReturnType<typeof createFinalReads>;
