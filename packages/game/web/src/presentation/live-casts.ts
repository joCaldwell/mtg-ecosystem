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
 * the stack instead. */
export function newCasts(before: View, view: View): Entry[] {
  if (view.turn_owner === view.viewer) return [];
  const known = new Set(before.stack.filter((e) => e.cast_complete).map(stackId));
  return view.stack.filter((e, at) => e.cast_complete && e.controller !== view.viewer && !e.triggered && !e.copy
    && !known.has(stackId(e)) && !answersViewer(view, at));
}

/** Whether what the viewer does now puts the list away: their own turn, once past its upkeep and draw step, where others' cards ask too. */
export const putsCastsAway = ({ turn_owner, viewer, turn }: View) => turn_owner === viewer && !['untap', 'upkeep', 'draw'].includes(turn.step);

interface Cast {
  readonly id: string;
  readonly step: LogStep;
  readonly entry: Entry;
  /** The permanent it became. */
  readonly made?: string | undefined;
  readonly failed?: { readonly as: 'countered' | 'fizzled'; readonly at: string } | undefined;
}
interface Trigger { readonly id: string; readonly step: LogStep; readonly entry: Entry }
/** What other players cast and what triggered since the viewer's last turn. */
export interface CastFeed {
  readonly scope: string | null;
  readonly last: LogStep | null;
  /** Where the viewer's last turn ended: older casts leave the list there. */
  readonly end: string | null;
  readonly casts: readonly Cast[];
  readonly triggers: readonly Trigger[];
}

const endsTurn = (before: View, view: View) => before.turn_owner === view.viewer && view.turn_owner !== view.viewer;

/** Adds the steps after the feed's last. A first view, or a gap (no events), brings nothing. */
export function observeCasts(feed: CastFeed | null, scope: string | null, trail: readonly LogStep[], replay = false): CastFeed {
  let next: CastFeed = feed && feed.scope === scope ? feed : { scope, last: null, end: null, casts: [], triggers: [] };
  const from = next.last ? trail.findLastIndex((s) => s.cursor === next.last!.cursor) + 1 : 0;
  for (const step of trail.slice(from)) {
    const before = next.last?.observation.view, { view } = step.observation;
    let { casts, triggers, end } = next;
    if (before && endsTurn(before, view)) {
      const kept = ({ step: { cursor } }: Cast | Trigger) => end === null || BigInt(cursor) >= BigInt(end);
      [casts, triggers, end] = [casts.filter(kept), triggers.filter(kept), step.cursor];
    }
    if (before && step.events && (replay || !view.players.some((p) => p.player === view.viewer && p.status === 'left'))) {
      const added = newCasts(before, view), known = new Set(before.stack.map(stackId));
      const triggered = view.turn_owner === view.viewer ? [] : view.stack.filter((e) => e.triggered && !known.has(stackId(e)));
      if (added.length) casts = [...casts, ...added.map((entry) => ({ id: stackId(entry), step, entry }))];
      if (triggered.length) triggers = [...triggers, ...triggered.map((entry) => ({ id: stackId(entry), step, entry }))];
      for (const e of step.events) {
        if (e.kind !== 'departed' || !casts.some((c) => c.id === e.handle)) continue;
        const { result } = e.outcome;
        casts = result === 'withdrawn' ? casts.filter((c) => c.id !== e.handle) : casts.map((c) => c.id !== e.handle ? c
          : { ...c, made: e.successor ?? undefined, ...(result === 'countered' || result === 'fizzled' ? { failed: { as: result, at: step.cursor } } : {}) });
      }
    }
    next = { ...next, last: step, end, casts, triggers };
  }
  return next;
}
/** The row on the table: from its first cast to the last one known, by cursor. */
export interface CastRow { readonly from: string; readonly to: string }

/** The viewer acted on their own turn, or put the list away: what the table shows from the
 * row (`from`), or after the step on screen (`at`), is still to come. */
export function clearCasts(feed: CastFeed, at: string | null, from: string | undefined): CastFeed {
  const later = ({ step: { cursor } }: Cast | Trigger) => (at !== null && BigInt(cursor) > BigInt(at)) || (from !== undefined && BigInt(cursor) >= BigInt(from));
  return { ...feed, casts: feed.casts.filter(later), triggers: feed.triggers.filter(later) };
}

/** The row and the list as of the step on screen (`at`, else the latest):
 * the same card of one player's is one entry with its count, a trigger
 * counts on the card that made it, and the row names the rest. */
export function castsAt({ end, ...feed }: CastFeed, at: string | null, row: CastRow | null, cardsAt: (step: LogStep) => readonly PlayCard[] | null): Pick<PlayCasts, 'row' | 'groups'> {
  const view = feed.last?.observation.view;
  if (!view || !feed.casts.length) return { row: null, groups: [] };
  // Out of the game, the viewer has no turn left to clear it: the next turn does.
  if (at === null && view.players.some((p) => p.player === view.viewer && p.status === 'left') && feed.casts.at(-1)!.step.observation.view.turn.number !== view.turn.number) return { row: null, groups: [] };
  const by = (cursor: string, to: string | null) => to === null || BigInt(cursor) <= BigInt(to);
  if (end !== null && by(end, at)) feed = { ...feed, casts: feed.casts.filter((c) => by(end, c.step.cursor)) };
  const inRow = (cursor: string) => row !== null && BigInt(cursor) >= BigInt(row.from);
  const tones = seatTones(view), seat = (player: number) => ({ name: seatName(player), tone: tones.get(player) ?? 1 });
  const cardOf = ({ id, step }: Cast | Trigger) => cardsAt(step)?.find((card) => card.id === id);
  const nameOf = (card: PlayCard) => card.onStack?.name ?? card.face.name;
  const happened = feed.triggers.filter((t) => by(t.step.cursor, at));
  const madeBy = (t: Trigger) => {
    const source = t.entry.triggered?.source, handles = [source?.announced, source?.current];
    return feed.casts.find((c) => handles.some((h) => h != null && (h === c.entry.spell || h === c.made)));
  };
  const entries = (casts: readonly Cast[]) => {
    const all = new Map<string, PlayCast & { readonly player: number }>();
    for (const cast of casts) {
      const card = cardOf(cast);
      if (!card) continue;
      const failed = cast.failed && by(cast.failed.at, at) ? cast.failed.as : null, ability = !cast.entry.spell;
      const key = JSON.stringify([cast.entry.controller, nameOf(card), ability, failed]), was = all.get(key);
      const triggers = happened.filter((t) => madeBy(t)?.id === cast.id).length, shown = by(cast.step.cursor, at);
      all.set(key, was ? { ...was, ids: [...was.ids, cast.id], count: was.count + (shown ? 1 : 0), triggers: was.triggers + triggers }
        : { ids: [cast.id], name: nameOf(card), card, count: shown ? 1 : 0, triggers, failed, ability, player: cast.entry.controller });
    }
    return [...all.values()];
  };
  const listed = entries(feed.casts.filter((c) => by(c.step.cursor, at) && !inRow(c.step.cursor)));
  const groups = [...new Set(listed.map((e) => e.player))].map((player) => ({ ...seat(player), casts: listed.filter((e) => e.player === player) }));
  const lined = row ? feed.casts.filter((c) => inRow(c.step.cursor) && by(c.step.cursor, row.to)) : [];
  if (!row || !lined.length) return { row: null, groups };
  const { turn_owner } = lined[0]!.step.observation.view, casters = new Set(lined.map((c) => c.entry.controller));
  const owner = casters.size === 1 ? lined[0]!.entry.controller : turn_owner;
  const also = new Map<string, { name: string; art: string | null; count: number }>();
  for (const t of happened) {
    const card = inRow(t.step.cursor) && !lined.some((c) => c.id === madeBy(t)?.id) && cardOf(t);
    if (!card) continue;
    const name = nameOf(card), was = also.get(name);
    also.set(name, { name, art: card.face.art ?? card.face.image ?? null, count: (was?.count ?? 0) + 1 });
  }
  const abilities = lined.filter((c) => !c.entry.spell).length;
  return { groups, row: { key: row.from, ...seat(owner), did: !abilities ? 'cast' : abilities === lined.length ? 'used' : 'cast and used',
    casts: entries(lined).map(({ player, ...cast }) => player === owner ? cast : { ...cast, by: seat(player) }), also: [...also.values()] } };
}

/** Rebuild only the visible stretch, so seeking backwards cannot reveal a
 * later cast or its outcome. A viewer who is out can still watch the bots. */
export function replayCasts(steps: readonly LogStep[], index: number, decisions: readonly number[], dismissed: number,
  cardsAt: Parameters<typeof castsAt>[3]): Pick<PlayCasts, 'row' | 'groups'> {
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
  return castsAt(feed, cursor, { from: cursor, to: cursor }, cardsAt);
}
