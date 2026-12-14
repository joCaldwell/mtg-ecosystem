import { useLayoutEffect, useRef, useState, type CSSProperties, type HTMLAttributes, type ReactNode, type RefObject } from 'react';
import styles from './FloatPanel.module.css';

/** A viewport box a panel opens beside: a card, a pile, or a pointer (zero size). */
export interface FloatSource { readonly left: number; readonly top: number; readonly right: number; readonly bottom: number }
export type FloatSide = 'right' | 'left' | 'above' | 'below';

/** Where a panel of `size` goes by `source` in a viewport of `view`: on the
 * preferred side, else the opposite side, else above, else below, the first
 * that fits whole; with none, the preferred side clamped inside the viewport
 * (covering the source only then). Sides keep the source's top; above and
 * below centre on it. Always at least `margin` inside the viewport. */
export function placeFloat(source: FloatSource, size: { width: number; height: number }, view: { width: number; height: number },
  prefer: FloatSide = 'right', gap = 8, margin = 8): { left: number; top: number } {
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, Math.max(lo, hi)));
  const x = (left: number) => clamp(left, margin, view.width - size.width - margin);
  const y = (top: number) => clamp(top, margin, view.height - size.height - margin);
  const middle = (source.left + source.right) / 2 - size.width / 2;
  const at: Record<FloatSide, { left: number; top: number; fits: boolean }> = {
    right: { left: source.right + gap, top: y(source.top), fits: source.right + gap + size.width <= view.width - margin },
    left: { left: source.left - gap - size.width, top: y(source.top), fits: source.left - gap - size.width >= margin },
    above: { left: x(middle), top: source.top - gap - size.height, fits: source.top - gap - size.height >= margin },
    below: { left: x(middle), top: source.bottom + gap, fits: source.bottom + gap + size.height <= view.height - margin },
  };
  const opposite: Record<FloatSide, FloatSide> = { right: 'left', left: 'right', above: 'below', below: 'above' };
  const order: FloatSide[] = [prefer, opposite[prefer], ...(['above', 'below', 'right', 'left'] as const)];
  const side = order.find((s) => at[s].fits) ?? prefer;
  return { left: x(at[side].left), top: y(at[side].top) };
}

/** The table's one contextual panel (design A "Float"): a frosted dark card
 * in the top layer beside its source, never past the viewport. Menus,
 * counters and other small choosers render in it. A `title` adds the head:
 * Back while drilled in, the title, and × (`onDismiss`). The caller owns
 * dismissal (its `popover` mode, `useDismiss`) through `panelRef`. */
export function FloatPanel({ panelRef, source, prefer, popover = 'manual', title, onBack, onDismiss, layoutKey, className, style, children, ...rest }: {
  panelRef?: RefObject<HTMLDivElement | null>;
  /** Read when the panel opens or its content changes size. */
  source: () => FloatSource;
  prefer?: FloatSide | undefined;
  popover?: 'manual' | 'auto';
  title?: ReactNode;
  onBack?: (() => void) | undefined;
  onDismiss?: (() => void) | undefined;
  /** Changes when the content is replaced, such as a drill-in: placement runs again. */
  layoutKey?: string | undefined;
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLDivElement>, 'title' | 'popover' | 'children'>) {
  const own = useRef<HTMLDivElement>(null);
  const root = panelRef ?? own;
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const read = useRef(source);
  read.current = source;
  useLayoutEffect(() => {
    const element = root.current;
    if (!element) return;
    if (element.showPopover && !element.matches(':popover-open')) element.showPopover();
    const view = element.ownerDocument.defaultView;
    const place = () => {
      const { width, height } = element.getBoundingClientRect();
      const next = placeFloat(read.current(), { width, height }, { width: view?.innerWidth ?? width, height: view?.innerHeight ?? height }, prefer);
      setPosition((prev) => prev && prev.left === next.left && prev.top === next.top ? prev : next);
    };
    place();
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(place);
    observer?.observe(element);
    return () => observer?.disconnect();
  }, [layoutKey, prefer]); // eslint-disable-line react-hooks/exhaustive-deps
  const placed: CSSProperties = position ?? { left: 0, top: 0, visibility: 'hidden' };
  return <div ref={root} popover={popover} data-play-popup="" className={`${styles.panel} ${className ?? ''}`}
    style={{ ...style, ...placed }} {...rest}>
    {title != null && <div className={styles.head}>
      {onBack && <button type="button" className={styles.back} onClick={onBack}>‹ Back</button>}
      <span className={styles.title}>{title}</span>
      {onDismiss && <button type="button" className={styles.close} aria-label="Close" tabIndex={-1} onClick={onDismiss}>×</button>}
    </div>}
    {children}
  </div>;
}

/** The Float body's shared parts, for controls inside a `FloatPanel` or a
 * table overlay drawn as one: rows, rules, quick-pick chips, a − n + stepper,
 * a text field and the go button. */
export const float = {
  surface: styles.surface!, head: styles.head!, title: styles.title!, close: styles.close!, row: styles.row!, label: styles.label!,
  detail: styles.detail!, kbd: styles.kbd!, rule: styles.rule!, chips: styles.chips!, stepper: styles.stepper!, value: styles.value!,
  line: styles.line!, field: styles.field!, go: styles.go!,
};
