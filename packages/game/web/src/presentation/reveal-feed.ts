import type { LogStep } from './live-log.ts';
import type { View } from './live-play.ts';

/** Cards one player revealed between two committed views, by Oracle identity. */
export interface Reveal {
  readonly player: number;
  readonly from: 'hand' | 'library';
  readonly cards: readonly string[];
}

/** The (player, Oracle id) rows `now` holds more often than `before`. */
export function addedRows(before: readonly [number, string][] | undefined, now: readonly [number, string][] | undefined): [number, string][] {
  const seen = new Map<string, number>();
  for (const [player, oracle] of before ?? []) seen.set(`${player}\n${oracle}`, (seen.get(`${player}\n${oracle}`) ?? 0) + 1);
  return (now ?? []).filter(([player, oracle]) => {
    const key = `${player}\n${oracle}`, n = seen.get(key) ?? 0;
    if (n) seen.set(key, n - 1);
    return !n;
  });
}

/** What the engine published as newly revealed (CR 701.20a): library cards
 * shown while a spell resolves, and hand cards newly known by identity.
 *
 * Stopgap guesses, until the engine publishes a reveal event: the view
 * carries knowledge, not reveals, so a repeat reveal of a known card shows
 * nothing, and a new hand row is skipped when it is certainly not a reveal
 * or may be private. Skipped: a row a reversed cast brought back (its
 * unfinished spell left the stack in the same diff); a row a library reveal
 * already showed (a revealed search put into hand); and another player's
 * row while the viewer's own spell or ability was on the stack, or across
 * more than one publication (`whole` false, as after a resume), which may be
 * the viewer's private look (CR 701.20e). Opening reveals (CR 103.6b) are
 * logged but get no table notice. A missed line beats a false one. */
export function revealsBetween(before: View | null, view: View, whole: boolean): Reveal[] {
  const out = new Map<string, { player: number; from: Reveal['from']; cards: string[] }>();
  const add = (player: number, from: Reveal['from'], oracle: string) => {
    const key = `${player}|${from}`;
    const group = out.get(key) ?? out.set(key, { player, from, cards: [] }).get(key)!;
    group.cards.push(oracle);
  };
  const library = addedRows(before?.revealed_library_cards, view.revealed_library_cards);
  const shown = new Set([...(before?.revealed_library_cards ?? []), ...(view.revealed_library_cards ?? [])].map(([p, o]) => `${p}\n${o}`));
  const onStack = new Set(view.objects.filter((o) => o.zone.zone === 'stack').map((o) => o.handle));
  const reversed = (before?.objects ?? []).filter((o) => o.zone.zone === 'stack' && !onStack.has(o.handle)
    && before!.stack.some((entry) => entry.spell === o.handle && !entry.cast_complete)).map((o) => `${o.owner}\n${o.oracle_id}`);
  const looking = !whole || (before?.stack.some((entry) => entry.controller === view.viewer) ?? false);
  for (const [player, oracle] of addedRows(before?.known_searched_hand, view.known_searched_hand)) {
    const key = `${player}\n${oracle}`, back = reversed.indexOf(key);
    if (back >= 0) { reversed.splice(back, 1); continue; }
    if (shown.has(key) || (looking && player !== view.viewer)) continue;
    add(player, 'hand', oracle);
  }
  for (const [player, oracle] of library) add(player, 'library', oracle);
  return [...out.values()];
}

/** Whether `cursor` is the publication right after `last` (seat cursors count up by one). */
export const follows = (last: string | null, cursor: string) => last !== null && BigInt(cursor) === BigInt(last) + 1n;

/** A reveal the table shows beside its revealer for a beat; `id` orders them. */
export interface QueuedReveal extends Reveal { readonly id: number }
export interface RevealFeed {
  readonly scope: string;
  readonly cursor: string | null;
  readonly view: View | null;
  readonly next: number;
  readonly queue: readonly QueuedReveal[];
}

const MAX_PENDING_REVEALS = 3;

/** Reads committed views as the log does; the first view is a baseline, so a
 * reload or reconnect replays nothing already known. */
export function observeReveals(feed: RevealFeed | null, scope: string, steps: readonly LogStep[]): RevealFeed {
  let next: RevealFeed = feed?.scope === scope ? feed : { scope, cursor: null, view: null, next: 0, queue: [] };
  for (const { cursor, observation } of steps) {
    if (next.cursor !== null && BigInt(cursor) <= BigInt(next.cursor)) continue;
    const view = observation.view, before = next.view;
    const added = before && !before.setup && !view.setup ? revealsBetween(before, view, follows(next.cursor, cursor)) : [];
    const [active, ...pending] = next.queue;
    const latest = [...pending, ...added.map((reveal, i) => ({ ...reveal, id: next.next + i }))].slice(-MAX_PENDING_REVEALS);
    next = { scope, cursor, view, next: next.next + added.length, queue: added.length ? (active ? [active, ...latest] : latest) : next.queue };
  }
  return next;
}

/** The table finished showing reveal `id`. */
export const dismissReveal = (feed: RevealFeed, id: number): RevealFeed =>
  feed.queue[0]?.id === id ? { ...feed, queue: feed.queue.slice(1) } : feed;
