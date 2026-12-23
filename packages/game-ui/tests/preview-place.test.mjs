import assert from 'node:assert/strict';
import test from 'node:test';
import { boxAt, placeOnStage } from '../src/preview-place.ts';

const box = (left, top, width, height) => boxAt({ left, top }, width, height);
const clear = (a, b) => a.left >= b.right || a.right <= b.left || a.top >= b.bottom || a.bottom <= b.top;

test('a stage card previews beside its group, else over faces, never over words, and goes unshown with no room', () => {
  const area = box(12, 112, 690, 644), bar = box(140, 520, 290, 60), title = box(80, 220, 400, 30);
  for (const [name, words, group, card, least, over] of [
    ['room on the right', [bar, title], box(115, 259, 325, 220), box(115, 259, 90, 126), 126, false],
    ['room on the left', [bar, title], box(400, 259, 300, 220), box(610, 259, 90, 126), 126, false],
    ['a group across the table', [box(20, 520, 670, 60), title], box(20, 260, 670, 250), box(20, 260, 90, 126), 126, true],
    ['a card as large as the room beside it', [box(12, 112, 360, 644)], box(400, 130, 220, 307), box(400, 130, 220, 307), 308, 'card'],
    ['words everywhere', [area], box(115, 259, 325, 220), box(115, 259, 90, 126), 126, null],
  ]) {
    const at = placeOnStage({ area, words, group }, card, least, 320);
    if (over === null) { assert.equal(at, null, name); continue; }
    const face = box(at.left, at.top, at.width, at.width * 1.396);
    assert.equal(at.over, Boolean(over), name);
    assert.ok(at.width >= least && [...words, ...over === 'card' ? [] : [card], ...over ? [] : [group]].every((b) => clear(face, b)), name);
  }
});
