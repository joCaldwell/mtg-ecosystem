import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import type { PlayCard, PlayStackDot } from '@multiverse/game-ui';
import { seatHandle, type View } from './live-play.ts';

type Zone = Extract<VisibleTableEvent, { kind: 'moved' }>['to'];
type Counter = Extract<VisibleTableEvent, { kind: 'counters_changed' }>['counter'];
type Outcome = Extract<VisibleTableEvent, { kind: 'departed' }>['outcome']['result'];

/** What lands as a beat ends, straight from the published events. */
export type BeatLanding =
  | { readonly kind: 'appear'; readonly id: string; readonly creator?: number }
  | { readonly kind: 'counter'; readonly object: string | null; readonly player: number | null; readonly delta: number; readonly counter: Counter }
  | { readonly kind: 'drawn'; readonly player: number; readonly count: number }
  | { readonly kind: 'life'; readonly player: number; readonly delta: number }
  | { readonly kind: 'left'; readonly id: string; readonly to: Zone };

/** One resolution (or a run of passes, or effects with no resolution) as
 * the live stack replays it (design E). The client works out nothing: every
 * field is a published event or view, in the published order. */
export interface StackBeat {
  readonly key: string;
  /** The stack while it plays, bottom first. */
  readonly stack: readonly PlayCard[];
  /** Once its object has gone, then once what it caused has landed (new
   * triggers drop in after deaths settle, CR 117.5). */
  readonly after: readonly PlayCard[];
  readonly settled: readonly PlayCard[];
  /** Dots filled when it starts, and those it fills (the closing passes). */
  readonly passed: readonly number[];
  readonly fills: readonly number[];
  readonly holder: number | null;
  readonly departing: { readonly id: string; readonly outcome: Outcome; readonly to: Zone | null; readonly successor: string | null } | null;
  readonly lands: readonly BeatLanding[];
  /** Its object's controller is the viewer: a shorter beat. */
  readonly own: boolean;
  /** Only passes: 200ms a dot. */
  readonly passes: boolean;
}

const quantity = (value: string) => Number(value);

/** One published step as beats: `before` and `after` are the stack zones of
 * the views on either side, `events` the step's ordered events. Objects put
 * on and taken off within the step show only where the views hold them. */
export function stepBeats(key: string, before: { readonly view: View; readonly stack: readonly PlayCard[] }, after: { readonly view: View; readonly stack: readonly PlayCard[] },
  events: readonly VisibleTableEvent[]): StackBeat[] {
  const beats: StackBeat[] = [];
  const viewer = after.view.viewer;
  let cur = [...before.stack];
  let passed: readonly number[] = before.view.passed ?? [];
  let holder: number | null = before.view.priority;
  type Draft = { -readonly [K in keyof StackBeat]: StackBeat[K] } & { handle: string | null; lands: BeatLanding[] };
  let open: Draft | null = null;
  const deferred: Extract<VisibleTableEvent, { kind: 'departed' }>[] = [];
  const controller = (id: string) => before.stack.find((card) => card.id === id)?.seat;
  const close = () => {
    if (!open) return;
    const { handle: _, ...beat } = open;
    beats.push({ ...beat, settled: [...cur] });
    open = null;
    passed = [];
    holder = null;
  };
  const start = (handle: string | null, fills: readonly number[]): Draft => {
    close();
    const seat = handle ? controller(handle) : undefined;
    return open = { key: `${key}:${beats.length}`, handle, stack: [...cur], after: [...cur], settled: [], passed, fills, holder, departing: null, lands: [],
      own: seat === seatHandle(viewer), passes: false };
  };
  const depart = (e: Extract<VisibleTableEvent, { kind: 'departed' }>) => {
    const beat = open && !open.departing && (open.handle === null || open.handle === e.handle) ? open : start(e.handle, []);
    beat.handle = e.handle;
    beat.own = controller(e.handle) === seatHandle(viewer);
    beat.departing = { id: e.handle, outcome: e.outcome.result, to: e.destination, successor: e.successor ?? null };
    if (e.outcome.result === 'countered' || e.outcome.result === 'fizzled') {
      const outcome = e.outcome.result;
      beat.stack = beat.stack.map((card) => card.id === e.handle && card.onStack ? { ...card, onStack: { ...card.onStack, outcome } } : card);
    }
    cur = cur.filter((card) => card.id !== e.handle);
    beat.after = [...cur];
    if (e.successor) beat.lands.push({ kind: 'appear', id: e.successor });
  };
  const land = (landing: BeatLanding) => (open ?? start(null, [])).lands.push(landing);
  for (const e of events) {
    switch (e.kind) {
      case 'pushed': {
        const card = after.stack.find((c) => c.id === e.handle);
        if (card && !cur.some((c) => c.id === card.id)) cur = [...cur, card];
        break;
      }
      case 'resolving': start(e.handle, e.passed); break;
      case 'departed':
        // A spell its resolving object takes off (a counter) goes once that
        // object has, as the new top.
        { const now = open as Draft | null;
          if (now && !now.departing && now.handle !== null && now.handle !== e.handle) { deferred.push(e); break; } }
        depart(e);
        for (const later of deferred.splice(0)) { close(); depart(later); }
        break;
      case 'moved':
        if (e.to.zone === 'battlefield' && e.successor) land({ kind: 'appear', id: e.successor });
        else if (e.from.zone === 'battlefield' && e.previous) land({ kind: 'left', id: e.previous, to: e.to });
        break;
      case 'token_created': land({ kind: 'appear', id: e.object, creator: e.creator }); break;
      case 'counters_changed': land({ kind: 'counter', object: e.holder.entity === 'object' ? e.holder.object : null,
        player: e.holder.entity === 'player' ? e.holder.player : null, delta: quantity(e.current) - quantity(e.previous), counter: e.counter }); break;
      case 'drawn': land({ kind: 'drawn', player: e.player, count: quantity(e.count) }); break;
      case 'life_changed': land({ kind: 'life', player: e.player, delta: quantity(e.current) - quantity(e.previous) }); break;
    }
  }
  for (const later of deferred.splice(0)) { close(); depart(later); }
  close();
  // A step that only passes: its new dots fill one by one.
  const now = after.view.passed ?? [];
  if (!events.length && now.length > passed.length && before.stack.map((c) => c.id).join() === after.stack.map((c) => c.id).join()) {
    const was = before.view.passed ?? [];
    beats.push({ key: `${key}:passes`, stack: before.stack, after: after.stack, settled: after.stack, passed: was, fills: now.filter((p) => !was.includes(p)),
      holder: before.view.priority, departing: null, lands: [], own: false, passes: true });
  }
  return beats;
}

/** The stack header's dots: each live seat in priority order from the
 * active player (CR 117.3a, the engine's turn order), filled once it passed. */
export function stackDots(view: Pick<View, 'live_turn_order' | 'active' | 'viewer' | 'priority'>, tones: ReadonlyMap<number, number>,
  passed: readonly number[], holder: number | null): PlayStackDot[] {
  const order = view.live_turn_order, at = view.active === null ? -1 : order.indexOf(view.active);
  const seats = at < 0 ? order : [...order.slice(at), ...order.slice(0, at)];
  return seats.map((player) => ({ seat: seatHandle(player), name: player === view.viewer ? 'You' : `Seat ${player + 1}`,
    tone: player === view.viewer ? 0 : tones.get(player) ?? 0, passed: passed.includes(player), holding: holder === player }));
}

/** Resolution speed: Instant plays no beats. */
export type BeatSpeed = 'instant' | 'normal' | 'slow';

/** A beat's phases in ms at a speed (design E): dots 80ms apart (200 for a
 * run of host passes), an exception's tag 650ms (400 still with reduced
 * motion), the flight, then the landing. Opponents' beats about 700ms,
 * the viewer's 450. */
export function beatPhases(beat: StackBeat, speed: BeatSpeed, reduced: boolean) {
  const base = (beat.own ? 450 : 700) * (speed === 'slow' ? 1.75 : 1);
  const fresh = beat.fills.filter((p) => !beat.passed.includes(p)).length;
  const tagged = beat.departing?.outcome === 'countered' || beat.departing?.outcome === 'fizzled';
  return {
    dot: reduced ? 0 : beat.passes ? 200 : 80, dots: fresh,
    tag: tagged ? reduced ? 400 : 650 * (speed === 'slow' ? 1.5 : 1) : 0,
    fly: beat.departing && !reduced ? base * .45 : 0,
    land: beat.lands.length && !reduced ? base * .3 : 0,
  };
}
export function beatLength(beat: StackBeat, speed: BeatSpeed, reduced: boolean): number {
  const p = beatPhases(beat, speed, reduced);
  return p.dot * p.dots + p.tag + p.fly + p.land;
}
