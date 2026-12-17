/** A viewport box a panel opens beside: a card, a pile, or a pointer (zero size). */
export interface FloatSource { readonly left: number; readonly top: number; readonly right: number; readonly bottom: number }
export type FloatSide = 'right' | 'left' | 'above' | 'below';

/** Where a panel of `size` goes by `source` in a viewport of `view`: on the
 * preferred side, else the opposite side, else above, else below, the first
 * that fits whole; with none, the preferred side clamped inside the viewport
 * (covering the source only then). Sides keep the source's top; above and
 * below centre on it. Always at least `margin` inside the viewport, and that
 * far above `bar` (the decision bar) when it would cover it and there is room,
 * unless it opens from the bar itself. */
export function placeFloat(source: FloatSource, size: { width: number; height: number }, view: { width: number; height: number },
  prefer: FloatSide = 'right', bar?: FloatSource, gap = 8, margin = 8): { left: number; top: number } {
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
  const place = { left: x(at[side].left), top: y(at[side].top) };
  const inBar = bar && source.top >= bar.top && source.bottom <= bar.bottom && source.left >= bar.left && source.right <= bar.right;
  const covers = bar && !inBar && place.top < bar.bottom && place.top + size.height > bar.top &&
    place.left < bar.right && place.left + size.width > bar.left;
  return covers && bar.top - size.height >= 2 * margin ? placeFloat(source, size, { width: view.width, height: bar.top }, prefer, undefined, gap, margin) : place;
}
