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

test('a die roll advances the high-water mark without queueing a coin', () => {
  const first = observeCoins(null, 'match', [], null);
  const roll: NonNullable<View['random_outcomes']>[number] = {
    kind: 'dice', id: 0, turn: 1, player: 0, source: { kind: 'effect' }, dice: [{ sides: 20, natural: 7 }],
  };
  const next = observeCoins(first, 'match', [roll, flip(1)], null);
  assert.deepEqual(next.queue.map(({ outcome }) => outcome.id), [1]);
  assert.equal(next.lastId, 1);
  const rolled = observeCoins(first, 'match', [roll], null);
  assert.deepEqual(rolled.queue, []);
  assert.equal(rolled.lastId, 0);
});
