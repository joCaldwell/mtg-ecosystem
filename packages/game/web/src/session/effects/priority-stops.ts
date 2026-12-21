import { DEFAULT_STOPS, STOP_PRESETS, migrateStops, parseMutes, parseRules, parseStops, type AbilityMute, type PassRule, type PriorityStops } from '../../decisions/priority-stops.ts';

export type { AbilityMute, PassRule, PriorityStops };

/** Stops and trigger rules are one account's preference in this browser
 * only: never journaled or sent to the host, and keyed by the product
 * account so two accounts sharing a browser never share them. Without an
 * account (the standalone table), or with unreadable or blocked storage,
 * the defaults hold and changes last for this page only. */
type StopStorage = Pick<Storage, 'getItem' | 'setItem'>;
const STOPS_KEY = 'multiverse.game.stops.v2';
const OLD_STOPS_KEY = 'multiverse.game.stops.v1';
const RULES_KEY = 'multiverse.game.pass-rules.v1';
/** This-game rules and mutes are kept for this many recent games at most. */
const KEPT_GAMES = 8;
export function stopsKey(account: string): string {
  return `${STOPS_KEY}:${account}`;
}
export function rulesKey(account: string): string {
  return `${RULES_KEY}:${account}`;
}
function browserStorage(): StopStorage | undefined {
  try { return globalThis.localStorage ?? undefined; } catch { return undefined; }
}
function read(storage: StopStorage, key: string): { found: boolean; value: unknown } {
  const text = storage.getItem(key);
  if (text === null) return { found: false, value: null };
  try { return { found: true, value: JSON.parse(text) }; } catch { return { found: true, value: undefined }; }
}

/** Saved stops; before any, the stops of the older format, moved over. */
export function loadStops(account: string | undefined, storage: StopStorage | undefined = browserStorage()): PriorityStops {
  if (!account || !storage) return DEFAULT_STOPS;
  try {
    const saved = read(storage, stopsKey(account));
    // Saved but unreadable is damaged: Full control.
    if (saved.found) return saved.value == null ? STOP_PRESETS.full : parseStops(saved.value);
    const old = read(storage, `${OLD_STOPS_KEY}:${account}`);
    return old.found ? migrateStops(old.value) : DEFAULT_STOPS;
  } catch { return DEFAULT_STOPS; }
}
export function saveStops(account: string | undefined, stops: PriorityStops, storage: StopStorage | undefined = browserStorage()): void {
  if (!account || !storage) return;
  try { storage.setItem(stopsKey(account), JSON.stringify(stops)); } catch { /* kept for this page only */ }
}

/** Trigger rules, every game's and this game's, and this game's ability
 * mutes, by game id. */
export interface PassRules {
  readonly every: readonly PassRule[];
  readonly game: readonly PassRule[];
  readonly mutes: readonly AbilityMute[];
}
export const NO_RULES: PassRules = { every: [], game: [], mutes: [] };
interface SavedRules { every: unknown; games: Record<string, unknown> }
function readRules(account: string, storage: StopStorage): SavedRules {
  const saved = read(storage, rulesKey(account)).value;
  const r = saved && typeof saved === 'object' && !Array.isArray(saved) ? saved as Record<string, unknown> : {};
  const games = r.games && typeof r.games === 'object' && !Array.isArray(r.games) ? r.games as Record<string, unknown> : {};
  return { every: r.every, games };
}
export function loadRules(account: string | undefined, game: string | null, storage: StopStorage | undefined = browserStorage()): PassRules {
  if (!account || !storage) return NO_RULES;
  try {
    const saved = readRules(account, storage);
    const here = game ? saved.games[game] as { rules?: unknown; mutes?: unknown } | undefined : undefined;
    return { every: parseRules(saved.every), game: parseRules(here?.rules), mutes: parseMutes(here?.mutes) };
  } catch { return NO_RULES; }
}
/** Saves the rules; `ended` drops this game's rules and mutes (the game is
 * over). Older games' beyond the last few are dropped. */
export function saveRules(account: string | undefined, game: string | null, rules: PassRules, ended = false,
  storage: StopStorage | undefined = browserStorage()): void {
  if (!account || !storage) return;
  try {
    const saved = readRules(account, storage);
    const games = Object.entries(saved.games).filter(([id]) => id !== game);
    if (game && !ended && (rules.game.length || rules.mutes.length)) games.push([game, { rules: rules.game, mutes: rules.mutes }]);
    storage.setItem(rulesKey(account), JSON.stringify({ every: rules.every, games: Object.fromEntries(games.slice(-KEPT_GAMES)) }));
  } catch { /* kept for this page only */ }
}
