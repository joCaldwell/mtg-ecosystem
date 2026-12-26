import { firstSpellMs, maxCatchUp, newRoll, nextSpellMs, ROLL_MS, type BeatSpeed } from './live-beats.ts';
import { answersViewer, newCasts, stackId } from './live-casts.ts';
import type { LogStep } from './live-log.ts';

/** One thing the bots did, as the table shows it. */
export interface Moment {
  readonly key: string;
  /** `cast`: a spell or ability stands on the stack. `stack`: its step's resolutions play on the stack;
   * `art`: the wait for an attack's pictures. */
  readonly kind: 'cast' | 'stack' | 'art' | 'attack' | 'damage';
  /** What the table shows meanwhile. */
  readonly step: LogStep;
  readonly ms: number;
  /** Combat on the viewer: never shortened, and outside the shared budget. */
  readonly kept: boolean;
}

/** The one order everything on the table follows: the board, the stack, the
 * bar and the panels show `moments[0]`, else the latest view. The viewer's
 * question opens once no moment is left. */
export interface Playback {
  readonly seen: LogStep | undefined;
  /** From the last step shown to `seen`. A step before it never shows again. */
  readonly path: readonly LogStep[];
  readonly moments: readonly Moment[];
  /** When the first moment began, and ends unless it is `kept`. */
  readonly since: number;
  readonly until: number;
  /** When the newest moment came, and what kept ones have taken since. */
  readonly arrived: number;
  readonly extra: number;
  /** What `path` still holds took no time in the order: it lands in one go. */
  readonly brief?: boolean;
  /** The viewer skips: nothing plays until their question or an attack on them. */
  readonly skips?: boolean;
}
export interface Pacing {
  readonly now: number;
  readonly speed: BeatSpeed;
  /** Stack objects the viewer has already had a question on. */
  readonly opened?: ReadonlySet<string>;
}

/** The latest view, with nothing left to show. */
export const live = (seen: LogStep | undefined, path: readonly LogStep[] = seen ? [seen] : []): Playback =>
  ({ seen, path, moments: [], since: 0, until: 0, arrived: 0, extra: 0 });

const scale = (speed: BeatSpeed) => speed === 'slow' ? 1.75 : 1;
const left = ({ observation: { view } }: LogStep, player = view.viewer) => view.players.some(p => p.player === player && p.status === 'left');
const from = (path: readonly LogStep[], step: LogStep) => path.slice(Math.max(0, path.findIndex(s => s.cursor === step.cursor)));

/** The steps after the last one seen join the order. On the bots' turns
 * each cast stands on the stack for its time; triggers and resolutions take
 * none and show with what follows them. What the viewer cast or was asked about, and
 * what answers it, plays on the stack. The viewer's own turn plays on the
 * live table unless the bots' turns before it are still showing. */
export function advance(state: Playback, trail: readonly LogStep[], pacing: Pacing): Playback {
  const seen = trail.at(-1);
  if (!state.skips) return added(state, trail, pacing);
  // What puts the viewer out still shows, and there is no question left to skip to.
  const all = added({ ...state, skips: false }, trail, pacing);
  return seen && left(seen) ? all : skip(all, pacing, 0);
}

/** Drops what is left to show, and what is still to come (`skips`), up to the
 * next attack on the viewer: one after the moment on screen, or from `first`.
 * One whose pictures are still awaited has not shown yet. */
export function skip(state: Playback, pacing: Pacing, first = state.moments[0]?.kind === 'art' ? 0 : 1): Playback {
  // An attack on the viewer always begins with the wait for its pictures.
  const at = state.moments.findIndex((m, i) => i >= first && m.kind === 'art'), attack = state.moments[at];
  if (attack) return settle({ ...state, moments: state.moments.slice(at), path: from(state.path, attack.step), since: pacing.now, arrived: pacing.now, extra: 0 }, pacing);
  const view = state.seen?.observation.view;
  // What came of the viewer's own turn since, such as its draw, still plays.
  return { ...(!first && view?.turn_owner === view?.viewer ? rest(state.seen, state.path, true) : live(state.seen)), skips: true };
}

function added(state: Playback, trail: readonly LogStep[], pacing: Pacing): Playback {
  const seen = trail.at(-1), at = state.seen ? trail.indexOf(state.seen) : -1;
  if (!seen || at < 0 || !seen.events) return live(seen);
  // Out of the game, the viewer sees what put them out, then follows the live table.
  if (left(state.seen!)) return state.moments.length ? { ...state, seen } : live(seen, trail.slice(at));
  const speed = scale(pacing.speed);
  const moments = [...state.moments];
  let fresh = false, brief = false;
  for (let i = at + 1; i < trail.length && !left(trail[i - 1]!); i++) {
    const step = trail[i]!, prev = trail[i - 1]!, before = prev.observation.view, { view } = step.observation, events = step.events ?? [];
    const theirs = view.turn_owner !== view.viewer;
    const add = (kind: Moment['kind'], ms: number, kept = false, shown = settled(prev, step)) => {
      fresh = true;
      moments.push({ key: `${step.cursor}:${kind}`, kind, step: shown, ms: ms * speed, kept });
    };
    const onViewer = (at: typeof view) => at.combat.filter(c => c.defender === view.viewer).length;
    const last = moments.at(-1), sameTurn = last?.step.observation.view.turn.number === view.turn.number;
    const departed = events.filter(e => e.kind === 'departed' && e.outcome.result !== 'withdrawn') as Extract<typeof events[number], { kind: 'departed' }>[];
    const roll = newRoll(before, view) !== undefined;
    const onStack = !theirs ? moments.length ? departed : [] : departed.filter(e => {
      const at = before.stack.findIndex(entry => stackId(entry) === e.handle), entry = before.stack[at];
      return roll || pacing.opened?.has(e.handle) || (entry && !entry.triggered && (entry.controller === view.viewer || answersViewer(before, at)));
    });
    if (theirs && view.combat.length && events.some(e => e.kind === 'attackers_declared')) {
      const count = onViewer(view);
      if (count) add('art', 0, true, prev);
      add('attack', count ? Math.min(1600, 1000 + 150 * (count - 1)) : 250, count > 0);
    } else if (theirs && before.combat.length && before.turn.step !== view.turn.step
      && (view.turn.step === 'first_strike_damage' || view.turn.step === 'combat_damage')) {
      add('damage', onViewer(before) ? 210 : 150, onViewer(before) > 0);
    } else if (onStack.length) {
      const spells = onStack.reduce((ms, e) => ms + (e.outcome.result === 'countered' || e.outcome.result === 'fizzled' ? 650 : 0)
        + (pacing.opened?.has(e.handle) ? 450 : firstSpellMs), 0);
      add('stack', roll ? Math.max(spells, ROLL_MS) : spells);
    } else if (departed.length) brief ||= theirs;
    else if (last?.kind === 'attack' && sameTurn && events.some(e => e.kind === 'blockers_declared')) moments[moments.length - 1] = { ...last, step };
    const casts = newCasts(before, view).length;
    if (casts) add('cast', nextSpellMs * casts);
  }
  const path = [...state.moments.length ? state.path : [state.seen!], ...trail.slice(at + 1)];
  if (!moments.length) return rest(seen, path, brief);
  const { now } = pacing;
  return settle({ seen, path, moments, until: 0, since: state.moments.length ? state.since : now,
    arrived: fresh ? now : state.arrived, extra: fresh ? 0 : state.extra }, pacing);
}

/** The step as its moment shows it: a player it puts out is still at the
 * table, with the life it leaves them, until the moment is over. */
function settled(prev: LogStep, step: LogStep): LogStep {
  const before = prev.observation.view, { view } = step.observation;
  if (!view.players.some(p => p.status === 'left' && !left(prev, p.player))) return step;
  const life = new Map(view.players.map(p => [p.player, p.life]));
  return { ...step, observation: { ...prev.observation, combat_forecast: [], decision: null, decision_context: null,
    view: { ...before, turn: view.turn, priority: view.turn_owner, players: before.players.map(p => ({ ...p, life: life.get(p.player) ?? p.life })) } } };
}

/** The first moment is over. */
export function next(state: Playback, pacing: Pacing): Playback {
  const [head, ...moments] = state.moments, { now } = pacing;
  if (!head) return state;
  return settle({ ...state, moments, path: from(state.path, head.step), since: now,
    extra: state.extra + (head.kept ? now - Math.max(state.since, state.arrived) : 0) }, pacing);
}

/** Times the first moment, past those there is no time for. */
function settle(state: Playback, { now, speed }: Pacing): Playback {
  let { moments, path } = state;
  // A run of combats on the viewer ends somewhere too.
  if (now >= state.arrived + 10_000 * scale(speed)) moments = [];
  for (; moments.length; moments = moments.slice(1)) {
    const head = moments[0]!, ms = pace(moments, state.arrived + maxCatchUp(speed) + state.extra - state.since)[0]!;
    if (head.kept || ms || !head.ms) return { ...state, moments, path, until: state.since + ms };
    path = from(path, head.step);
  }
  return rest(state.seen, path, true);
}

/** The latest view. What is left of the viewer's own turn still plays, such as its draw. */
function rest(seen: LogStep | undefined, path: readonly LogStep[], brief: boolean): Playback {
  const view = seen?.observation.view;
  if (view?.turn_owner !== view?.viewer) return { ...live(seen, path), brief };
  return live(seen, path.slice(Math.max(0, path.findLastIndex(s => s.observation.view.turn.number !== view?.turn.number))));
}

/** Time for each moment within `budget`: past it all shorten alike, so every one still shows. */
function pace(moments: readonly Moment[], budget: number): number[] {
  const total = moments.reduce((sum, m) => sum + (m.kept ? 0 : m.ms), 0), share = total > budget ? Math.max(0, budget) / total : 1;
  return moments.map(m => m.kept ? m.ms : m.ms * share);
}
