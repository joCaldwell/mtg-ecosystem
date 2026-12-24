import assert from 'node:assert/strict';
import test from 'node:test';
import { foldLines } from '../src/log-fold.ts';

const avatar = { key: 'o7', name: "Verdant Sun's Avatar" };
const line = (key, ...parts) => ({ key, parts });
const text = (lines) => foldLines(lines).map((l) => l.parts.map((p) => (typeof p === 'string' ? p : p.name)).join(''));

test('a stretch of one line, or of one pair, reads once with a count; another line between ends it', () => {
  const fired = [1, 2, 3].map((i) => line(`t${i}`, avatar, ' triggered'));
  const pairs = [52, 53, 54].flatMap((life) => [line(`g${life}`, `Gained 1 life (${life})`), line(`r${life}`, avatar, ' resolved')]);
  assert.deepEqual(text([...fired, ...pairs, line('x', 'Drew a card'), ...fired.slice(0, 1)]),
    ["Verdant Sun's Avatar triggered ×3", 'Gained 1 life ×3 (54)', "Verdant Sun's Avatar resolved ×3", 'Drew a card', "Verdant Sun's Avatar triggered"]);
  assert.deepEqual(text([fired[0], line('o', { key: 'o8', name: "Verdant Sun's Avatar" }, ' triggered'), fired[1]]),
    ["Verdant Sun's Avatar triggered", "Verdant Sun's Avatar triggered", "Verdant Sun's Avatar triggered"]);
  const made = [1, 2, 3].map((i) => ({ ...line(`c${i}`, 'Created ', { key: 'tt', name: 'Treasure Token' }, ' ×2'), adds: true }));
  const hit = [1, 2, 3].map((i) => line(`d${i}`, 'Dealt 1 damage each to ', { key: 'tt', name: 'Treasure Token' }, ' ×2'));
  assert.deepEqual(text([...made, ...hit]), ['Created Treasure Token ×6', 'Dealt 1 damage each to Treasure Token ×2 (×3)']);
  const grew = (key, ...on) => ({ ...line(key, { key: 'bear', name: 'Bears' }, ' got 1 +1/+1 counter'), on });
  assert.deepEqual(text([grew('a', 'x'), grew('b', 'x'), grew('c', 'y')]), ['Bears got 1 +1/+1 counter (×2)', 'Bears got 1 +1/+1 counter']);
  // Lines that open fold only when they came to the same.
  const zapped = (key, digest) => ({ ...line(key, 'Zap resolved'), digest, details: [line(`${key}.0`, 'Bears died')] });
  assert.deepEqual(text([zapped('a', '1 died'), zapped('b', '1 died'), zapped('c', '2 died')]), ['Zap resolved ×2', 'Zap resolved']);
  // The amount is one line's, never the run's.
  assert.deepEqual(foldLines([zapped('a', '6 damage to Seat 2'), zapped('b', '6 damage to Seat 2')]).map((l) => l.digest), ['each time 6 damage to Seat 2']);
});
