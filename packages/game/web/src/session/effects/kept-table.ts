import type { PrintedCard } from '@multiverse/game-server-sdk';
import { Recording } from '../../presentation/replay.ts';
import type { LiveLog } from '../../presentation/live-log.ts';
import type { HeldPasses } from '../../decisions/priority-stops.ts';

export type { HeldPasses };

/** What only the open page knows of a running game, kept for its tab so a
 * reload, Resume or a return from Play carries on: the log it read with
 * the cards it names, replay captions, the passes held and the order the
 * hand was dragged into. The next game replaces them. */
const CHOICES = 'multiverse-game-choices';
const LOG = 'multiverse-game-log', PASSES = 'multiverse-game-passes', HAND = 'multiverse-game-hand', CARDS = 'multiverse-game-cards';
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
export function keepLog(log: LiveLog, cards: readonly PrintedCard[]) {
  keep(LOG, log.scope, { ...log, called: [...log.called], aimed: [...log.aimed], begun: null });
  keep(CARDS, log.scope, cards);
}
export function keepChoices(scope: string, recording: Recording) {
  keep(CHOICES, scope, { entries: recording.choiceEntries(), pending: recording.pendingChoice });
}
// Only the open tab holds the steps. After a host restart its recent history
// may no longer reach back to the opening, even on an immediate Resume.
let live: { scope: string; recording: Recording } | null = null;
export function forgetRecording() {
  live = null;
  forget(CHOICES);
}
export function resumeRecording(scope: string): Recording {
  if (live?.scope === scope) return live.recording;
  const recording = new Recording();
  // Protect decisions from folding before the first live or backfilled steps arrive.
  const kept = take<{ entries: ReturnType<Recording['choiceEntries']>; pending: Recording['pendingChoice'] }>(CHOICES, scope);
  if (kept) {
    recording.pendingChoice = kept.pending;
    recording.merge([], kept.entries, false);
  }
  live = { scope, recording };
  return recording;
}
export const takeCards = (scope: string) => take<readonly PrintedCard[]>(CARDS, scope) ?? [];
export function takeLog(scope: string): LiveLog | null {
  const kept = take<Omit<LiveLog, 'called' | 'aimed'> & Record<'called' | 'aimed', Iterable<[string, never]>>>(LOG, scope);
  return kept && { ...kept, called: new Map(kept.called), aimed: new Map(kept.aimed) };
}
export const keepPasses = (scope: string, held: HeldPasses) => keep(PASSES, scope, held);
export const takePasses = (scope: string) => take<HeldPasses>(PASSES, scope);
/** An empty order, as of a finished game, keeps nothing. */
export const keepHand = (scope: string, order: readonly string[]) => order.length ? keep(HAND, scope, order) : forget(HAND);
export const takeHand = (scope: string) => take<readonly string[]>(HAND, scope);
