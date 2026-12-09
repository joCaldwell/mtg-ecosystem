import assert from 'node:assert/strict';
import test from 'node:test';
import { coinSummary } from '../src/coin-result.ts';

test('coin summaries retain exact face, call and winner with singular counts', () => {
  assert.equal(coinSummary([{ heads: false, call: 'heads', won: false }]).text, 'Tails · called heads · Lost');
  assert.equal(coinSummary([{ heads: true }, { heads: true }, { heads: false }]).text, '2 heads · 1 tail');
  assert.equal(coinSummary([{ heads: true }, { heads: false }, { heads: false }]).text, '1 head · 2 tails');
  assert.equal(coinSummary([{ heads: false, call: 'heads' }]).text, 'Tails · called heads');
  assert.equal(coinSummary([{ heads: true, call: 'heads', won: true }, { heads: false, call: 'heads', won: false }]).text,
    '1 head · 1 tail · called heads · 1 won · 1 lost');
});
