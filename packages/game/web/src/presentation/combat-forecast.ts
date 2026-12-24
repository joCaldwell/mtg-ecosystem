import type { Observation } from '@multiverse/game-server-sdk';
import type { PlayForecast } from '@multiverse/game-ui';
import { seatHandle } from './live-printings.ts';

export type CombatForecast = NonNullable<Observation['combat_forecast']>[number];

/** A row in the seat's words; undefined without a result. Core's numbers show
 * as they come: nothing here adds, compares or judges them. A life total
 * below zero that core doesn't call a loss (the player can't lose) is not
 * shown. `commanders` are the names the seats' commander damage goes by, by
 * designation. */
export function combatForecast({ blocks, result }: CombatForecast, commanders: ReadonlyMap<string, string>): PlayForecast | undefined {
  if (!result) return undefined;
  const { damage, life, poison, loses } = result;
  const hurt = damage !== '0', poisoned = result.poison_added !== '0';
  const open = blocks ? '' : ' if unblocked';
  if (loses) {
    const top = loses === 'commander_damage' ? result.commanders?.[0] : undefined, name = top && commanders.get(top.designation);
    const note = loses === 'poison' ? `Poison ${poison}${open}` : name ? `${name} ${top.damage}${open}` : blocks ? `${damage} damage` : `${damage}${open}`;
    const cause = loses === 'poison' ? `poison ${poison}` : name ? `commander damage ${top.damage} from ${name}` : `${damage} combat damage`;
    return { total: 'Lethal', lethal: true, note, label: `Lethal${open}: ${cause}` };
  }
  if (poisoned && !hurt) return { lead: 'Poison', total: poison, note: `${result.poison_added}${open || ' poison'}`,
    label: `Combat adds ${result.poison_added} poison${open}: poison ${poison}` };
  if (life.startsWith('-')) return undefined;
  return { lead: '→', total: life, note: `${damage}${open || ' damage'}${poisoned ? ` · Poison ${poison}` : ''}`,
    label: `${damage} combat damage${open}: life ${life}${poisoned ? `, poison ${poison}` : ''}` };
}

/** The players' rows by seat handle, without those of attacked planeswalkers. */
export function seatForecasts(rows: readonly CombatForecast[] | undefined, commanders: ReadonlyMap<string, string>): ReadonlyMap<string, PlayForecast> {
  return new Map((rows ?? []).flatMap((row) => { const said = row.permanent ? undefined : combatForecast(row, commanders); return said ? [[seatHandle(row.player), said] as const] : []; }));
}
