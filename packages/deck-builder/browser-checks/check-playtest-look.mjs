// Against a disposable fixture server only (node serve.ts --port 8830):
// looking at the top of the library asks for N first, in a popover by the
// library that takes focus and confirms a quick number in one click, and
// renders only those cards; Escape belongs to the innermost open thing, keeps staged placements
// while focus is elsewhere or another library prompt takes the strip's place,
// and returns focus to the opener; Done applies the staged arrangement in one step.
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
view = await api('POST', '/actions', { session_id: view.session.id, expected_version: view.session.version, action: { type: 'keep' } });
const library = view.session.frame.zones.library;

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
  const strip = page.locator('section[role="dialog"][aria-label$="of library"]');
  const prompt = page.getByRole('dialog', { name: 'Library', exact: true });
  const looked = () => strip.locator('[data-look]').evaluateAll((els) => els.map((el) => el.getAttribute('data-look')));

  // S asks for N before any card shows.
  await page.mouse.click(5, 300);
  await page.keyboard.press('s');
  await prompt.waitFor();
  assert.equal(await strip.count(), 0, 'no card shows before N is chosen');
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute('type')), 'number', 'the count field takes focus');
  await prompt.getByRole('spinbutton').fill('1');
  await page.keyboard.press('Enter');
  await strip.waitFor();
  assert.deepEqual(await looked(), [library[0]], 'a look at 1 renders only the top card');
  assert.equal(await page.locator(`[data-look="${library[1]}"]`).count(), 0);
  await page.keyboard.press('Escape');
  await strip.waitFor({ state: 'detached' });

  // Clicking the library opens the prompt, prefilled with the last N; Escape
  // there closes only the prompt.
  const pile = page.locator('[data-play-pile="library"]');
  await pile.click();
  await prompt.waitFor();
  assert.equal(await prompt.getByRole('spinbutton').inputValue(), '1');
  await page.keyboard.press('Escape');
  await prompt.waitFor({ state: 'detached' });
  assert.equal(await strip.count(), 0);
  // A quick number confirms at once.
  await pile.click();
  await prompt.getByRole('button', { name: '2', exact: true }).click();
  await strip.waitFor();
  assert.deepEqual(await looked(), library.slice(0, 2));
  await page.keyboard.press('Escape');
  await strip.waitFor({ state: 'detached' });
  await pile.click();
  await prompt.getByRole('spinbutton').fill('3');
  await page.keyboard.press('Enter');
  await strip.waitFor();
  assert.deepEqual(await looked(), library.slice(0, 3));

  // Stage: the top card to the graveyard pile, then open a card's menu.
  await strip.locator(`[data-look="${library[0]}"]`).focus();
  await page.keyboard.press('g');
  const graveyard = strip.locator('[data-place="graveyard"] [data-look]');
  assert.equal(await graveyard.count(), 1);
  await strip.locator(`li[data-look="${library[1]}"]`).click();
  await strip.getByRole('button', { name: 'Put on…' }).click();
  await strip.getByRole('menu').waitFor();
  await page.keyboard.press('Escape');
  assert.equal(await strip.getByRole('menu').count(), 0, 'Escape closes the menu first');
  assert.equal(await strip.count(), 1, 'the look stays open');
  assert.equal(await graveyard.count(), 1, 'staged placements survive');

  // Escape typed into a field outside the panel is not the look's.
  await page.getByRole('button', { name: 'Notes' }).click();
  const field = page.locator('textarea').first();
  await field.waitFor();
  await field.focus();
  await page.keyboard.press('Escape');
  assert.equal(await strip.count(), 1, 'Escape in another input keeps the look');
  assert.equal(await graveyard.count(), 1);
  const closeNotes = page.getByRole('button', { name: 'Close Notes' });
  if (await closeNotes.count()) await closeNotes.click();

  // Escape in the panel discards it and returns focus to the library.
  await strip.locator(`li[data-look="${library[1]}"]`).focus();
  await page.keyboard.press('Escape');
  await strip.waitFor({ state: 'detached' });
  await page.waitForTimeout(100);
  assert.equal(await page.evaluate(() => document.activeElement?.closest('[data-play-pile]')?.getAttribute('data-play-pile')), 'library', 'focus returns to the opener');
  assert.deepEqual((await api('GET')).session.frame.zones.library.slice(0, 3), library.slice(0, 3), 'discarding changes nothing');

  // Done applies the staged arrangement as one step.
  await pile.click();
  await prompt.getByRole('spinbutton').fill('3');
  await page.keyboard.press('Enter');
  await strip.waitFor();
  await strip.locator(`[data-look="${library[0]}"]`).focus();
  await page.keyboard.press('b');
  const bottom = strip.locator('[data-place="bottom"] [data-look]');
  assert.equal(await bottom.count(), 1);
  // Another count prompt takes the strip's place; cancelled, the strip
  // comes back with its placements.
  await page.getByRole('button', { name: 'Game', exact: true }).click();
  await page.locator('[focusgroup~="menu"] button, [role="menuitem"]').filter({ hasText: /^Draw several…/ }).click();
  const drawPrompt = page.getByRole('dialog', { name: 'Library', exact: true });
  await drawPrompt.waitFor();
  assert.equal(await drawPrompt.getByRole('button', { name: 'Draw', exact: true }).getAttribute('aria-pressed'), 'true', 'the panel opens on Draw');
  await page.keyboard.press('Escape');
  await drawPrompt.waitFor({ state: 'detached' });
  await strip.waitFor();
  assert.equal(await bottom.count(), 1, 'staging survives the count prompt');
  assert.equal(await bottom.first().getAttribute('data-look'), library[0]);
  await strip.getByRole('button', { name: 'Done' }).click();
  await strip.waitFor({ state: 'detached' });
  await page.waitForTimeout(500);
  const after = (await api('GET')).session.frame.zones.library;
  assert.deepEqual(after.slice(0, 2), library.slice(1, 3));
  assert.equal(after.at(-1), library[0]);
  assert.deepEqual(errors, []);
  console.log('PASS: count popover before any card (focused, quick numbers), look at 1 renders one card, Escape scoped (menu, other input, panel), focus returns, staging survives another count prompt, Done arranges.');
} finally {
  await browser.close();
}
