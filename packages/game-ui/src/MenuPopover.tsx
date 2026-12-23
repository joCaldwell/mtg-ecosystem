import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import styles from './TableBar.module.css';

// Fallback panels share one Escape stack per document, keyed by a registered
// symbol so the host's own layers (multiverse `ui/internal.ts`) join it: one
// Escape closes only the topmost surface.
const ESCAPE_LAYERS = Symbol.for('mtg.escapeLayers');
function escapeLayersOf(doc: object): (() => void)[] {
  const owner = doc as { [ESCAPE_LAYERS]?: (() => void)[] };
  return owner[ESCAPE_LAYERS] ??= [];
}

/** Where a box of `size` goes beside `anchor` in a viewport of `view`: the
 * preferred side if it fits, else the opposite side if that fits or has
 * more room, clamped inside the viewport. */
function placeNear(anchor: DOMRect, size: { width: number; height: number }, view: { width: number; height: number },
  prefer: 'below' | 'above', align: 'start' | 'end' | 'center'): { left: number; top: number } {
  const gap = 4, margin = 8;
  const below = view.height - margin - (anchor.bottom + gap), above = anchor.top - gap - margin;
  const side = prefer === 'below'
    ? below < size.height && (above >= size.height || above > below) ? 'above' : 'below'
    : above < size.height && (below >= size.height || below > above) ? 'below' : 'above';
  const top = side === 'below' ? anchor.bottom + gap : anchor.top - gap - size.height;
  const left = align === 'end' ? anchor.right - size.width : align === 'center' ? anchor.left + (anchor.width - size.width) / 2 : anchor.left;
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, Math.max(lo, hi)));
  return { left: clamp(left, margin, view.width - size.width - margin), top: clamp(top, margin, view.height - size.height - margin) };
}

/** A panel by its anchor in the top layer: anchor-positioned where CSS
 * supports it, measured otherwise. Native light dismiss closes it where the
 * browser knows its source; elsewhere an outside press or Escape does.
 * `onClose` says `outside` when focus has left both panel and anchor. */
export function MenuPopover({ anchor, open, onClose, placement, align, manual, variant, narrow, className, children }: {
  anchor: HTMLElement | null;
  open: boolean;
  onClose: (reason?: 'outside' | 'escape') => void;
  placement: 'below' | 'above';
  align: 'start' | 'end' | 'center';
  manual?: boolean | undefined;
  variant?: 'settings' | undefined;
  narrow?: boolean | undefined;
  className?: string | undefined;
  children: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const anchorName = `--game-menu-${useId().replace(/[^a-zA-Z0-9_-]/g, '')}`;
  const nativePopover = typeof HTMLElement !== 'undefined' && Object.hasOwn(HTMLElement.prototype, 'popover');
  // Native light dismiss treats a button's <label> as outside its source;
  // labelled triggers keep manual dismissal while still in the top layer.
  const labelledAnchor = typeof HTMLButtonElement !== 'undefined' && anchor instanceof HTMLButtonElement && !!anchor.labels?.length;
  const nativeDismiss = nativePopover && !manual && !labelledAnchor && typeof ToggleEvent !== 'undefined' && 'source' in ToggleEvent.prototype;
  const anchored = nativePopover && typeof CSS !== 'undefined' && CSS.supports('position-area: block-end');
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const closeRef = useRef(onClose);
  useLayoutEffect(() => { closeRef.current = onClose; });

  useLayoutEffect(() => {
    if (!open || !anchor || !panel.current) { setPos(null); return; }
    const el = panel.current, doc = el.ownerDocument, view = doc.defaultView;
    const previousAnchor = anchor.style.getPropertyValue('anchor-name');
    if (anchored) anchor.style.setProperty('anchor-name', [previousAnchor, anchorName].filter(Boolean).join(', '));
    // beforetoggle keeps controlled state in step before another input can
    // reopen a natively dismissed panel; toggle is queued too late.
    const onToggle = (event: Event) => {
      if ((event as ToggleEvent).newState !== 'closed') return;
      const focused = doc.activeElement;
      closeRef.current(focused === anchor || (focused !== null && el.contains(focused)) ? 'escape' : 'outside');
    };
    el.addEventListener('beforetoggle', onToggle);
    if (nativePopover) (el.showPopover as (options: { source: HTMLElement }) => void)({ source: anchor });
    const place = () => {
      if (anchored || !view) return;
      const { width, height } = el.getBoundingClientRect();
      setPos(placeNear(anchor.getBoundingClientRect(), { width, height }, { width: view.innerWidth, height: view.innerHeight }, placement, align));
    };
    place();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(place);
    observer?.observe(el);
    observer?.observe(anchor);
    view?.addEventListener('resize', place);
    view?.addEventListener('scroll', place, true);
    return () => {
      el.removeEventListener('beforetoggle', onToggle);
      observer?.disconnect();
      view?.removeEventListener('resize', place);
      view?.removeEventListener('scroll', place, true);
      if (nativePopover && el.matches(':popover-open')) el.hidePopover();
      if (anchored) {
        if (previousAnchor) anchor.style.setProperty('anchor-name', previousAnchor);
        else anchor.style.removeProperty('anchor-name');
      }
    };
  }, [open, anchor, placement, align, anchored, nativePopover, anchorName]);

  useEffect(() => {
    const el = panel.current;
    if (!open || nativeDismiss || !el) return;
    const doc = el.ownerDocument;
    const onDown = (e: Event) => {
      const t = e.target as Node;
      // The anchor toggles the panel itself; closing here would reopen it.
      if (el.contains(t) || anchor?.contains(t)) return;
      if (anchor instanceof HTMLButtonElement && Array.from(anchor.labels ?? []).some((l) => l.contains(t))) {
        e.preventDefault();
        return;
      }
      closeRef.current('outside');
    };
    const close = () => closeRef.current('escape');
    const escapeLayers = escapeLayersOf(doc);
    escapeLayers.push(close);
    const onKey = (e: Event) => {
      const k = e as Event & { isComposing: boolean; keyCode: number; key: string };
      if (k.isComposing || k.keyCode === 229 || k.key !== 'Escape' || escapeLayers.at(-1) !== close) return;
      k.preventDefault(); k.stopImmediatePropagation(); close();
    };
    doc.addEventListener('pointerdown', onDown);
    doc.addEventListener('keydown', onKey, true);
    return () => {
      const index = escapeLayers.indexOf(close);
      if (index >= 0) escapeLayers.splice(index, 1);
      doc.removeEventListener('pointerdown', onDown);
      doc.removeEventListener('keydown', onKey, true);
    };
  }, [open, anchor, nativeDismiss]);

  if (!open || !anchor) return null;
  return (
    <div ref={panel} popover={nativePopover ? (nativeDismiss ? 'auto' : 'manual') : undefined}
      data-placement={placement} data-align={align} data-anchored={anchored || undefined}
      data-variant={variant} data-narrow={narrow || undefined}
      className={`${styles.menuPanel} ${className ?? ''}`}
      onKeyDown={(event) => {
        // Keep Escape inside without cancelling the browser's own dismissal.
        if (event.key === 'Escape' && !event.nativeEvent.isComposing && event.nativeEvent.keyCode !== 229) event.stopPropagation();
      }}
      style={anchored ? { positionAnchor: anchorName } as CSSProperties : pos ? { left: pos.left, top: pos.top } : { left: 0, top: 0, opacity: 0 }}>
      {children}
    </div>
  );
}
