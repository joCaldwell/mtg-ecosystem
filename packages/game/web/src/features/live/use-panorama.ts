import { useCallback, useMemo, useState } from 'react';
import type { PlayTableModel } from '@multiverse/game-ui';

/** A seat pick opens its full board. Toggling layouts keeps
 * both the focused board and the whole order, including seats off screen. */
export function usePanorama(model: PlayTableModel, count: number, setFocus: (seat: string | null) => void) {
  const [enabled, setEnabled] = useState(false);
  const [assigned, setAssigned] = useState<readonly string[]>([]);
  const order = useMemo(() => {
    const available = (model.opponents ?? []).filter(s => s.battlefield && !s.out).map(s => s.id);
    return [...assigned.filter(id => available.includes(id)), ...available.filter(id => !assigned.includes(id))];
  }, [assigned, model.opponents]);
  const limit = Math.min(4, order.length + 1);
  const available = limit > 1 && model.handReveal !== 'full';
  const active = available && enabled;
  const toggle = useCallback(() => setEnabled(on => !on), []);
  const show = useCallback((seat: string | null) => {
    setEnabled(false);
    setFocus(seat);
  }, [setFocus]);
  const panorama = useMemo(() => active ? {
    seats: order.slice(0, count - 1),
    swap: (from: string, to: string) => {
      if (from === to || !order.includes(from) || !order.includes(to)) return;
      setAssigned(order.map(id => id === from ? to : id === to ? from : id));
    },
  } : undefined, [active, count, order]);
  return { active, available, limit, toggle, show, panorama };
}
