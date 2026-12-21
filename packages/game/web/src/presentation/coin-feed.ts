import type { View } from './live-printings.ts';

type Outcome = NonNullable<View['random_outcomes']>[number];

/** A coin flip or a die roll the engine published, replayed beside its source. */
export interface QueuedCoin {
  readonly outcome: Outcome;
  readonly prompt: string | null;
}

const MAX_PENDING_COINS = 3;

export interface CoinFeed {
  readonly scope: string;
  readonly lastId: number;
  readonly queue: readonly QueuedCoin[];
}

/** The producer publishes a retained, oldest-first window of game-monotonic
 * IDs (#696). Retain its high-water mark across gaps and reconnects. The
 * first view establishes a baseline, even when its window is empty. Coin
 * flips and die rolls share the ID sequence and queue alike. */
export function observeCoins(feed: CoinFeed | null, scope: string, outcomes: readonly Outcome[], prompt: string | null): CoinFeed {
  const first = feed?.scope !== scope;
  let lastId = first ? -1 : feed.lastId;
  const added: QueuedCoin[] = [];
  for (const outcome of outcomes) {
    if (outcome.id <= lastId) continue;
    lastId = outcome.id;
    if (!first && (outcome.kind === 'coin' ? outcome.coins.length : outcome.dice.length)) added.push({ outcome, prompt });
  }
  if (!first && lastId === feed.lastId) return feed;
  if (first) return { scope, lastId, queue: [] };
  const [active, ...pending] = feed.queue;
  const latest = [...pending, ...added].slice(-MAX_PENDING_COINS);
  // A new publication can replace waiting results without cutting off a toss.
  return { scope, lastId, queue: active ? [active, ...latest] : latest };
}

/** Only a new prompt that needs the player can shorten the notice. */
export function coinPromptInterrupts(previous: string | null, current: string | null, passing: boolean): boolean {
  return current !== null && current !== previous && !passing;
}
