import type { GameRound, RoundSeat } from './round-types.ts';
import type { Placed } from './live-log-details.ts';
import type { LiveLog, LogStep } from './live-log.ts';
import type { View } from './live-printings.ts';

/** Sample each committed round, including views between paints. The log has
 * already undone withdrawn casts. A gap ends cumulative counts, never life. */
export function sampleRound(log: LiveLog, cursor: string, view: View, events: LogStep['events'], lines: readonly Placed[]): GameRound[] {
  const rounds = log.rounds ?? [], previous = rounds.at(-1);
  const round = view.setup ? 0 : view.turn.round;
  const seats = view.players.map((p): RoundSeat => {
    const seat = p.player, prior = previous?.seats.find(s => s.seat === seat);
    if (prior?.out) return prior;
    const totals = view.setup || (log.view?.setup && events && round === 1) ? { damage: 0, gained: 0, drawn: 0, spells: 0 }
      : events && prior?.totals ? { ...prior.totals } : null;
    if (totals && !view.setup) {
      for (const e of events ?? []) {
        if (e.kind === 'damage_dealt' && e.controller === seat) totals.damage += Number(e.amount);
        if (e.kind === 'life_changed' && e.player === seat) totals.gained += Math.max(0, Number(e.current) - Number(e.previous));
        if (e.kind === 'drawn' && e.player === seat) totals.drawn += Number(e.count);
      }
      for (const { entry } of lines) if (entry.player === seat && entry.cast !== undefined) totals.spells++;
    }
    return { seat, life: Number(p.life), out: p.status === 'left', ...(p.lost ? { reason: p.lost } : {}),
      ...(totals && Object.values(totals).every(Number.isSafeInteger) ? { totals } : {}) };
  });
  const next = previous?.round === round ? rounds.slice(0, -1) : rounds.slice();
  next.push({ cursor, round, seats });
  return next;
}
