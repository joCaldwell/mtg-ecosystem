import type { Observation } from '@multiverse/game-server-sdk';
import type { PlayBadge, PlayCard, PlayForecast } from '@multiverse/game-ui';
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

/** An attacked planeswalker with the loyalty it has and will have; without a result, as it was. */
export function walkerForecast(card: PlayCard, rows: readonly CombatForecast[]): PlayCard {
  const row = rows.find((r) => r.permanent === card.id), now = card.counters?.find((c) => c.key === 'loyalty')?.value;
  if (!row?.result || now === undefined) return card;
  const { damage, life } = row.result, open = row.blocks ? '' : ' if unblocked';
  const mark: PlayBadge = { key: 'forecast', short: `${now} → ${life}`, ...(open ? { named: open.trim() } : {}), tone: 'bad', choice: true, label: `${damage} combat damage${open}: loyalty ${life}` };
  return { ...card, stackKey: null, marks: [...card.marks ?? [], mark] };
}
