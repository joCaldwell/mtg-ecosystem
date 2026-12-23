import { useCallback, useMemo, useReducer, useState } from 'react';
import type { PlayTableModel } from '@multiverse/game-ui';

function exchange(order: readonly string[], from: string, to: string) {
  return order.map(id => id === from ? to : id === to ? from : id);
}

/** A seat pick opens its full board. Toggling layouts keeps both the
 * focused board and the whole order, including seats off screen. */
export function usePanorama(model: PlayTableModel, count: number, setFocus: (seat: string | null) => void) {
  const [enabled, setEnabled] = useState(false);
  const [assigned, setAssigned] = useState<readonly string[]>([]);
  const [manualRevision, changed] = useReducer((n: number) => n + 1, 0);
  const order = useMemo(() => {
    const available = (model.opponents ?? []).filter(s => s.battlefield && !s.out).map(s => s.id);
    return [...assigned.filter(id => available.includes(id)), ...available.filter(id => !assigned.includes(id))];
  }, [assigned, model.opponents]);
  const limit = Math.min(4, order.length + 1);
  const available = limit > 1 && model.handReveal !== 'full';
  const active = available && enabled;
  const toggle = useCallback(() => { changed(); setEnabled(on => !on); }, []);
  const show = useCallback((seat: string | null) => {
    changed();
    setEnabled(false);
    setFocus(seat);
  }, [setFocus]);
  const assign = useCallback((next: readonly string[]) => { changed(); setAssigned(next); }, []);
  return { active, available, limit, toggle, show, order, count, assign, manualRevision, changed };
}

/** Borrow the last mat only while a decision needs an absent opponent.
 * A manual replacement wins for this request. Edits on other mats keep
 * their own assignments without pinning the temporary seat. */
export function useDecisionMats({ active, order, count, assign }: ReturnType<typeof usePanorama>, identity: string, needed: string | null | undefined) {
  // Undefined holds a pending answer. Null ends the request.
  const [held, setHeld] = useState<{ identity: string; seat: string; dismissed: boolean } | null>(null);
  const request = held?.identity === identity && (needed === undefined || held.seat === needed)
    ? held : needed ? { identity, seat: needed, dismissed: false } : null;
  if (held !== request) setHeld(request);
  return useMemo(() => {
    if (!active) return undefined;
    const seats = order.slice(0, count - 1);
    const seat = request?.dismissed ? null : request?.seat;
    const displaced = seat && order.includes(seat) && !seats.includes(seat) ? seats.at(-1) : null;
    if (displaced && seat) seats[seats.length - 1] = seat;
    return {
      seats,
      swap: (from: string, to: string) => {
        if (from === to || !order.includes(from) || !order.includes(to)) return;
        const explicit = seat && (from === seat || to === seat);
        if (explicit && request) setHeld({ ...request, dismissed: true });
        const base = explicit && displaced ? exchange(order, displaced, seat) : order;
        assign(exchange(base, from, to));
      },
    };
  }, [active, order, count, assign, request]);
}
