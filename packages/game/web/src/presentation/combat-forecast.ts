import type { PlayAmount, PlayForecast } from '@multiverse/game-ui';
import { seatHandle } from './live-printings.ts';

/** Core's word on what combat damage will do to one attacked player, as the
 * wire carries it. A local mirror until the SDK generates it (BOARD-14): then
 * this type and `wireRows` go. */
export interface CombatForecast {
  readonly player: number;
  /** That player's blocks are in the numbers. */
  readonly blocks: boolean;
  /** Left out when core cannot say. */
  readonly result?: {
    readonly damage: PlayAmount;
    readonly life: PlayAmount;
    readonly poison_added: PlayAmount;
    readonly poison: PlayAmount;
    /** Each commander's total on the player afterwards, highest first. */
    readonly commanders?: readonly { readonly designation: string; readonly damage: PlayAmount }[];
    readonly loses?: 'life' | 'poison' | 'commander_damage';
  };
}
/** The rows of a view's observation or of a draft check's reply. */
export function wireRows(from: object | null | undefined): readonly CombatForecast[] | undefined {
  const { combat_forecast, forecast } = (from ?? {}) as { combat_forecast?: readonly CombatForecast[]; forecast?: readonly CombatForecast[] };
  return combat_forecast ?? forecast;
}

/** A row in the seat's words; undefined without a result. Core's numbers show
 * as they come: nothing here adds, compares or judges them. `commanders` are
 * the names the seats' commander damage goes by, by designation. */
export function combatForecast({ blocks, result }: CombatForecast, commanders: ReadonlyMap<string, string>): PlayForecast | undefined {
  if (!result) return undefined;
  const { damage, life, poison, loses } = result;
  const hurt = String(damage) !== '0', poisoned = String(result.poison_added) !== '0';
  const open = blocks ? '' : ' if unblocked';
  if (loses) {
    const top = loses === 'commander_damage' ? result.commanders?.[0] : undefined, name = top && commanders.get(top.designation);
    const note = loses === 'poison' ? `Poison ${poison}${open}` : name ? `${name} ${top.damage}${open}` : blocks ? `${damage} damage` : `${damage}${open}`;
    const cause = loses === 'poison' ? `poison ${poison}` : name ? `commander damage ${top.damage} from ${name}` : `${damage} combat damage`;
    return { total: 'Lethal', lethal: true, note, label: `Lethal${open}: ${cause}` };
  }
  if (poisoned && !hurt) return { lead: 'Poison', total: String(poison), note: `${result.poison_added}${open || ' poison'}`,
    label: `Combat adds ${result.poison_added} poison${open}: poison ${poison}` };
  return { lead: '→', total: String(life), note: `${damage}${open || ' damage'}${poisoned ? ` · Poison ${poison}` : ''}`,
    label: `${damage} combat damage${open}: life ${life}${poisoned ? `, poison ${poison}` : ''}` };
}

/** The rows by seat handle. */
export function seatForecasts(rows: readonly CombatForecast[] | undefined, commanders: ReadonlyMap<string, string>): ReadonlyMap<string, PlayForecast> {
  return new Map((rows ?? []).flatMap((row) => { const said = combatForecast(row, commanders); return said ? [[seatHandle(row.player), said] as const] : []; }));
}
