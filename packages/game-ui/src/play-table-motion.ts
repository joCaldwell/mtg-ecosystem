import { useLayoutEffect, useRef, useState } from 'react';
import { SLIDE } from './play-drag.tsx';
import { decodeHandles } from './play-groups.ts';

/** The slots a field's slide moves: each lane's own. */
export const FIELD_SLOTS = ':scope [data-play-lane] > [data-play-slot]';

/** Each slot's left edge in `scope`, by its first card. */
function slotLefts(scope: HTMLElement, slots: string) {
  const origin = scope.getBoundingClientRect().left;
  return new Map(Array.from(scope.querySelectorAll<HTMLElement>(slots),
    (slot) => [slot.dataset.playFirst ?? '', slot.getBoundingClientRect().left - origin]));
}

/** Each card's place, by the cards its slot holds, and whether it is tapped. */
function cardPlaces(scope: HTMLElement) {
  return Array.from(scope.querySelectorAll<HTMLElement>('[data-play-slot][data-play-ids]'), (slot) => {
    const node = slot.querySelector<HTMLElement>(':scope > [data-play-card]');
    const rect = node?.getBoundingClientRect();
    return { slot, node, ids: decodeHandles(slot.dataset.playIds), tapped: slot.hasAttribute('data-tapped'),
      x: rect ? rect.left + rect.width / 2 : 0, y: rect ? rect.top + rect.height / 2 : 0 };
  });
}

/** Centred cards (a hand, or a board whose lanes share rows) that gain,
 * lose, reorder, tap or untap slide to their new places (FLIP) rather than
 * jumping, those that only move as a lane beside theirs grows or narrows
 * among them; the old places are read during render, before React changes
 * the cards. A card that comes to a new slot, such as part of a stack turning
 * behind the rest, slides there from where its cards were, turning if they
 * tapped or untapped. `slots` selects the slots that slide, in `scope`. */
export function useSlide(scope: { readonly current: HTMLElement | null }, order: string, slots = ':scope > [data-play-slot]') {
  const committed = useRef(order);
  const first = useRef<{ lefts: Map<string, number>; cards: ReturnType<typeof cardPlaces> } | null>(null);
  if (order !== committed.current && scope.current && !first.current) first.current = { lefts: slotLefts(scope.current, slots), cards: cardPlaces(scope.current) };
  const sliding = useRef<(Animation | undefined)[]>([]);
  useLayoutEffect(() => {
    const from = first.current, element = scope.current;
    committed.current = order;
    first.current = null;
    if (!from || !element || typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    // Every new place is read before any slide starts, as a slide moves what
    // it measures; a slide still running ends first, the old places having
    // caught where it had brought each card.
    for (const slide of sliding.current) slide?.cancel();
    const to = slotLefts(element, slots), cards = cardPlaces(element), shifts = new Map<HTMLElement, number>();
    for (const slot of element.querySelectorAll<HTMLElement>(slots)) {
      const was = from.lefts.get(slot.dataset.playFirst ?? ''), now = to.get(slot.dataset.playFirst ?? '');
      shifts.set(slot, was !== undefined && now !== undefined && Math.abs(was - now) > .5 ? was - now : 0);
    }
    const old = new Set(from.cards.map(({ node }) => node));
    // A new card slides with its whole slot (badges, count and edges) from
    // the old place of the cards that changed, preferring those that tapped
    // or untapped, and its card turns between the two.
    const turns = cards.flatMap((card) => {
      if (!card.node || old.has(card.node)) return [];
      const sources = from.cards.filter((was) => was.ids.some((id) => card.ids.includes(id)));
      const source = sources.find((was) => was.tapped !== card.tapped) ?? sources[0];
      if (!source) return [];
      let outer: HTMLElement | null = card.slot;
      while (outer && outer !== element && !shifts.has(outer)) outer = outer.parentElement;
      // A slot that is itself the lane's takes this slide in place of the lane's.
      const lane = outer && outer !== card.slot ? shifts.get(outer) ?? 0 : 0;
      if (outer === card.slot) shifts.set(outer, 0);
      const dx = source.x - card.x - lane, dy = source.y - card.y;
      return source.tapped !== card.tapped || Math.abs(dx) > .5 || Math.abs(dy) > .5 ? [{ slot: card.slot, node: card.node, dx, dy, from: source.tapped, to: card.tapped }] : [];
    });
    sliding.current = [...shifts].map(([slot, shift]) => shift ? slot.animate?.([{ transform: `translateX(${shift}px)` }, { transform: 'none' }], { duration: 160, easing: 'ease-out', id: SLIDE }) : undefined);
    for (const { slot, node, dx, dy, from: was, to: now } of turns) {
      slot.animate?.([{ translate: `${dx}px ${dy}px` }, { translate: '0px 0px' }], { duration: 160, easing: 'ease-out', id: SLIDE });
      if (was !== now) node.animate?.([{ transform: `rotate(${was ? 90 : 0}deg)` }, { transform: `rotate(${now ? 90 : 0}deg)` }], { duration: 160, easing: 'ease-out', id: SLIDE });
    }
  });
}

const EASE_MS = 220;

/** `target`, reached over EASE_MS when it changes from one height to another;
 * at once when motion is reduced, or when either is 0 (the row comes or goes)
 * unless `edges`. */
export function useEase(target: number, edges = false): number {
  const [value, setValue] = useState(target);
  const now = useRef(target);
  useLayoutEffect(() => {
    const from = now.current;
    if (from === target) return;
    const set = (to: number) => { now.current = to; setValue(to); };
    if ((!edges && (!from || !target)) || typeof matchMedia !== 'function' || matchMedia('(prefers-reduced-motion: reduce)').matches) { set(target); return; }
    let frame = 0, start: number | null = null;
    const step = (time: number) => {
      start ??= time;
      const t = Math.min(1, (time - start) / EASE_MS);
      // Eased in and out, so no one frame carries most of the change.
      set(t < 1 ? from + (target - from) * (1 - Math.cos(Math.PI * t)) / 2 : target);
      if (t < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [target]);
  // The row coming or going applies in this very render.
  return edges || (target && value) ? value : target;
}

/** Fits the rail's zone cards to their names: no card is narrower than its
 * longest name word or cost, nor the column than an emblem's longest word
 * (`--game-rail-word`), and each card covered by
 * the next shows its whole name as a band above it (`--game-band`). The rail
 * budgets those bands (`--game-rail-bands`) at that narrowest width, where
 * names wrap most, so its cards never depend on their own size. */
export function useRailNames(rail: { readonly current: HTMLElement | null }, key: string) {
  useLayoutEffect(() => {
    const box = rail.current;
    if (!box) return;
    const ctx = box.ownerDocument.createElement('canvas').getContext('2d');
    const fit = () => {
      const names = [...box.querySelectorAll<HTMLElement>('[data-play-cascade] [data-face-name]')];
      const text = names[0]?.closest<HTMLElement>('[data-face-text]');
      const emblems = [...box.querySelectorAll<HTMLElement>('[data-emblem-words]')];
      if (!ctx || (!text && !emblems.length)) { box.style.removeProperty('--game-rail-word'); box.style.removeProperty('--game-rail-bands'); return; }
      const use = (element: HTMLElement) => {
        const font = getComputedStyle(element);
        ctx.font = `${font.fontStyle} ${font.fontWeight} ${font.fontSize} ${font.fontFamily}`;
        return font;
      };
      const widest = (elements: HTMLElement[]) => Math.ceil(Math.max(0, ...elements.flatMap((name) => (name.textContent ?? '').split(/\s+/))
        .map((word) => ctx.measureText(word).width))) + 1;
      // Measured first: the card names below leave their own font set.
      const emblem = emblems.length ? (use(emblems[0]!), widest(emblems)) : 0;
      if (!text) { box.style.setProperty('--game-rail-word', `${emblem}px`); box.style.removeProperty('--game-rail-bands'); return; }
      const css = getComputedStyle(text), font = use(names[0]!);
      const pad = parseFloat(css.paddingInlineStart) + parseFloat(css.paddingInlineEnd);
      const line = parseFloat(font.lineHeight) || parseFloat(font.fontSize) * 1.25;
      const top = parseFloat(css.paddingBlockStart), gap = parseFloat(css.rowGap) || 0;
      const words = names.map((name) => (name.textContent ?? '').split(/\s+/).filter(Boolean));
      const cost = Math.max(0, ...names.map((name) => (name.nextElementSibling as HTMLElement | null)?.offsetWidth ?? 0));
      const inner = Math.ceil(Math.max(cost, ...words.flat().map((word) => ctx.measureText(word).width))) + 1;
      // Each covered name wrapped greedily at the narrowest inner width.
      const lines = (list: string[]) => {
        let n = 0, at = '';
        for (const word of list) {
          if (at && ctx.measureText(`${at} ${word}`).width <= inner) at = `${at} ${word}`;
          else { n += 1; at = word; }
        }
        return n;
      };
      const bands = names.reduce((sum, name, i) => name.closest('[data-play-slot]')?.nextElementSibling ? sum + top + lines(words[i]!) * line + gap : sum, 0);
      box.style.setProperty('--game-rail-word', `${Math.max(inner + pad, emblem)}px`);
      box.style.setProperty('--game-rail-bands', `${Math.ceil(bands)}px`);
      for (const name of names) {
        const slot = name.closest<HTMLElement>('[data-play-slot]');
        slot?.style.setProperty('--game-band', `${name.offsetTop + name.offsetHeight + gap}px`);
      }
    };
    fit();
    const observer = new ResizeObserver(fit);
    // Slots, not names: a face rebuilt by its art or the text setting keeps its slot.
    for (const slot of box.querySelectorAll('[data-play-cascade] > [data-play-slot]')) observer.observe(slot);
    void box.ownerDocument.fonts?.ready.then(fit);
    return () => observer.disconnect();
  }, [rail, key]);
}
