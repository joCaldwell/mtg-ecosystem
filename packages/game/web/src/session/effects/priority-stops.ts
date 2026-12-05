import { parseStops, type PriorityStops } from '../../decisions/priority-stops.ts';

export type { PriorityStops };

/** Phase stops are one account's preference in this browser only: never
 * journaled or sent to the host, and keyed by the product account so two
 * accounts sharing a browser never share stops. Without an account (the
 * standalone table), or with unreadable or blocked storage, every stop holds
 * and changes last for this page only, so the client passes nothing unasked. */
type StopStorage = Pick<Storage, 'getItem' | 'setItem'>;
const STOPS_KEY = 'multiverse.game.stops.v1';
export function stopsKey(account: string): string {
  return `${STOPS_KEY}:${account}`;
}
function browserStorage(): StopStorage | undefined {
  try { return globalThis.localStorage ?? undefined; } catch { return undefined; }
}
export function loadStops(account: string | undefined, storage: StopStorage | undefined = browserStorage()): PriorityStops {
  if (!account || !storage) return parseStops(null);
  try { return parseStops(JSON.parse(storage.getItem(stopsKey(account)) ?? 'null')); } catch { return parseStops(null); }
}
export function saveStops(account: string | undefined, stops: PriorityStops, storage: StopStorage | undefined = browserStorage()): void {
  if (!account || !storage) return;
  try { storage.setItem(stopsKey(account), JSON.stringify(stops)); } catch { /* kept for this page only */ }
}
