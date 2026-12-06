import type { View } from './live-play.ts';

type Outcome = NonNullable<View['random_outcomes']>[number];

export interface QueuedCoin {
  readonly outcome: Outcome;
  readonly prompt: string | null;
}

export interface CoinFeed {
  readonly scope: string;
  readonly lastId: number;
  readonly queue: readonly QueuedCoin[];
}

/** The producer publishes a retained, oldest-first window of game-monotonic
 * IDs (#696). Retain its high-water mark across gaps and reconnects. The
 * first view establishes a baseline, even when its window is empty. */
export function observeCoins(feed: CoinFeed | null, scope: string, outcomes: readonly Outcome[], prompt: string | null): CoinFeed {
  const first = feed?.scope !== scope;
  let lastId = first ? -1 : feed.lastId;
  const added: QueuedCoin[] = [];
  for (const outcome of outcomes) {
    if (outcome.id <= lastId) continue;
    lastId = outcome.id;
    if (!first && outcome.coins.length) added.push({ outcome, prompt });
  }
  if (!first && lastId === feed.lastId) return feed;
  return { scope, lastId, queue: first ? [] : [...feed.queue, ...added] };
}
