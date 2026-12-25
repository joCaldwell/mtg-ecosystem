// Against a disposable fixture server only (node serve.ts --port 8830):
// every table action is held until the check releases its answer, so each
// claim is an order, not a time. A dropped card is on the field while its
// answer is held, ends the drag (no outlines left) and stays the same
// element, with its art, once the answer lands; a refused drop is on the
// field while held and back in the hand, with a toast, after; two quick drags
// both show while the first answer is held, and the second is sent only after
// that answer, against the version the first left.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { expandView } from '../src/playtest/lean.ts';
import { originArg, stubExternal, closeBrowser } from './lib/browser.mjs';

const base = originArg('http://127.0.0.1:8830');
const DECK = Number(process.env.CHECKS_DECK ?? 2);
/** The limit for anything that must happen; only a slow machine reaches it. */
const LIMIT = 15_000;
/** The wait before asserting that something has not happened. */
const QUIET = 500;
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
const shownInField = (page, id, shown, what) => page.waitForFunction(([id, shown]) =>
  !!document.querySelector(`[data-play-field] [data-play-id="${id}"]`) === shown, [id, shown], { timeout: LIMIT })
  .catch(() => assert.fail(what));
/** Waits for something the check itself counts. */
async function until(test, what) {
  const end = Date.now() + LIMIT;
  while (!test()) {
    if (Date.now() > end) assert.fail(`timed out: ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
}

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
  await stubExternal(context, base);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  // Every table action is held until `release`; `release(true)` answers it
  // with a 400 instead of sending it on. Each send records how many answers
  // had left before it.
  const sent = [], held = [];
  let answered = 0;
  await page.route(/\/playtest\/actions(?:\?|$)/, async (route) => {
    const body = route.request().postDataJSON();
    sent.push({ version: body.expected_version, answeredBefore: answered });
    const refuse = await new Promise((resolve) => held.push(resolve));
    if (refuse) await route.fulfill({ status: 400, contentType: 'application/json', body: JSON.stringify({ error: 'The check refused this move' }) });
    else await route.fulfill({ response: await route.fetch() });
    answered++;
  });
  const release = (refuse = false) => {
    assert.equal(held.length, 1, 'one answer is held');
    held.shift()(refuse);
  };
  const saving = page.getByRole('status').filter({ hasText: 'Saving…' });
  const { field, hand } = await setup();
  await page.goto(`${base}/deck/${DECK}/playtest`);
  await page.waitForSelector('[aria-label="Playtest table"]');
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  const fieldBox = await page.locator('[data-play-field]').first().boundingBox();
  const fieldSpot = { x: fieldBox.x + fieldBox.width * 0.5, y: fieldBox.y + fieldBox.height * 0.75 };

  // 1. The card lands while its answer is held, and the answer changes nothing.
  await drag(page, await center(page, `[data-play-hand] [data-play-id="${hand[0]}"]`), fieldSpot);
  await shownInField(page, hand[0], true, 'the card landed before the server answered');
  await until(() => sent.length > 0, 'the drop was sent');
  assert.equal(answered, 0, 'the card landed before the server answered');
  await page.evaluate((id) => {
    const card = document.querySelector(`[data-play-field] [data-play-id="${id}"]`);
    card.dataset.checkMark = 'kept';
    window.__art = card.querySelector('img');
  }, hand[0]);
  // The table says it is saving while the answer is held, and stops once the
  // answer is applied.
  await saving.waitFor({ timeout: LIMIT });
  release();
  await until(() => answered === 1, 'the drop was answered');
  await saving.waitFor({ state: 'hidden', timeout: LIMIT });
  assert.equal(answered, 1);
  assert.equal(sent.length, 1, 'one drop, one send');
  // The dragged card unmounted on the drop, yet the drag ended: no target
  // stays outlined and the hover preview works again.
  assert.equal(await page.locator('[data-dragging], [data-eligible]').count(), 0, 'the drag ended with the drop');
  assert.equal(await page.evaluate((id) => {
    const card = document.querySelector(`[data-play-field] [data-play-id="${id}"]`);
    return card?.dataset.checkMark === 'kept' && card.querySelector('img') === window.__art;
  }, hand[0]), true, 'the confirmed card is the same element with the same art');
  view = await api('GET');
  assert.ok(view.session.frame.zones.battlefield.includes(hand[0]), 'the server saved the drop');

  // 2. A refused drop shows while held, then goes back to the server's table.
  await drag(page, await center(page, `[data-play-hand] [data-play-id="${hand[1]}"]`), fieldSpot);
  await shownInField(page, hand[1], true, 'the refused card landed before the server answered');
  await until(() => sent.length > 1, 'the refused drop was sent');
  assert.equal(answered, 1, 'the refused card landed before the server answered');
  release(true);
  await shownInField(page, hand[1], false, 'the refused card left the field');
  assert.equal(await inHand(page, hand[1]), 1, 'the refused card is back in the hand');
  await page.getByText('The check refused this move').first().waitFor({ timeout: LIMIT });
  view = await api('GET');
  assert.ok(view.session.frame.zones.hand.includes(hand[1]));

  // 3. Two quick drags: both show while the first answer is held, sent in order.
  const sentBefore = sent.length, answeredBefore = answered, version = view.session.version;
  await drag(page, await center(page, `[data-play-hand] [data-play-id="${hand[2]}"]`), fieldSpot);
  await drag(page, await center(page, `[data-play-field] [data-play-id="${field[0]}"]`), await center(page, '[data-play-pile="graveyard"]'));
  await shownInField(page, hand[2], true, 'the first drag shows before any answer');
  await shownInField(page, field[0], false, 'the second drag shows before any answer');
  await until(() => sent.length > sentBefore, 'the first drag was sent');
  assert.equal(answered, answeredBefore, 'both drags finished before any answer');
  await page.waitForTimeout(QUIET);
  assert.equal(sent.length, sentBefore + 1, 'the second waits for the first answer');
  release();
  await until(() => sent.length > sentBefore + 1, 'the second drag was sent after the first answer');
  assert.equal(sent[sentBefore + 1].answeredBefore, answeredBefore + 1, 'the second is sent only after the first answer');
  assert.deepEqual(sent.slice(sentBefore).map((s) => s.version), [version, version + 1], 'the second is sent against the first one\'s version');
  const finished = page.waitForEvent('requestfinished', { predicate: (r) => /\/playtest\/actions(?:\?|$)/.test(r.url()), timeout: LIMIT });
  release();
  await until(() => answered === answeredBefore + 2, 'the second drag was answered');
  await finished;
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  assert.equal(sent.length, sentBefore + 2);
  view = await api('GET');
  assert.ok(view.session.frame.zones.battlefield.includes(hand[2]));
  assert.ok(view.session.frame.zones.graveyard.includes(field[0]));
  assert.equal(await inField(page, hand[2]), 1);
  assert.equal(await inField(page, field[0]), 0);

  // 4. Behind a shuffle, which only the server can work out, a drop waits with
  // its preview, and lands as soon as it is answered: moved, or put back.
  const landing = () => page.locator('[data-play-landing]').count(), slots = () => page.locator('[data-play-lane]').first().locator(':scope > [data-play-slot]')
    .evaluateAll((all) => all.map((slot) => slot.getAttribute('data-play-first')));
  for (const refuse of [false, true]) {
    const row = await slots(), last = await center(page, `[data-play-field] [data-play-id="${row.at(-1)}"]`), sends = sent.length, answers = answered;
    await page.keyboard.press('Control+s');
    await until(() => held.length === 1, 'the shuffle was sent');
    await drag(page, await center(page, `[data-play-field] [data-play-id="${row[0]}"]`), { x: last.x + 100, y: last.y });
    assert.equal(await landing(), 1, 'the copy waits for the answer');
    assert.deepEqual(await slots(), row);
    release(refuse);
    // Answered, the shuffle leaves nothing the table can't show, though the drop's own answer is still held.
    await page.waitForFunction(() => !document.querySelector('[data-play-landing], [data-play-gap]'), null, { timeout: 1000 }).catch(() => assert.fail('the drop lands once answered'));
    assert.deepEqual(await slots(), refuse ? row : [...row.slice(1), row[0]]);
    if (!refuse) { await until(() => held.length === 1, 'the drop was sent'); release(); }
    await until(() => answered === answers + (refuse ? 1 : 2), 'all is answered');
    await saving.waitFor({ state: 'hidden', timeout: LIMIT });
    assert.equal(sent.length, sends + (refuse ? 1 : 2));
  }
  assert.deepEqual(errors, []);
  console.log('playtest optimistic actions: ok');
} finally {
  await closeBrowser(browser);
}
