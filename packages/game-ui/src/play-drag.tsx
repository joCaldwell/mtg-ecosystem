import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { usePlay } from './play-context.ts';
import type { PlayPlace } from './play-model.ts';
import styles from './play-drag.module.css';

/** What a drop target tells the drag (useDrop registers one per target). */
export interface DropTarget {
  readonly takes: (ids: readonly string[], stack: readonly string[] | null) => boolean;
  /** The pointer is over it; ordered targets place their gap. */
  readonly point: (x: number, y: number, ids: readonly string[]) => void;
  readonly leave: () => void;
  /** Drops the cards; whether the host answered with a menu. */
  readonly drop: (ids: readonly string[], stack: readonly string[] | null, x: number, y: number) => boolean;
}

export type BeginDrag = (e: ReactPointerEvent<HTMLElement>, ids: readonly string[], stack?: readonly string[] | null) => void;
export type RegisterDrop = (element: HTMLElement, key: string, target: DropTarget) => () => void;

interface Session {
  readonly pointer: number; readonly touch: boolean; readonly source: HTMLElement;
  readonly x0: number; readonly y0: number; readonly ids: readonly string[]; readonly stack: readonly string[] | null;
  readonly t0: number; x: number; y: number; frame: number;
  lift?: { fly: HTMLElement; dx: number; dy: number; w: number; h: number; dimmed: HTMLElement[] };
  over?: { key: string; target: DropTarget; element: HTMLElement } | undefined;
}

/** Movement before a press becomes a drag (CenterStage's DRAG_FROM); touch
 * keeps PlayCard's long-press slop, so a still press still opens the menu. */
const DRAG_FROM = 5, TOUCH_FROM = 10;
/** A still touch this long opens the card's menu (PlayCard) and starts no drag. */
export const LONG_PRESS_MS = 500;
const SETTLE_MS = 165, RETURN_MS = 215, LIFT_MS = 120, EASE = 'cubic-bezier(.2, .8, .25, 1)';
/** What the copy leaves behind: identity, focus, and the table's rings (it wears the lift's). */
const COPY_DROPS = ['id', 'tabindex', 'role', 'aria-label', 'aria-describedby', 'data-play-card', 'data-play-id', 'data-drag',
  'data-eligible', 'data-target', 'data-selected', 'data-current', 'data-candidate', 'data-quiet', 'data-suggested', 'data-lit', 'data-counting',
  'data-drag-source', 'data-drag-landing'];
/** The custom properties a card's own layout reads, frozen on the fly. */
const SIZES = ['--game-w', '--game-h', '--game-card-radius', '--game-text-w'];

const still = () => typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
const frames = (run: () => void) => requestAnimationFrame(() => requestAnimationFrame(run));

/** Card drags on the table, on pointer events: a card lifts after a small
 * movement and follows the pointer, the target under it lights and ordered
 * targets open their gap, and a release drops through the same adapter path
 * the targets always used. The lifted copy settles where the cards landed,
 * or glides home on a refused drop, Esc or a lost pointer. */
export function useDragControl(root: { readonly current: HTMLElement | null }, { setDragging, setOver, hover }: {
  setDragging: (ids: readonly string[] | null, stack?: readonly string[] | null) => void;
  setOver: (key: string | null) => void;
  hover: (card: null, element: null) => void;
}) {
  const targets = useRef(new Map<HTMLElement, { key: string; target: DropTarget }>());
  const session = useRef<Session | null>(null);
  const deps = useRef({ setDragging, setOver, hover });
  deps.current = { setDragging, setOver, hover };

  const register = useCallback<RegisterDrop>((element, key, target) => {
    targets.current.set(element, { key, target });
    return () => { if (targets.current.get(element)?.target === target) targets.current.delete(element); };
  }, []);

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
    try { source.setPointerCapture(s.pointer); } catch { /* the pointer already ended */ }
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
    s.lift = { fly, dx: s.x0 - (box.left + box.width / 2), dy: s.y0 - (box.top + box.height / 2), w, h, dimmed };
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
      if (hit && hit.target.takes(s.ids, s.stack)) { found = { ...hit, element: element as HTMLElement }; break; }
    }
    if (s.over && s.over.key !== found?.key) s.over.target.leave();
    if (s.over?.key !== found?.key) deps.current.setOver(found?.key ?? null);
    s.over = found;
    found?.target.point(s.x, s.y, s.ids);
  }

  function drop(s: Session, release: boolean) {
    const { fly, dimmed } = s.lift!, over = s.over;
    let menu = false, took = false;
    if (release && over && over.target.takes(s.ids, s.stack)) {
      took = true;
      menu = over.target.drop(s.ids, s.stack, s.x, s.y);
    }
    over?.target.leave();
    deps.current.setOver(null);
    deps.current.setDragging(null);
    const finish = () => { fly.remove(); for (const el of dimmed) el.removeAttribute('data-drag-source'); };
    if (still()) { finish(); return; }
    // Once the table shows the result: onto the moved card where it landed,
    // home on a refused drop, or a fade where it fell (a menu, or a host
    // still answering).
    frames(() => {
      const root_ = root.current;
      const landed = took ? root_?.querySelector<HTMLElement>(`[data-play-card][data-play-id="${CSS.escape(s.ids[0]!)}"]`) : s.source;
      const home = landed && landed.isConnected && (!took || (!menu && over!.element.contains(landed))) ? landed : null;
      // The card it lands on shows once the copy is down, never both at once.
      home?.setAttribute('data-drag-landing', '');
      for (const el of dimmed) el.removeAttribute('data-drag-source');
      const done = () => { finish(); home?.removeAttribute('data-drag-landing'); };
      const from = fly.style.transform;
      let to: string;
      if (home) {
        const box = settledBox(home), turned = home.closest('[data-tapped]') !== null;
        to = `${place(box.left + box.width / 2, box.top + box.height / 2, s.lift!)} scale(${(home.offsetWidth || box.width) / s.lift!.w})`;
        fly.firstElementChild!.animate([{}, { transform: `rotate(${turned ? 90 : 0}deg)`, boxShadow: 'none' }], { duration: took ? SETTLE_MS : RETURN_MS, easing: EASE, fill: 'forwards' });
      } else to = `${from} scale(.94)`;
      fly.animate([{ transform: from, opacity: 1 }, { transform: to, opacity: home ? 1 : 0 }], { duration: took || !home ? SETTLE_MS : RETURN_MS, easing: EASE, fill: 'forwards' })
        .finished.then(done, done);
    });
  }

  return { begin, register };
}

/** Eats the click a pointer release is about to send. */
function swallowClick(win: Window) {
  const swallow = (ev: Event) => { ev.stopPropagation(); ev.preventDefault(); };
  win.addEventListener('click', swallow, { capture: true, once: true });
  setTimeout(() => win.removeEventListener('click', swallow, true), 0);
}

/** Where an element rests once the slides now moving it (useSlide) end. */
function settledBox(element: HTMLElement) {
  const moving = element.ownerDocument.getAnimations().filter((a) => a.effect instanceof KeyframeEffect && a.effect.target?.contains(element)
    && Number.isFinite(a.effect.getComputedTiming().endTime));
  const times = moving.map((a) => a.currentTime);
  for (const a of moving) a.currentTime = a.effect!.getComputedTiming().endTime as number;
  const box = element.getBoundingClientRect();
  moving.forEach((a, i) => { a.currentTime = times[i]!; });
  return box;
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
export function useDrop(place: Omit<PlayPlace, 'before'>, ordered: boolean, whole = false, enabled = true) {
  const { adapter, dragging: picked, draggingStack, over, openMenu, registerDrop } = usePlay();
  const dragging = !enabled ? null : whole && draggingStack ? draggingStack : picked;
  const key = `${place.zone}\u0000${place.lane ?? ''}\u0000${place.seat ?? ''}\u0000${place.card ?? ''}`;
  const ref = useRef<HTMLDivElement>(null);
  const [caret, setCaret] = useState<{ before: string | null } | null>(null);
  const slots = useRef<{ slot: HTMLElement; box: DOMRect }[] | null>(null);
  // The drop reads the latest place, even before its render.
  const latest = useRef<string | null>(null);
  useEffect(() => { if (!dragging) { setCaret(null); slots.current = null; } }, [dragging]);
  // A card never takes itself.
  const allowed = (ids: readonly string[]) => !(place.card && ids.includes(place.card)) && (adapter.canDrop?.(ids, { ...place, before: null }) ?? true);
  const eligible = dragging !== null && allowed(dragging);
  const live: DropTarget = {
    takes: (ids, stack) => enabled && allowed(whole && stack ? stack : ids),
    point(x, y, ids) {
      if (!ordered || !ref.current) return;
      slots.current ??= Array.from(ref.current.querySelectorAll<HTMLElement>(':scope > [data-play-slot]'), (slot) => ({ slot, box: slot.getBoundingClientRect() }))
        .filter(({ slot }) => !ids.includes(slot.dataset.playFirst ?? ''));
      const next = locate(slots.current, x, y);
      latest.current = next.before;
      setCaret((prev) => prev && prev.before === next.before ? prev : next);
    },
    leave() { slots.current = null; latest.current = null; setCaret(null); },
    drop(ids, stack, x, y) {
      const moving = whole && stack ? [...stack] : ids;
      const menu = adapter.move(moving, { ...place, before: ordered ? latest.current : null, ...(whole && stack && stack.length > 1 ? { stack: true } : {}) });
      if (!menu) return false;
      // The host asks what the drop means: the card's menu opens where it landed.
      const card = ref.current?.closest('[data-play-table]')?.querySelector<HTMLElement>(`[data-play-card][data-play-id="${CSS.escape(menu.id)}"]`);
      openMenu(menu, x, y, card ?? ref.current!);
      return true;
    },
  };
  const current = useRef(live);
  current.current = live;
  // Every render: a host may swap the element (Gallery's views) under the same key.
  useEffect(() => {
    const element = ref.current;
    if (!element || !enabled) return;
    return registerDrop(element, key, {
      takes: (...a) => current.current.takes(...a), point: (...a) => current.current.point(...a),
      leave: () => current.current.leave(), drop: (...a) => current.current.drop(...a),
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

/** Where in a lane the pointer points. A lane may wrap: the visual line
 * nearest the pointer's height first (the slots level with the nearest one),
 * then the place along it by the middle of each card's visible part. */
function locate(slots: readonly { slot: HTMLElement; box: DOMRect }[], x: number, y: number) {
  const off = (box: DOMRect) => Math.max(0, box.top - y, y - box.bottom);
  const line = slots.reduce<DOMRect | null>((best, { box }) => !best || off(box) < off(best) ? box : best, null);
  const on = slots.filter(({ box }) => line && box.top < line.bottom && box.bottom > line.top);
  const at = on.find(({ box }, i) => x < (box.left + Math.min(box.right, on[i + 1]?.box.left ?? Infinity)) / 2)
    ?? slots[slots.indexOf(on.at(-1)!) + 1];
  return { before: at?.slot.dataset.playFirst ?? null };
}
