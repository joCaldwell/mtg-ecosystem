import type { VisibleTableEvent } from '@multiverse/game-server-sdk';

/* What each of one update's table events nests under, as core states it: a
 * `batch` marker names the cause of every result after it until the next.
 * Nothing here reads a cause from what an event looks like. */

/** What a line nests under: stack object `r` resolving or `c` being paid for
 * (then its handle), combat damage `d` or a declaration `a` (then its marker's index). */
export type Under = `${'r' | 'c'}:${string}` | `${'d' | 'a'}:${number}`;

/** Events that stand on their own: a marker says nothing of them, and they don't end it.
 * What `OWN` holds is its resolution's own, so it parts nothing that resolution did. */
const ALONE = new Set<VisibleTableEvent['kind']>(['pushed', 'resolving', 'optional_answered', 'schedule_changed', 'departed', 'revealed', 'looked_at', 'searched', 'piles_separated', 'pile_chosen', 'choices_revealed', 'kept_tapped']);
const OWN = new Set<VisibleTableEvent['kind'] | undefined>(['optional_answered', 'schedule_changed']);

/** The object still resolving as an update ends; `latest`: nothing has followed its own last result. */
export interface Resolving { readonly handle: string; readonly latest: boolean }

/** Each event's `Under`, null when core ties it to nothing the log shows; `open`: the
 * object already resolving as the update began. Events that stand alone belong to the
 * object resolving around them (CR 608.2). */
export function causesOf(events: readonly VisibleTableEvent[], open: Resolving | null): readonly (Under | null)[] {
  let resolving = open?.handle ?? null, cause: Under | null = null;
  /** What a state-based batch here directly follows (CR 704.3): core links it to no
   * stack object, so anything between but that object's own departure parts them. */
  let last: Under | null = open?.latest ? `r:${open.handle}` : null;
  return events.map((e, i) => {
    if (e.kind === 'batch') {
      const by = e.cause;
      if (by.kind === 'resolution') last = cause = `r:${by.stack}`;
      else if (by.kind === 'cost') cause = `c:${by.stack}`;
      else if (by.kind === 'state_based') cause = last;
      else if (by.kind === 'combat') {
        const end = events.findIndex((n, j) => j > i && n.kind === 'batch'), own = events.slice(i + 1, end < 0 ? undefined : end);
        cause = own.some((n) => n.kind === 'damage_dealt' || n.kind === 'damage_prevented') ? `d:${i}` : own.some((n) => n.kind === 'attackers_declared' || n.kind === 'blockers_declared') ? `a:${i}` : null;
      } else cause = null;
      return null;
    }
    // What a turn holds follows from nothing in the turn before it; a skip ends the step before it.
    if (e.kind === 'turn_began' || e.kind === 'skipped') return last = cause = null;
    if (!ALONE.has(e.kind)) {
      last = cause && /^[rd]/.test(cause) ? cause : null;
      return cause;
    }
    if (e.kind === 'resolving') resolving = e.handle;
    // Its resolution began before the log did.
    else if (e.kind === 'optional_answered') resolving ??= e.source ?? null;
    const around: Under | null = resolving === null ? null : `r:${resolving}`;
    if (OWN.has(e.kind) ? last !== around : e.kind !== 'departed' || last !== `r:${e.handle}`) last = null;
    if (e.kind === 'departed' && e.handle === resolving) resolving = null;
    return around;
  });
}

/** `Resolving.latest` once these events have passed. */
export function latest(events: readonly VisibleTableEvent[], causes: readonly (Under | null)[], open: Resolving): boolean {
  let at = events.length - 1;
  while (events[at]?.kind === 'batch' || events[at]?.kind === 'resolving' || OWN.has(events[at]?.kind)) {
    const e = events[at--]!;
    if (e.kind === 'batch' && e.cause.kind === 'resolution') return e.cause.stack === open.handle;
  }
  return at < 0 ? open.latest : !ALONE.has(events[at]!.kind) && causes[at] === `r:${open.handle}`;
}

type Moved = Extract<VisibleTableEvent, { kind: 'moved' }>;
type Action = Extract<VisibleTableEvent, { kind: 'keyword_action' }>;
/** The results a keyword action is made of (CR 701.25, 701.44, 701.50, 701.62). */
const MADE: Partial<Record<Action['action']['keyword'], (by: number, e: Moved) => boolean>> = {
  surveil: (by, { from, to }) => from.zone === 'library' && from.owner === by && to.zone === 'graveyard',
  manifest_dread: (by, { from, to }) => from.zone === 'library' && from.owner === by && (to.zone === 'battlefield' || to.zone === 'graveyard'),
  explore: (by, { from, to }) => from.zone === 'library' && from.owner === by && (to.zone === 'hand' || to.zone === 'graveyard'),
  connive: (by, { from, to }) => from.zone === 'hand' && from.owner === by && to.zone === 'graveyard',
  // CR 701.22a: a scry moves nothing; its bottom cards are a placement.
  scry: () => false,
};
/** The events a keyword action made: core sends it after them, so the unbroken run just
 * before it, of one cause, of what the action does. A mill names its own cards. */
export function madeBy(events: readonly VisibleTableEvent[], under: readonly (Under | null)[], at: number): ReadonlySet<number> {
  const action = events[at] as Action, made = MADE[action.action.keyword], out = new Set<number>();
  for (let i = at - 1; made && i >= 0; i--) {
    const e = events[i]!;
    if (e.kind === 'batch') continue;
    const counters = e.kind === 'counters_changed' && e.holder.entity === 'object' && action.objects.includes(e.holder.object);
    const bottom = e.kind === 'library_placed' && action.action.keyword === 'scry' && e.owner === action.player && e.end === 'bottom';
    if (under[i] !== under[at] || !(counters || bottom || (e.kind === 'moved' && made(action.player, e)))) break;
    out.add(i);
  }
  return out;
}
