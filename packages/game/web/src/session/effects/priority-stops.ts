import { parseStops, type PriorityStops } from '../../decisions/priority-stops.ts';

export type { PriorityStops };

/** Phase stops are the viewer's preference in this browser only: never
 * journaled or sent to the host. Unreadable or blocked storage means every
 * stop, so the client passes nothing for the player. */
const STOPS_KEY = 'multiverse.game.stops.v1';
export function loadStops(): PriorityStops {
  try { return parseStops(JSON.parse(globalThis.localStorage?.getItem(STOPS_KEY) ?? 'null')); } catch { return parseStops(null); }
}
export function saveStops(stops: PriorityStops): void {
  try { globalThis.localStorage?.setItem(STOPS_KEY, JSON.stringify(stops)); } catch { /* kept for this page only */ }
}
