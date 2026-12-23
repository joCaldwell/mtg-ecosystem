// Against a fresh disposable fixture server only (node serve.ts --port 8830):
// a deck with no game deals one at once, with no dialog; the opening row's
// rule menu switches Commander and Practice (re-picking the rule in force
// saves nothing) and leaves with the row on Keep; New game mid-game is one
// undo step back to the game it replaced, with its deck revision, and closes
// a library search open in another tab; Settings then shows the rule locked. `--out DIR` saves a screenshot of each state at 1440x900 and 1280x800.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { openBrowser, opt, originArg, stubExternal, closeBrowser } from './lib/browser.mjs';

const base = originArg('http://127.0.0.1:8830');
const OUT = opt('out');
if (OUT) mkdirSync(OUT, { recursive: true });
const api = async (deck) => (await (await fetch(`${base}/api/decks/${deck}/playtest`, { headers: { Cookie: 'checks_user=1' } })).json()).playtest;
const browser = await openBrowser({ args: [] });
try {
// Fixture deck with no game yet (seed.json: kinnan).
for (const [w, h, deck] of OUT ? [[1440, 900, 3], [1280, 800, 4]] : [[1440, 900, 3]]) {
  assert.equal(await api(deck), null, `deck ${deck} has no game yet`);
  const context = await browser.newContext({ viewport: { width: w, height: h } });
  await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
  await stubExternal(context, base, { realImages: !!OUT });
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  const shot = async (name) => {
    if (!OUT) return;
    await page.waitForLoadState('networkidle');
    await page.waitForTimeout(600);
    await page.screenshot({ path: `${OUT}/${w}x${h}-${name}.png` });
  };
  await page.goto(`${base}/deck/${deck}/playtest`);
  const rule = page.getByRole('button', { name: 'Mulligans: Commander' });
  await rule.waitFor();
  assert.equal(await page.getByRole('dialog').count(), 0, 'no dialog on the first visit');
  await shot('1-first-visit');
  // A look over the opening hand brings its own buttons, then hands the row back.
  await page.keyboard.press('s');
  await page.getByRole('dialog', { name: 'Library', exact: true }).getByRole('button', { name: /^Look/ }).last().click();
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await page.getByRole('button', { name: /^Keep/ }).waitFor();
  // A card dragged out of the hand before Keep goes to the battlefield.
  const card = await page.locator('[data-play-hand] [data-play-id]').first().boundingBox(), chips = await page.getByRole('group', { name: 'Players' }).boundingBox();
  await page.mouse.move(card.x + 20, card.y + 40);
  await page.mouse.down();
  await page.mouse.move(w / 2, chips.y + chips.height + 15, { steps: 12 });
  await page.mouse.up();
  await page.getByRole('group', { name: 'Battlefield' }).locator('[data-play-id]').waitFor();
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await page.getByRole('button', { name: /^Keep/ }).waitFor();
  await rule.click();
  await page.getByRole('menuitemradio', { name: 'Practice' }).waitFor();
  assert.equal(await page.getByRole('menuitemradio', { name: 'Commander' }).getAttribute('aria-checked'), 'true');
  await shot('2-rule-menu-open');
  // Re-picking the active rule changes nothing.
  const before = (await api(deck)).session.version;
  await page.getByRole('menuitemradio', { name: 'Commander' }).click();
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  await page.waitForTimeout(80);
  assert.equal((await api(deck)).session.version, before);
  await rule.click();
  await page.getByRole('menuitemradio', { name: 'Practice' }).click();
  await page.getByRole('button', { name: 'Mulligans: Practice' }).waitFor();
  for (let i = 0; i < 2; i++) {
    await page.getByRole('button', { name: /Redraw seven/ }).click();
    await page.waitForFunction((n) => document.querySelector('[aria-label="Opening hand"]')?.textContent?.includes(`${n} redraw`), i + 1);
  }
  await shot('3-practice-two-redraws');
  await page.getByRole('button', { name: /^Keep/ }).click();
  await page.getByRole('button', { name: /Next turn/ }).waitFor();
  assert.equal(await page.getByRole('button', { name: /^Mulligans:/ }).count(), 0, 'the rule leaves with the opening row');
  // Play a little: draw, next turn.
  const draw1 = page.waitForResponse((r) => r.url().includes('/playtest/actions') && r.request().postDataJSON()?.action?.type === 'draw' && r.ok());
  await page.keyboard.press('d');
  await draw1;
  const turn1 = page.waitForResponse((r) => r.url().includes('/playtest/actions') && r.request().postDataJSON()?.action?.type === 'next-turn' && r.ok());
  await page.keyboard.press('n');
  await turn1;
  const played = await api(deck);
  // Another tab is searching the library when the new game starts.
  const other = await context.newPage();
  other.on('pageerror', (e) => errors.push(String(e)));
  await other.goto(`${base}/deck/${deck}/playtest`);
  await other.locator('[data-play-pile="library"]').click();
  await other.getByRole('dialog', { name: 'Library', exact: true }).getByText('Search the library').click();
  const search = other.locator('input[type="search"]');
  await search.waitFor();
  await page.bringToFront();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('menuitem', { name: /^New game/ }).click();
  await page.getByRole('button', { name: 'Mulligans: Practice' }).waitFor();
  await other.getByRole('button', { name: 'Mulligans: Practice' }).waitFor();
  assert.equal(await search.count(), 0, 'the other tab closes its library search');
  await other.close();
  await shot('4-new-game-mid-game');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await page.getByRole('button', { name: /Next turn/ }).waitFor();
  const back = await api(deck);
  const { game, ...frame } = back.session.frame;
  assert.deepEqual(frame, played.session.frame);
  assert.deepEqual([game.deck_revision, back.session.deck_revision], [played.session.deck_revision, played.session.deck_revision]);
  await shot('5-new-game-undone');
  await page.getByRole('button', { name: 'Settings' }).click();
  const locked = page.getByRole('menuitemradio', { name: 'Practice' });
  assert.equal(await locked.isDisabled(), true);
  await shot('6-settings-locked-rule');
  assert.deepEqual(errors, []);
  await context.close();
}
} finally { await closeBrowser(browser); }
console.log('PASS: the first visit deals with no dialog; the opening row switches the rule, re-picking saves nothing, and it leaves on Keep; New game closes a library search in another tab and undoes to the game it replaced; Settings shows the rule locked.');
