// Against a disposable fixture server only (node serve.ts --port 8830):
// battlefield lanes centre their cards; a lane past its most overlap wraps
// inside the field (no card clipped at either end) and a drop on its second
// line lands where the caret was; with a card on the stack, the creature lane
// still spans its share of the row, and a drop in its empty band to the left
// of its cards lands in that lane, first.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';

const base = process.env.CHECKS_URL ?? 'http://127.0.0.1:8830';
assert.equal(new URL(base).hostname, '127.0.0.1');
const DECK = Number(process.env.CHECKS_DECK ?? 2);
const api = async (method, path = '', body) => {
  const response = await fetch(`${base}/api/decks/${DECK}/playtest${path}`, {
    method, headers: { Cookie: 'checks_user=1', Origin: base, 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  assert.equal(response.ok, true, `${method} ${path}: ${response.status} ${await response.clone().text()}`);
  return (await response.json()).playtest;
};
let view;
const act = async (action) => {
  view = await api('POST', '/actions', { session_id: view.session.id, expected_version: view.session.version, action });
};
/** A fresh game: `field` non-land cards in the creature row, `hand` more in hand, `stack` on the stack. */
async function setup(field, hand, stack = 0) {
  view = await api('GET');
  view = await api('POST', '', { mode: 'commander', replace: true, ...(view ? { session_id: view.session.id, expected_version: view.session.version } : {}) });
  if (view.session.frame.opponents.length) await act({ type: 'opponents', count: 0 });
  await act({ type: 'keep' });
  const printed = (id) => view.session.cards[view.session.frame.objects[id].oracle_id];
  const all = [...view.session.frame.zones.hand, ...view.session.frame.zones.library]
    .filter((id) => !/\bLand\b/.test(printed(id).type_line ?? printed(id).faces?.[0]?.type_line ?? ''));
  assert.ok(all.length >= field + hand + stack, `the deck has ${all.length} non-land cards`);
  await act({ type: 'move', ids: view.session.frame.zones.hand, zone: 'library' });
  await act({ type: 'move', ids: all.slice(0, field), zone: 'battlefield', row: 'creatures' });
  await act({ type: 'move', ids: all.slice(field, field + hand), zone: 'hand' });
  if (stack) await act({ type: 'move', ids: all.slice(field + hand, field + hand + stack), zone: 'stack' });
  return all.slice(field, field + hand);
}
const lane = (page) => page.evaluate(() => {
  const field = document.querySelector('[data-play-field]').getBoundingClientRect();
  const lanes = [...document.querySelectorAll('[data-play-row]')[0].querySelectorAll(':scope > [data-play-lane]')];
  const rect = (b) => ({ left: b.left, right: b.right, top: b.top, bottom: b.bottom });
  return {
    field: rect(field), row: rect(document.querySelectorAll('[data-play-row]')[0].getBoundingClientRect()),
    lanes: lanes.map((l) => ({ stack: l.hasAttribute('data-stack'), box: rect(l.getBoundingClientRect()),
      slots: [...l.querySelectorAll(':scope > [data-play-slot]')].map((s) => ({ id: s.dataset.playFirst, ...rect(s.getBoundingClientRect()) })) })),
  };
});
async function drag(page, id, x, y) {
  const from = await page.locator(`[data-play-hand] [data-play-id="${id}"]`).first().boundingBox();
  assert.ok(from, `hand card ${id}`);
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + from.width / 2 + 10, from.y + from.height / 2 - 20, { steps: 4 });
  await page.mouse.move(x, y, { steps: 14 });
  await page.mouse.move(x + 2, y, { steps: 3 });
  await page.waitForTimeout(300);
  await page.mouse.up();
  await page.waitForTimeout(1000);
}

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  const open = async () => {
    await page.goto(`${base}/deck/${DECK}/playtest`);
    await page.waitForSelector('[aria-label="Playtest table"]');
    await page.waitForTimeout(1000);
  };

  // A few cards centre in their lane.
  await setup(3, 2);
  await open();
  let at = await lane(page);
  let [creatures] = at.lanes, cards = creatures.slots;
  const before = cards[0].left - creatures.box.left, after = creatures.box.right - cards.at(-1).right;
  assert.ok(Math.abs(before - after) <= 2, `three cards centre in the lane: ${before} vs ${after}`);

  // Too many distinct cards for one line even overlapped: the lane wraps inside the field.
  let hand = await setup(56, 2);
  await open();
  at = await lane(page);
  [creatures] = at.lanes;
  cards = creatures.slots;
  const lines = [...new Set(cards.map((c) => Math.round(c.bottom)))];
  assert.ok(lines.length >= 2, `56 cards wrap onto ${lines.length} lines`);
  assert.ok(creatures.box.right <= at.field.right + 1 && creatures.box.left >= at.field.left - 1, 'the lane stays inside the field');
  for (const c of cards) assert.ok(c.left >= at.field.left - 1 && c.right <= at.field.right + 1, `card ${c.id} is inside the field: ${c.left}..${c.right}`);
  // A drop on the second line, over the left half of its second card, lands before it.
  const second = cards.filter((c) => Math.round(c.bottom) === lines[1]);
  const target = second[1];
  await drag(page, hand[0], target.left + 4, (target.top + target.bottom) / 2);
  let order = (await lane(page)).lanes[0].slots.map((s) => s.id);
  assert.equal(order[order.indexOf(hand[0]) + 1], target.id, 'the drop on the second line lands before the card under the caret');

  // With a card on the stack, the creature lane spans its share of the row and
  // its empty band left of the cards is still a drop into that lane.
  hand = await setup(2, 2, 1);
  await open();
  at = await lane(page);
  const stack = at.lanes.find((l) => l.stack);
  [creatures] = at.lanes;
  assert.ok(stack && !creatures.stack, 'the creature lane and the stack share the first row');
  assert.ok(creatures.box.right >= stack.box.left - 12 && creatures.box.left <= at.row.left + 1,
    `the creature lane spans its share: ${JSON.stringify(creatures.box)} beside ${JSON.stringify(stack.box)}`);
  const first = creatures.slots[0];
  assert.ok(first.left - creatures.box.left > 100, 'there is empty band left of the cards');
  await drag(page, hand[0], creatures.box.left + 30, (first.top + first.bottom) / 2);
  order = (await lane(page)).lanes[0].slots.map((s) => s.id);
  assert.equal(order[0], hand[0], 'the drop left of the cards lands first in the creature lane');
  assert.equal(order[1], first.id);
  assert.deepEqual(errors, []);
  console.log('PASS: lanes centre their cards; a crowded lane wraps inside the field and drops by line; beside the stack the lane keeps its full drop band.');
} finally {
  await browser.close();
}
