#!/usr/bin/env node
// The deck list keeps its place, under real wheel input, while the panel
// scrolls, a card opens, and a search is made and cleared.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { chromium } from 'playwright-core';
import { BROWSER_ARGS, VIEWPORTS, closeBrowser, newContext, opt, originArg } from './lib/browser.mjs';
import { seedPaths } from './lib/paths.mjs';

const origin = originArg();
const info = JSON.parse(readFileSync(resolve(dirname(opt('seed', seedPaths().default)), 'seed.json')));
const browser = await chromium.launch({ args: BROWSER_ARGS });
try {
  const context = await newContext(browser, { origin, vp: VIEWPORTS[1440], user: info.users.owner, frozenNow: '2026-10-20T17:00:00Z', notes: { blocked: new Set(), imageFailures: new Set() } });
  const page = await context.newPage();
  const frames = n => page.evaluate(n => new Promise(done => { const tick = () => --n <= 0 ? done() : requestAnimationFrame(tick); requestAnimationFrame(tick); }), n);
  const position = () => page.evaluate(() => {
    const root = document.querySelector('[data-deck-page]');
    const list = root.querySelector('[data-deck-list]');
    const row = list.querySelector('button[data-oracle-id]').getBoundingClientRect();
    return { header: root.scrollTop, list: list.scrollTop, row: row.top, x: row.left };
  });
  await page.goto(`${origin}/deck/${info.decks.najeela}`);
  await page.locator('[data-deck-list] button[data-oracle-id]').first().waitFor();
  await frames(20);
  await page.locator('[data-deck-list]').hover();
  await page.mouse.wheel(0, 120);
  await frames(20);
  const before = await position();
  await page.locator('[data-deck-panel]').hover();
  await page.mouse.wheel(0, 360);
  await frames(20);
  assert.deepEqual(await position(), before, 'panel scroll must leave header and list alone');
  await page.locator('[data-deck-list] button[data-oracle-id]').first().click();
  await frames(3);
  assert.deepEqual(await position(), before, 'opening card details must preserve all list geometry');
  const cardName = await page.locator('[data-deck-panel]').getByRole('heading', { level: 2 }).first().textContent();
  const find = page.getByRole('searchbox', { name: 'Search this deck', exact: true });
  await find.fill(cardName);
  await frames(5);
  await find.fill('');
  await frames(5);
  assert.deepEqual(await position(), before, 'clearing find must restore header, rows and list');
  await context.close();
  console.log('check-header-scroll passed');
} finally {
  await closeBrowser(browser);
}
