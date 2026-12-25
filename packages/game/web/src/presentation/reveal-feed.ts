import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import type { LogStep } from './live-log.ts';
import type { View } from './live-printings.ts';

type Revealed = Extract<VisibleTableEvent, { kind: 'revealed' }>;
type VisibleObject = View['objects'][number];
export type Vote = NonNullable<View['votes']>[number];

/** One reveal or look core published (CR 701.20a, 701.20e, 708.9), on the
 * step of each seat that saw it: its player's cards, the zone as sent and
 * the source object as this step or the one before it showed it. A look
 * (`looked`) is this seat's own, at `player`'s cards. */
export interface Reveal {
  readonly player: number;
  readonly looked: boolean;
  readonly from: Revealed['from']['zone'];
  readonly cards: readonly string[];
  readonly source: VisibleObject | null;
  /** The ballots of a vote (CR 701.38a), told like a reveal, under its first voter. */
  readonly vote?: Vote;
}

/** The reveals one step's events carry; `before` is the view before the step. */
export function revealsIn(events: readonly VisibleTableEvent[], view: View, before: View | null): Reveal[] {
  const object = (handle: string) => view.objects.find((o) => o.handle === handle) ?? before?.objects.find((o) => o.handle === handle) ?? null;
  return events.flatMap((e) => e.kind === 'revealed'
    ? [{ player: e.player, looked: e.looked, from: e.from.zone, cards: e.cards, source: e.source ? object(e.source) : null }] : []);
}

/** The votes a step added ballots to that the viewer's own question no longer lists: once theirs is in, with what came after it. */
function votesIn({ view, decision_context: asks }: LogStep['observation'], before: View): Reveal[] {
  const voters = view.players.filter((p) => p.status === 'live'), votes = voters.some((p) => p.player === view.viewer);
  return (view.votes ?? []).flatMap((vote) => {
    const cast = vote.ballots ?? [], first = cast[0];
    if (!first || cast.length <= (before.votes?.find((v) => v.id === vote.id)?.ballots?.length ?? 0) || asks?.vote === vote.id) return [];
    if (votes && (!cast.some((b) => b.voter === view.viewer) || cast.at(-1)!.voter === view.viewer && cast.length < voters.length)) return [];
    return [{ player: first.voter, looked: false, from: 'stack' as const, cards: vote.source.oracle_id ? [vote.source.oracle_id] : [], source: null, vote }];
  });
}

/** A reveal the table shows beside its player for a beat; `id` orders them. */
export interface QueuedReveal extends Reveal { readonly id: number; readonly cursor: string; readonly turn: number }
export interface RevealFeed {
  readonly scope: string;
  readonly cursor: string | null;
  readonly view: View | null;
  readonly next: number;
  readonly queue: readonly QueuedReveal[];
}

const MAX_PENDING_REVEALS = 3;

/** Queues the reveals of steps after the first: a reload or reconnect, whose step has no events, replays nothing. */
export function observeReveals(feed: RevealFeed | null, scope: string, steps: readonly LogStep[]): RevealFeed {
  let next: RevealFeed = feed?.scope === scope ? feed : { scope, cursor: null, view: null, next: 0, queue: [] };
  for (const { cursor, observation, events } of steps) {
    if (next.cursor !== null && BigInt(cursor) <= BigInt(next.cursor)) continue;
    const view = observation.view;
    const votes = next.view && events ? votesIn(observation, next.view) : [];
    const added = next.view ? [...votes, ...revealsIn(events ?? [], view, next.view)] : [];
    // A vote that goes on is told anew.
    const [active, ...pending] = next.queue.filter((was) => !votes.some(({ vote }) => vote!.id === was.vote?.id));
    const latest = [...pending, ...added.map((reveal, i) => ({ ...reveal, id: next.next + i, cursor, turn: view.turn.number }))].slice(-MAX_PENDING_REVEALS);
    next = { scope, cursor, view, next: next.next + added.length, queue: added.length ? (active ? [active, ...latest] : latest) : next.queue };
  }
  return next;
}

/** How long the first reveal stands: its usual time, only briefly once another
 * waits or its turn is over, and the last one of the step that asked the
 * viewer's open question (`asked`, its cursor) until the answer. A vote is
 * read before what it decided, so nothing cuts it short. */
export function revealPace({ queue: [shown, waiting], view }: RevealFeed, asked: string | null): 'brief' | 'stay' | undefined {
  if (shown?.cursor === asked) return waiting ? undefined : 'stay';
  return !shown?.vote && (waiting || shown?.turn !== view?.turn.number) ? 'brief' : undefined;
}

/** The table finished showing reveal `id`. */
export const dismissReveal = (feed: RevealFeed, id: number): RevealFeed =>
  feed.queue[0]?.id === id ? { ...feed, queue: feed.queue.slice(1) } : feed;
