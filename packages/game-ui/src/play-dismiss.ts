import { useEffect, useRef, type RefObject } from 'react';

/** Whether a longer text, such as a report's note, is being written on the
 * page: what opens by itself then leaves the keys there. */
export const writing = (page: Document | undefined): boolean => !!page?.activeElement?.matches('textarea');

interface DismissEvent {
  readonly type: string;
  readonly key?: string;
  readonly defaultPrevented?: boolean;
  readonly target?: unknown;
  composedPath?: () => readonly unknown[];
}

export interface DismissOptions {
  /** A popup button that opens and closes the panel itself: presses and
   * focus on it are left to it. */
  readonly toggle?: unknown;
  /** What the panel sits beside: scrolling anything that holds it closes the
   * panel, which would otherwise stay put beside the wrong place. */
  readonly anchor?: unknown;
}

/** What closes a `popover="manual"` panel the table opened: a press that
 * starts outside it, focus moving outside it and its opener (such as Tab),
 * scrolling what holds its anchor, or Escape that reaches the document. Only
 * a press's start counts, so the release of the gesture that opened the panel
 * never closes it: on Linux a right-click's `contextmenu` fires on mouse down
 * and native light dismiss would close the new menu on the button's release
 * (as it would a touch long-press). Scrolling inside the panel, such as a long
 * submenu, never closes it. Pure, for tests. */
export function dismisses(event: DismissEvent, panel: unknown, { toggle, anchor }: DismissOptions = {}): boolean {
  if (event.type === 'keydown') return event.key === 'Escape' && !event.defaultPrevented;
  const path = event.composedPath?.() ?? [];
  if (path.includes(panel)) return false;
  if (event.type === 'scroll') {
    const target = event.target as { contains?: (node: unknown) => boolean } | null | undefined;
    return !!anchor && !!target?.contains?.(anchor);
  }
  if (event.type === 'focusin') {
    // Focus landing on the anchor itself (the opener, as a press's default
    // action may focus it after the menu opened) keeps the panel.
    return event.target !== anchor && !(toggle && path.includes(toggle));
  }
  if (event.type !== 'pointerdown') return false;
  return !(toggle && path.includes(toggle));
}

/** What a press on keeps a table overlay open: the piles, whose own click
 * opens, closes or swaps the overlay, the table's popups (a card menu, a
 * counters panel or the preview, which may be opened from the overlay) and
 * any open popover, such as a host menu the overlay portals to the page. */
export const OVERLAY_KEEP = '[data-play-pile], [data-play-popup], [popover]';

/** What closes a table overlay, such as a zone viewer beside its pile: a
 * press that starts outside it and outside `keep` (so a drag out of it, or
 * the press that toggles it on its pile, never does), or Escape that reaches
 * the document. Focus moving away and scrolling leave it open: it is a
 * working panel, not a menu. Pure, for tests. */
export function overlayDismisses(event: DismissEvent, panel: unknown, keep: (node: unknown) => boolean): boolean {
  if (event.type === 'keydown') return event.key === 'Escape' && !event.defaultPrevented;
  if (event.type !== 'pointerdown') return false;
  const path = event.composedPath?.() ?? [];
  return !path.includes(panel) && !path.some(keep);
}

/** Calls `onDismiss` while `open` on what `overlayDismisses` accepts. Escape
 * is left to a modal dialog or an open popover (a card menu) first; with
 * `escOnly` every outside press leaves it open. */
export function useOverlayDismiss(panel: RefObject<HTMLElement | null>, open: boolean, onDismiss: (() => void) | undefined, escOnly = false) {
  const latest = useRef(onDismiss);
  latest.current = onDismiss;
  const enabled = open && !!onDismiss;
  useEffect(() => {
    const element = panel.current;
    if (!enabled || !element) return;
    const doc = element.ownerDocument;
    const keep = (node: unknown) => (node as Element | null)?.matches?.(OVERLAY_KEEP) ?? false;
    const listen = (event: Event) => {
      if (!overlayDismisses(event, element, keep)) return;
      if (event.type === 'keydown' && doc.querySelector('dialog:modal, [aria-modal="true"], [popover]:popover-open:not([aria-hidden])')) return;
      if (event.type === 'keydown') event.preventDefault();
      latest.current?.();
    };
    // Capture, so a target that stops its own presses still closes the overlay.
    if (!escOnly) doc.addEventListener('pointerdown', listen, true);
    doc.addEventListener('keydown', listen);
    return () => {
      doc.removeEventListener('pointerdown', listen, true);
      doc.removeEventListener('keydown', listen);
    };
  }, [panel, enabled, escOnly]);
}

// The table's one open menu: opening another closes it.
let open: (() => void) | null = null;

/** Calls `onDismiss` on an outside press or focus, a scroll of what holds the
 * anchor, or a document Escape while the panel is mounted (see `dismisses`).
 * An `exclusive` panel closes the exclusive panel open before it. */
export function useDismiss(panel: RefObject<HTMLElement | null>, onDismiss: () => void,
  { toggle, anchor, exclusive = false }: DismissOptions & { readonly exclusive?: boolean } = {}) {
  const latest = useRef(onDismiss);
  latest.current = onDismiss;
  useEffect(() => {
    const element = panel.current;
    if (!element) return;
    const doc = element.ownerDocument;
    const dismiss = () => latest.current();
    if (exclusive) {
      const prior = open;
      open = dismiss;
      prior?.();
    }
    // Where the anchor sat when the panel opened. A scroll counts only once
    // the anchor has moved: the focus of the press that opened the panel can
    // scroll a clipped card into view, and that scroll's event arrives a
    // frame after the panel opened beside the card where it already sits.
    const place = (anchor as Element | undefined)?.getBoundingClientRect?.();
    const moved = () => {
      const now = (anchor as Element | undefined)?.getBoundingClientRect?.();
      return !place || !now || now.top !== place.top || now.left !== place.left;
    };
    const listen = (event: Event) => {
      if (!dismisses(event, element, { toggle, anchor })) return;
      if (event.type === 'scroll' && !moved()) return;
      dismiss();
    };
    // Capture, so a target that stops its own presses still closes the
    // panel, and an element's own scroll (which does not bubble) is seen.
    doc.addEventListener('pointerdown', listen, true);
    doc.addEventListener('focusin', listen, true);
    doc.addEventListener('scroll', listen, true);
    doc.addEventListener('keydown', listen);
    return () => {
      if (open === dismiss) open = null;
      doc.removeEventListener('pointerdown', listen, true);
      doc.removeEventListener('focusin', listen, true);
      doc.removeEventListener('scroll', listen, true);
      doc.removeEventListener('keydown', listen);
    };
  }, [panel, toggle, anchor, exclusive]);
}
