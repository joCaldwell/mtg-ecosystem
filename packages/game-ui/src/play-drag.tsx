import { useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { usePlay } from './play-context.ts';
import { decodeHandles } from './play-groups.ts';
import type { PlayPlace } from './play-model.ts';
import styles from './play-drag.module.css';

/** What a drop target tells the drag (useDrop registers one per target). */
export interface DropTarget {
  readonly takes: (ids: readonly string[], stack: readonly string[] | null, x: number, y: number) => boolean;
  /** The pointer is over it; ordered targets place their gap. */
  readonly point: (x: number, y: number, ids: readonly string[]) => void;
  readonly leave: () => void;
  /** Drops the cards: whether the host answered with a menu, and an ordered target's place. */
  readonly drop: (ids: readonly string[], stack: readonly string[] | null, x: number, y: number) => { readonly menu: boolean; readonly before?: string | null };
  /** Cards dropped here rest inside it; a card or a seat sends them elsewhere. */
  readonly holds: boolean;
  /** A card: the lifted copy shrinks over it, so the card it goes onto shows. */
  readonly onto: boolean;
}

export type BeginDrag = (e: ReactPointerEvent<HTMLElement>, ids: readonly string[], stack?: readonly string[] | null) => void;
export type RegisterDrop = (element: HTMLElement, key: string, target: DropTarget) => () => void;

interface Session {
  readonly pointer: number; readonly touch: boolean; readonly source: HTMLElement;
  readonly x0: number; readonly y0: number; readonly ids: readonly string[]; readonly stack: readonly string[] | null;
  readonly t0: number; x: number; y: number; frame: number;
  lift?: { fly: HTMLElement; card: HTMLElement; dx: number; dy: number; w: number; h: number; dimmed: HTMLElement[] };
  over?: { key: string; target: DropTarget; element: HTMLElement } | undefined;
}

/** A released drag until its copy is down: `wait` keeps the drop's preview
 * (gap, lifted card) until the table shows the card moved, `show` aims the
 * copy once the table has dropped the preview, `fly` is the copy's move. */
interface Landing {
  readonly s: Session;
  /** The grabbed card, which the copy shows; the host may remake it under a new id (remade()). */
  id: string;
  /** Its element at release; the same element later means it has not moved. */
  readonly from: HTMLElement | null;
  /** Where it was dropped; none sends it home. */
  to: { readonly element: HTMLElement; readonly before: string | null | undefined; readonly holds: boolean; readonly known: ReadonlySet<string> } | undefined;
  /** Where the copy is headed: the release point, then the card's resting centre. */
  at: { x: number; y: number };
  phase: 'wait' | 'show' | 'fly';
  timer: ReturnType<typeof setTimeout> | undefined;
  /** The card the copy comes down on; hidden while it flies when it is the grabbed card itself. */
  card?: HTMLElement;
  motion?: Animation;
}

/** Movement before a press becomes a drag (CenterStage's DRAG_FROM); touch
 * keeps PlayCard's long-press slop, so a still press still opens the menu. */
const DRAG_FROM = 5, TOUCH_FROM = 10;
/** A still touch this long opens the card's menu (PlayCard) and starts no drag. */
export const LONG_PRESS_MS = 500;
const SETTLE_MS = 260, RETURN_MS = 300, LIFT_MS = 150, EASE = 'cubic-bezier(.2, .8, .25, 1)';
/** How long a drop keeps its preview for a host that has not yet moved the card; then it goes home. */
const WAIT_MS = 1200;
/** Pointer travel that wakes hover again after a release or a change under a still pointer (the card under it stays put). */
export const QUIET_FROM = 6;
/** The id of a lane's slides (PlayTable's useSlide), which a landing reads to their end. */
export const SLIDE = 'play-slide';
/** What the copy leaves behind: identity, focus, and the table's rings (it wears the lift's). */
const COPY_DROPS = ['id', 'tabindex', 'role', 'aria-label', 'aria-describedby', 'data-play-card', 'data-play-id', 'data-drag',
  'data-eligible', 'data-target', 'data-selected', 'data-current', 'data-candidate', 'data-quiet', 'data-suggested', 'data-asking', 'data-lit', 'data-counting',
  'data-drag-source', 'data-drag-landing'];
/** The custom properties a card's own layout reads, frozen on the fly. */
const SIZES = ['--game-w', '--game-h', '--game-card-radius', '--game-text-w'];

const still = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/** Whether pointer hover is held off under `element`: just after a drop,
 * until the pointer moves, and on the landed card until the pointer leaves it
 * (play-drag.tsx; CSS reads `[data-drag-quiet]`). */
export const dragQuiet = (element: Element) => element.closest('[data-drag-quiet]') !== null;

/** Card drags on the table, on pointer events: a card lifts after a small
 * movement and follows the pointer, the target under it lights and ordered
 * targets open their gap, and a release drops through the same adapter path
 * the targets always used. The drop's preview holds until the table shows
 * the card moved, then the lifted copy comes down on the card's own resting
 * pose (fan turn, size, tap) and the card replaces it in the same frame;
 * a refused drop, Esc or a lost pointer glides it home. */
export function useDragControl(root: { readonly current: HTMLElement | null }, { setDragging, setOver, hover }: {
  setDragging: (ids: readonly string[] | null, stack?: readonly string[] | null) => void;
  setOver: (key: string | null) => void;
  hover: (card: null, element: null) => void;
}) {
  const targets = useRef(new Map<HTMLElement, { key: string; target: DropTarget }>());
  const session = useRef<Session | null>(null);
  const landing = useRef<Landing | null>(null);
  /** The pointer moved on while a copy was still landing: hover wakes once it is down. */
  const woke = useRef(false);
  /** The card the last copy came down on: it lifts again only on a fresh pointer enter. */
  const rested = useRef<HTMLElement | null>(null);
  const deps = useRef({ setDragging, setOver, hover });
  deps.current = { setDragging, setOver, hover };

  const register = useCallback<RegisterDrop>((element, key, target) => {
    targets.current.set(element, { key, target });
    return () => { if (targets.current.get(element)?.target === target) targets.current.delete(element); };
  }, []);

  // Every commit of the table: the host's answer to a drop, then the
  // dropped preview, then any remount under the flying copy.
  useLayoutEffect(() => {
    const l = landing.current;
    if (!l) return;
    if (l.phase === 'wait') arrived(l);
    else if (l.phase === 'show') show(l);
    else {
      const card = target(l);
      if (card && card !== l.card) aim(l, card);
    }
  });
  useEffect(() => () => { if (landing.current) done(landing.current); }, []);

  const begin = useCallback<BeginDrag>((e, ids, stack = null) => {
    if (session.current || e.button !== 0 || !ids.length) return;
    const s: Session = { pointer: e.pointerId, touch: e.pointerType === 'touch', source: e.currentTarget,
      x0: e.clientX, y0: e.clientY, t0: performance.now(), x: e.clientX, y: e.clientY, ids, stack, frame: 0 };
    session.current = s;
    const win = s.source.ownerDocument.defaultView!;
    const mine = (ev: PointerEvent) => ev.pointerId === s.pointer && session.current === s;
    const move = (ev: PointerEvent) => {
      if (!mine(ev)) return;
      s.x = ev.clientX; s.y = ev.clientY;
      if (!s.lift && Math.hypot(s.x - s.x0, s.y - s.y0) < (s.touch ? TOUCH_FROM : DRAG_FROM)) return;
      // A long press has opened the menu instead.
      if (!s.lift && s.touch && performance.now() - s.t0 >= LONG_PRESS_MS) { end(false, false); return; }
      if (!s.lift) lift(s);
      if (!s.frame) s.frame = requestAnimationFrame(() => { s.frame = 0; track(s); });
    };
    const up = (ev: PointerEvent) => {
      if (!mine(ev)) return;
      // Drop where it is released, not where the last frame saw it.
      if (s.lift && ev.type === 'pointerup') { s.x = ev.clientX; s.y = ev.clientY; track(s); }
      end(ev.type === 'pointerup', true);
    };
    const key = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape' || !s.lift) return;
      ev.preventDefault();
      ev.stopPropagation();
      end(false, false);
    };
    const blur = () => end(false, false);
    // Touch captures implicitly to the touched child; only the source losing capture cancels.
    const lost = (ev: PointerEvent) => { if (mine(ev) && ev.target === s.source) end(false, false); };
    /** `up`: the pointer is up; otherwise its release is still to come. */
    const end = (release: boolean, up_: boolean) => {
      if (session.current !== s) return;
      session.current = null;
      cancelAnimationFrame(s.frame);
      win.removeEventListener('pointermove', move, true);
      win.removeEventListener('pointerup', up, true);
      win.removeEventListener('pointercancel', up, true);
      win.removeEventListener('keydown', key, true);
      win.removeEventListener('blur', blur);
      s.source.removeEventListener('lostpointercapture', lost);
      if (!s.lift) return;
      drop(s, release);
      // The release is no click on the card it started on.
      if (up_) swallowClick(win);
      else {
        const later = (ev: PointerEvent) => {
          if (ev.pointerId !== s.pointer) return;
          win.removeEventListener('pointerup', later, true);
          win.removeEventListener('pointerdown', later, true);
          if (ev.type === 'pointerup') swallowClick(win);
        };
        win.addEventListener('pointerup', later, true);
        win.addEventListener('pointerdown', later, true);
      }
    };
    win.addEventListener('pointermove', move, true);
    win.addEventListener('pointerup', up, true);
    win.addEventListener('pointercancel', up, true);
    win.addEventListener('keydown', key, true);
    win.addEventListener('blur', blur);
    s.source.addEventListener('lostpointercapture', lost);
  }, []);

  function lift(s: Session) {
    const { source } = s, doc = source.ownerDocument;
    // A new grab lands the last drop at once.
    if (landing.current) done(landing.current, true);
    try { source.setPointerCapture(s.pointer); } catch { /* the pointer already ended */ }
    // A press focused the card; a drag is no focus on it (its slot would stand while it lands).
    if (doc.activeElement === source && !source.matches(':focus-visible')) root.current?.focus({ preventScroll: true });
    deps.current.hover(null, null);
    deps.current.setDragging(s.ids, s.ids.length === 1 && s.stack && s.stack.length > 1 ? s.stack : null);
    const box = source.getBoundingClientRect(), w = source.offsetWidth || box.width, h = source.offsetHeight || box.height;
    const fly = doc.createElement('div');
    fly.className = styles.fly!;
    fly.setAttribute('aria-hidden', 'true');
    fly.inert = true;
    const sizes = getComputedStyle(source);
    for (const name of SIZES) { const value = sizes.getPropertyValue(name); if (value) fly.style.setProperty(name, value); }
    fly.style.inlineSize = `${w}px`;
    fly.style.blockSize = `${h}px`;
    const card = doc.createElement('div');
    card.className = styles.lift!;
    // A copy of what the table shows: a face-down or hidden card stays a back.
    const copy = source.cloneNode(true) as HTMLElement;
    for (const el of [copy, ...copy.querySelectorAll<HTMLElement>('*')]) {
      for (const name of COPY_DROPS) el.removeAttribute(name);
    }
    copy.classList.add(styles.copy!);
    card.append(copy);
    // Where it was grabbed, from its middle: it shrinks towards the pointer.
    card.style.setProperty('--game-grab-x', `${s.x0 - (box.left + box.width / 2)}px`);
    card.style.setProperty('--game-grab-y', `${s.y0 - (box.top + box.height / 2)}px`);
    if (s.ids.length > 1) {
      const count = doc.createElement('span');
      count.className = styles.count!;
      count.textContent = String(s.ids.length);
      card.append(count);
    }
    fly.append(card);
    (root.current ?? doc.body).append(fly);
    // In the top layer it rides over an open zone viewer too.
    if ('showPopover' in fly) { fly.popover = 'manual'; fly.showPopover(); }
    const dimmed = s.ids.flatMap((id) => [...(root.current?.querySelectorAll<HTMLElement>(`[data-play-card][data-play-id="${CSS.escape(id)}"]`) ?? [])]);
    if (!dimmed.includes(source)) dimmed.push(source);
    for (const el of dimmed) el.setAttribute('data-drag-source', '');
    s.lift = { fly, card, dx: s.x0 - (box.left + box.width / 2), dy: s.y0 - (box.top + box.height / 2), w, h, dimmed };
    if (!still()) card.animate([{ transform: 'none', boxShadow: 'none' }, {}], { duration: LIFT_MS, easing: EASE });
    track(s);
  }

  /** The copy follows the pointer from where it was grabbed; the target under it lights. */
  function track(s: Session) {
    const lifted = s.lift;
    if (!lifted) return;
    lifted.fly.style.transform = place(s.x - lifted.dx, s.y - lifted.dy, lifted);
    const doc = s.source.ownerDocument;
    let found: Session['over'];
    for (const element of doc.elementsFromPoint(s.x, s.y)) {
      const hit = targets.current.get(element as HTMLElement);
      if (hit && hit.target.takes(s.ids, s.stack, s.x, s.y)) { found = { ...hit, element: element as HTMLElement }; break; }
    }
    if (s.over && s.over.key !== found?.key) s.over.target.leave();
    if (s.over?.key !== found?.key) deps.current.setOver(found?.key ?? null);
    s.over = found;
    lifted.card.toggleAttribute('data-onto', !!found?.target.onto);
    found?.target.point(s.x, s.y, s.ids);
  }

  function drop(s: Session, release: boolean) {
    const { card } = s.lift!, over = s.over;
    // The copy holds the pose it was painted in, a lift still under way included.
    const painted = getComputedStyle(card);
    const [transform, shadow] = [painted.transform, painted.boxShadow];
    for (const a of card.getAnimations()) a.cancel();
    Object.assign(card.style, { transform, boxShadow: shadow });
    // Let go: the copy still in the top layer is no layer that takes the keys.
    s.lift!.fly.setAttribute('data-play-landing', '');
    quiet(s);
    const id = s.source.dataset.playId ?? s.ids[0]!;
    const l: Landing = { s, id, from: find(root.current, id), to: undefined, at: { x: s.x, y: s.y }, phase: 'show', timer: undefined };
    landing.current = l;
    if (release && over && over.target.takes(s.ids, s.stack, s.x, s.y)) {
      const { menu, before } = over.target.drop(s.ids, s.stack, s.x, s.y);
      // The host asks what the drop means: the copy fades where it fell.
      if (menu) { clear(l); fade(l); return; }
      l.to = { element: over.element, before, holds: over.target.holds, known: new Set(ids(root.current!)) };
      l.phase = 'wait';
      // The preview holds for the host's answer (a commit, arrived()), at most WAIT_MS.
      l.timer = setTimeout(() => { if (landing.current === l && l.phase === 'wait') { l.to = undefined; l.phase = 'show'; clear(l); } }, WAIT_MS);
      // No commit by the next frame: a drop back in its own place, a seat or card's answer, or a host still answering.
      requestAnimationFrame(() => { if (landing.current === l && l.phase === 'wait') arrived(l); });
      return;
    }
    clear(l);
  }

  /** The table committed while a drop waits: the card has moved, has left
   * the table's view, or stays where it was. */
  function arrived(l: Landing) {
    const to = l.to!, card = find(to.element, l.id) ?? find(root.current, l.id) ?? remade(l);
    const moved = card && (card !== l.from || (to.element.contains(card) && placed(card, to.element, to.before, l.s.ids)));
    if (moved) { l.phase = 'show'; clear(l); return; }
    // Gone from view, or sent to a seat or card: no preview to keep.
    if (!card || !to.holds) { clear(l); fade(l); }
  }

  /** The drop's preview is gone from the table: aim at where the card rests. */
  function show(l: Landing) {
    for (const el of l.s.lift!.dimmed) el.removeAttribute('data-drag-source');
    const card = target(l);
    if (card) aim(l, card); else fade(l);
  }

  /** Where the copy comes down: the moved card, or home. */
  function target(l: Landing) {
    const card = l.to ? (l.to.element.isConnected ? find(l.to.element, l.id) : null) ?? find(root.current, l.id) ?? remade(l) : find(root.current, l.id) ?? (l.s.source.isConnected ? l.s.source : null);
    const box = card?.getBoundingClientRect();
    return card && box!.width && box!.height ? card : null;
  }

  /** Flies the copy from the pose it shows now onto `card`'s resting pose. */
  function aim(l: Landing, card: HTMLElement) {
    const { fly, card: lifted, w, h } = l.s.lift!;
    // A card that joined a stack lands on the stack's top card, which stays shown.
    const own = card.dataset.playId === l.id || card === l.s.source;
    const rest = pose(card, own ? l.s.ids : null, root.current);
    // A remount with no pose yet: the copy keeps flying to the last one.
    if (!rest && l.motion) return;
    if (rest) l.at = rest;
    l.card?.removeAttribute('data-drag-landing');
    l.card = card;
    if (own) card.setAttribute('data-drag-landing', '');
    if (!rest || still()) { done(l); return; }
    // A re-aim starts from the pose shown, the follow offset (below) included.
    const shift = getComputedStyle(fly).translate, at = shift === 'none' ? '' : `translate(${shift.replace(' ', ', ')}) `;
    const [from, tilt, shadow] = [at + getComputedStyle(fly).transform, getComputedStyle(lifted).transform, getComputedStyle(lifted).boxShadow];
    fly.style.translate = '';
    l.motion?.cancel();
    for (const a of lifted.getAnimations()) a.cancel();
    const ms = l.to ? SETTLE_MS : RETURN_MS;
    lifted.animate([{ transform: tilt, boxShadow: shadow }, { transform: `rotate(${rest.turn}rad) scale(${rest.w / w}, ${rest.h / h})`, boxShadow: 'none' }],
      { duration: ms, easing: EASE, fill: 'forwards' });
    const motion = l.motion = fly.animate([{ transform: from }, { transform: place(rest.x, rest.y, { w, h }) }], { duration: ms, easing: EASE, fill: 'forwards' });
    l.phase = 'fly';
    // The row may still settle under it (a gap closing): the copy follows the
    // card, by as much of the way as it has flown, so it ends on it exactly.
    const follow = () => {
      if (l.motion !== motion || motion.playState !== 'running') return;
      const box = card.getBoundingClientRect(), p = motion.effect?.getComputedTiming().progress ?? 0;
      if (box.width) fly.style.translate = `${(box.x + box.width / 2 - rest.x) * p}px ${(box.y + box.height / 2 - rest.y) * p}px`;
      requestAnimationFrame(follow);
    };
    requestAnimationFrame(follow);
    // Finished animations resolve before the frame paints: the copy and the card swap at one pose.
    motion.finished.then(() => { if (l.motion === motion) done(l); }, () => {});
  }

  /** The card the host remade under a new id where it was dropped (a zone
   * change): the new one there nearest where the copy is headed. */
  function remade(l: Landing): HTMLElement | null {
    const to = l.to!, scope = to.element.isConnected ? to.element : root.current;
    // Within three card widths: farther is some other new card, and the copy fades instead.
    let best: { id: string; card: HTMLElement } | null = null, near = 3 * l.s.lift!.w;
    for (const id of scope ? ids(scope) : []) {
      const card = to.known.has(id) ? null : find(scope, id), box = card?.getBoundingClientRect();
      const d = box ? Math.hypot(box.x + box.width / 2 - l.at.x, box.y + box.height / 2 - l.at.y) : Infinity;
      if (card && d < near) { best = { id, card }; near = d; }
    }
    if (best) l.id = best.id;
    return best?.card ?? null;
  }

  /** The drop's preview leaves the table. A commit that changes nothing
   * runs no effect: the next frame shows the card where it is then. */
  function clear(l: Landing) {
    l.s.over?.target.leave();
    deps.current.setOver(null);
    deps.current.setDragging(null);
    requestAnimationFrame(() => { if (landing.current === l && l.phase === 'show') show(l); });
  }

  /** A fade where the copy fell: a menu, or a card the table does not show. */
  function fade(l: Landing) {
    const { fly, dimmed } = l.s.lift!;
    if (landing.current === l) end();
    clearTimeout(l.timer);
    for (const el of dimmed) el.removeAttribute('data-drag-source');
    if (still()) { fly.remove(); return; }
    const from = getComputedStyle(fly).transform;
    fly.animate([{ transform: from, opacity: 1 }, { transform: `${from} scale(.94)`, opacity: 0 }], { duration: SETTLE_MS, easing: EASE, fill: 'forwards' })
      .finished.then(() => fly.remove(), () => fly.remove());
  }

  /** The copy is down: the card shows in its place. `now`: cut short, by a new grab. */
  function done(l: Landing, now = false) {
    if (landing.current === l) end(l.card);
    clearTimeout(l.timer);
    if (now && l.phase !== 'fly') clear(l);
    l.motion?.cancel();
    l.s.lift!.fly.remove();
    for (const el of l.s.lift!.dimmed) el.removeAttribute('data-drag-source');
    l.card?.removeAttribute('data-drag-landing');
  }

  /** Holds hover off from a release until the pointer moves on: the card
   * under it stays in its resting pose and no preview opens. Focus is kept. */
  function quiet(s: Session) {
    const table = root.current, win = s.source.ownerDocument.defaultView;
    if (!table || !win) return;
    table.setAttribute('data-drag-quiet', '');
    table.setAttribute('data-drag-settling', '');
    woke.current = false;
    rested.current = null;
    const moved = (ev: PointerEvent) => {
      if (ev.type === 'pointermove' && Math.hypot(ev.clientX - s.x, ev.clientY - s.y) < QUIET_FROM) return;
      win.removeEventListener('pointermove', moved, true);
      win.removeEventListener('pointerdown', moved, true);
      woke.current = true;
      // The card under the copy keeps its resting pose until the copy is down.
      if (!landing.current) wake();
    };
    win.addEventListener('pointermove', moved, true);
    win.addEventListener('pointerdown', moved, true);
  }

  /** The landing is over: hand slides come back, and hover once the pointer has moved. */
  function end(card: HTMLElement | null = null) {
    landing.current = null;
    rested.current = card;
    root.current?.removeAttribute('data-drag-settling');
    wake();
  }

  function wake() {
    if (!woke.current) return;
    woke.current = false;
    root.current?.removeAttribute('data-drag-quiet');
    // A pointer that moves off the landed card does not lift it on the way out.
    const slot = rested.current?.closest<HTMLElement>('[data-play-slot]');
    rested.current = null;
    if (!slot?.matches(':hover')) return;
    slot.setAttribute('data-drag-quiet', '');
    slot.addEventListener('pointerleave', () => slot.removeAttribute('data-drag-quiet'), { once: true });
  }

  return { begin, register };
}

/** Eats the click a pointer release is about to send. */
function swallowClick(win: Window) {
  const swallow = (ev: Event) => { ev.stopPropagation(); ev.preventDefault(); };
  win.addEventListener('click', swallow, { capture: true, once: true });
  setTimeout(() => win.removeEventListener('click', swallow, true), 0);
}

/** Every card id shown under `scope`, grouped ones included. */
function ids(scope: ParentNode): string[] {
  return [...Array.from(scope.querySelectorAll<HTMLElement>('[data-play-card][data-play-id]'), (el) => el.dataset.playId!),
    ...Array.from(scope.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]'), (el) => decodeHandles(el.dataset.playIds)).flat()];
}

/** Card `id`'s element under `scope`: its own, a pile's top card, or the top
 * card of the stack it joined. */

function find(scope: ParentNode | null, id: string): HTMLElement | null {
  if (!scope) return null;
  const key = CSS.escape(id);
  const own = scope.querySelector<HTMLElement>(`[data-play-card][data-play-id="${key}"]`) ?? scope.querySelector<HTMLElement>(`[data-play-pile] > [data-play-id="${key}"]`);
  if (own) return own;
  const slot = Array.from(scope.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]')).find((el) => decodeHandles(el.dataset.playIds).includes(id));
  return slot?.querySelector<HTMLElement>(':scope > [data-play-card]') ?? null;
}

/** Whether `card` sits in `list` before the slot `before` (last when null),
 * past any other moved card; any place does for a target with none. */
function placed(card: HTMLElement, list: HTMLElement, before: string | null | undefined, ids: readonly string[]) {
  if (before === undefined) return true;
  let slot = card.closest<HTMLElement>('[data-play-slot]');
  while (slot && slot.parentElement !== list) slot = slot.parentElement?.closest<HTMLElement>('[data-play-slot]') ?? null;
  let next = slot?.nextElementSibling;
  while (next && (!next.hasAttribute('data-play-slot') || ids.includes(next.getAttribute('data-play-first') ?? ''))) next = next.nextElementSibling;
  return Boolean(slot) && (next?.getAttribute('data-play-first') ?? null) === before;
}

/** Where `card` rests once the lane slides moving it (useSlide's, SLIDE)
 * end: its centre, its own untransformed size scaled, and its turn, through
 * every transform up to `root`. A moved card (`ids` holds its slot's cards)
 * stops its own slide and transitions first: it takes its place at once,
 * hidden under the copy, and never slides a second time. */
function pose(card: HTMLElement, ids: readonly string[] | null, root: HTMLElement | null) {
  const slot = card.closest<HTMLElement>('[data-play-slot]');
  if (ids && slot && decodeHandles(slot.dataset.playIds).every((id) => ids.includes(id))) {
    for (const a of slot.getAnimations({ subtree: true })) {
      if (a.id === SLIDE) a.cancel();
      else if (typeof CSSTransition === 'function' && a instanceof CSSTransition) a.finish();
    }
  }
  const slides = card.ownerDocument.getAnimations().filter((a) => a.id === SLIDE && a.currentTime !== null
    && a.effect instanceof KeyframeEffect && a.effect.target?.contains(card));
  const times = slides.map((a) => a.currentTime);
  for (const a of slides) a.currentTime = a.effect!.getComputedTiming().endTime as number;
  const box = card.getBoundingClientRect();
  let m = new DOMMatrix();
  for (let el: Element | null = card; el && el !== root; el = el.parentElement) {
    const css = getComputedStyle(el);
    let own = new DOMMatrix();
    if (css.rotate && css.rotate !== 'none') own = own.rotate(parseFloat(css.rotate.split(' ').at(-1)!));
    if (css.scale && css.scale !== 'none') { const [x = 1, y = x] = css.scale.split(' ').map(Number); own = own.scale(x, y); }
    if (css.transform && css.transform !== 'none') own = own.multiply(new DOMMatrix(css.transform));
    m = own.multiply(m);
  }
  slides.forEach((a, i) => { a.currentTime = times[i]!; });
  if (!box.width || !box.height) return null;
  return { x: box.left + box.width / 2, y: box.top + box.height / 2, turn: Math.atan2(m.b, m.a),
    w: card.offsetWidth * Math.hypot(m.a, m.b), h: card.offsetHeight * Math.hypot(m.c, m.d) };
}

/** The fly's transform, centred on (x, y). */
function place(x: number, y: number, { w, h }: { w: number; h: number }) {
  return `translate(${x - w / 2}px, ${y - h / 2}px)`;
}

/** A drop target. During a drag every target the host accepts shows an
 * outline and the one under the pointer lights; ordered targets (lanes, the
 * hand) place a gap where the cards will land: render `gap` before the slot
 * whose first handle is `before`, or last when it is null. Card slots are
 * ordered targets' direct children; their places are read once as the
 * pointer enters, so the opening gap never moves them. A `whole` target
 * takes every card in a dragged stack, not only its top card. */
export function useDrop(place: Omit<PlayPlace, 'before'>, ordered: boolean, whole = false, enabled = true,
  /** The sizes the target takes on while `ids` are over it; card places are read under them. */
  sized?: (ids: readonly string[]) => Readonly<Record<string, string>> | undefined) {
  const { adapter, dragging: picked, draggingStack, over, openMenu, registerDrop } = usePlay();
  const dragging = !enabled ? null : whole && draggingStack ? draggingStack : picked;
  const key = `${place.zone}\u0000${place.lane ?? ''}\u0000${place.seat ?? ''}\u0000${place.card ?? ''}`;
  const ref = useRef<HTMLDivElement>(null);
  const [caret, setCaret] = useState<{ before: string | null } | null>(null);
  const slots = useRef<{ slot: HTMLElement; box: DOMRect; next: DOMRect | undefined }[] | null>(null);
  // The drop reads the latest place, even before its render.
  const latest = useRef<string | null>(null);
  useEffect(() => { if (!dragging) { setCaret(null); slots.current = null; } }, [dragging]);
  // A card never takes itself.
  const allowed = (ids: readonly string[], edge = false) => !(place.card && ids.includes(place.card))
    && (adapter.canDrop?.(ids, { ...place, before: null, ...(edge ? { edge } : {}) }) ?? true);
  const eligible = dragging !== null && allowed(dragging);
  const live: DropTarget = {
    takes: (ids, stack, x) => enabled && allowed(whole && stack ? stack : ids, !!place.card && atEdge(ref.current, x)),
    point(x, y, ids) {
      if (!ordered || !ref.current) return;
      const element = ref.current;
      slots.current ??= under(element, sized?.(ids), () => Array.from(element.querySelectorAll<HTMLElement>(':scope > [data-play-slot]'), (slot) => ({ slot, box: resting(slot) })))
        .flatMap((read, i, all) => ids.includes(read.slot.dataset.playFirst ?? '') ? [] : [{ ...read, next: all[i + 1]?.box }]);
      const next = locate(slots.current, x, y);
      latest.current = next.before;
      setCaret((prev) => prev && prev.before === next.before ? prev : next);
    },
    leave() { slots.current = null; latest.current = null; setCaret(null); },
    drop(ids, stack, x, y) {
      const moving = whole && stack ? [...stack] : ids, before = ordered ? latest.current : null;
      const menu = adapter.move(moving, { ...place, before, ...(whole && stack && stack.length > 1 ? { stack: true } : {}) });
      if (!menu) return ordered ? { menu: false, before } : { menu: false };
      // The host asks what the drop means: the card's menu opens where it landed.
      // The stack's button is a target outside the table, in the host's bar.
      const card = ref.current?.ownerDocument.querySelector<HTMLElement>(`[data-play-table] [data-play-card][data-play-id="${CSS.escape(menu.id)}"]`);
      openMenu(menu, x, y, card ?? ref.current!);
      return { menu: true };
    },
    holds: !place.card && !whole, onto: !!place.card,
  };
  const current = useRef(live);
  current.current = live;
  // Every render: a host may swap the element (Gallery's views) under the same key.
  useEffect(() => {
    const element = ref.current;
    if (!element || !enabled) return;
    return registerDrop(element, key, {
      takes: (...a) => current.current.takes(...a), point: (...a) => current.current.point(...a),
      leave: () => current.current.leave(), drop: (...a) => current.current.drop(...a), holds: current.current.holds, onto: current.current.onto,
    });
  });
  const target = eligible && over === key;
  const before = target && caret && ordered ? caret.before : undefined;
  return {
    ref, before,
    gap: <span className={styles.gap} aria-hidden="true" data-play-gap="" />,
    /** Spread on the target element. */
    state: { 'data-eligible': eligible || undefined, 'data-target': target || undefined },
  };
}

/** What `read` sees with the custom properties `vars` on `element`, which
 * then has its own back before anything paints. */
function under<T>(element: HTMLElement, vars: Readonly<Record<string, string>> | undefined, read: () => T): T {
  const was = Object.keys(vars ?? {}).map((name) => [name, element.style.getPropertyValue(name)] as const);
  for (const [name, value] of Object.entries(vars ?? {})) element.style.setProperty(name, value);
  const seen = read();
  for (const [name, value] of was) element.style.setProperty(name, value);
  return seen;
}

/** How much of a card's visible width is its edge, on each side. */
const EDGE = .2;
/** Whether `x` is on the left or right edge of what a lane shows of `card`:
 * the next card may lie over its right, and in a partly tapped stack the
 * untapped part over the tapped part's left (PlayTable.module.css .split). */
function atEdge(card: HTMLElement | null, x: number) {
  if (!card) return false;
  const slot = card.closest<HTMLElement>('[data-play-slot]'), split = slot?.parentElement?.closest('[data-play-slot]');
  const box = card.getBoundingClientRect(), next = (split ?? slot)?.nextElementSibling?.getBoundingClientRect();
  const front = split && slot!.dataset.tapped !== undefined ? split.querySelector('[data-play-slot]:not([data-tapped]) [data-play-card]')?.getBoundingClientRect() : null;
  const left = Math.max(box.left, front?.right ?? 0);
  const right = next && next.width && next.top < box.bottom && next.left > left ? Math.min(box.right, next.left) : box.right;
  return Math.min(x - left, right - x) < (right - left) * EDGE;
}

/** Where `slot` rests: less any slide it is still making (useSlide). */
function resting(slot: HTMLElement) {
  const box = slot.getBoundingClientRect();
  const slide = slot.getAnimations?.().length ? new DOMMatrixReadOnly(getComputedStyle(slot).transform).m41 : 0;
  return new DOMRect(box.x - slide, box.y, box.width, box.height);
}

/** Where in a lane the pointer points. A lane may wrap: the visual line
 * nearest the pointer's height first (the slots level with the nearest one),
 * then the place along it by the middle of each card's visible part. That
 * middle never lies past the card `next` to it, a held one, so lifting a card
 * by its edge moves no other. */
function locate(slots: readonly { slot: HTMLElement; box: DOMRect; next: DOMRect | undefined }[], x: number, y: number) {
  const off = (box: DOMRect) => Math.max(0, box.top - y, y - box.bottom);
  const line = slots.reduce<DOMRect | null>((best, { box }) => !best || off(box) < off(best) ? box : best, null);
  const on = slots.filter(({ box }) => line && box.top < line.bottom && box.bottom > line.top);
  const at = on.find(({ box, next }, i) => x < Math.min((box.left + Math.min(box.right, on[i + 1]?.box.left ?? Infinity)) / 2,
    next && next.top < box.bottom ? next.left : Infinity))
    ?? slots[slots.indexOf(on.at(-1)!) + 1];
  return { before: at?.slot.dataset.playFirst ?? null };
}
