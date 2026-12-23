// Unified product checks against a disposable browser-checks/serve.ts fixture.
// Existing fixture cookies select test actors; no production authentication is used.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { chromium } from 'playwright-core';
import { opt, originArg, stubExternal, closeBrowser } from './lib/browser.mjs';

const origin = originArg('http://127.0.0.1:8862');
const out = opt('out') ? resolve(opt('out')) : null;
if (out) mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ headless: true });
const checks = [];
async function check(name, run) {
  await run();
  checks.push(name);
  console.log(`Passed: ${name}`);
}
async function actor(id, viewport = { width: 1440, height: 900 }) {
  const context = await browser.newContext({ baseURL: origin, viewport, reducedMotion: 'reduce' });
  if (id !== null) await context.addCookies([{ name: 'checks_user', value: String(id), url: origin }]);
  await stubExternal(context, origin, { realImages: !!out });
  return context;
}
async function heading(page, name) { await page.getByRole('heading', { name, exact: true }).waitFor(); }
async function noOverflow(page) {
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'No page-wide horizontal overflow');
}

try {
  const owner = await actor(1);
  const response = await owner.request.get('/api/decks');
  assert.equal(response.status(), 200);
  const decks = await response.json();
  const deck = decks.find(value => value.visibility === 'private' && value.commander_art.length > 0 && value.category !== 'archived');
  assert.ok(deck, 'Source-backed populated deck fixture required');
  const before = await (await owner.request.get(`/api/decks/${deck.id}`)).json();
  const page = await owner.newPage();
  const errors = [], gameRequests = [];
  // The disposable app has no native host or precon catalog.
  const precons = [1, 2, 3, 4, 5].map(id => ({ id, name: 'Starter ' + id, commanders: ['Commander ' + id],
    commanders_playable: true, color_identity: null, commander_art: [] }));
  await page.route('**/api/games/precons', route => route.fulfill({ json: { precons } }));
  page.on('pageerror', error => errors.push(error.message));
  page.on('request', request => { if (/\/(v1|presentation)\//.test(new URL(request.url()).pathname)) gameRequests.push(request.url()); });

  await check('The splash gives way to the page with one session request', async () => {
    const sessions = [];
    const count = request => { if (new URL(request.url()).pathname === '/api/session') sessions.push(request.url()); };
    page.on('request', count);
    await page.goto('/');
    assert.equal(await page.locator('#boot').count(), 1, 'the first paint is the splash');
    await page.locator('#boot').waitFor({ state: 'detached', timeout: 5000 });
    await heading(page, 'Home');
    assert.equal(sessions.length, 1, 'the session preload is reused, not fetched twice');
    page.off('request', count);
  });

  await check('Home and owned deck setup share the existing account', async () => {
    await page.goto('/'); await heading(page, 'Home');
    await page.locator('a[href="/play"]:visible').first().click();
    await heading(page, 'New game');
    await page.getByRole('button', { name: 'List', exact: true }).click();
    const select = page.getByRole('button', { name: /^Your deck:/ });
    await select.click();
    await page.getByRole('dialog').getByText(deck.name, { exact: true }).first().click();
    await page.getByRole('button', { name: 'Use this deck' }).click();
    await page.getByRole('link', { name: 'Edit deck', exact: true }).waitFor();
    const seats = page.getByRole('group', { name: 'Game seats' }).locator('button[aria-haspopup="dialog"]');
    assert.equal(await seats.count(), 4);
    assert.ok((await page.locator('main').innerText()).includes(deck.name));
    assert.ok(await page.getByRole('button', { name: 'Start game', exact: true }).isDisabled());
    if (out) await page.screenshot({ path: join(out, 'setup-1440.png'), fullPage: true });
  });

  await check('A /play?deck= link lands on Play setup with its deck', async () => {
    await page.goto(`/play?deck=${deck.id}`);
    await heading(page, 'New game');
    assert.ok((await page.getByRole('button', { name: /^Your deck:/ }).innerText()).includes(deck.name));
    assert.deepEqual(await (await owner.request.get(`/api/decks/${deck.id}`)).json(), before, 'Setup must not change the builder deck');
    assert.deepEqual(gameRequests, [], 'Setup sends no game requests');
    await page.getByRole('link', { name: 'Edit deck', exact: true }).click();
    await heading(page, deck.name);
  });

  await check('Library, deep links and deck-to-Play entry remain available', async () => {
    await page.locator(`a[href="/play?deck=${deck.id}"]:visible`).first().click();
    await heading(page, 'New game');
    assert.ok((await page.getByRole('button', { name: /^Your deck:/ }).innerText()).includes(deck.name));
    await page.goto('/decks'); await heading(page, 'My decks');
    await page.getByRole('button', { name: 'Compact', exact: true }).click();
    await page.reload(); await heading(page, 'My decks');
    await page.getByRole('button', { name: 'Compact', pressed: true }).waitFor();
    const { user } = await (await owner.request.get('/api/session')).json();
    await page.goto(`/u/${user.handle}`);
    await page.getByRole('button', { name: 'Gallery', pressed: true }).waitFor();
    await page.getByRole('button', { name: 'Compact', exact: true }).click();
    await page.reload();
    await page.getByRole('button', { name: 'Compact', pressed: true }).waitFor();
    await page.goto('/browse');
    await page.getByRole('button', { name: 'Gallery', pressed: true }).waitFor();
    await page.goto(`/play?deck=${deck.id}`); await heading(page, 'New game');
    assert.ok((await page.getByRole('button', { name: /^Your deck:/ }).innerText()).includes(deck.name));
    await page.goto('/'); await heading(page, 'Home');
    if (out) await page.screenshot({ path: join(out, 'home-1440.png'), fullPage: true });
  });

  await check('Changing layouts and visiting Servers keeps the selected decks', async () => {
    const second = decks.find(value => value.id !== deck.id && value.category !== 'archived');
    await page.goto(`/play?deck=${deck.id}`);
    const bot = page.getByRole('button', { name: /^Bot 1:/ });
    await bot.click();
    await page.getByRole('searchbox', { name: 'Search decks' }).fill(second.name);
    await page.getByRole('dialog').getByText(second.name, { exact: true }).first().click();
    await page.getByRole('button', { name: 'Use this deck' }).click();
    await page.getByRole('button', { name: 'Unlock Bot 1' }).waitFor();
    await page.getByRole('button', { name: 'Shuffle opponents' }).click();
    assert.ok((await bot.getAttribute('aria-label')).includes(second.name));
    await page.getByRole('button', { name: 'List', exact: true }).click();
    await page.getByRole('link', { name: 'Manage servers' }).click();
    await page.getByRole('link', { name: 'Back to Play' }).click();
    assert.ok((await bot.innerText()).includes(second.name));
    assert.equal(new URL(page.url()).searchParams.get('deck'), String(deck.id));
  });

  await check('An open game keeps Play setup available through server pairing and blocks a second launch', async () => {
    const game = { id: 'a'.repeat(32), state: 'active', deck: { deck_id: deck.id, revision: deck.revision } };
    await page.route('**/api/games', route => route.fulfill({ json: { games: [game] } }));
    await page.goto(`/play?deck=${deck.id}&server=site`);
    await page.getByRole('region', { name: deck.name, exact: true }).getByRole('button', { name: 'Resume' }).waitFor();
    assert.equal(await page.getByRole('heading', { name: 'Saved games' }).count(), 0);
    await page.getByRole('link', { name: 'Manage servers' }).click();
    await page.getByRole('link', { name: 'Add server' }).first().click();
    await page.getByRole('link', { name: 'Back to Play' }).click();
    await page.getByRole('button', { name: 'Resume', exact: true }).waitFor();
    await page.getByRole('button', { name: 'Your deck: ' + deck.name, exact: true }).waitFor();
    assert.equal(new URL(page.url()).searchParams.get('server'), 'site');
    assert.equal(await page.getByRole('button', { name: 'Start game' }).count(), 0);
    await page.unroute('**/api/games');
  });

  await check('Empty account and unreadable selected deck never leak another owner', async () => {
    const empty = await actor(2), other = await empty.newPage();
    await other.goto('/'); await heading(other, 'Start your first deck');
    assert.equal((await other.locator('main').innerText()).includes(deck.name), false);
    await other.getByRole('link', { name: 'Playgroups', exact: true }).click();
    await other.getByRole('button', { name: 'Join with link' }).waitFor();
    await other.getByRole('button', { name: 'New playgroup' }).click();
    await other.getByRole('dialog').getByRole('textbox').fill('Friday night');
    await other.getByRole('button', { name: 'Start playgroup' }).click();
    await other.getByRole('textbox', { name: 'Message playgroup' }).fill('Welcome!');
    await other.getByRole('button', { name: 'Send', exact: true }).click();
    await other.getByRole('log').getByText('Welcome!', { exact: true }).waitFor();
    await other.getByRole('tab', { name: 'Activity' }).click();
    assert.equal(await other.getByRole('log').count(), 0);
    await other.goto('/playgroups/999999');
    await other.getByRole('link', { name: 'Your playgroups' }).click();
    await other.getByRole('log').getByText('Welcome!', { exact: true }).waitFor();
    await other.goto(`/play?deck=${deck.id}`); await heading(other, 'New game');
    await other.getByText('Deck unavailable', { exact: true }).waitFor();
    assert.equal((await other.locator('main').innerText()).includes(deck.name), false);
    assert.equal(await other.getByRole('link', { name: 'Edit deck', exact: true }).count(), 0);
    await empty.close();
  });

  await check('Signed-out game setup stays behind the existing sign-in boundary', async () => {
    const anonymous = await actor(null), signedOut = await anonymous.newPage();
    const privateRequests = [];
    signedOut.on('request', request => { if (new URL(request.url()).pathname === '/api/decks') privateRequests.push(request.url()); });
    const missing = await signedOut.goto('/missing-address');
    assert.equal(missing.status(), 404);
    await signedOut.locator('main a[href="/browse"]').waitFor();
    await signedOut.goto('/play?deck=23');
    const provider = signedOut.getByRole('button', { name: /Google|Discord/ }).first();
    await provider.waitFor();
    assert.equal(await signedOut.getByRole('checkbox').count(), 0);
    await signedOut.route('**/api/auth/sign-in/social', route => route.fulfill({ status: 503, json: { error: 'Fixture offline' } }));
    const [start] = await Promise.all([signedOut.waitForRequest('**/api/auth/sign-in/social'), provider.click()]);
    assert.equal(start.postDataJSON().callbackURL, origin + '/play?deck=23');
    assert.equal(await signedOut.getByRole('button', { name: /^Your deck:/ }).count(), 0);
    await signedOut.goto('/');
    const play = signedOut.getByRole('button', { name: 'Play', exact: true });
    await play.click();
    const dialog = signedOut.getByRole('dialog');
    await dialog.getByRole('button', { name: 'Create account' }).click();
    await dialog.getByLabel('Invite code').fill('fixture');
    assert.ok(await provider.isDisabled());
    await dialog.getByRole('checkbox').check();
    assert.ok(await provider.isEnabled());
    await signedOut.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    assert.ok(await play.evaluate(node => document.activeElement === node));
    assert.deepEqual(privateRequests, []);
    await anonymous.close();
  });

  await check('Desktop, tablet and phone Home/Play retain navigation and fit', async () => {
    for (const width of [1280, 768, 375]) {
      await page.setViewportSize({ width, height: 800 });
      await page.goto('/'); await heading(page, 'Home'); await noOverflow(page);
      if (out) await page.screenshot({ path: join(out, `home-${width}.png`), fullPage: true });
      await page.goto(`/play?deck=${deck.id}`);
      await page.getByRole('heading', { name: /New game|Open on a larger screen/ }).waitFor();
      await noOverflow(page);
      if (out) await page.screenshot({ path: join(out, `setup-${width}.png`), fullPage: true });
    }
  });
  await check('Private folders persist across the sidebar, My decks and Play', async () => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/decks');
    const sidebar = page.getByRole('complementary', { name: 'Sidebar' });
    const dialog = page.getByRole('dialog');
    const main = page.locator('main');
    const archived = main.getByRole('button', { name: /^Archived/, expanded: false });
    await archived.waitFor();
    await sidebar.getByRole('button', { name: 'New folder' }).click();
    await dialog.getByLabel('Folder name').fill('Friday night');
    await dialog.getByRole('checkbox', { name: deck.name, exact: true }).check();
    await dialog.getByRole('button', { name: 'Create folder' }).click();
    const folder = sidebar.getByRole('button', { name: /^Friday night/ });
    await folder.waitFor();
    await page.getByRole('button', { name: 'Undo', exact: true }).click();
    await archived.waitFor();
    await sidebar.getByRole('button', { name: 'Group decks by' }).click();
    await page.getByRole('menuitemradio', { name: 'None' }).click();
    await main.getByRole('button', { name: 'Group by: None' }).click();
    await page.getByRole('menuitemradio', { name: 'Folders' }).click();
    await folder.click();
    await sidebar.getByRole('button', { name: /^Friday night/, expanded: false }).waitFor();
    await page.reload();
    await page.locator('main').getByRole('button', { name: /^Friday night/, expanded: false }).waitFor();
    await page.goto('/play');
    await page.getByRole('button', { name: /^Your deck:/ }).click();
    await dialog.getByRole('searchbox').fill('Friday night');
    await dialog.getByText(deck.name, { exact: true }).waitFor();
    const other = await actor(2);
    assert.deepEqual((await (await other.request.get('/api/preferences')).json()).deck_layout.folders, []);
    await other.close();
  });
  await check('The owner can sign out from their profile and return as a visitor', async () => {
    const { user } = await (await owner.request.get('/api/session')).json();
    const profile = `/u/${user.handle}`;
    await page.goto(profile);
    await page.getByRole('complementary', { name: 'Sidebar' }).getByRole('button', { name: 'Sign out' }).waitFor();
    await page.getByRole('button', { name: 'More', exact: true }).click();
    await page.route('**/api/auth/sign-out', async route => {
      await owner.clearCookies({ name: 'checks_user' });
      await route.fulfill({ json: { success: true } });
    });
    await page.getByText('Sign out', { exact: true }).click();
    await page.waitForURL(origin + '/');
    await page.goto(profile);
    await page.getByRole('button', { name: 'More', exact: true }).click();
    await page.getByText('Copy profile link', { exact: true }).waitFor();
    assert.equal(await page.getByText('Sign out', { exact: true }).count(), 0);
  });
  assert.deepEqual(errors, []);
  await owner.close();
  if (out) writeFileSync(join(out, 'report.json'), JSON.stringify({ status: 'passed', checks, browser: browser.version(), omissions: ['Real native host', 'Live match creation', 'Full-game play', 'Dense-board usability'] }, null, 2) + '\n');
} catch (error) {
  if (out) writeFileSync(join(out, 'report.json'), JSON.stringify({ status: 'failed', checks, error: String(error) }, null, 2) + '\n');
  throw error;
} finally {
  await closeBrowser(browser);
}
