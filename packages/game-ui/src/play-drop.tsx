import { useEffect, useRef, useState, type DragEvent } from 'react';
import { carriesPlay, readDrag, usePlay } from './play-context.ts';
import type { PlayPlace } from './play-model.ts';
import styles from './play-drop.module.css';

/** A drop target. During a drag every target the host accepts shows an
 * outline and the one under the pointer fills; ordered targets (lanes, the
 * hand) open a gap with a caret where the cards will land: render `gap`
 * before the slot whose first handle is `before`, or last when it is null.
 * Card slots are ordered targets' direct children. A `whole` target takes
 * every card in a dragged stack, not only its top card. */
export function useDrop(place: Omit<PlayPlace, 'before'>, ordered: boolean, whole = false, enabled = true) {
  const { adapter, dragging: picked, draggingStack, over, setOver, openMenu } = usePlay();
  const dragging = !enabled ? null : whole && draggingStack ? draggingStack : picked;
  const key = `${place.zone}\u0000${place.lane ?? ''}\u0000${place.seat ?? ''}\u0000${place.card ?? ''}`;
  const ref = useRef<HTMLDivElement>(null);
  const [caret, setCaret] = useState<{ before: string | null } | null>(null);
  useEffect(() => { if (!dragging) setCaret(null); }, [dragging]);
  const allowed = (ids: readonly string[]) => adapter.canDrop?.(ids, { ...place, before: null }) ?? true;
  const eligible = dragging !== null && allowed(dragging);
  // A lane may wrap: the visual line nearest the pointer's height first
  // (the slots level with the nearest one), then the place along it by the
  // middle of each card's visible part. A lifted slot (a moving hand card,
  // collapsed) is never the place: dropping before a moving card does nothing.
  function locate(e: DragEvent<HTMLElement>) {
    const slots = Array.from(ref.current!.querySelectorAll<HTMLElement>(':scope > [data-play-slot]:not([data-lifted])'),
      (slot) => ({ slot, box: slot.getBoundingClientRect() }));
    const off = (box: DOMRect) => Math.max(0, box.top - e.clientY, e.clientY - box.bottom);
    const line = slots.reduce<DOMRect | null>((best, { box }) => !best || off(box) < off(best) ? box : best, null);
    const on = slots.filter(({ box }) => line && box.top < line.bottom && box.bottom > line.top);
    const at = on.find(({ box }, i) => e.clientX < (box.left + Math.min(box.right, on[i + 1]?.box.left ?? Infinity)) / 2)
      ?? slots[slots.indexOf(on.at(-1)!) + 1];
    return { before: at?.slot.dataset.playFirst ?? null };
  }
  const handlers = {
    onDragOver(e: DragEvent<HTMLElement>) {
      if (!enabled || !carriesPlay(e.dataTransfer) || (dragging && !allowed(dragging))) return;
      e.preventDefault();
      e.stopPropagation();
      e.dataTransfer.dropEffect = 'move';
      if (over !== key) setOver(key);
      if (!ordered) return;
      const next = locate(e);
      setCaret((prev) => prev && prev.before === next.before ? prev : next);
    },
    onDragLeave(e: DragEvent<HTMLElement>) {
      if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
      setCaret(null);
      if (over === key) setOver(null);
    },
    onDrop(e: DragEvent<HTMLElement>) {
      if (!enabled) return;
      const at = caret;
      setCaret(null);
      setOver(null);
      const stack = whole && draggingStack ? [...draggingStack] : null;
      const ids = stack ?? readDrag(e.dataTransfer);
      if (!ids.length || !allowed(ids)) return;
      e.preventDefault();
      e.stopPropagation();
      const menu = adapter.move(ids, { ...place, before: ordered ? at?.before ?? null : null, ...(stack && stack.length > 1 ? { stack: true } : {}) });
      if (!menu) return;
      // The host asks what the drop means: the card's menu opens where it landed.
      const card = e.currentTarget.closest('[data-play-table]')?.querySelector<HTMLElement>(`[data-play-card][data-play-id="${CSS.escape(menu.id)}"]`);
      openMenu(menu, e.clientX, e.clientY, card ?? e.currentTarget);
    },
  };
  const target = eligible && over === key;
  const before = target && caret && ordered ? caret.before : undefined;
  return {
    ref, handlers, before,
    gap: <span className={styles.gap} aria-hidden="true" data-play-gap="" />,
    /** Spread on the target element. */
    state: { 'data-eligible': eligible || undefined, 'data-target': target || undefined },
  };
}
