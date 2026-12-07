// Against a disposable fixture server on the browser-check seed, which has a
// token catalog (node serve.ts --port 8830): a seat's token
// button opens the token search under that seat, yours or an opponent's; it
// finds catalog tokens by name and by Scryfall syntax, Enter creates the
// highlighted token for that seat and Escape returns focus to the button.
// Without opponents the Game menu opens it for you.
// CHECKS_SHOTS=<dir> saves screenshots at 1440×900 and 1280×800.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { chromium } from 'playwright-core';
import { expandView } from '../src/playtest/lean.ts';
import { originArg, stubExternal, closeBrowser } from './lib/browser.mjs';

const base = originArg('http://127.0.0.1:8830');
const DECK = Number(process.env.CHECKS_DECK ?? 2);
const shots = process.env.CHECKS_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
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
// A seed without a token catalog returns only cards from token searches.
{
  const response = await fetch(`${base}/api/search?q=treasure&filter=off&tokens=on`, { headers: { Cookie: 'checks_user=1' } });
  const found = response.ok ? await response.json() : [];
  if (!found.some((c) => c.name === 'Treasure' && /\bToken\b/.test(c.type_line ?? ''))) {
    console.error('This check needs a seed with a token catalog; rebuild the seeds: sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts');
    process.exit(2);
  }
}
let view;
const act = async (action) => {
  view = await api('POST', '/actions', { session_id: view.session.id, expected_version: view.session.version, action });
};
const tokens = async () => {
  view = await api('GET');
  return Object.values(view.session.frame.objects).filter((o) => o.token)
    .map((o) => ({ owner: o.owner, name: view.session.cards[o.oracle_id].name }));
};

const browser = await chromium.launch({ headless: true });
try {
  for (const [width, height] of shots ? [[1440, 900], [1280, 800]] : [[1440, 900]]) {
    view = await api('GET');
    view = await api('POST', '', { mode: 'commander', replace: true, ...(view ? { session_id: view.session.id, expected_version: view.session.version } : {}) });
    await act({ type: 'opponents', count: 2 });
    await act({ type: 'keep' });

    const context = await browser.newContext({ viewport: { width, height } });
    await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
    await stubExternal(context, base, { realImages: !!shots });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    const shot = async (name) => {
      if (!shots) return;
      // The visible rows' art has loaded and faded in (the fixture serves real image URLs).
      await page.waitForFunction(() => [...document.querySelectorAll('[role="dialog"] [role="option"] img')].slice(0, 8)
        .every((img) => img.hasAttribute('data-loaded')), null, { timeout: 8000 }).catch(() => {});
      await page.waitForTimeout(300);
      await page.screenshot({ path: `${shots}/${width}x${height}-${name}.png` });
    };
    await page.goto(`${base}/deck/${DECK}/playtest`);
    await page.waitForSelector('[aria-label="Playtest table"]');
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

    const button = (seat) => page.locator(`[data-play-seat="${seat}"] [data-play-add]`);
    /** The button shows while its seat is hovered or holds keyboard focus. */
    const openFor = async (seat) => {
      await page.locator(`[data-play-seat="${seat}"]`).hover();
      await button(seat).click();
      await search.waitFor();
    };
    const search = page.locator('[role="dialog"] input[role="combobox"]');
    const options = page.locator('[role="dialog"] [role="option"]');
    const settle = async () => {
      await page.waitForFunction(() => {
        const dialog = document.querySelector('[role="dialog"] [role="listbox"]')?.closest('[role="dialog"]');
        return !!dialog && !/Searching/.test(dialog.textContent ?? '');
      });
    };

    // Your seat: the search opens empty and focused, under the seat.
    await openFor('player');
    assert.equal(await search.evaluate((e) => e === document.activeElement), true, 'the search takes focus');
    assert.equal(await options.count(), 0, 'an empty search lists nothing');
    const [seatBox, dropBox] = [await page.locator('[data-play-seat="player"]').boundingBox(), await page.locator('[role="dialog"]').boundingBox()];
    assert.ok(dropBox.y >= seatBox.y + seatBox.height - 1, 'the search opens under the seat');
    await shot('1-open-empty');

    // By name: catalog tokens lead.
    await search.fill('treasure');
    await settle();
    assert.match(await options.first().innerText(), /^Treasure\n/, 'Treasure leads the results');
    const inside = async () => {
      const [drop, table] = [await page.locator('[role="dialog"]').boundingBox(), await page.locator('[aria-label="Playtest table"]').boundingBox()];
      assert.ok(drop.x >= table.x && drop.x + drop.width <= table.x + table.width + 1, 'the search fits the table across');
      assert.ok(drop.y + drop.height <= Math.min(height, table.y + table.height) + 1, 'the search ends above the bottom');
    };
    await inside();
    await shot('2-treasure');

    // Escape closes and returns focus to the button.
    await page.keyboard.press('Escape');
    await page.locator('[role="dialog"] input[role="combobox"]').waitFor({ state: 'detached' });
    assert.equal(await button('player').evaluate((e) => e === document.activeElement), true, 'Escape refocuses the token button');

    // Scryfall syntax runs over the catalog.
    await openFor('player');
    await search.fill('t:token c:w pow>=2');
    await settle();
    assert.ok(await options.count() > 0, 'the syntax query finds white tokens');
    const first = await options.first().innerText();
    await shot('3-syntax');
    await page.keyboard.press('Escape');

    // The last opponent's seat, at the right: Enter creates the highlighted token for that seat.
    await openFor('opponent:2');
    assert.match(await page.locator('[role="dialog"]').first().getAttribute('aria-label'), /Create a token for /);
    await search.fill('treasure');
    await settle();
    await inside();
    await shot('4-opponent');
    const oppCreate = page.waitForResponse((r) => r.url().includes('/playtest/actions') && r.ok());
    await page.keyboard.press('Enter');
    await page.locator('[role="dialog"] input[role="combobox"]').waitFor({ state: 'detached' });
    await oppCreate;
    assert.deepEqual(await tokens(), [{ owner: 2, name: 'Treasure' }], 'the opponent owns the new Treasure');

    // ArrowDown then Enter on your own seat creates the second result.
    await openFor('player');
    await search.fill('t:token c:w pow>=2');
    await settle();
    const second = (await options.nth(1).innerText()).split('\n')[0];
    await page.keyboard.press('ArrowDown');
    const ownCreate = page.waitForResponse((r) => r.url().includes('/playtest/actions') && r.ok());
    await page.keyboard.press('Enter');
    await ownCreate;
    assert.deepEqual((await tokens()).map((t) => t.owner).sort(), [0, 2]);
    assert.equal((await tokens()).find((t) => t.owner === 0).name, second, 'Enter creates the highlighted result');
    await shot('5-created');
    assert.ok(first, 'results have text');

    // No opponents, so no seat buttons: the Game menu opens the search for
    // you, inside the table; Escape returns focus to the menu's button.
    view = await api('GET');
    await act({ type: 'opponents', count: 0 });
    await page.reload();
    await page.waitForSelector('[aria-label="Playtest table"]');
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    assert.equal(await page.locator('[data-play-add]').count(), 0, 'a table without opponents has no seat buttons');
    const game = page.getByRole('button', { name: 'Game', exact: true });
    const fromMenu = async () => {
      await game.click();
      await page.getByText('Create token…', { exact: true }).click();
      await search.waitFor();
    };
    await fromMenu();
    assert.equal(await search.evaluate((e) => e === document.activeElement), true, 'the search takes focus');
    await page.keyboard.press('Escape');
    await search.waitFor({ state: 'detached' });
    assert.equal(await game.evaluate((e) => e === document.activeElement), true, 'Escape refocuses the Game menu button');
    await fromMenu();
    await search.fill('treasure');
    await settle();
    await inside();
    await shot('6-solo');
    const before = (await tokens()).filter((t) => t.owner === 0).length;
    const soloCreate = page.waitForResponse((r) => r.url().includes('/playtest/actions') && r.ok());
    await page.keyboard.press('Enter');
    await soloCreate;
    const mine = (await tokens()).filter((t) => t.owner === 0);
    assert.equal(mine.length, before + 1, 'the Game menu creates your token');
    assert.equal(mine.at(-1).name, 'Treasure');

    assert.deepEqual(errors, [], 'no page errors');
    await context.close();
  }
  console.log('check-playtest-token: ok');
} finally {
  await closeBrowser(browser);
}
