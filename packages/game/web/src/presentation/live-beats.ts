import { seatName } from './seat-names.ts';
import type { VisibleTableEvent } from '@multiverse/game-server-sdk';
import type { PlayAmount, PlayBadge, PlayCard, PlayStackDot } from '@multiverse/game-ui';
import { seatHandle, type View } from './live-printings.ts';

type Zone = Extract<VisibleTableEvent, { kind: 'moved' }>['to'];
type Counter = Extract<VisibleTableEvent, { kind: 'counters_changed' }>['counter'];
type Outcome = Extract<VisibleTableEvent, { kind: 'departed' }>['outcome']['result'];

/** What lands as a beat ends, straight from the published events. */
export type BeatLanding =
  | { readonly kind: 'appear'; readonly id: string; readonly creator?: number; readonly previous?: string }
  | { readonly kind: 'counter'; readonly object: string | null; readonly player: number | null; readonly delta: number; readonly counter: Counter }
  | { readonly kind: 'drawn'; readonly player: number; readonly count: number }
  | { readonly kind: 'hand'; readonly player: number; readonly delta: number; readonly id?: string }
  | { readonly kind: 'life'; readonly player: number; readonly delta: number }
  /** `as`: the card it becomes there, in a pile everyone sees. */
  | { readonly kind: 'left'; readonly id: string; readonly to: Zone; readonly as?: string };

/** One resolution (or a run of passes, or effects with no resolution) as
 * the live stack replays it (design E). The client works out nothing: every
 * field is a published event or view, in the published order. */
export interface StackBeat {
  readonly key: string;
  readonly cursor: string;
  /** The stack while it plays, bottom first. */
  readonly stack: readonly PlayCard[];
  /** The object on top as it starts: the one the seats passed on. */
  readonly top: string | null;
  /** It opens with an object the table has not shown yet: that arrives first. */
  readonly arrives: boolean;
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
  /** A coin or die decided it: nothing lands before the table has told the result. */
  readonly rollId?: number;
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
    return open = { cursor: key, key: `${key}:${beats.length}`, handle, stack: [...cur], top: cur.at(-1)?.id ?? null, arrives: false, after: [...cur], settled: [], passed, fills, holder,
      departing: null, lands: [], own: seat === seatHandle(viewer), passes: false };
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
    if (e.destination?.zone === 'hand') beat.lands.push({ kind: 'hand', player: e.destination.owner, delta: 1 });
  };
  const land = (landing: BeatLanding) => (open ?? start(null, [])).lands.push(landing);
  /** Core draws one card at a time (CR 121.2): a beat's draws are one total for each player. */
  const draw = (player: number, count: number) => {
    const lands = (open ?? start(null, [])).lands, at = lands.findIndex((l) => l.kind === 'drawn' && l.player === player), prior = lands[at];
    if (prior?.kind === 'drawn') lands[at] = { ...prior, count: prior.count + count };
    else lands.push({ kind: 'drawn', player, count });
  };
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
        if (e.to.zone === 'battlefield' && e.successor) land({ kind: 'appear', id: e.successor, ...(e.previous ? { previous: e.previous } : {}) });
        else if (e.from.zone === 'battlefield' && e.previous) land({ kind: 'left', id: e.previous, to: e.to, ...(e.successor ? { as: e.successor } : {}) });
        if (e.from.zone === 'hand') land({ kind: 'hand', player: e.from.owner, delta: -1 });
        if (e.to.zone === 'hand') land({ kind: 'hand', player: e.to.owner, delta: 1,
          ...(e.to.owner === viewer && e.successor ? { id: e.successor } : {}) });
        break;
      case 'prepare_copy_created': break; // CR 723.3c: created in exile.
      case 'token_created': land({ kind: 'appear', id: e.object, creator: e.creator }); break;
      case 'counters_changed': land({ kind: 'counter', object: e.holder.entity === 'object' ? e.holder.object : null,
        player: e.holder.entity === 'player' ? e.holder.player : null, delta: quantity(e.current) - quantity(e.previous), counter: e.counter }); break;
      case 'drawn': draw(e.player, quantity(e.count)); land({ kind: 'hand', player: e.player, delta: quantity(e.count) }); break;
      case 'life_changed': land({ kind: 'life', player: e.player, delta: quantity(e.current) - quantity(e.previous) }); break;
    }
  }
  for (const later of deferred.splice(0)) { close(); depart(later); }
  close();
  const rollId = newRoll(before.view, after.view);
  if (rollId !== undefined) beats.forEach((beat, i) => { beats[i] = { ...beat, rollId }; });
  // Pass dots only have a home while an object is on the stack.
  const now = after.view.passed ?? [];
  if (before.stack.length && !events.length && now.length > passed.length && before.stack.map((c) => c.id).join() === after.stack.map((c) => c.id).join()) {
    const was = before.view.passed ?? [];
    beats.push({ cursor: key, key: `${key}:passes`, stack: before.stack, top: before.stack.at(-1)?.id ?? null, arrives: false, after: after.stack, settled: after.stack, passed: was, fills: now.filter((p) => !was.includes(p)),
      holder: before.view.priority, departing: null, lands: [], own: false, passes: true });
  }
  return beats;
}

/** The last new result in this step. Dice and coins share a publication order. */
export function newRoll(before: View, after: View): number | undefined {
  const id = after.random_outcomes?.at(-1)?.id;
  return id !== undefined && id > (before.random_outcomes?.at(-1)?.id ?? -1) ? id : undefined;
}
/** Budget for a throw including the notice's fallback when frames stall. */
export const ROLL_MS = 2000;

/** The cards the queued beats have still to put where the view already has them. */
export const toLand = (queue: readonly StackBeat[]): ReadonlySet<string> => new Set(queue.flatMap((beat) =>
  beat.lands.flatMap((land) => land.kind === 'appear' ? [land.id] : land.kind === 'left' && land.as ? [land.as] : [])));

/** The queue with a step's beats after it. A seat whose published hand
 * changed by more or less than the step's beats land (a cast from a hidden
 * hand, or a move the viewer saw neither side of) lands the rest with the
 * step's beats, gains with its first and losses with its last (so a count
 * never dips below what it held), else with the last beat queued before the
 * step: never before the beats ahead of it have played. The viewer's own
 * hand shows its cards at once, so its count does too. */
export function enqueue(queue: readonly StackBeat[], before: View, after: View, beats: readonly StackBeat[]): StackBeat[] {
  const all = [...queue, ...beats];
  if (!all.length) return all;
  const rest = after.players.flatMap((p): Extract<BeatLanding, { kind: 'hand' }>[] => {
    if (p.player === after.viewer) return [];
    const sum = beats.reduce((n, b) => n + b.lands.reduce((m, l) => m + (l.kind === 'hand' && l.player === p.player ? l.delta : 0), 0), 0);
    const delta = p.hand_count - (before.players.find((q) => q.player === p.player)?.hand_count ?? p.hand_count - sum) - sum;
    return delta ? [{ kind: 'hand', player: p.player, delta }] : [];
  });
  const add = (at: number, lands: BeatLanding[]) => { if (lands.length) all[at] = { ...all[at]!, lands: [...all[at]!.lands, ...lands] }; };
  add(beats.length ? queue.length : all.length - 1, rest.filter((l) => l.delta > 0));
  add(all.length - 1, rest.filter((l) => l.delta < 0));
  return all;
}

/** Life and hand size a seat's queued landings have still to change. */
export interface Owed { readonly life: number; readonly hand: number }

/** What the queued beats have still to land, by seat handle; `landed`: the
 * first one already has. */
export function owedBy(queue: readonly StackBeat[], landed: boolean): ReadonlyMap<string, Owed> {
  const owed = new Map<string, Owed>();
  const add = (player: number, life: number, hand: number) => {
    const was = owed.get(seatHandle(player)) ?? { life: 0, hand: 0 };
    owed.set(seatHandle(player), { life: was.life + life, hand: was.hand + hand });
  };
  queue.forEach((beat, i) => {
    if (i === 0 && landed) return;
    for (const land of beat.lands) {
      if (land.kind === 'life') add(land.player, land.delta, 0);
      else if (land.kind === 'hand') add(land.player, 0, land.delta);
    }
  });
  return owed;
}

/** A seat chip as it read before what `owed` holds: life and its hand badge. */
export function heldSeat<T extends { readonly id?: string | undefined; readonly life: PlayAmount; readonly counters: readonly PlayBadge[] }>(seat: T, owed: ReadonlyMap<string, Owed>): T {
  const held = owed.get(seat.id ?? '');
  if (!held) return seat;
  const less = (value: PlayAmount, by: number): PlayAmount => typeof value === 'number' ? value - by : String(BigInt(value) - BigInt(by));
  return { ...seat, life: less(seat.life, held.life),
    counters: held.hand ? seat.counters.map((badge) => badge.key === 'hand' && badge.value !== undefined ? { ...badge, value: less(badge.value, held.hand) } : badge) : seat.counters };
}

/** The beats with `arrives` set where one opens on an object `shown` (the
 * stack on screen) or the beat before it did not hold. */
export function withArrivals(shown: readonly PlayCard[], beats: readonly StackBeat[]): StackBeat[] {
  let ids = new Set(shown.map((card) => card.id));
  return beats.map((beat) => {
    const arrives = beat.stack.some((card) => !ids.has(card.id));
    ids = new Set(beat.settled.map((card) => card.id));
    return arrives ? { ...beat, arrives } : beat;
  });
}

/** The stack header's dots: each live seat in priority order from the
 * active player (CR 117.3a, the engine's turn order), filled once it passed;
 * `hosted`: the viewer's pass was the host's, as they never saw the object. */
export function stackDots(view: Pick<View, 'live_turn_order' | 'active' | 'viewer' | 'priority'>, tones: ReadonlyMap<number, number>,
  passed: readonly number[], holder: number | null, hosted = false): PlayStackDot[] {
  const order = view.live_turn_order, at = view.active === null ? -1 : order.indexOf(view.active);
  const seats = at < 0 ? order : [...order.slice(at), ...order.slice(0, at)];
  return seats.map((player) => ({ seat: seatHandle(player), name: player === view.viewer ? 'You' : seatName(player),
    tone: player === view.viewer ? 0 : tones.get(player) ?? 0, passed: passed.includes(player), holding: holder === player,
    ...(hosted && player === view.viewer && passed.includes(player) ? { hosted } : {}) }));
}

/** Visible board results and net seat changes still to land when a new decision or game end
 * needs the current board immediately. Never replay an already landed beat. */
export function remainingLandings(queue: readonly StackBeat[], landed: boolean): BeatLanding[] {
  const life = new Map<number, number>(), draws = new Map<number, number>();
  const results = new Map<string, BeatLanding>();
  const departed = new Set<string>();
  for (const beat of landed ? queue.slice(1) : queue) {
    for (const item of beat.lands) {
      if (item.kind === 'appear') results.set(item.id, item);
      if (item.kind === 'left') {
        departed.add(item.id);
        // An arrival still waiting to land never appeared on the board.
        if (!results.delete(item.id)) results.set(item.id, item);
      }
      if (item.kind === 'counter') {
        const key = JSON.stringify([item.player, item.object, item.counter]);
        const prior = results.get(key);
        results.delete(key);
        results.set(key, { ...item, delta: item.delta + (prior?.kind === 'counter' ? prior.delta : 0) });
      }
      if (item.kind === 'life') life.set(item.player, (life.get(item.player) ?? 0) + item.delta);
      if (item.kind === 'drawn') draws.set(item.player, (draws.get(item.player) ?? 0) + item.count);
    }
  }
  return [
    // Bound board work on a long catch-up. Seat totals always get through.
    ...[...results.values()].filter(item => item.kind === 'counter' && item.player !== null),
    ...[...results.values()].filter(item => item.kind === 'appear' || item.kind === 'left' ||
      (item.kind === 'counter' && item.object !== null && !departed.has(item.object))).slice(-6),
    ...Array.from(life, ([player, delta]) => ({ kind: 'life' as const, player, delta })),
    ...Array.from(draws, ([player, count]) => ({ kind: 'drawn' as const, player, count })),
  ];
}

/** Resolution speed: Instant plays no beats. */
export type BeatSpeed = 'instant' | 'normal' | 'slow';

/** How long a new object travels to the stack. */
export const arrivalMs = (speed: BeatSpeed) => speed === 'instant' ? 0 : 320 * (speed === 'slow' ? 1.75 : 1);

/** Travel and landing are separate. Give simultaneous changes one shared
 * landing, with more time for visible results than hand bookkeeping.
 * Reduced motion keeps these times: each part shows as long, without moving. */
export function beatPhases(beat: StackBeat, speed: BeatSpeed) {
  const slow = speed === 'slow' ? 1.75 : 1;
  const major = beat.lands.some((l) => l.kind === 'life' || l.kind === 'left' || l.kind === 'counter');
  const landing = major ? 460 : beat.lands.some((l) => l.kind !== 'hand') ? 310 : 0;
  const fresh = beat.fills.filter((p) => !beat.passed.includes(p)).length;
  const tagged = beat.departing?.outcome === 'countered' || beat.departing?.outcome === 'fizzled';
  return {
    arrive: beat.arrives ? arrivalMs(speed) : 0,
    dot: beat.passes ? 200 : 80, dots: fresh,
    tag: tagged ? 650 * (speed === 'slow' ? 1.5 : 1) : 0,
    fly: beat.departing ? (beat.own ? 270 : 330) * slow : 0,
    land: landing * slow,
  };
}
export function beatLength(beat: StackBeat, speed: BeatSpeed): number {
  const p = beatPhases(beat, speed);
  return p.arrive + p.dot * p.dots + p.tag + p.fly + p.land;
}

/** Longest catch-up before the next decision, shared by stack and combat. */
export const maxCatchUp = (speed: BeatSpeed) => 3000 * (speed === 'slow' ? 1.75 : 1);

/** Nominal time for one unseen spell at Normal, before sharing the cap. */
export const firstSpellMs = 1500;
/** And for each further one, or one a bot casts on its own turn: its arrival, then time to read it. */
export const nextSpellMs = 600;

/** How long the queued beats may still play once a decision of the viewer's
 * is waiting, its controls held meanwhile. Objects the viewer had a decision
 * on (`seen`) were seen arriving: 250ms. Any other, passed by the host or the
 * bots in one go, was not: at speed, within 1.5s for the first such object
 * and 0.6s for each further one, at most 3s (Slow 1.75 times). A trigger's
 * whole beat at Normal (arrive 320, three host-pass dots 600, flight and
 * landing 580) is about 1.5s; 0.6s still shows a resolution's flight and
 * landing; 3s bounds a long chain. */
export function decisionBudget(queue: readonly StackBeat[], seen: ReadonlySet<string>, speed: BeatSpeed): number {
  const unseen = new Set(queue.flatMap((beat) => beat.top !== null && !seen.has(beat.top) ? [beat.top] : []));
  if (!unseen.size) return 250;
  const cap = Math.min(maxCatchUp(speed), (firstSpellMs + nextSpellMs * (unseen.size - 1)) * (speed === 'slow' ? 1.75 : 1));
  return Math.min(cap, queue.reduce((sum, beat) => sum + beatLength(beat, speed), 0));
}

/** The beats left can no longer show: less than a frame each before the
 * decision's deadline. Played anyway, they would redraw the table several
 * times each in one go and freeze the page. A few beats cost little, so they
 * play out and what they changed still shows. */
export const overdue = (queued: number, left: number): boolean => queued > 6 && left < queued * 16;
