// Against a disposable fixture server (node serve.ts --port 8830): plays a
// four-player game through the API, three turns then a long fourth with an
// opponent's turn, and checks the Log panel. The drawer has no head, close
// button or outline and stands 12px inside the seat band's top; past turns fold to
// 40px rows with one label column, thumbnails (opponents' ringed, "+N" past
// four) and one chevron edge; the current turn is open and follows the
// newest entry under its stuck header; every line keeps the 24px rhythm,
// card chips included; Enter and clicks expand a folded turn in place; pointing at a
// chip shows the table's preview; the bar's Notes and Log buttons switch and
// close the drawer; Notes opens its deck checks from one row. The log
// entries themselves are unchanged.
// CHECKS_SHOTS=<dir> saves screenshots at 1440×900 and 1280×800.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { chromium } from 'playwright-core';
import { expandView } from '../src/playtest/lean.ts';
import { originArg, stubExternal, closeBrowser } from './lib/browser.mjs';

const base = originArg('http://127.0.0.1:8830');
const DECK = Number(process.env.CHECKS_DECK ?? 2), OPPONENT_DECK = Number(process.env.CHECKS_OPPONENT_DECK ?? 3);
const shots = process.env.CHECKS_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const api = async (method, path = '', body) => {
  const response = await fetch(`${base}/api/decks/${DECK}/playtest${path}`, {
    method, headers: { Cookie: 'checks_user=1', Origin: base, 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  assert.equal(response.ok, true, `${method} ${path}: ${response.status} ${await response.clone().text()}`);
  const data = await response.json();
  return 'playtest_lean' in data ? expandView(view, data.playtest_lean) : data.playtest;
};
let view;
const act = async (action) => {
  view = await api('POST', '/actions', { session_id: view.session.id, expected_version: view.session.version, action });
};
const f = () => view.session.frame;
const typeOf = (id) => { const c = view.session.cards[f().objects[id].oracle_id]; return c.faces?.[0]?.type_line ?? c.type_line ?? ''; };
const mine = (zone, seat = 0) => f().zones[zone].filter((id) => f().objects[id].owner === seat);
const LAND = /\bLand\b/, ARTIFACT = /\bArtifact\b/, CREATURE = /\bCreature\b/, INSTANT = /\b(Instant|Sorcery)\b/;
const find = (re, seat = 0, not = false) => mine('library', seat).find((id) => re.test(typeOf(id)) !== not);
/** A card from the library to hand, then played as a land or cast and resolved. */
async function play(re, seat = 0, not = false) {
  const id = find(re, seat, not);
  assert.ok(id, `a card for ${re}`);
  await act({ type: 'move', ids: [id], zone: 'hand' });
  if (LAND.test(typeOf(id)) && !not) { await act({ type: 'move', ids: [id], zone: 'battlefield', intent: 'land' }); return id; }
  await act({ type: 'move', ids: [id], zone: 'stack', intent: 'cast' });
  await act({ type: 'move', ids: [id], zone: INSTANT.test(typeOf(id)) ? 'graveyard' : 'battlefield', intent: 'resolve' });
  return id;
}
/** An artifact, or any spell once the library has none. */
const artifact = () => (find(ARTIFACT) ? play(ARTIFACT) : play(LAND, 0, true));
const untilYou = async () => { while (f().active !== 0) await act({ type: 'next-turn' }); };
async function opponentTurn(spells, attack = false) {
  await act({ type: 'phase', phase: 'draw', untap: true, draw: true });
  await play(LAND, 1);
  for (let i = 0; i < spells; i++) await play(LAND, 1, true);
  const creature = attack && f().zones.battlefield.find((id) => f().objects[id].controller === 1 && CREATURE.test(typeOf(id)) && f().objects[id].entered?.turn !== f().turn);
  if (creature) { await act({ type: 'phase', phase: 'combat' }); await act({ type: 'attack', ids: [creature], defender: 0 }); }
}

// Three turns: an opening with two mulligans, an opponent playing a deck.
view = await api('GET');
view = await api('POST', '', { mode: 'commander', replace: true, ...(view ? { session_id: view.session.id, expected_version: view.session.version } : {}) });
await act({ type: 'opponents', count: 3 });
await act({ type: 'seat-deck', seat: 1, deck_id: OPPONENT_DECK });
await act({ type: 'mulligan' });
await act({ type: 'mulligan' });
await act({ type: 'bottom', ids: mine('hand').slice(0, 1) });
await act({ type: 'keep' });
if (f().opponents[0].deck) await act({ type: 'keep', seat: 1 }).catch(() => {});
const turn = () => act({ type: 'phase', phase: 'draw', untap: true, draw: true });
await turn();
await play(LAND);
await act({ type: 'next-turn' });
if (f().active === 1) { await opponentTurn(1); await act({ type: 'next-turn' }); }
await untilYou();
await turn();
await play(LAND);
const attacker = await play(CREATURE);
await act({ type: 'next-turn' });
if (f().active === 1) { await opponentTurn(0); await act({ type: 'next-turn' }); }
await untilYou();
await turn();
await act({ type: 'phase', phase: 'combat' });
await act({ type: 'attack', ids: [attacker], defender: 2 });
await act({ type: 'phase', phase: 'main2' });
for (let i = 0; i < 9; i++) await act({ type: 'draw', count: 1 });
await play(LAND);
const second = await play(CREATURE);
await play(INSTANT);
await act({ type: 'mill', count: 2 });
const normalLog = view.session.log.length;

const browser = await chromium.launch({ headless: true });
try {
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: 'dark', reducedMotion: 'reduce' });
await context.addCookies([{ name: 'checks_user', value: '1', url: base }]);
await stubExternal(context, base, { realImages: !!shots });
const page = await context.newPage();
const errors = [];
page.on('pageerror', (e) => errors.push(e.message));
const drawer = page.locator('aside[aria-label="Log"]');
const feed = drawer.getByLabel('Action log');
const openLog = async () => {
  await page.goto(`${base}/deck/${DECK}/playtest`);
  await page.getByRole('button', { name: 'Log', exact: true }).click();
  await feed.waitFor();
  await page.waitForFunction(() => {
    const el = document.querySelector('aside[aria-label="Log"]');
    return el && Math.abs(innerWidth - el.getBoundingClientRect().right - 8) <= 1;
  });
};
const shoot = async (name) => {
  if (!shots) return;
  for (const [width, height] of [[1440, 900], [1280, 800]]) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(250);
    await page.screenshot({ path: `${shots}/${width}x${height}-${name}.png` });
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForTimeout(250);
};
if (shots) {
  await openLog();
  await shoot('log-normal');
}

// The long fourth turn: more of turn 3, then yours and an opponent's turn 4.
for (let i = 0; i < 4; i++) await artifact();
await act({ type: 'next-turn' });
if (f().active === 1) { await opponentTurn(1); await act({ type: 'next-turn' }); }
await untilYou();
await turn();
await play(LAND);
const third = await play(CREATURE);
await play(INSTANT);
await act({ type: 'counter', ids: [third], name: 'p1p1', delta: 2 });
await act({ type: 'phase', phase: 'combat' });
await act({ type: 'attack', ids: [attacker], defender: 3 });
await act({ type: 'attack', ids: [second], defender: 2 });
await act({ type: 'phase', phase: 'main2' });
await artifact();
await act({ type: 'mill', count: 3 });
await act({ type: 'shuffle' });
await act({ type: 'next-turn' });
if (f().active === 1) await opponentTurn(2, true);
await act({ type: 'life', value: 31, seat: 1 });
assert.ok(view.session.log.length > normalLog);
const stored = structuredClone(view.session.log);

await openLog();
// The drawer: no head, close button or outline; a panel inset from the seat band, which runs to the table's edge.
assert.equal(await drawer.getByRole('heading', { level: 2 }).count(), 0, 'no drawer title');
assert.equal(await drawer.getByRole('button', { name: /^Close/ }).count(), 0, 'no close button');
const box = await drawer.evaluate((el) => {
  const style = getComputedStyle(el), r = el.getBoundingClientRect();
  const seat = [...document.querySelectorAll('[data-play-seat], [data-seat]')].map((s) => s.closest('[class*="seats"]')).find(Boolean);
  const outlined = style.borderTopWidth !== '0px' && style.borderTopColor !== 'rgba(0, 0, 0, 0)';
  return { outlined, top: r.top, right: innerWidth - r.right, seatTop: seat.getBoundingClientRect().top };
});
assert.equal(box.outlined, false, 'no visible border');
assert.equal(box.right, 8);
assert.equal(box.top - box.seatTop, 12, `drawer top ${box.top} inside the seat band ${box.seatTop}`);

// Rows: one height, one label column, one chevron edge; the current turn open.
const rows = await drawer.evaluate((el) => [...el.querySelectorAll('h3 button, [role="group"]:not([aria-label^="Opponent"])')]
  .filter((row) => getComputedStyle(row).display === 'grid').map((row) => {
    const [label, , chevron] = row.children, r = row.getBoundingClientRect();
    return { name: label.textContent, h: Math.round(r.height), label: Math.round(label.getBoundingClientRect().left), chevron: Math.round(chevron.getBoundingClientRect().right), expanded: row.getAttribute('aria-expanded') };
  }));
assert.deepEqual([...new Set(rows.map((r) => r.h))], [40], JSON.stringify(rows));
assert.equal(new Set(rows.map((r) => r.label)).size, 1, 'one label column');
assert.equal(new Set(rows.filter((r) => r.expanded !== null).map((r) => r.chevron)).size, 1, 'one chevron edge');
const turns = rows.filter((r) => r.expanded !== null);
assert.deepEqual(turns.map((r) => [r.name, r.expanded]), [['Opening', 'false'], ['Turn 1', 'false'], ['Turn 2', 'false'], ['Turn 3', 'false'], ['Turn 4', 'true']]);
assert.match(await drawer.getByRole('button', { name: /^Opening/ }).innerText(), /Kept 6, 2 mulligans/);
assert.ok(await drawer.getByRole('group', { name: 'Game totals' }).isVisible());

// A turn of nine cards shows four and "+5"; an opponent's are ringed.
const turn3 = drawer.getByRole('button', { name: /^Turn 3/ });
assert.equal(await turn3.locator('img, [data-seat]').count(), 4);
assert.equal((await turn3.innerText()).match(/\+(\d+)/)?.[1], '5');
assert.ok(await drawer.locator('h3 [data-seat]').count() > 0, 'an opponent thumbnail');

// Following the newest entry: scrolled to the end, the open turn's header stuck at the top.
const follow = await feed.evaluate((el) => {
  const head = [...el.querySelectorAll('[aria-expanded="true"]')].at(-1).closest('h3');
  return { end: el.scrollHeight - el.scrollTop - el.clientHeight, scrolls: el.scrollHeight > el.clientHeight, stuck: Math.round(head.getBoundingClientRect().top - el.getBoundingClientRect().top) };
});
assert.ok(follow.scrolls, 'the long turn scrolls');
assert.ok(follow.end <= 1, `at the newest entry: ${JSON.stringify(follow)}`);
assert.equal(follow.stuck, 0, 'header stuck');
// Every line is a whole number of 24px lines; chips sit inside them.
const lines = await feed.evaluate((el) => [...el.querySelectorAll('li')].filter((li) => li.offsetParent).map((li) => ({
  h: li.getBoundingClientRect().height, chips: [...li.querySelectorAll('img')].map((img) => img.parentElement.getBoundingClientRect().height),
  left: Math.round(li.getBoundingClientRect().left + parseFloat(getComputedStyle(li.querySelector(':scope > button') ?? li).paddingLeft)), text: li.textContent,
})));
assert.ok(lines.length > 20);
for (const line of lines) {
  assert.equal(line.h % 24, 0, `${line.text}: ${line.h}px`);
  for (const chip of line.chips) assert.ok(chip <= 20, `${line.text}: chip ${chip}px`);
}
// A line of several cards opens to them on the same 24px rhythm, and closes again.
const cardsId = await feed.locator('li > button[aria-expanded="false"]').last().getAttribute('aria-controls');
const several = feed.locator(`[aria-controls="${cardsId}"]`), cards = feed.locator(`[id="${cardsId}"]`);
assert.equal(await cards.isVisible(), false);
await several.focus();
await page.keyboard.press('Enter');
assert.equal(await cards.isVisible(), true);
assert.equal(await cards.evaluate((el) => el.querySelector('li').getBoundingClientRect().height % 24), 0);
await shoot('log-line-open');
await page.keyboard.press('Space');
assert.equal(await cards.isVisible(), false);
assert.equal(new Set(lines.map((l) => l.left)).size, 1, 'lines share the header text edge');
assert.equal(new Set(lines.map((l) => l.left)).values().next().value, rows[0].label, 'and the label column');
// Grouping is display only: one line for nine draws, an opponent's run named once.
assert.ok(lines.some((l) => l.text === 'Drew a card'));
const run = drawer.getByRole('group', { name: 'Opponent 1' });
assert.ok(await run.count() > 0, 'an opponent run');
assert.ok(!(await run.first().locator('li').allInnerTexts()).some((t) => t.startsWith('Opponent 1 ')), 'run lines drop the name');
assert.equal(await feed.getAttribute('data-more'), null, 'no fade at the newest entry');
await feed.evaluate((el) => { el.scrollTop = 0; });
await feed.and(page.locator('[data-more]')).waitFor({ timeout: 2000 }); // fades above the totals while more lies below
await shoot('log-stress');
await feed.evaluate((el) => { el.scrollTop = el.scrollHeight; });
await page.waitForTimeout(100);
await shoot('log-stress-newest');

// Expanding: Enter on a folded row, then a click. The heading stays put
// under the row before it; only what follows moves.
const gap3 = () => turn3.evaluate((b) => Math.round(b.getBoundingClientRect().top - b.closest('section').previousElementSibling.getBoundingClientRect().bottom));
const folded3 = await gap3();
await turn3.focus();
await page.keyboard.press('Enter');
assert.equal(await turn3.getAttribute('aria-expanded'), 'true');
assert.equal(await gap3(), folded3, 'opening a turn keeps its heading in place');
const panel3 = page.locator(`[id="${await turn3.getAttribute('aria-controls')}"]`);
assert.ok(await panel3.isVisible());
assert.ok((await panel3.innerText()).includes('Drew 9 cards'), 'nine single draws read as one line');
await turn3.scrollIntoViewIfNeeded();
await shoot('log-expanded');
await turn3.click();
assert.equal(await turn3.getAttribute('aria-expanded'), 'false');
await drawer.getByRole('button', { name: /^Turn 1/ }).click();
assert.equal(await drawer.getByRole('button', { name: /^Turn 1/ }).getAttribute('aria-expanded'), 'true');

// Pointing at a chip shows the card in the table's preview, the widest
// (a long name, wider than a card the preview would skip) included.
const widest = await feed.evaluate((el) => {
  const chips = [...el.querySelectorAll('li img')].map((img) => img.parentElement.offsetWidth);
  return chips.indexOf(Math.max(...chips));
});
const chip = feed.locator('li img').nth(widest).locator('..');
await chip.scrollIntoViewIfNeeded();
await chip.hover();
await page.locator('[data-play-popup]').first().waitFor({ timeout: 3000 });
await page.mouse.move(10, 10);

// The bar switches to Notes and closes the drawer.
await page.getByRole('button', { name: 'Notes', exact: true }).click();
const notes = page.locator('aside[aria-label="Notes"]');
await notes.waitFor();
// Notes: the deck's checks as one row that opens, the subject, a Save that needs text.
const checks = notes.locator('button[aria-expanded]').first();
if (await checks.count()) {
  await checks.click();
  assert.equal(await checks.getAttribute('aria-expanded'), 'true');
  assert.ok(await notes.locator(`[id="${await checks.getAttribute('aria-controls')}"]`).isVisible());
  await checks.click();
  assert.ok(await notes.locator(`[id="${await checks.getAttribute('aria-controls')}"]`).isHidden());
}
assert.ok(await notes.getByText('Whole deck', { exact: true }).isVisible());
const save = notes.getByRole('button', { name: 'Save', exact: true });
assert.equal(await save.isDisabled(), true);
await notes.getByLabel('Playtest observation').fill('Draws nine on turn three.');
assert.equal(await save.isDisabled(), false);
await notes.getByLabel('Playtest observation').fill('');
await notes.getByLabel('Playtest observation').blur();
await shoot('notes');
await page.getByRole('button', { name: 'Notes', exact: true }).click();
await page.locator('aside[aria-label]').filter({ has: page.getByLabel('Playtest observation') }).waitFor({ state: 'detached' });

// The stored log is what the API returned before the panel was opened.
assert.deepEqual((await api('GET')).session.log, stored);
assert.deepEqual(errors, []);
} finally { await closeBrowser(browser); }
console.log('check-playtest-log: ok');
