import type { TrailStep } from '../session/read-state.ts';
import { firstSpellMs, maxCatchUp, rolled, ROLL_MS, type BeatSpeed } from './live-beats.ts';

/** One thing the bots did, as the table shows it. */
export interface Moment {
  readonly key: string;
  /** `stack`: its step's resolutions play on the stack; `art`: the wait for an attack's pictures. */
  readonly kind: 'stack' | 'art' | 'attack' | 'damage';
  /** What the table shows meanwhile. */
  readonly step: TrailStep;
  readonly ms: number;
  /** Combat on the viewer: never shortened, and outside the shared budget. */
  readonly kept: boolean;
}

/** The one order everything on the table follows: the board, the stack, the
 * bar and the panels show `moments[0]`, else the latest view. The viewer's
 * question opens once no moment is left. */
export interface Playback {
  readonly seen: TrailStep | undefined;
  /** From the last step shown to `seen`. A step before it never shows again. */
  readonly path: readonly TrailStep[];
  readonly moments: readonly Moment[];
  /** When the first moment began, and ends unless it is `kept`. */
  readonly since: number;
  readonly until: number;
  /** When the newest moment came, and what kept ones have taken since. */
  readonly arrived: number;
  readonly extra: number;
}
export interface Pacing {
  readonly now: number;
  readonly speed: BeatSpeed;
  readonly reduced?: boolean;
  /** Stack objects the viewer has already had a question on. */
  readonly opened?: ReadonlySet<string>;
}

/** The latest view, with nothing left to show. */
export const live = (seen: TrailStep | undefined, path: readonly TrailStep[] = seen ? [seen] : []): Playback =>
  ({ seen, path, moments: [], since: 0, until: 0, arrived: 0, extra: 0 });

const scale = (speed: BeatSpeed) => speed === 'slow' ? 1.75 : 1;
const left = ({ observation: { view } }: TrailStep, player = view.viewer) => view.players.some(p => p.player === player && p.status === 'left');
const from = (path: readonly TrailStep[], step: TrailStep) => path.slice(Math.max(0, path.findIndex(s => s.cursor === step.cursor)));

/** The steps after the last one seen join the order. Steps with nothing to
 * show pass with the next moment; the viewer's own turn plays on the live
 * table unless the bots' turns before it are still showing. */
export function advance(state: Playback, trail: readonly TrailStep[], pacing: Pacing): Playback {
  const seen = trail.at(-1), at = state.seen ? trail.indexOf(state.seen) : -1;
  if (!seen || at < 0 || !seen.events) return live(seen);
  // Out of the game, the viewer sees what put them out, then the table as it is.
  if (left(state.seen!)) return state.moments.length ? { ...state, seen } : live(seen);
  const pace = scale(pacing.speed), moments = [...state.moments];
  let added = false;
  for (let i = at + 1; i < trail.length && !left(trail[i - 1]!); i++) {
    const step = trail[i]!, prev = trail[i - 1]!, before = prev.observation.view, { view } = step.observation, events = step.events ?? [];
    const theirs = view.turn_owner !== view.viewer;
    const add = (kind: Moment['kind'], ms: number, kept = false, shown = settled(prev, step)) => {
      added = true;
      moments.push({ key: `${step.cursor}:${kind}`, kind, step: shown, ms: ms * pace, kept });
    };
    const onViewer = (at: typeof view) => at.combat.filter(c => c.defender === view.viewer).length;
    const departed = events.filter(e => e.kind === 'departed');
    if (theirs && view.combat.length && events.some(e => e.kind === 'attackers_declared')) {
      const count = onViewer(view);
      if (count) add('art', 0, true, prev);
      add('attack', count ? Math.min(1600, 1000 + 150 * (count - 1)) : 650, count > 0);
    } else if (theirs && before.combat.length && before.turn.step !== view.turn.step
      && (view.turn.step === 'first_strike_damage' || view.turn.step === 'combat_damage')) {
      add('damage', 210, onViewer(before) > 0);
    } else if (departed.length && (theirs || moments.length)) {
      add('stack', departed.reduce((ms, e) => ms + (e.outcome.result === 'countered' || e.outcome.result === 'fizzled' ? 650 : 0)
        + (pacing.reduced ? 0 : pacing.opened?.has(e.handle) ? 450 : firstSpellMs), !pacing.reduced && rolled(before, view) ? ROLL_MS / 2 : 0));
    } else if (events.some(e => e.kind === 'blockers_declared')) {
      const last = moments.at(-1);
      if (last?.kind === 'attack' && last.step.observation.view.turn.number === view.turn.number) moments[moments.length - 1] = { ...last, step };
    }
  }
  const path = [...state.moments.length ? state.path : [state.seen!], ...trail.slice(at + 1)];
  if (!moments.length) return live(seen, path);
  const { now } = pacing;
  return settle({ seen, path, moments, until: 0, since: state.moments.length ? state.since : now,
    arrived: added ? now : state.arrived, extra: added ? 0 : state.extra }, pacing);
}

/** The step as its moment shows it: a player it puts out is still at the
 * table, with the life it leaves them, until the moment is over. */
function settled(prev: TrailStep, step: TrailStep): TrailStep {
  const before = prev.observation.view, { view } = step.observation;
  if (!view.players.some(p => p.status === 'left' && !left(prev, p.player))) return step;
  const life = new Map(view.players.map(p => [p.player, p.life]));
  return { ...step, observation: { ...prev.observation, combat_forecast: [], decision: null, decision_context: null,
    view: { ...before, turn: view.turn, players: before.players.map(p => ({ ...p, life: life.get(p.player) ?? p.life })) } } };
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
  // The viewer's own turn still plays from its start, such as its draw.
  const { seen } = state, view = seen?.observation.view;
  const own = view?.turn_owner === view?.viewer ? path.findLastIndex(s => s.observation.view.turn.number !== view?.turn.number) : -1;
  return live(seen, own < 0 ? undefined : path.slice(own));
}

/** Time for each moment within `budget`. Resolutions give way before
 * combat and older ones before newer, each in turn to under half, then to a
 * glimpse, then altogether. */
export function pace(moments: readonly Moment[], budget: number): number[] {
  const times = moments.map(m => m.ms), shared = moments.flatMap((m, i) => m.kept ? [] : [i]);
  const order = [...shared.filter(i => moments[i]!.kind === 'stack'), ...shared.filter(i => moments[i]!.kind !== 'stack')];
  let over = shared.reduce((sum, i) => sum + times[i]!, 0) - budget;
  for (const part of [.45, .2, 0]) for (const i of order) {
    if (over <= 0) return times;
    const cut = part ? Math.min(over, Math.max(0, times[i]! - moments[i]!.ms * part)) : times[i]!;
    times[i]! -= cut;
    over -= cut;
  }
  return times;
}

/** The live table shows the attack that is next to show, as when blocks are asked for. */
export function showsAttack({ seen, moments }: Playback): boolean {
  const attack = moments.at(-1), view = seen?.observation.view;
  return attack?.kind === 'attack' && moments.every(m => m === attack || m.kind === 'art')
    && !!view?.combat.length && attack.step.observation.view.turn.number === view.turn.number;
}
