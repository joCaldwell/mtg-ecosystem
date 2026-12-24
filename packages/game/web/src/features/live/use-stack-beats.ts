import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { decodeHandles, departStack, SLIDE, type PlayCard, type PlayStackDot } from '@multiverse/game-ui';
import type { TrailStep } from '../../session/read-state.ts';
import { beatLength, beatPhases, decisionBudget, enqueue, overdue, owedBy, remainingLandings, ROLL_MS, stackDots, stepBeats, toLand, withArrivals, type BeatLanding, type BeatSpeed, type Owed, type StackBeat } from '../../presentation/live-beats.ts';
import { seatHandle, type View } from '../../presentation/live-printings.ts';
import styles from './StackBeats.module.css';


export function useSkipBeats(active: boolean, skip: () => void) {
  // Esc skips to now, unless something else took it first (an overlay
  // closing). It never takes Esc from what follows: a cast or payment
  // still backs out on the same press.
  useEffect(() => {
    if (!active) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || e.repeat
        || (e.target as Element)?.closest?.('input, textarea, [contenteditable], dialog, [role="menu"], [popover], [data-play-overlay]')) return;
      skip();
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [active]);
}

/** What the stack section shows while beats play: a stack and dots behind
 * the latest view, which everything else on the table already shows. */
interface Shown { readonly stack: readonly PlayCard[]; readonly passed: readonly number[]; readonly holder: number | null; readonly landed?: true }
/** `fresh`: the beats the last new view added, whose objects wait hidden;
 * `combatThrough`: number of beats to land as a displayed forecast clears;
 * `dropped`: that view cut the queue short (a gap, a resume or Instant). */
interface State { readonly seen: string | null; readonly queue: readonly StackBeat[]; readonly shown: Shown | null; readonly fresh: readonly StackBeat[]; readonly combatThrough?: number; readonly dropped?: true }

const NONE: ReadonlySet<string> = new Set();
const untagged = (stack: readonly PlayCard[]): readonly PlayCard[] => stack.map((card) => {
  if (!card.onStack?.outcome) return card;
  const { outcome: _, ...info } = card.onStack;
  return { ...card, onStack: info };
});
const opening = (beat: StackBeat): Shown => ({ stack: untagged(beat.stack), passed: beat.passed, holder: beat.holder });
const reducedMotion = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Replays the published events of each new view on the live stack (design
 * E): the dots fill, an exception's tag holds, the top flies to where it
 * went and what it did lands. Cosmetic only: the table, the bar and every
 * input already follow the latest view; only the stack section and its
 * dots lag while a beat plays, and the board's new objects wait hidden for
 * their landing. A decision of the viewer's holds its controls while what
 * is left plays within `decisionBudget`. Esc or `skip` goes to now. */
export function useStackBeats({ scope, board, manualRevision, trail, stackAt, view, tones, speed, finished, atOnce, onStackIdle, until, yours, objects, played }: {
  readonly scope: RefObject<HTMLElement | null>;
  readonly board: string | null;
  /** Only explicit layout or seat changes retire old departure copies. */
  readonly manualRevision: number;
  readonly trail: readonly TrailStep[];
  /** The stack zone each committed view shows. */
  readonly stackAt: (step: TrailStep) => readonly PlayCard[] | null;
  readonly view: View;
  readonly tones: ReadonlyMap<number, number>;
  readonly speed: BeatSpeed;
  readonly finished: boolean;
  /** What the steps did lands in one go: combat, or bots' casts the row shows. */
  readonly atOnce: boolean;
  /** Release the next combat view once the displayed prefix has played. */
  readonly onStackIdle: (() => void) | undefined;
  readonly until: number | undefined;
  /** The viewer's open decision's key, or ''. */
  readonly yours: string;
  /** The hand card the viewer's own land play already shows on the board, or '': it lands once, not again. */
  readonly played: string;
  /** A table object by handle, for a token's name on a seat chip. */
  readonly objects: ReadonlyMap<string, PlayCard>;
}): {
  readonly playingView: TrailStep['observation'] | undefined;
  readonly stack: readonly PlayCard[] | null; readonly dots: readonly PlayStackDot[];
  /** A decision of the viewer's waits for the beats: its controls hold. */
  readonly hurried: boolean;
  readonly resultReady: boolean;
  /** The objects whose beats are still to play or playing. */
  readonly pending: ReadonlySet<string>;
  /** Cards on their way to where the view has them, such as a graveyard. */
  readonly landing: ReadonlySet<string>;
  /** To now, as Esc. */
  readonly skip: () => void;
  readonly skipRollThrough: number;
  readonly onRollLand: (id: number) => void;
  /** Life and hand changes still to land, by seat handle: the chips show the counts from before them. */
  readonly owed: ReadonlyMap<string, Owed>;
} {
  const last = trail.at(-1)?.cursor ?? null;
  const [state, setState] = useState<State>({ seen: last, queue: [], shown: null, fresh: [] });
  const fx = useRef<Effects | null>(null);
  const [flying, setFlying] = useState(NONE);
  fx.current ??= new Effects((id, active) => setFlying(was => {
    const next = new Set(was);
    if (active) next.add(id);
    else next.delete(id);
    return next;
  }));
  // A notice can be dropped during catch-up. Never depend on it indefinitely.
  const rollLimit = useRef(0);
  let now = state;
  if (last !== state.seen) {
    // Past what was dropped (`live-playback.ts`), only what follows the
    // trail's first step plays. A gap (a resume read) leaves nothing to:
    // the table snaps to it, and so does Instant.
    const found = trail.findIndex((step) => step.cursor === state.seen), from = Math.max(0, found), lost = found < 0;
    const snap = speed === 'instant' || (lost && trail.length < 2);
    const kept = lost ? [] : state.queue;
    if (lost && !snap && state.queue.length) fx.current.skip();
    // A step can resize a hand with no beat of its own (a cast from a hidden hand).
    let all: StackBeat[] = [...kept];
    // Only forecasts from the last displayed view were on screen. A page
    // can contain combat and several later spells affecting the same seat.
    const forecast = new Set(trail[from]?.observation.combat_forecast?.filter(row => row.result && !row.permanent).map(row => row.player));
    let combatThrough = 0;
    if (!snap) trail.slice(from + 1).forEach((step, i) => {
      const prev = trail[from + i]!, was = { view: prev.observation.view }, is = { view: step.observation.view };
      const news = (step.events?.length ?? 0) + (is.view.passed?.length ?? 0) > 0;
      const before = news ? stackAt(prev) : null, after = before && stackAt(step);
      const beats = before && after
        ? stepBeats(step.cursor, { ...was, stack: before }, { ...is, stack: after }, step.events ?? [])
          .map((b) => played ? { ...b, lands: b.lands.filter((l) => l.kind !== 'appear' || l.previous !== played) } : b) : [];
      for (const player of forecast) {
        const row = step.observation.combat_forecast?.find(row => row.player === player && !row.permanent);
        if (row?.result) continue;
        const hit = beats.findIndex(beat => beat.lands.some(land => land.kind === 'life' && land.player === player));
        // A row can lack its result while damage is being dealt. Once
        // gone, a fully blocked attack must not claim a later spell.
        if (!row || hit >= 0) forecast.delete(player);
        if (hit >= 0) combatThrough = Math.max(combatThrough, all.length + hit + 1);
      }
      all = enqueue(all, was.view, is.view, beats);
    });
    const queued = all.slice(0, kept.length), beats = all.slice(kept.length);
    const onScreen = kept.at(-1)?.settled ?? (trail[from] ? stackAt(trail[from]) : null) ?? [];
    const arriving = withArrivals(onScreen, beats);
    if (arriving.some((beat) => beat.rollId !== undefined)) rollLimit.current = performance.now() + ROLL_MS + 310;
    // What leaves the board is gone once this view commits: keep a copy now.
    if (arriving.length && scope.current) fx.current.capture(scope.current, arriving);
    now = snap ? { seen: last, queue: [], shown: null, fresh: [], ...(state.queue.length ? { dropped: true as const } : {}) }
      : { seen: last, queue: [...queued, ...arriving], shown: (kept.length ? state.shown : null) ?? (arriving[0] ? opening(arriving[0]) : null), fresh: arriving, combatThrough };
    setState(now);
  }
  // New objects wait hidden for their landing, from the first paint.
  const pending = now.queue.length;
  useLayoutEffect(() => {
    if (now.dropped) fx.current!.skip();
    else if (scope.current && now.fresh.length) fx.current!.hide(scope.current, now.fresh, view.viewer);
  }, [now.seen]);
  const previousBoard = useRef({ board, manualRevision });
  useLayoutEffect(() => {
    if (board !== previousBoard.current.board && scope.current) {
      fx.current!.moveBoard(scope.current, now.queue.slice(now.shown?.landed ? 1 : 0), manualRevision !== previousBoard.current.manualRevision);
    }
    previousBoard.current = { board, manualRevision };
  }, [board, manualRevision]);
  const current = { view, speed, objects, queue: now.queue, landed: !!now.shown?.landed };
  const latest = useRef(current);
  latest.current = current;
  // Skipping to the board result must settle its throw on the same paint.
  const skipRollThrough = useRef(-1);
  const toNow = useRef((finish: boolean) => {
    skipRollThrough.current = latest.current.view.random_outcomes?.at(-1)?.id ?? -1;
    fx.current!.skip(finish);
    setState((s) => ({ seen: s.seen, queue: [], shown: null, fresh: [] }));
  }).current;
  // Instant chosen mid-queue: to now.
  useEffect(() => { if (speed === 'instant') toNow(true); }, [speed]);
  // Objects on top while the viewer had a decision: they saw those arrive.
  const seen = useRef(new Set<string>());
  const onTop = view.stack.at(-1), topId = onTop?.handle ?? onTop?.spell;
  if (yours && topId) seen.current.add(topId);
  // A decision of the viewer's: what is left plays within its budget.
  const deadline = useRef<number | null>(null);
  const asked = useRef(yours);
  if (yours !== asked.current) {
    asked.current = yours;
    deadline.current = yours && pending
      ? performance.now() + decisionBudget(now.queue, seen.current, speed) : null;
    // A result to come is worth the wait.
    if (deadline.current !== null && now.queue.some((beat) => beat.rollId !== undefined)) deadline.current = Math.max(deadline.current, rollLimit.current);
  }
  if (!pending) deadline.current = null;
  else if (onStackIdle && until !== undefined) deadline.current = until;
  useLayoutEffect(() => { if (!pending) onStackIdle?.(); }, [pending, onStackIdle]);
  // Skipped while its beats still play: they go to now too.
  const held = useRef({ last, stack: !!onStackIdle });
  useLayoutEffect(() => {
    if (held.current.stack && !onStackIdle && held.current.last === last && pending) toNow(true);
    held.current = { last, stack: !!onStackIdle };
  }, [last, onStackIdle]);
  // The phase already waiting ends now; the rest is paced to the deadline.
  useEffect(() => { if (yours && deadline.current !== null) fx.current!.hurry(); }, [yours]);
  const playing = now.queue[0]?.key;
  // The controls and the final board must describe the live view. Collapse
  // outstanding results together instead of erasing them like a manual skip.
  const catchUp = (root: HTMLElement, count = latest.current.queue.length) => {
    const { queue, landed, view, objects } = latest.current;
    const through = queue.slice(0, count), rest = queue.slice(count);
    const lands = remainingLandings(through, landed);
    const reduced = reducedMotion();
    // The row marks its own.
    const tagged = through.findLast(({ departing, own }, i) => (i > 0 || !landed) && (own || !atOnce)
      && (departing?.outcome === 'countered' || departing?.outcome === 'fizzled'));
    if (tagged) fx.current!.outcome(root, tagged, beatPhases(tagged, latest.current.speed).tag);
    fx.current!.land(root, lands, view.viewer, objects, 310, reduced, true);
    if (!rest.length) return toNow(false);
    fx.current!.release(through);
    setState(s => s.queue === queue ? { seen: s.seen, queue: rest, shown: opening(rest[0]!), fresh: [] } : s);
  };
  const first = now.queue[0];
  const incoming = view.combat.some(c => c.defender === view.viewer);
  useLayoutEffect(() => { if (incoming) fx.current!.clearLife(); }, [incoming, view.turn.number]);
  const behind = !!yours && !!topId && !!first && ![first.stack, first.after, first.settled].some((cards) => cards.some((card) => card.id === topId));
  // Damage replaces its forecast in the same paint. Keep any later
  // spells queued unless a decision or the end needs the whole board.
  const settle = atOnce && (!onStackIdle || !now.queue.some(b => b.departing || b.top));
  const immediate = finished || behind || settle ? pending : now.combatThrough ?? 0;
  useLayoutEffect(() => {
    if (!playing || !immediate || speed === 'instant') return;
    const root = scope.current?.querySelector<HTMLElement>('[data-play-table]');
    if (root) catchUp(root, immediate);
    else toNow(true);
  }, [playing, immediate, speed]);
  useEffect(() => {
    const beat = latest.current.queue[0], root = scope.current?.querySelector<HTMLElement>('[data-play-table]');
    if (!beat || !root || immediate) return;
    const run = fx.current!.start();
    const show = (shown: Partial<Shown>) => setState((s) => s.queue[0]?.key === beat.key ? { ...s, shown: { ...s.shown ?? opening(beat), ...shown } } : s);
    const reduced = reducedMotion();
    const phases = beatPhases(beat, latest.current.speed);
    // Above three resolutions queued, twice as fast; a decision of the
    // viewer's fits what is left in its deadline.
    let spent = 0;
    const duration = (ms: number) => {
      const { queue, speed: pace } = latest.current;
      let k = queue.filter((b) => b.departing).length > 3 ? .5 : 1;
      if (deadline.current !== null) {
        const left = queue.reduce((sum, b) => sum + beatLength(b, pace), 0) - spent;
        k = Math.min(k, Math.max(0, deadline.current - performance.now()) / Math.max(1, left));
      }
      spent += ms;
      return ms * k;
    };
    const wait = async (ms: number) => {
      await run.wait(ms);
      if (deadline.current === null || !overdue(latest.current.queue.length, deadline.current - performance.now())) return;
      // What already landed finishes showing.
      catchUp(root);
      await run.wait(0);
    };
    void (async () => {
      // The arriving object slides onto the stack (PlayStack) first.
      await wait(duration(phases.arrive));
      const filled = [...beat.passed];
      for (const player of beat.fills) {
        if (filled.includes(player)) continue;
        await wait(duration(phases.dot));
        filled.push(player);
        show({ passed: [...filled] });
      }
      if (phases.tag) {
        const hold = duration(phases.tag);
        // Only the drawer can label its top card. A result that would
        // flash by gets its own lifetime, independent of the next input.
        const inline = hold === phases.tag && beat.top === beat.departing?.id && root.querySelector('[data-play-stack]');
        const decision = asked.current;
        if (inline) show({ stack: beat.stack });
        else fx.current!.outcome(root, beat, phases.tag);
        await wait(hold);
        // A decision can also hurry a tag already on screen.
        if (inline && asked.current && asked.current !== decision) {
          show({ stack: untagged(beat.stack) });
          fx.current!.outcome(root, beat, phases.tag);
        }
      }
      const fly = duration(phases.fly);
      const fading = beat.departing && fly > 1 ? run.depart(root, beat, fly) : null;
      // Without motion it stays as long, then goes.
      const stays = fading || reduced;
      if (!stays) show({ stack: beat.after, holder: null });
      await wait(fly);
      if (stays) show({ stack: beat.after, holder: null });
      if (fading) {
        // Gone with the commit; a row still listed shows again.
        requestAnimationFrame(() => requestAnimationFrame(() => fading.cancel()));
      }
      if (!reduced && beat.rollId !== undefined && beat.rollId > fx.current!.told) {
        run.roll = beat.rollId;
        await wait(Math.min(rollLimit.current, deadline.current ?? Infinity) - performance.now());
        run.roll = null;
      }
      const land = duration(phases.land);
      if (latest.current.queue[0]?.key !== beat.key) return;
      latest.current.landed = true;
      run.land(root, beat.lands, latest.current.view.viewer, latest.current.objects, Math.max(land, 280), reduced);
      show({ stack: beat.settled, landed: true });
      await wait(land);
      run.done();
      setState((s) => s.queue[0]?.key === beat.key ? { ...s, queue: s.queue.slice(1), shown: s.queue[1] ? opening(s.queue[1]) : null } : s);
    })();
    return () => run.stop();
  }, [playing]);
  const skip = () => toNow(true);
  // Catch-up empties the queue as the last damage starts to show.
  // Keep the board visible until those effects finish or the player skips.
  const [resultReady, setResultReady] = useState(false);
  useLayoutEffect(() => {
    if (!finished || pending) { setResultReady(false); return; }
    return fx.current!.whenIdle(() => setResultReady(true));
  }, [finished, pending]);
  useSkipBeats(!!playing || (finished && !resultReady), skip);
  useEffect(() => () => fx.current?.skip(), []);
  const shown = now.shown;
  const owed = useMemo(() => owedBy(now.queue, !!shown?.landed), [now.queue, shown?.landed]);
  const landing = useMemo(() => now.queue.length ? new Set([...flying, ...toLand(now.queue)]) : flying, [now.queue, flying]);
  useLayoutEffect(() => fx.current!.retire(landing), [landing]);
  const pendingIds = useMemo(() => new Set(now.queue.flatMap((beat) => beat.top === null ? [] : [beat.top])), [now.queue]);
  // The viewer's filled dot on an object they never saw is the host's pass:
  // while a beat plays, the object its dots are for.
  const top = playing ? now.queue[0]!.top : topId;
  // The segment ends just before combat, often several steps ahead
  // of the spell on screen. Use the host forecast from the same beat as life.
  const at = onStackIdle && first ? trail.findIndex(s => s.cursor === first.cursor) : -1;
  const playingView = at > 0 ? trail[shown?.landed ? at : at - 1]?.observation : undefined;
  return {
    skipRollThrough: speed === 'instant' ? Infinity : skipRollThrough.current,
    resultReady, playingView, owed, skip, onRollLand: id => fx.current!.tell(id), pending: pendingIds, landing,
    stack: playing && shown ? shown.stack : null,
    dots: stackDots(view, tones, playing && shown ? shown.passed : view.passed ?? [], playing && shown ? shown.holder : view.priority, !!top && !seen.current.has(top)),
    hurried: !!playing && deadline.current !== null,
  };
}

/** A board object's element, or the grouped slot it is one of, never its name in an open list. */
function boardElement(root: ParentNode, id: string): HTMLElement | null {
  const layout = root.querySelector('[data-play-layout]') ?? root;
  const own = layout.querySelector<HTMLElement>(`[data-play-id="${CSS.escape(id)}"]:not([data-play-popup] *)`);
  if (own) return own;
  const slot = [...layout.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]')].find((s) => decodeHandles(s.dataset.playIds).includes(id));
  return slot?.querySelector<HTMLElement>('[data-play-card]') ?? slot ?? null;
}
const seatChip = (root: ParentNode, player: number) => root.querySelector<HTMLElement>(`[data-play-seat="${CSS.escape(seatHandle(player))}"]`);
const visible = (element: Element | null | undefined) => {
  const box = element?.getBoundingClientRect();
  return box && box.width > 0 ? box : null;
};
type Zone = Extract<BeatLanding, { kind: 'left' }>['to'];
/** Where something going to `to` lands on screen: its pile on the shown
 * board, the hand, else its owner's seat chip. */
function zoneBox(root: ParentNode, to: Zone, owner: number, viewer: number): DOMRect | null {
  const pile = (name: string) => visible(root.querySelector(`[data-play-pile="${CSS.escape(owner === viewer ? name : `${seatHandle(owner)}:${name}`)}"]`));
  const box = to.zone === 'graveyard' || to.zone === 'library' || to.zone === 'exile' ? pile(to.zone)
    : to.zone === 'hand' && owner === viewer ? visible(root.querySelector('[data-play-hand]')) : null;
  return box ?? visible(seatChip(root, owner));
}
const playerOf = (seat: string | undefined) => seat?.startsWith('seat:') ? Number(seat.slice(5)) : null;

/** The beats' marks on the board: copies that fly in a layer over the
 * table, new objects held hidden until they land, pulses and floats. Only
 * transform and opacity animate. */
class Effects {
  private readonly flight: (id: string, active: boolean) => void;
  private arrived = new Map<string, HTMLElement>();
  constructor(flight: Effects['flight']) { this.flight = flight; }
  private animations = new Set<Animation>();
  private idle: (() => void) | null = null;
  whenIdle(done: () => void) {
    if (!this.animations.size) return done();
    this.idle = done;
    return () => { this.idle = null; };
  }
  private life = new Set<Animation>();
  clearLife() { for (const animation of this.life) animation.finish(); }
  private hidden = new Map<string, { animations: Animation[]; elements: HTMLElement[] }>();
  private captured = new Map<string, { node: HTMLElement; box: DOMRect; lane: Element | null }>();
  private slides = new Map<Animation, Set<HTMLElement>>();
  private hand = new Set<string>();
  private runs = new Set<Run>();
  private result: { key: string; animation: Animation } | null = null;

  /** Copies of what leaves the board and the hand's cards, before the view commits. */
  capture(scope: HTMLElement, beats: readonly StackBeat[]) {
    const root = scope.querySelector<HTMLElement>('[data-play-table]');
    if (!root) return;
    for (const beat of beats) for (const landing of beat.lands) {
      if (landing.kind !== 'left' || this.captured.has(landing.id)) continue;
      const element = boardElement(root, landing.id), box = visible(element);
      if (!element || !box) continue;
      const node = copy(element);
      node.inert = true;
      if (element.parentElement?.dataset.size === 'tucked') node.style.zIndex = '-1';
      this.captured.set(landing.id, { node, box, lane: element.closest('[data-play-lane]') });
    }
    this.hand = new Set([...root.querySelectorAll<HTMLElement>('[data-play-hand] [data-play-id]')].map((card) => card.dataset.playId!));
  }

  /** Automatic focus can change on the very commit that takes a card
   * away. Keep its departure, rebinding arrivals without restarting a beat. */
  moveBoard(scope: HTMLElement, queue: readonly StackBeat[], manual: boolean) {
    if (manual) {
      for (const node of scope.querySelectorAll(`[data-beat-layer] > .${styles.ghost}`)) node.remove();
      this.captured.clear();
      this.resumeSlides();
    }
    for (const node of scope.querySelectorAll(`[data-beat-layer] > .${styles.ring}`)) node.remove();
    for (const [key, held] of this.hidden) if (!held.elements[0]?.isConnected) this.show(key);
    this.hide(scope, queue, null);
  }

  hide(scope: HTMLElement, queue: readonly StackBeat[], viewer: number | null) {
    const root = scope.querySelector<HTMLElement>('[data-play-table]');
    if (!root) return;
    const hold = (key: string, element: HTMLElement | null) => {
      if (!element || this.hidden.has(key)) return;
      // Bounded: whatever happens, it shows again within a minute.
      // A tucked card has its own timing. In that case move the host
      // face and its badges together, leaving nested slots independent.
      const elements = element.matches('[data-play-slot]') && element.querySelector('[data-play-slot]')
        ? [...element.querySelectorAll<HTMLElement>(':scope > :not([data-play-slot], [hidden])')] : [element];
      const hidden = { opacity: 0, visibility: 'hidden' };
      const animations = elements.map(el => el.animate([hidden, hidden], { duration: 60_000 }));
      this.hidden.set(key, { animations, elements });
    };
    const arrivals = new Set(queue.flatMap(b => b.lands.flatMap(l => l.kind === 'appear' ? [l.id] : [])));
    for (const beat of queue) for (const landing of beat.lands) {
      if (viewer === null && landing.kind !== 'appear') continue;
      if (landing.kind === 'left') {
        // The committed board no longer has this card. Keep its copy in
        // place from this paint until its own resolution takes it away.
        const kept = this.captured.get(landing.id);
        if (!kept) continue;
        this.place(root, kept.node, kept.box);
        // The lane has already re-centred. Hold its new slides at their
        // starting positions until the departing copies are out of the way.
        const lane = kept.lane;
        if (lane) for (const slide of lane.getAnimations({ subtree: true })) {
          if (slide.id !== SLIDE) continue;
          if (!this.slides.has(slide)) {
            slide.pause();
            this.slides.set(slide, new Set());
          }
          this.slides.get(slide)!.add(kept.node);
        }
      }
      if (landing.kind === 'appear') {
        const card = boardElement(root, landing.id);
        const slot = card?.closest<HTMLElement>('[data-play-slot]');
        // Move a pile once, and only when all of it just arrived.
        if (slot && (slot.dataset.playFirst !== landing.id
          || decodeHandles(slot.dataset.playIds).some(id => !arrivals.has(id)))) continue;
        hold(landing.id, slot ?? card);
      }
      if (landing.kind === 'hand' && landing.id) {
        hold(landing.id, root.querySelector<HTMLElement>(`[data-play-hand] [data-play-id="${CSS.escape(landing.id)}"]`));
      }
      if (landing.kind === 'drawn' && landing.player === viewer) {
        for (const card of root.querySelectorAll<HTMLElement>('[data-play-hand] [data-play-id]'))
          if (!this.hand.has(card.dataset.playId!)) hold(`drawn:${card.dataset.playId}`, card);
      }
    }
  }

  private show(key: string) {
    const held = this.hidden.get(key);
    held?.animations.forEach(animation => animation.cancel());
    this.hidden.delete(key);
    return held?.elements;
  }

  private layer(root: HTMLElement): HTMLElement {
    let layer = root.querySelector<HTMLElement>(':scope > [data-beat-layer]');
    if (!layer) {
      layer = root.ownerDocument.createElement('div');
      layer.className = styles.layer!;
      layer.dataset.beatLayer = '';
      layer.setAttribute('aria-hidden', 'true');
      root.append(layer);
    }
    return layer;
  }

  private play(element: Element, frames: Keyframe[], options: KeyframeAnimationOptions, then?: () => void) {
    return this.track(element.animate(frames, options), then);
  }

  /** An animation a skip finishes. */
  private track(animation: Animation, then?: () => void) {
    this.animations.add(animation);
    const end = () => {
      this.animations.delete(animation);
      then?.();
      if (!this.animations.size) this.idle?.();
    };
    animation.onfinish = end;
    animation.oncancel = end;
    return animation;
  }

  private place(root: HTMLElement, node: HTMLElement, from: DOMRect) {
    const frame = root.getBoundingClientRect();
    Object.assign(node.style, { left: `${from.left - frame.left}px`, top: `${from.top - frame.top}px`, width: `${from.width}px`, height: `${from.height}px` });
    node.classList.add(styles.ghost!);
    this.layer(root).append(node);
  }

  /** Retire the copy on the same paint that puts the card in its pile. */
  retire(landing: ReadonlySet<string>) {
    for (const [id, node] of this.arrived) if (!landing.has(id)) {
      node.remove();
      this.arrived.delete(id);
    }
    this.resumeSlides();
  }

  private resumeSlides(finish = false) {
    for (const [slide, copies] of this.slides) {
      if (!finish && [...copies].some(node => node.isConnected)) continue;
      if (slide.playState === 'paused') {
        if (finish) slide.finish();
        else slide.play();
      }
      this.slides.delete(slide);
    }
  }

  private fly(node: HTMLElement, from: DOMRect, to: DOMRect | null, ms: number, id?: string) {
    if (id) this.flight(id, true);
    const dx = to ? to.left + to.width / 2 - (from.left + from.width / 2) : 0, dy = to ? to.top + to.height / 2 - (from.top + from.height / 2) : 0;
    const scale = to ? Math.max(.2, Math.min(1, to.height / from.height)) : .6;
    this.play(node, [
      { transform: 'none', opacity: 1 },
      { transform: 'translateY(-9px) rotate(-3deg) scale(1.055)', opacity: 1, offset: .24 },
      { transform: `translate(${dx * .76}px, ${dy * .76 - 9}px) rotate(2deg) scale(${scale + .12})`, opacity: .94, offset: .72 },
      { transform: `translate(${dx}px, ${dy}px) scale(${scale})`, opacity: to ? .35 : 0 },
    ], { duration: ms, easing: 'cubic-bezier(.4, 0, .2, 1)', fill: 'forwards' }, () => {
      if (id) {
        this.arrived.set(id, node);
        this.flight(id, false);
      } else {
        node.remove();
        this.resumeSlides();
      }
    });
  }

  /** Hold the latest exception below the stack button even when a new decision replaces the stack. */
  outcome(root: HTMLElement, beat: StackBeat, ms: number) {
    const leaving = beat.departing;
    if (!leaving || this.result?.key === beat.key) return;
    const card = beat.stack.find(c => c.id === leaving.id);
    const button = visible(root.ownerDocument.querySelector('[data-play-stack-button]'));
    if (!card || !button) return;
    this.result?.animation.finish();
    const frame = root.getBoundingClientRect(), node = root.ownerDocument.createElement('span');
    const field = visible(root.querySelector('[data-play-field]')) ?? frame;
    const right = Math.min(button.right, field.right - 6);
    const label = leaving.outcome === 'countered' ? 'Countered' : 'Fizzled';
    node.className = styles.float!;
    node.textContent = `${label} · ${card.onStack?.name ?? card.face.name}`;
    Object.assign(node.style, {
      top: `${Math.max(button.bottom, field.top) - frame.top + 6}px`, right: `${frame.right - right}px`,
      maxWidth: `${right - frame.left}px`, transform: 'none', overflow: 'hidden', textOverflow: 'ellipsis',
    });
    this.layer(root).append(node);
    const animation = this.play(node, [{ opacity: 1 }, { opacity: 1, offset: ms / (ms + 150) }, { opacity: 0 }],
      { duration: ms + 150, fill: 'forwards' }, () => {
        node.remove();
        if (this.result?.key === beat.key) this.result = null;
      });
    this.result = { key: beat.key, animation };
  }

  /** A short line that rises from a seat chip's foot, as the bar covers what is
   * above the chip: "+2 cards · Treasure", "−3 life". */
  private float(root: HTMLElement, player: number, text: string, ms: number, reduced: boolean, lifeChange: boolean) {
    const chip = visible(seatChip(root, player));
    if (!chip) return;
    const frame = root.getBoundingClientRect(), node = root.ownerDocument.createElement('span');
    node.className = styles.float!;
    node.textContent = text;
    Object.assign(node.style, { left: `${chip.left + chip.width / 2 - frame.left}px`, top: `${chip.bottom - frame.top}px` });
    this.layer(root).append(node);
    const life = Math.min(1450, Math.max(ms * 3, 1000));
    const animation = this.play(node, reduced ? [{ opacity: 1 }, { opacity: 1, offset: .85 }, { opacity: 0 }]
      : [{ transform: 'translate(-50%, 0)', opacity: 0 }, { transform: 'translate(-50%, -.75rem)', opacity: 1, offset: .2 }, { transform: 'translate(-50%, -1.75rem)', opacity: 0 }],
    { duration: life, easing: 'ease-out', fill: 'forwards' }, () => { node.remove(); this.life.delete(animation); });
    if (lifeChange) this.life.add(animation);
  }

  start(): Run {
    const run = new Run(this);
    this.runs.add(run);
    return run;
  }
  finish(run: Run) { this.runs.delete(run); }
  told = -1;
  tell(id: number) {
    this.told = Math.max(this.told, id);
    for (const run of this.runs) if (run.roll === id) run.hurry();
  }
  /** A new decision can shorten travel, but cannot reveal a roll's effect. */
  hurry() { for (const run of this.runs) if (run.roll === null) run.hurry(); }

  /** The departing object leaves within its own area: in the drawer its row
   * fades in place, and the list holds (the caller shows what is left once
   * the returned fade ends, then cancels it), so no text slides under it;
   * while the stack is closed, its art leaves the bar's button as long. */
  depart(root: HTMLElement, beat: StackBeat, ms: number): Animation | null {
    const leaving = beat.departing!;
    const stack = root.querySelector('[data-play-stack]');
    if (!stack) for (const animation of departStack(root.ownerDocument, leaving.id, ms)) this.track(animation);
    const element = stack?.querySelector<HTMLElement>(`[data-play-slot][data-play-first="${CSS.escape(leaving.id)}"]`) ?? null;
    if (!element || !visible(element) || reducedMotion()) return null;
    return this.track(element.animate([{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'scale(.96)' }],
      { duration: ms, easing: 'cubic-bezier(.4, 0, .2, 1)', fill: 'forwards' }));
  }

  /** What the beat did lands: new objects appear with a ring, counters
   * pulse, draws fly from the library, chips say the rest. */
  land(root: HTMLElement, lands: readonly BeatLanding[], viewer: number, objects: ReadonlyMap<string, PlayCard>, ms: number, reduced: boolean, summary = false) {
    const floats = new Map<number, string[]>();
    const say = (player: number, text: string) => floats.set(player, [...floats.get(player) ?? [], text]);
    const span = Math.max(ms, 1);
    for (const landing of lands) {
      switch (landing.kind) {
        case 'hand':
          if (landing.id) this.show(landing.id);
          break;
        case 'appear': {
          const elements = this.show(landing.id);
          const box = visible(elements?.[0]);
          if (!elements || !box) {
            const name = objects.get(landing.id)?.face.name;
            if (!summary && landing.creator !== undefined && name && !boardElement(root, landing.id)) say(landing.creator, name);
            break;
          }
          if (reduced) break;
          // Individual transforms leave the card's tapped orientation intact.
          for (const element of elements) this.play(element, [
            { opacity: 0, translate: '0 -12px', rotate: '-3deg', scale: '1.07' },
            { opacity: 1, translate: '0 1px', rotate: '0deg', scale: '.986', offset: .72 },
            { opacity: 1, translate: '0 0', rotate: '0deg', scale: '1' },
          ], { duration: span, easing: 'ease-out' });
          const ring = root.ownerDocument.createElement('span'), frame = root.getBoundingClientRect();
          ring.className = styles.ring!;
          Object.assign(ring.style, { left: `${box.left - frame.left - 3}px`, top: `${box.top - frame.top - 3}px`, width: `${box.width + 6}px`, height: `${box.height + 6}px` });
          this.layer(root).append(ring);
          this.play(ring, [{ opacity: 1, transform: 'none' }, { opacity: 0, transform: 'scale(1.15)' }], { duration: Math.max(500, span * 2), easing: 'ease-out', fill: 'forwards' }, () => ring.remove());
          break;
        }
        case 'counter': {
          const signed = `${landing.delta > 0 ? '+' : '−'}${Math.abs(landing.delta)} ${landing.counter}`;
          if (landing.player !== null) { if (landing.delta) say(landing.player, signed); break; }
          const badges = landing.object ? boardElement(root, landing.object)?.closest('[data-play-slot]')?.querySelector('[data-play-badges]') : null;
          if (badges && !reduced) this.play(badges, [{ transform: 'scale(1.5)' }, { transform: 'none' }], { duration: 300, easing: 'ease-out' });
          break;
        }
        case 'drawn': {
          if (landing.player !== viewer) { say(landing.player, `+${landing.count} card${landing.count === 1 ? '' : 's'}`); break; }
          const library = visible(root.querySelector('[data-play-pile="library"]'));
          for (const card of root.querySelectorAll<HTMLElement>('[data-play-hand] [data-play-id]')) {
            if (!this.show(`drawn:${card.dataset.playId}`) || reduced) continue;
            const box = visible(card);
            if (!box || !library) continue;
            this.play(card, [{ transform: `translate(${library.left - box.left}px, ${library.top - box.top}px) scale(${library.height / box.height})`, transformOrigin: 'top left', opacity: .4 },
              { transform: 'none', transformOrigin: 'top left', opacity: 1 }], { duration: Math.max(200, span), easing: 'cubic-bezier(.2, .7, .3, 1)' });
          }
          break;
        }
        case 'life': {
          if (!landing.delta) break;
          say(landing.player, `${landing.delta > 0 ? '+' : '−'}${Math.abs(landing.delta)} life`);
          const total = seatChip(root, landing.player)?.querySelector('[data-play-life]');
          if (total && !reduced) this.play(total, [{ scale: '1' }, { scale: '1.13', offset: .26 }, { scale: '1' }],
            { duration: Math.max(420, span), easing: 'ease-out' });
          break;
        }
        case 'left': {
          const kept = this.captured.get(landing.id);
          this.captured.delete(landing.id);
          if (!kept) break;
          if (reduced) { kept.node.remove(); this.resumeSlides(); break; }
          const owner = 'owner' in landing.to ? landing.to.owner : playerOf(objects.get(landing.id)?.seat) ?? viewer;
          this.fly(kept.node, kept.box, zoneBox(root, landing.to, owner, viewer), Math.max(200, span), landing.as);
          break;
        }
      }
    }
    for (const [player, texts] of floats) this.float(root, player, texts.join(' · '), span, reduced,
      lands.some(l => l.kind === 'life' && l.player === player));
  }

  /** Release even the board changes omitted from the bounded summary.
   * Later beats still need their hidden arrivals and captured departures. */
  release(beats: readonly StackBeat[]) {
    for (const run of this.runs) run.stop();
    for (const beat of beats) for (const landing of beat.lands) {
      if ((landing.kind === 'appear' || landing.kind === 'hand') && landing.id) this.show(landing.id);
      if (landing.kind === 'left') {
        this.captured.get(landing.id)?.node.remove();
        this.captured.delete(landing.id);
      }
    }
    this.resumeSlides();
  }

  /** To now: every held object shows, and every flight ends unless it may `finish` by itself. */
  skip(finish = true) {
    for (const run of this.runs) run.stop();
    if (finish) for (const animation of [...this.animations]) animation.finish();
    for (const key of [...this.hidden.keys()]) this.show(key);
    for (const { node } of this.captured.values()) node.remove();
    this.captured.clear();
    this.resumeSlides(finish);
  }
}

/** One beat's timers, stopped together. */
class Run {
  private timers = new Map<ReturnType<typeof setTimeout>, () => void>();
  roll: number | null = null;
  private stopped = false;
  private readonly fx: Effects;
  constructor(fx: Effects) { this.fx = fx; }
  wait(ms: number): Promise<void> {
    if (this.stopped) return new Promise(() => {});
    if (ms < 1) return Promise.resolve();
    return new Promise((resolve) => { const t = setTimeout(() => { this.timers.delete(t); resolve(); }, ms); this.timers.set(t, resolve); });
  }
  private fade: Animation | null = null;
  /** The fade holds its end only while this beat runs: a stop shows the row again. */
  depart(...args: Parameters<Effects['depart']>) { return this.fade = this.stopped ? null : this.fx.depart(...args); }
  land(...args: Parameters<Effects['land']>) { if (!this.stopped) this.fx.land(...args); }
  done() { this.fx.finish(this); }
  hurry() {
    for (const [t, resolve] of this.timers) { clearTimeout(t); resolve(); }
    this.timers.clear();
  }
  stop() {
    this.stopped = true;
    this.fade?.cancel();
    for (const t of this.timers.keys()) clearTimeout(t);
    this.timers.clear();
    this.fx.finish(this);
  }
}

/** A copy of an element that keeps its seat colour outside its section. */
function copy(element: HTMLElement): HTMLElement {
  const node = element.cloneNode(true) as HTMLElement;
  const seat = getComputedStyle(element).getPropertyValue('--game-seat');
  if (seat) node.style.setProperty('--game-seat', seat);
  node.removeAttribute('id');
  for (const named of node.querySelectorAll('[id]')) named.removeAttribute('id');
  return node;
}
