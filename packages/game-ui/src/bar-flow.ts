import { useLayoutEffect, useRef, type RefObject } from 'react';

/** The bottom bar's one motion (play-table.md, decision bar): short, eased, no bounce. */
export const FLOW_MS = 200;
export const FLOW_EASE = 'cubic-bezier(.2, 0, 0, 1)';
/** A waiting status whose words get longer: they change often, and are cut until it has grown. */
const WAIT_MS = 80;
/** How far a control that comes or goes slides while it fades. */
const SLIDE = 6;
/** The controls that move on their own: the frame's children, or a zone's. */
const ITEMS = ':scope > [data-flow] > :not([data-zone], [popover]), :scope > [data-flow] > [data-zone] > :not([popover])';

interface Shot { readonly rect: DOMRect; readonly text: string; readonly html: string }
interface Before { readonly box: DOMRect; readonly items: Map<HTMLElement, Shot> }

/** The box's size animation now running, so only the latest clears the frame. */
const sizing = new WeakMap<HTMLElement, Animation>();
/** The size of the bar that last left each place (its parent), for the bar replacing it. */
const left = new WeakMap<Element, DOMRect>();

function moving(box: HTMLElement): boolean {
  return typeof box.animate === 'function' && box.isConnected && !box.hasAttribute('data-probe')
    && !box.ownerDocument.defaultView?.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    // Over a void the content waits for the rim (TableVoid): nothing to move yet.
    && (box.dataset['void'] === undefined || box.dataset['voidShown'] !== undefined);
}

const itemsOf = (box: HTMLElement) => [...box.querySelectorAll<HTMLElement>(ITEMS)];

/** The bar hugs its content, and a change moves instead of jumping: `box`
 * (the bar, with `[data-flow]`, its frame, as its child) resizes from where
 * it stood, the controls that stay glide from their old places, and those
 * that come, go or change their words fade and slide. The frame keeps its
 * new size meanwhile, so nothing reflows mid-motion; the box is centred and
 * grows upward, so the frame's content stands still while it resizes.
 * Reduced motion, a measuring pass (`data-probe`) or a void not yet open
 * change at once. */
export function useBarFlow(box: RefObject<HTMLElement | null>, fit?: (frame: HTMLElement) => void) {
  const before = useRef<Before | null>(null);
  // A bar replacing another in the same commit (a decision of another kind)
  // grows from the size the other had; its controls all come in.
  const arrived = useRef<DOMRect | null>(null);
  useLayoutEffect(() => {
    const element = box.current, place = element?.parentElement;
    if (!element || !place) return;
    // StrictMode's remount finds no entry and keeps what the mount found.
    arrived.current = left.get(place) ?? arrived.current;
    left.delete(place);
    return () => {
      // A joined end (`data-flow-tail`, such as Pass's ▾) leaves with it, so the next box grows from both.
      const tail = element.nextElementSibling?.hasAttribute('data-flow-tail') ? element.nextElementSibling.getBoundingClientRect() : null;
      const own = element.getBoundingClientRect();
      const rect = tail?.width ? new DOMRect(own.left, own.top, Math.max(own.right, tail.right) - own.left, own.height) : own;
      // A measuring pass is not a size anyone saw; the first bar to leave a place in a commit
      // is the one replaced, not a status row beside it.
      if (element.isConnected && rect.width && !element.hasAttribute('data-probe') && !left.has(place)) left.set(place, rect);
      // Kept only through the commit that removes this bar.
      queueMicrotask(() => { if (left.get(place) === rect) left.delete(place); });
    };
  }, [box]);
  // Read during render: the bar as last painted, mid-motion included. A
  // measuring pass is never painted, so the shot before it stands.
  const element = box.current;
  if (element && moving(element)) {
    const items = new Map<HTMLElement, Shot>();
    for (const item of itemsOf(element)) {
      const rect = item.getBoundingClientRect();
      if (rect.width || rect.height) items.set(item, { rect, text: item.textContent ?? '', html: item.innerHTML });
    }
    before.current = { box: element.getBoundingClientRect(), items };
  }
  // The layout the last motion ran to: a render that changes nothing lets it run on.
  const shape = useRef('');
  useLayoutEffect(() => {
    const element = box.current, frame = element?.querySelector<HTMLElement>(':scope > [data-flow]');
    if (!element || !frame) return;
    if (element.hasAttribute('data-probe')) { settle(element, frame); fit?.(frame); shape.current = ''; return; }
    const was = before.current ?? (arrived.current && { box: arrived.current, items: new Map<HTMLElement, Shot>() });
    before.current = null;
    arrived.current = null;
    if (shapeOf(element, frame) === shape.current) return;
    settle(element, frame);
    fit?.(frame);
    if (was && moving(element)) flow(element, frame, was);
    shape.current = shapeOf(element, frame);
  });
}

/** The box the bar has, or is resizing to: its frame already has that size,
 * centred in it, and its bottom stands still. */
export function settledBox(box: HTMLElement): { left: number; right: number; top: number; bottom: number } {
  const now = box.getBoundingClientRect(), frame = box.querySelector(':scope > [data-flow]')?.getBoundingClientRect();
  if (!frame?.height) return now;
  const css = getComputedStyle(box), px = (v: string) => parseFloat(v) || 0;
  return { left: frame.left - px(css.paddingLeft), right: frame.right + px(css.paddingRight), bottom: now.bottom,
    top: now.bottom - Math.max(px(css.minHeight), frame.height + px(css.paddingTop) + px(css.paddingBottom)) };
}

/** Where each control sits in the frame, its size and its words: the same
 * mid-motion as at its end, as the frame keeps its new size meanwhile. */
const shapeOf = (box: HTMLElement, frame: HTMLElement) => `${frame.offsetWidth}x${frame.offsetHeight}|${itemsOf(box).map((item) =>
  `${item.offsetLeft - frame.offsetLeft},${item.offsetTop - frame.offsetTop},${item.offsetWidth},${item.offsetHeight}:${item.textContent}`).join('|')}`;

/** Ends this bar's motion at once (never a leaving copy's fade). */
function settle(box: HTMLElement, frame: HTMLElement) {
  for (const target of [box, ...itemsOf(box)]) for (const a of target.getAnimations()) if (a.id === 'flow') a.cancel();
  release(box, frame);
}

/** The frame back to its own size, the box to its own alignment. */
function release(box: HTMLElement, frame: HTMLElement) {
  sizing.delete(box);
  delete box.dataset['flowing'];
  frame.style.inlineSize = '';
  frame.style.blockSize = '';
}

function flow(box: HTMLElement, frame: HTMLElement, was: Before) {
  const now = box.getBoundingClientRect();
  const options = { duration: FLOW_MS, easing: FLOW_EASE, id: 'flow' };
  if (Math.abs(now.width - was.box.width) > .5 || Math.abs(now.height - was.box.height) > .5) {
    const css = getComputedStyle(box), px = (v: string) => parseFloat(v) || 0;
    const content = css.boxSizing !== 'border-box';
    const dw = content ? px(css.paddingLeft) + px(css.paddingRight) + px(css.borderLeftWidth) + px(css.borderRightWidth) : 0;
    const dh = content ? px(css.paddingTop) + px(css.paddingBottom) + px(css.borderTopWidth) + px(css.borderBottomWidth) : 0;
    const inner = frame.getBoundingClientRect();
    frame.style.inlineSize = `${inner.width}px`;
    frame.style.blockSize = `${inner.height}px`;
    // Centred even past the box's edges, as the frame may be wider mid-motion.
    box.dataset['flowing'] = '';
    const size = box.animate([{ width: `${was.box.width - dw}px`, height: `${was.box.height - dh}px` },
      { width: `${now.width - dw}px`, height: `${now.height - dh}px` }],
    box.hasAttribute('data-busy') && now.width > was.box.width ? { ...options, duration: WAIT_MS } : options);
    sizing.set(box, size);
    size.finished.then(() => { if (sizing.get(box) === size) release(box, frame); }, () => {});
  }
  const doc = box.ownerDocument, kept = new Set<HTMLElement>();
  for (const item of itemsOf(box)) {
    const rect = item.getBoundingClientRect();
    if (!rect.width && !rect.height) continue;
    const shot = was.items.get(item);
    if (!shot) { item.animate([{ opacity: 0, transform: `translateY(${SLIDE}px)` }, { opacity: 1, transform: 'none' }], options); continue; }
    kept.add(item);
    const dx = shot.rect.left - rect.left, dy = shot.rect.bottom - rect.bottom;
    // New words fade in, sliding from where the old stood (no copy of the old,
    // so the words are never on screen twice); a field or a focused control only glides.
    const swapped = shot.text !== (item.textContent ?? '') && !item.querySelector('input, select, textarea') && !item.contains(doc.activeElement);
    if (swapped) {
      item.animate([{ opacity: 0, transform: `translate(${dx}px, ${dy}px)` }, { opacity: 1, transform: 'none' }], options);
    } else if (Math.abs(dx) > .5 || Math.abs(dy) > .5) {
      item.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }], options);
    }
  }
  for (const [item, shot] of was.items) if (!kept.has(item)) leave(box, item, shot, now, options);
}

/** A still copy of a control as it was, fading out where it stood. Held
 * from the box's centre and bottom, which stay put while it resizes. */
function leave(box: HTMLElement, item: HTMLElement, shot: Shot, now: DOMRect, options: KeyframeAnimationOptions) {
  const copy = item.cloneNode(false) as HTMLElement;
  copy.innerHTML = shot.html;
  for (const named of [copy, ...copy.querySelectorAll('[id]')]) named.removeAttribute('id');
  copy.inert = true;
  copy.setAttribute('aria-hidden', 'true');
  copy.dataset['flowGhost'] = '';
  const s = copy.style;
  s.position = 'absolute'; s.margin = '0'; s.boxSizing = 'border-box'; s.pointerEvents = 'none'; s.transform = 'none';
  s.left = `calc(50% + ${shot.rect.left - (now.left + now.width / 2)}px)`;
  s.bottom = `${now.bottom - shot.rect.bottom}px`;
  s.width = `${shot.rect.width}px`; s.height = `${shot.rect.height}px`;
  box.append(copy);
  copy.animate([{ opacity: 1, transform: 'none' }, { opacity: 0, transform: `translateY(${SLIDE}px)` }], { ...options, fill: 'forwards' })
    .finished.then(() => copy.remove(), () => copy.remove());
}
