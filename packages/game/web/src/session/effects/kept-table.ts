import type { LiveLog } from '../../presentation/live-log.ts';
import type { HeldPasses } from '../../decisions/priority-stops.ts';

export type { HeldPasses };

/** What only the open page knows of a running game, kept for its tab so a
 * reload, Resume or a return from Play carries on: the log it read, and the
 * passes held. The tab keeps one game's; the next game's replace them. */
const LOG = 'multiverse-game-log', PASSES = 'multiverse-game-passes';
function keep(key: string, scope: string, value: unknown) {
  try { sessionStorage.setItem(key, JSON.stringify({ scope, value })); } catch { forget(key); }
}
function forget(key: string) { try { sessionStorage.removeItem(key); } catch { /* nothing kept */ } }
/** `scope`'s kept value, taken out: one an older build wrote can break a page only once. */
function take<T>(key: string, scope: string): T | null {
  try {
    const kept = JSON.parse(sessionStorage.getItem(key) ?? 'null') as { scope: string; value: T } | null;
    forget(key);
    return kept?.scope === scope ? kept.value : null;
  } catch { return null; }
}
export const keepLog = (log: LiveLog) => keep(LOG, log.scope, { ...log, called: [...log.called] });
export function takeLog(scope: string): LiveLog | null {
  const kept = take<Omit<LiveLog, 'called'> & { readonly called: Iterable<[string, never]> }>(LOG, scope);
  return kept && { ...kept, called: new Map(kept.called) };
}
export const keepPasses = (scope: string, held: HeldPasses) => keep(PASSES, scope, held);
export const takePasses = (scope: string) => take<HeldPasses>(PASSES, scope);
