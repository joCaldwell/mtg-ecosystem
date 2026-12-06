import assert from 'node:assert/strict';
import test from 'node:test';
import { observeCoins } from '../web/src/presentation/coin-feed.ts';
import type { View } from '../web/src/presentation/live-play.ts';

function flip(id: number): NonNullable<View['random_outcomes']>[number] {
  return { kind: 'coin', id, turn: 1, player: 0, source: { kind: 'effect' }, coins: [{ heads: true }] };
}

test('initial and reconnect views never replay retained IDs, and fresh IDs queue in publication order', () => {
  const first = observeCoins(null, 'match', [flip(0), flip(1)], null);
  assert.deepEqual(first.queue, []);
  const next = observeCoins(first, 'match', [flip(1), flip(2), flip(3)], 'priority');
  assert.deepEqual(next.queue.map(({ outcome, prompt }) => [outcome.id, prompt]), [[2, 'priority'], [3, 'priority']]);
  const dismissed = { ...next, queue: [] };
  assert.equal(observeCoins(dismissed, 'match', [], null), dismissed);
  assert.equal(observeCoins(dismissed, 'match', [flip(1), flip(2), flip(3)], null), dismissed);
  assert.deepEqual(observeCoins(dismissed, 'other-match', [flip(0)], null).queue, []);
  assert.deepEqual(observeCoins(observeCoins(null, 'new', [], null), 'new', [flip(0)], null).queue.map((item) => item.outcome.id), [0]);
});
