// Against a disposable fixture server only (node serve.ts --port 8830):
// with every table action delayed 300 ms, a dropped card lands before the
// server answers, ends the drag (no outlines left) and stays the same
// element, with its art, once it does; a refused drop goes back to the server's table with a toast; two quick drags
// show at once and are sent one after the other, the second against the
// version the first left.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { expandView } from '../src/playtest/lean.ts';
import { originArg, stubExternal } from './lib/browser.mjs';

const base = originArg('http://127.0.0.1:8830');
const DECK = Number(process.env.CHECKS_DECK ?? 2);
const DELAY = 350;
const api = async (method, path = '', body) => {
  const response = await fetch(`${base}/api/decks/${DECK}/playtest${path}`, {
    method, headers: { Cookie: 'checks_user=1', Origin: base, 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  assert.equal(response.ok, true, `${method} ${path}: ${response.status} ${await response.clone().text()}`);
  const data = await response.json();
  // A write answers with its change from the table it was sent against.
  return 'playtest_lean' in data ? expandView(view, data.playtest_lean) : data.playtest;
};
let view;
const act = async (action) => {
  view = await api('POST', '/actions', { session_id: view.session.id, expected_version: view.session.version, action });
};
/** A fresh game: three non-land cards on the field, four in hand. */
async function setup() {
  view = await api('GET');
  view = await api('POST', '', { mode: 'commander', replace: true, ...(view ? { session_id: view.session.id, expected_version: view.session.version } : {}) });
  if (view.session.frame.opponents.length) await act({ type: 'opponents', count: 0 });
  await act({ type: 'keep' });
  const printed = (id) => view.session.cards[view.session.frame.objects[id].oracle_id];
  const all = [...view.session.frame.zones.hand, ...view.session.frame.zones.library]
    .filter((id) => !/\bLand\b/.test(printed(id).type_line ?? printed(id).faces?.[0]?.type_line ?? ''));
  await act({ type: 'move', ids: view.session.frame.zones.hand, zone: 'library' });
  await act({ type: 'move', ids: all.slice(0, 3), zone: 'battlefield', row: 'creatures' });
  await act({ type: 'move', ids: all.slice(3, 7), zone: 'hand' });
  return { field: all.slice(0, 3), hand: all.slice(3, 7) };
}
const center = async (page, selector) => {
  const box = await page.locator(selector).first().boundingBox();
  assert.ok(box, selector);
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};
async function drag(page, from, to) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 10, from.y - 20, { steps: 3 });
  await page.mouse.move(to.x, to.y, { steps: 8 });
  await page.mouse.move(to.x + 2, to.y, { steps: 2 });
  await page.mouse.up();
}
const inField = (page, id) => page.locator(`[data-play-field] [data-play-id="${id}"]`).count();
const inHand = (page, id) => page.locator(`[data-play-hand] [data-play-id="${id}"]`).count();

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
  await stubExternal(context, base);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  // Every table action waits; `refuse` answers the next one with a 400.
  const sent = [];
  let answered = 0, refuse = false;
  await page.route(/\/playtest\/actions(?:\?|$)/, async (route) => {
    const body = route.request().postDataJSON();
    sent.push({ at: Date.now(), version: body.expected_version });
    await new Promise((resolve) => setTimeout(resolve, DELAY));
    if (refuse) {
      refuse = false;
      await route.fulfill({ status: 400, contentType: 'application/json', body: JSON.stringify({ error: 'The check refused this move' }) });
    } else await route.fulfill({ response: await route.fetch() });
    answered++;
  });
  const { field, hand } = await setup();
  await page.goto(`${base}/deck/${DECK}/playtest`);
  await page.waitForSelector('[aria-label="Playtest table"]');
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const fieldBox = await page.locator('[data-play-field]').first().boundingBox();
  const fieldSpot = { x: fieldBox.x + fieldBox.width * 0.5, y: fieldBox.y + fieldBox.height * 0.75 };

  // 1. The card lands before the response, and the response changes nothing.
  await drag(page, await center(page, `[data-play-hand] [data-play-id="${hand[0]}"]`), fieldSpot);
  await page.waitForFunction((id) => !!document.querySelector(`[data-play-field] [data-play-id="${id}"]`), hand[0], { timeout: DELAY / 2 });
  assert.equal(answered, 0, 'the card landed before the server answered');
  await page.evaluate((id) => {
    const card = document.querySelector(`[data-play-field] [data-play-id="${id}"]`);
    card.dataset.checkMark = 'kept';
    window.__art = card.querySelector('img');
  }, hand[0]);
  await page.waitForTimeout(DELAY + 300);
  assert.equal(answered, 1);
  // The dragged card unmounted on the drop, yet the drag ended: no target
  // stays outlined and the hover preview works again.
  assert.equal(await page.locator('[data-dragging], [data-eligible]').count(), 0, 'the drag ended with the drop');
  assert.equal(await page.evaluate((id) => {
    const card = document.querySelector(`[data-play-field] [data-play-id="${id}"]`);
    return card?.dataset.checkMark === 'kept' && card.querySelector('img') === window.__art;
  }, hand[0]), true, 'the confirmed card is the same element with the same art');
  view = await api('GET');
  assert.ok(view.session.frame.zones.battlefield.includes(hand[0]), 'the server saved the drop');

  // 2. A refused drop shows at once, then goes back to the server's table.
  refuse = true;
  await drag(page, await center(page, `[data-play-hand] [data-play-id="${hand[1]}"]`), fieldSpot);
  await page.waitForFunction((id) => !!document.querySelector(`[data-play-field] [data-play-id="${id}"]`), hand[1], { timeout: DELAY / 2 });
  await page.waitForFunction((id) => !document.querySelector(`[data-play-field] [data-play-id="${id}"]`), hand[1], { timeout: DELAY * 4 });
  assert.equal(await inHand(page, hand[1]), 1, 'the refused card is back in the hand');
  await page.getByText('The check refused this move').first().waitFor({ timeout: 2000 });
  view = await api('GET');
  assert.ok(view.session.frame.zones.hand.includes(hand[1]));

  // 3. Two quick drags: both show at once, sent in order.
  const before = sent.length, version = view.session.version;
  await drag(page, await center(page, `[data-play-hand] [data-play-id="${hand[2]}"]`), fieldSpot);
  await drag(page, await center(page, `[data-play-field] [data-play-id="${field[0]}"]`), await center(page, '[data-play-pile="graveyard"]'));
  assert.equal(answered, before, 'both drags finished before any answer');
  assert.equal(await inField(page, hand[2]), 1);
  assert.equal(await inField(page, field[0]), 0);
  await page.waitForTimeout(DELAY * 3);
  const deadline = Date.now() + 5000;
  while (answered < before + 2 && Date.now() < deadline) await page.waitForTimeout(50);
  assert.equal(sent.length, before + 2);
  assert.deepEqual(sent.slice(before).map((s) => s.version), [version, version + 1], 'the second is sent against the first one\'s version');
  assert.ok(sent[before + 1].at - sent[before].at >= DELAY - 20, 'the second waits for the first answer');
  view = await api('GET');
  assert.ok(view.session.frame.zones.battlefield.includes(hand[2]));
  assert.ok(view.session.frame.zones.graveyard.includes(field[0]));
  assert.equal(await inField(page, hand[2]), 1);
  assert.equal(await inField(page, field[0]), 0);
  assert.deepEqual(errors, []);
  await page.unrouteAll({ behavior: 'ignoreErrors' });
  console.log('playtest optimistic actions: ok');
} finally {
  await browser.close();
}
