import { useLayoutEffect, useState, type RefObject } from 'react';
import { decodeHandles } from './play-model.ts';

const GAP = 8;

/** Where a table notice floats: beside the `anchor` card on the shown board,
 * else under `dockSeat`'s chip, kept inside the table frame and left of the
 * pile rail and an open drawer (the stack or a zone panel), so it never
 * covers a pile, its label, the stack or a chip. It overlays the
 * table, so nothing else moves. Null until measured. */
export function useNoticePlacement(frame: RefObject<HTMLElement | null>, panel: RefObject<HTMLElement | null>,
  anchor: string | null, dockSeat: string | undefined, active: boolean): { left: number; top: number } | null {
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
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
      const next = {
        left: Math.max(GAP, Math.min(left, limit - width - GAP)),
        top: Math.max(GAP, Math.min(top, bounds.height - height - GAP)),
      };
      setPosition((before) => (before?.left === next.left && before.top === next.top ? before : next));
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(node);
    observer.observe(parent);
    const field = parent.querySelector('[data-play-field]');
    if (field) observer.observe(field);
    parent.addEventListener('scroll', place, true);
    return () => {
      observer.disconnect();
      parent.removeEventListener('scroll', place, true);
    };
  });
  return position;
}
