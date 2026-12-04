// Against a disposable fixture server only (node serve.ts --port 8830):
// clicking a card's counter badge opens its counter panel directly; the "+"
// handle sits inside the card; the panel opens beside the card on the side
// of its row with fewer cards, never over it.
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
let view = await api('GET');
view = await api('POST', '', { mode: 'commander', replace: true, ...(view ? { session_id: view.session.id, expected_version: view.session.version } : {}) });
const act = async (action) => {
  view = await api('POST', '/actions', { session_id: view.session.id, expected_version: view.session.version, action });
};
await act({ type: 'keep' });
// Eight cards in one battlefield row, the counter on the fourth: more
// cards lie to its right, so the panel opens on its left.
const all = [...view.session.frame.zones.hand, ...view.session.frame.zones.library];
const printed = (id) => view.session.cards[view.session.frame.objects[id].oracle_id];
const row = all.filter((id) => !/\bLand\b/.test(printed(id).type_line ?? '')).slice(0, 8);
assert.equal(row.length, 8);
await act({ type: 'move', ids: row, zone: 'battlefield', row: 'creatures' });
const first = row[3];
await act({ type: 'counter', id: first, name: 'p1p1', delta: 2 });
const name = printed(first).name;

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(`${base}/deck/${DECK}/playtest`);
  await page.waitForSelector('[aria-label="Playtest table"]');
  await page.waitForTimeout(800);

  const card = page.locator(`[data-play-card][data-play-id="${first}"]`);
  const box = await card.boundingBox();
  // The "+" handle shows on hover, inside the card's bounds.
  await card.hover();
  const plus = page.getByRole('button', { name: `Counters on ${name}`, exact: true });
  await plus.waitFor();
  const handle = await plus.boundingBox();
  assert.ok(handle.x >= box.x && handle.y >= box.y && handle.x + handle.width <= box.x + box.width && handle.y + handle.height <= box.y + box.height,
    `the + handle sits inside the card: ${JSON.stringify({ handle, box })}`);

  // One click on the counter badge opens the panel.
  await page.mouse.move(5, 300);
  const badge = page.getByRole('button', { name: new RegExp(`^Counters on ${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}: `) });
  await badge.click();
  const panel = page.getByRole('dialog', { name: `${name}: counters` });
  await panel.waitFor();
  const at = await panel.boundingBox();
  assert.ok(at.x + at.width <= box.x || at.x >= box.x + box.width, 'the panel sits beside the card, not over it');
  assert.ok(at.x + at.width <= box.x, 'with more cards to its right, the panel opens on the left');
  // The panel steps the same counters the badge shows.
  await panel.getByRole('button', { name: 'Add one: +1/+1 counters' }).click();
  await page.waitForTimeout(500);
  assert.equal((await api('GET')).session.frame.objects[first].counters.p1p1, 3);
  await page.keyboard.press('Escape');
  await panel.waitFor({ state: 'detached' });
  assert.deepEqual(errors, []);
  console.log('PASS: the counter badge opens the panel in one click, the + handle sits inside the card, the panel opens beside it on the emptier side.');
} finally {
  await browser.close();
}
