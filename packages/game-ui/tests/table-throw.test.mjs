import assert from 'node:assert/strict';
import test from 'node:test';
import { simulate } from '../src/table-throw.ts';
import { turn } from '../src/throw-solids.ts';

test('a mixed pool lands with the supplied faces up, including percentile tens and units', () => {
  const dice = [{ sides: 6, value: 5 }, { sides: 20, value: 14 }, { sides: 100, value: 73 }];
  const { bodies } = simulate({ id: 7, dice, coins: [] }, 2);
  const visible = bodies.map(({ frames, shape, labels }) => {
    const last = frames.at(-1);
    return labels[shape.tops.findIndex(n => turn(last.rotation, n)[2] > .999)];
  });
  assert.deepEqual(visible, ['5', '14', '70', '3']);
});

test('dice have no landing spot when no lane is big enough', async () => {
  const { freeLane } = await import('../src/free-lane.ts');
  const area = { x: 0, y: 0, w: 1000, h: 400 };
  assert.equal(freeLane(area, [{ x: 0, y: 0, w: 1000, h: 350 }], { w: 144, h: 112 }), null);
});
