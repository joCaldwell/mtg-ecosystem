import { useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { SLIDE } from './play-drag.tsx';
import { decodeHandles } from './play-groups.ts';

const GAP = 8;

/** Where a table notice floats: beside the `anchor` card on the shown board,
 * else under `dockSeat`'s chip, kept inside the table frame and left of the
 * pile rail and an open drawer (the stack or a zone panel), so it never
 * covers a pile, its label, the stack or a chip. It overlays the
 * table, so nothing else moves. Given `room`, it lies over no battlefield
 * card: under the chip when that is clear, else at the nearest clear spot on
 * the board above the prompt, else under the chip with `room` asking the board
 * for the px to leave free at its top, until the notice goes. Null until
 * measured. */
export function useNoticePlacement(frame: RefObject<HTMLElement | null>, panel: RefObject<HTMLElement | null>,
  anchor: string | null, dockSeat: string | undefined, active: boolean, room?: (px: number) => void): { left: number; top: number } | null {
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  // Once asked, the room stays: the cards it moves would no longer be under it.
  const asked = useRef(false);
  // The latest place(), for a wait on sliding cards that outlives its render.
  const again = useRef<(() => void) | null>(null);
  const waiting = useRef(false);
  useLayoutEffect(() => {
    const parent = frame.current,
      node = panel.current;
    if (!active || !parent || !node) return;
    const place = () => {
      const bounds = parent.getBoundingClientRect();
      const card =
        anchor &&
        [...parent.querySelectorAll<HTMLElement>('[data-play-field] [data-play-slot]')]
          .find((element) => decodeHandles(element.dataset.playIds).includes(anchor))
          ?.querySelector(':scope > [data-play-card]')
          ?.getBoundingClientRect();
      const chip = [...parent.querySelectorAll<HTMLElement>('[data-play-seat]')]
        .find((element) => element.dataset.playSeat === dockSeat)
        ?.getBoundingClientRect();
      const strip = parent.querySelector('[data-play-seats]')?.getBoundingClientRect();
      // A drawer is measured where it settles, not where its slide-in starts.
      const table = parent.closest<HTMLElement>('[data-play-table]') ?? parent;
      const rail = parent.querySelector('[data-play-rail]')?.getBoundingClientRect();
      const drawers = [...table.querySelectorAll<HTMLElement>(':scope > aside')].flatMap((aside) => {
        const base = aside.offsetParent;
        return base && aside.offsetWidth > 0 ? [base.getBoundingClientRect().left + base.clientLeft + aside.offsetLeft] : [];
      });
      const limit = Math.min(bounds.width, ...[...(rail && rail.width > 0 ? [rail.left] : []), ...drawers].map((left) => left - bounds.left));
      const { width, height } = node.getBoundingClientRect();
      const right = card ? card.right - bounds.left + GAP : 0;
      const left = card
        ? right + width + GAP <= limit
          ? right
          : card.left - bounds.left - width - GAP
        : (chip?.left ?? bounds.left) - bounds.left;
      const top = card ? card.top - bounds.top : (strip?.bottom ?? bounds.top) - bounds.top + GAP;
      const dock = {
        left: Math.max(GAP, Math.min(left, limit - width - GAP)),
        top: Math.max(GAP, Math.min(top, bounds.height - height - GAP)),
      };
      let next = dock;
      const board = parent.querySelector<HTMLElement>('[data-play-field]');
      const field = board?.getBoundingClientRect();
      if (room && board && field) {
        // Cards mid-slide are judged again where they come to rest.
        const sliding = board.getAnimations({ subtree: true }).filter((animation) => animation.id === SLIDE);
        if (sliding.length && !waiting.current) {
          waiting.current = true;
          void Promise.allSettled(sliding.map((animation) => animation.finished)).then(() => { waiting.current = false; again.current?.(); });
        }
        const cards = [...parent.querySelectorAll('[data-play-field] [data-play-card]')].map((card) => card.getBoundingClientRect()).filter((r) => r.width > 0);
        const clear = (at: { left: number; top: number }) => cards.every((r) => r.right <= bounds.left + at.left || r.left >= bounds.left + at.left + width
          || r.bottom <= bounds.top + at.top || r.top >= bounds.top + at.top + height);
        if (!asked.current && !clear(dock)) {
          const bar = parent.querySelector('[data-play-prompt]')?.getBoundingClientRect();
          const right = Math.min(field.right - bounds.left, limit) - width - GAP;
          const bottom = Math.min(field.bottom, bar?.top ?? Infinity) - bounds.top - height - GAP;
          let best: typeof dock | null = null, far = Infinity;
          for (let y = dock.top; y <= bottom; y += GAP) for (let x = field.left - bounds.left + GAP; x <= right; x += GAP) {
            const d = Math.hypot(x - dock.left, y - dock.top);
            if (d < far && clear({ left: x, top: y })) { best = { left: x, top: y }; far = d; }
          }
          if (best) next = best;
          else asked.current = true;
        }
        if (asked.current) room(Math.max(0, Math.ceil(bounds.top + dock.top + height + GAP - field.top)));
      }
      setPosition((before) => (before?.left === next.left && before.top === next.top ? before : next));
    };
    again.current = place;
    place();
    const observer = new ResizeObserver(place);
    observer.observe(node);
    observer.observe(parent);
    const field = parent.querySelector('[data-play-field]');
    if (field) observer.observe(field);
    parent.addEventListener('scroll', place, true);
    return () => {
      again.current = null;
      observer.disconnect();
      parent.removeEventListener('scroll', place, true);
    };
  });
  return position;
}
