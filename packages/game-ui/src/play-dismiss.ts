import { useEffect, useRef, type RefObject } from 'react';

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
    const listen = (event: Event) => { if (dismisses(event, element, { toggle, anchor })) dismiss(); };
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
