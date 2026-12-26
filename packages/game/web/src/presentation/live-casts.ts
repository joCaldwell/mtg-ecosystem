import { seatName } from './seat-names.ts';
import type { PlayCard, PlayCast, PlayCasts } from '@multiverse/game-ui';
import { seatTones, type View } from './live-printings.ts';
import type { LogStep } from './live-log.ts';

type Entry = View['stack'][number];
export const stackId = (entry: Entry) => entry.handle ?? entry.spell ?? '';

/** Whether a spell of the viewer's lies under `view.stack[at]`: what is above answers it. */
export const answersViewer = (view: View, at: number) => view.stack.slice(0, at).some((e) => e.spell && e.controller === view.viewer);

/** The spells and activated abilities other players finished putting on the
 * stack between two views of another player's turn. One taken back never
 * gets here (`cast_complete`), and an answer to the viewer's spell plays on
 * the stack instead. A replay stops while one is still being cast (`replay`),
 * so there it counts from then. */
export function newCasts(before: View, view: View, replay = false): Entry[] {
  if (view.turn_owner === view.viewer) return [];
  const known = new Set(before.stack.filter((e) => replay || e.cast_complete).map(stackId));
  return view.stack.filter((e, at) => (replay || e.cast_complete) && e.controller !== view.viewer && !e.triggered && !e.copy
    && !known.has(stackId(e)) && !answersViewer(view, at));
}

/** Whether what the viewer does now puts the list away: their own turn, once past its upkeep and draw step, where others' cards ask too. */
export const putsCastsAway = ({ turn_owner, viewer, turn }: View) => turn_owner === viewer && !['untap', 'upkeep', 'draw'].includes(turn.step);

interface Cast {
  readonly id: string;
  readonly step: LogStep;
  readonly entry: Entry;
  readonly failed?: { readonly as: 'countered' | 'fizzled'; readonly at: string } | undefined;
}
/** What other players cast since the viewer's last turn. */
export interface CastFeed {
  readonly scope: string | null;
  readonly last: LogStep | null;
  /** Where the viewer's last turn ended: older casts leave the list there. */
  readonly end: string | null;
  readonly casts: readonly Cast[];
}

const endsTurn = (before: View, view: View) => before.turn_owner === view.viewer && view.turn_owner !== view.viewer;

/** Adds the steps after the feed's last. A first view, or a gap (no events), brings nothing. */
export function observeCasts(feed: CastFeed | null, scope: string | null, trail: readonly LogStep[], replay = false): CastFeed {
  let next: CastFeed = feed && feed.scope === scope ? feed : { scope, last: null, end: null, casts: [] };
  const from = next.last ? trail.findLastIndex((s) => s.cursor === next.last!.cursor) + 1 : 0;
  for (const step of trail.slice(from)) {
    const before = next.last?.observation.view, { view } = step.observation;
    let { casts, end } = next;
    if (before && endsTurn(before, view)) {
      const kept = ({ step: { cursor } }: Cast) => end === null || BigInt(cursor) >= BigInt(end);
      [casts, end] = [casts.filter(kept), step.cursor];
    }
    if (before && step.events && (replay || !view.players.some((p) => p.player === view.viewer && p.status === 'left'))) {
      const added = newCasts(before, view, replay);
      if (added.length) casts = [...casts, ...added.map((entry) => ({ id: stackId(entry), step, entry }))];
      for (const e of step.events) {
        if (e.kind !== 'departed' || !casts.some((c) => c.id === e.handle)) continue;
        const { result } = e.outcome;
        casts = result === 'withdrawn' ? casts.filter((c) => c.id !== e.handle) : casts.map((c) => c.id !== e.handle ? c
          : { ...c, ...(result === 'countered' || result === 'fizzled' ? { failed: { as: result, at: step.cursor } } : {}) });
      }
    }
    next = { ...next, last: step, end, casts };
  }
  return next;
}

/** The viewer acted on their own turn, or put the list away: what comes after the step on screen (`at`) is still to come. */
export const clearCasts = (feed: CastFeed, at: string | null): CastFeed =>
  ({ ...feed, casts: at === null ? [] : feed.casts.filter(({ step }) => BigInt(step.cursor) > BigInt(at)) });

/** The list as of the step on screen (`at`, else the latest): the same card
 * of one player's is one entry with its count. */
export function castsAt({ end, last, casts }: CastFeed, at: string | null, cardsAt: (step: LogStep) => readonly PlayCard[] | null): PlayCasts {
  const view = last?.observation.view;
  if (!view || !casts.length) return { groups: [] };
  // Out of the game, the viewer has no turn left to clear it: the next turn does.
  if (at === null && view.players.some((p) => p.player === view.viewer && p.status === 'left') && casts.at(-1)!.step.observation.view.turn.number !== view.turn.number) return { groups: [] };
  const by = (cursor: string, to: string | null) => to === null || BigInt(cursor) <= BigInt(to);
  const tones = seatTones(view), players = new Map<number, Map<string, PlayCast>>();
  for (const { id, step, entry, failed: lost } of casts) {
    const card = by(step.cursor, at) && (end === null || !by(end, at) || by(end, step.cursor)) && cardsAt(step)?.find((c) => c.id === id);
    if (!card) continue;
    const name = card.onStack?.name ?? card.face.name, failed = lost && by(lost.at, at) ? lost.as : null, ability = !entry.spell;
    const all = players.get(entry.controller) ?? new Map<string, PlayCast>(), key = JSON.stringify([name, ability, failed]), was = all.get(key);
    all.set(key, was ? { ...was, ids: [...was.ids, id], count: was.count + 1 } : { ids: [id], name, card, count: 1, failed, ability });
    players.set(entry.controller, all);
  }
  return { groups: [...players].map(([player, all]) => ({ name: seatName(player), tone: tones.get(player) ?? 1, casts: [...all.values()] })) };
}

/** Rebuild only the visible stretch, so seeking backwards cannot reveal a
 * later cast or its outcome. A viewer who is out can still watch the bots. */
export function replayCasts(steps: readonly LogStep[], index: number, decisions: readonly number[], dismissed: number,
  cardsAt: Parameters<typeof castsAt>[2]): PlayCasts {
  const step = steps[index]!, { cursor } = step;
  const { turn: { round }, players, viewer } = step.observation.view, viewAt = (i: number) => steps[i]!.observation.view;
  const out = players.some((p) => p.player === viewer && p.status === 'left');
  let start = Math.max(decisions.findLast((i) => i < index && putsCastsAway(viewAt(i))) ?? 0, dismissed <= index ? dismissed : 0);
  for (let i = index; i > start; i--) {
    if (!steps[i]!.events || endsTurn(viewAt(i - 1), viewAt(i)) || (out && viewAt(i - 1).turn.round !== round)) {
      // The prior view establishes which spells are new.
      start = steps[i]!.events ? i - 1 : i;
      break;
    }
  }
  const feed = observeCasts(null, 'replay', steps.slice(start, index + 1), true);
  return castsAt(feed, cursor, cardsAt);
}
