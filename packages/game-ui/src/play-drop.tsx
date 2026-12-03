import { useEffect, useRef, useState, type DragEvent } from 'react';
import { carriesPlay, readDrag, usePlay } from './play-context.ts';
import type { PlayPlace } from './play-model.ts';
import styles from './play-drop.module.css';

/** A drop target. During a drag every target the host accepts shows an
 * outline and the one under the pointer fills; ordered targets (lanes, the
 * hand) show a card-sized marker where the cards will land. Ordered targets'
 * direct children are card slots. */
export function useDrop(place: Omit<PlayPlace, 'before'>, ordered: boolean) {
  const { adapter, dragging, over, setOver } = usePlay();
  const key = `${place.zone}\u0000${place.lane ?? ''}`;
  const ref = useRef<HTMLDivElement>(null);
  const [caret, setCaret] = useState<{ before: string | null; x: number } | null>(null);
  useEffect(() => { if (!dragging) setCaret(null); }, [dragging]);
  const allowed = (ids: readonly string[]) => adapter.canDrop?.(ids, { ...place, before: null }) ?? true;
  const eligible = dragging !== null && allowed(dragging);
  function locate(e: DragEvent<HTMLElement>) {
    const area = ref.current!, frame = area.getBoundingClientRect();
    const slots = Array.from(area.querySelectorAll<HTMLElement>(':scope > [data-play-slot]'));
    let previous: DOMRect | null = null;
    for (const slot of slots) {
      const box = slot.getBoundingClientRect();
      if (e.clientX < box.left + box.width / 2) {
        // The middle of the gap before this slot.
        const x = previous ? (previous.right + box.left) / 2 : box.left - 3;
        return { before: slot.dataset.playFirst ?? null, x: x - frame.left };
      }
      previous = box;
    }
    return { before: null, x: previous ? previous.right - frame.left + 3 : 12 };
  }
  const handlers = {
    onDragOver(e: DragEvent<HTMLElement>) {
      if (!carriesPlay(e.dataTransfer) || (dragging && !allowed(dragging))) return;
      e.preventDefault();
      e.stopPropagation();
      e.dataTransfer.dropEffect = 'move';
      if (over !== key) setOver(key);
      if (!ordered) return;
      const next = locate(e);
      setCaret((prev) => prev && prev.before === next.before && Math.abs(prev.x - next.x) < 1 ? prev : next);
    },
    onDragLeave(e: DragEvent<HTMLElement>) {
      if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
      setCaret(null);
      if (over === key) setOver(null);
    },
    onDrop(e: DragEvent<HTMLElement>) {
      const at = caret;
      setCaret(null);
      setOver(null);
      const ids = readDrag(e.dataTransfer);
      if (!ids.length || !allowed(ids)) return;
      e.preventDefault();
      e.stopPropagation();
      adapter.move(ids, { ...place, before: ordered ? at?.before ?? null : null });
    },
  };
  const target = eligible && over === key;
  const marker = target && caret && ordered
    ? <span className={styles.marker} style={{ insetInlineStart: caret.x }} aria-hidden="true" /> : null;
  return {
    ref, handlers, marker,
    /** Spread on the target element. */
    state: { 'data-eligible': eligible || undefined, 'data-target': target || undefined },
  };
}
