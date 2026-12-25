import { ServiceError } from "@mtg-ecosystem/deck-builder/application";
import { TABLE_PHRASES, type GameSignal, type TablePhrase, type TableSignal } from "../shared/together.ts";

/** How long a phrase or nudge stays in memory for status reads to pick up. */
export const SIGNAL_TTL_MS = 10_000;
/** Minimum time between two phrases from one seat, and the rolling cap per minute. */
export const PHRASE_GAP_MS = 3_000;
export const PHRASE_WINDOW_MS = 60_000;
export const PHRASE_MAX = 10;
/** Minimum visible wait before a nudge is accepted, and the cooldown between nudges. */
export const NUDGE_WAIT_MS = 30_000;
export const NUDGE_GAP_MS = 60_000;
/** How long phrases stay open after a shared game ends. */
export const AFTER_END_MS = 2 * 60_000;

const PHRASES = new Set<string>(TABLE_PHRASES.map(([id]) => id));

/** Validates a phrase or nudge against the fixed list; rejects unknown values with 400. */
export function parseSignal(value: unknown): TableSignal {
  if (typeof value === "string" && (value === "nudge" || PHRASES.has(value))) return value as TableSignal;
  throw new ServiceError("That isn't a table message.", 400);
}

interface Entry {
  readonly id: string;
  readonly seat: number;
  readonly say: TableSignal;
  readonly to?: readonly number[];
  readonly at: number;
}
interface GameSignals {
  entries: Entry[];
  phrases: Map<number, number[]>;
  nudges: Map<number, number>;
}

/** Transient phrases and nudges for shared games, in memory on the site only:
 * kept at most 10 seconds, never written to storage or sent to a game host. */
export function createSignals(now: () => number) {
  const games = new Map<string, GameSignals>();
  let seq = 0;
  const stateOf = (game: string): GameSignals => {
    let state = games.get(game);
    if (!state) { state = { entries: [], phrases: new Map(), nudges: new Map() }; games.set(game, state); }
    return state;
  };
  const liveEntries = (entries: Entry[], at: number) => entries.filter(entry => at - entry.at < SIGNAL_TTL_MS);

  return {
    /** Records one phrase from `seat` if within per-seat limits; replaces their prior phrase. */
    phrase(game: string, seat: number, say: TablePhrase): boolean {
      const at = now(), state = stateOf(game);
      const recent = (state.phrases.get(seat) ?? []).filter(ts => at - ts < PHRASE_WINDOW_MS);
      if (recent.length >= PHRASE_MAX || (recent.length > 0 && at - recent[recent.length - 1]! < PHRASE_GAP_MS)) {
        state.phrases.set(seat, recent);
        return false;
      }
      recent.push(at);
      state.phrases.set(seat, recent);
      state.entries = liveEntries(state.entries, at).filter(entry => !(entry.seat === seat && entry.say !== "nudge"));
      state.entries.push({ id: String(++seq), seat, say, at });
      return true;
    },
    /** Records a nudge from `seat` to `targets` if within the per-seat cooldown. */
    nudge(game: string, seat: number, targets: readonly number[]): boolean {
      if (!targets.length) return false;
      const at = now(), state = stateOf(game), last = state.nudges.get(seat);
      if (last !== undefined && at - last < NUDGE_GAP_MS) return false;
      state.nudges.set(seat, at);
      state.entries = liveEntries(state.entries, at).filter(entry => !(entry.seat === seat && entry.say === "nudge"));
      state.entries.push({ id: String(++seq), seat, say: "nudge", to: [...targets], at });
      return true;
    },
    /** Non-expired signals visible to `viewer`, excluding their own and departed seats. */
    forSeat(game: string, viewer: number, gone: readonly number[]): GameSignal[] {
      const state = games.get(game);
      if (!state) return [];
      const at = now();
      state.entries = liveEntries(state.entries, at);
      return state.entries.flatMap(entry =>
        entry.seat !== viewer && !gone.includes(entry.seat) && (!entry.to || entry.to.includes(viewer))
          ? [{ id: entry.id, seat: entry.seat, say: entry.say }] : []);
    },
    /** Drops a seat's pending signals and limits once they leave or are removed. */
    dropSeat(game: string, seat: number): void {
      const state = games.get(game);
      if (!state) return;
      state.phrases.delete(seat);
      state.nudges.delete(seat);
      state.entries = state.entries.flatMap(entry => {
        if (entry.seat === seat) return [];
        if (!entry.to) return [entry];
        const to = entry.to.filter(target => target !== seat);
        return to.length ? [{ ...entry, to }] : [];
      });
    },
    /** Drops all in-memory state when a game is removed. */
    forget(game: string): void { games.delete(game); },
    /** Prunes expired entries and forgets finished games once nothing remains active. */
    prune(over: (game: string) => boolean): void {
      const at = now();
      for (const [game, state] of games) {
        state.entries = liveEntries(state.entries, at);
        for (const [seat, times] of state.phrases) {
          const kept = times.filter(ts => at - ts < PHRASE_WINDOW_MS);
          if (kept.length) state.phrases.set(seat, kept); else state.phrases.delete(seat);
        }
        for (const [seat, ts] of state.nudges) if (at - ts >= NUDGE_GAP_MS) state.nudges.delete(seat);
        if (!state.entries.length && !state.phrases.size && !state.nudges.size && over(game)) games.delete(game);
      }
    },
  };
}
export type Signals = ReturnType<typeof createSignals>;
