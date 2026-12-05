import { useEffect, useRef, type RefObject } from 'react';

/** What closes a `popover="manual"` panel the table opened: a press that
 * starts outside it, or Escape that reaches the document. Only a press's
 * start counts, so the release of the gesture that opened the panel never
 * closes it: on Linux a right-click's `contextmenu` fires on mouse down and
 * native light dismiss would close the new menu on the button's release
 * (as it would a touch long-press). A press on `toggle`, a popup button that
 * opens and closes the panel itself, is left to that button. Pure, for tests. */
export function dismisses(event: { readonly type: string; readonly key?: string; readonly defaultPrevented?: boolean; composedPath?: () => readonly unknown[] },
  panel: unknown, toggle?: unknown): boolean {
  if (event.type === 'keydown') return event.key === 'Escape' && !event.defaultPrevented;
  if (event.type !== 'pointerdown') return false;
  const path = event.composedPath?.() ?? [];
  return !path.includes(panel) && !(toggle && path.includes(toggle));
}

/** Calls `onDismiss` on an outside press or a document Escape while the
 * panel is mounted (see `dismisses`). */
export function useDismiss(panel: RefObject<HTMLElement | null>, onDismiss: () => void, toggle?: HTMLElement | null) {
  const latest = useRef(onDismiss);
  latest.current = onDismiss;
  useEffect(() => {
    const element = panel.current;
    if (!element) return;
    const doc = element.ownerDocument;
    const listen = (event: Event) => { if (dismisses(event as PointerEvent | KeyboardEvent, element, toggle)) latest.current(); };
    // Capture, so a target that stops its own presses still closes the panel.
    doc.addEventListener('pointerdown', listen, true);
    doc.addEventListener('keydown', listen);
    return () => {
      doc.removeEventListener('pointerdown', listen, true);
      doc.removeEventListener('keydown', listen);
    };
  }, [panel, toggle]);
}
