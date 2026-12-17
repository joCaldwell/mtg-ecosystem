#!/usr/bin/env node
// Consolidated playtest table-interaction regressions against a disposable
// fixture server: counter badge & panel, drag from hand onto a crowded
// battlefield, and library look count prompt / staging / Escape.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { expandView } from "../src/playtest/lean.ts";
import { originArg, stubExternal, closeBrowser } from "./lib/browser.mjs";

const base = originArg("http://127.0.0.1:8830");
const DECK = Number(process.env.CHECKS_DECK ?? 2);
const api = async (method, path = "", body) => {
  const response = await fetch(`${base}/api/decks/${DECK}/playtest${path}`, {
    method,
    headers: { Cookie: "checks_user=1", Origin: base, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  assert.equal(response.ok, true, `${method} ${path}: ${response.status} ${await response.clone().text()}`);
  const data = await response.json();
  // A write answers with its change from the table it was sent against.
  return "playtest_lean" in data ? expandView(view, data.playtest_lean) : data.playtest;
};
let view;
const act = async (action) => {
  view = await api("POST", "/actions", { session_id: view.session.id, expected_version: view.session.version, action });
};
async function resetGame() {
  view = await api("GET");
  view = await api("POST", "", {
    mode: "commander",
    replace: true,
    ...(view ? { session_id: view.session.id, expected_version: view.session.version } : {}),
  });
  if (view.session.frame.opponents.length) await act({ type: "opponents", count: 0 });
  await act({ type: "keep" });
}
const nonLands = () => {
  const printed = (id) => view.session.cards[view.session.frame.objects[id].oracle_id];
  return [...view.session.frame.zones.hand, ...view.session.frame.zones.library]
    .filter((id) => !/\bLand\b/.test(printed(id).type_line ?? printed(id).faces?.[0]?.type_line ?? ""));
};
async function setupLanes(field, hand) {
  await resetGame();
  const all = nonLands();
  assert.ok(all.length >= field + hand, `the deck has ${all.length} non-land cards`);
  await act({ type: "move", ids: view.session.frame.zones.hand, zone: "library" });
  await act({ type: "move", ids: all.slice(0, field), zone: "battlefield", row: "creatures" });
  await act({ type: "move", ids: all.slice(field, field + hand), zone: "hand" });
  return all.slice(field, field + hand);
}
const fieldCards = (page) => page.evaluate(() => {
  const rect = (el) => { const { left, right, top, bottom } = el.getBoundingClientRect(); return { left, right, top, bottom }; };
  const field = document.querySelector("[data-play-field]");
  return { field: rect(field), cards: [...field.querySelectorAll("[data-play-slot]")].map((s) => ({ id: s.dataset.playFirst, ...rect(s) })) };
});
/** An optimistic table update can appear before the saved version advances. */
const savedAction = page => page.waitForResponse(r => r.url().endsWith("/playtest/actions") && r.ok());
async function dragFromHand(page, id, x, y) {
  const from = await page.locator(`[data-play-hand] [data-play-id="${id}"]`).first().boundingBox();
  assert.ok(from, `hand card ${id}`);
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + from.width / 2 + 10, from.y + from.height / 2 - 20, { steps: 3 });
  await page.mouse.move(x, y, { steps: 10 });
  await page.mouse.move(x + 2, y, { steps: 2 });
  await page.waitForTimeout(80);
  await Promise.all([savedAction(page), page.mouse.up()]);
  await page.locator(`[data-play-field] [data-play-id="${id}"]`).waitFor({ timeout: 5000 });
}

const browser = await chromium.launch({ headless: true });
try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addCookies([{ name: "checks_user", value: "1", url: base }]);
  await stubExternal(context, base);
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const openTable = async () => {
    await page.goto(`${base}/deck/${DECK}/playtest`);
    await page.waitForSelector('[aria-label="Playtest table"]');
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  };

  // ---- 1. Counters: hover shows the + handle, the badge opens the panel, stepping writes ----
  {
    await resetGame();
    const row = nonLands().slice(0, 8);
    assert.equal(row.length, 8);
    await act({ type: "move", ids: row, zone: "battlefield", row: "creatures" });
    const target = row[3];
    await act({ type: "counter", id: target, name: "p1p1", delta: 2 });
    const name = view.session.cards[view.session.frame.objects[target].oracle_id].name;
    await openTable();
    const card = page.locator(`[data-play-card][data-play-id="${target}"]`);
    await card.hover();
    const plus = page.getByRole("button", { name: `Counters on ${name}`, exact: true });
    await plus.waitFor();
    await page.mouse.move(5, 300);
    const badge = page.getByRole("button", { name: new RegExp(`^Counters on ${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}: `) });
    await badge.click();
    const panel = page.getByRole("dialog", { name: `${name}: counters` });
    await panel.waitFor();
    const stepDone = savedAction(page);
    await panel.getByRole("button", { name: "Add one: +1/+1 counters" }).click();
    await stepDone;
    assert.equal((await api("GET")).session.frame.objects[target].counters.p1p1, 3);
    await page.keyboard.press("Escape");
    await panel.waitFor({ state: "detached" });
  }

  // ---- 2. Library look: prompt before cards, quick number, Escape hierarchy, Done applies once ----
  {
    await resetGame();
    const library = view.session.frame.zones.library;
    await openTable();
    const strip = page.locator('section[role="dialog"][aria-label$="of library"]');
    const prompt = page.getByRole("dialog", { name: "Library", exact: true });
    const looked = () => strip.locator("[data-look]").evaluateAll((els) => els.map((el) => el.getAttribute("data-look")));

    await page.mouse.click(5, 300);
    await page.keyboard.press("s");
    await prompt.waitFor();
    assert.equal(await strip.count(), 0, "no card shows before N is chosen");
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("type")), "number");
    await prompt.getByRole("spinbutton").fill("1");
    await page.keyboard.press("Enter");
    await strip.waitFor();
    assert.deepEqual(await looked(), [library[0]]);
    assert.equal(await page.locator(`[data-look="${library[1]}"]`).count(), 0);
    await page.keyboard.press("Escape");
    await strip.waitFor({ state: "detached" });

    const pile = page.locator('[data-play-pile="library"]');
    await pile.click();
    await prompt.waitFor();
    assert.equal(await prompt.getByRole("spinbutton").inputValue(), "1");
    await prompt.getByRole("button", { name: "2", exact: true }).click();
    await strip.waitFor();
    assert.deepEqual(await looked(), library.slice(0, 2));
    await page.keyboard.press("Escape");
    await strip.waitFor({ state: "detached" });

    await pile.click();
    await prompt.getByRole("spinbutton").fill("3");
    await page.keyboard.press("Enter");
    await strip.waitFor();
    await strip.locator(`[data-look="${library[0]}"]`).focus();
    await page.keyboard.press("g");
    const graveyard = strip.locator('[data-place="graveyard"] [data-look]');
    assert.equal(await graveyard.count(), 1);
    await strip.locator(`li[data-look="${library[1]}"]`).click();
    await strip.getByRole("button", { name: "Put on…" }).click();
    await strip.getByRole("menu").waitFor();
    await page.keyboard.press("Escape");
    assert.equal(await strip.getByRole("menu").count(), 0, "Escape closes menu first");
    assert.equal(await graveyard.count(), 1, "staged placements survive");

    await page.getByRole("button", { name: "Notes" }).click();
    const field = page.locator("textarea").first();
    await field.waitFor();
    await field.focus();
    await page.keyboard.press("Escape");
    assert.equal(await strip.count(), 1, "Escape in Notes keeps the look open");
    await page.getByRole("button", { name: "Notes" }).click();

    await strip.locator(`li[data-look="${library[1]}"]`).focus();
    await page.keyboard.press("Escape");
    await strip.waitFor({ state: "detached" });
    await page.waitForFunction(() => document.activeElement?.closest("[data-play-pile]")?.getAttribute("data-play-pile") === "library", null, { timeout: 2000 });
    assert.deepEqual((await api("GET")).session.frame.zones.library.slice(0, 3), library.slice(0, 3));

    await pile.click();
    await prompt.getByRole("spinbutton").fill("3");
    await page.keyboard.press("Enter");
    await strip.waitFor();
    await strip.locator(`[data-look="${library[0]}"]`).focus();
    await page.keyboard.press("b");
    await page.getByRole("button", { name: "Game", exact: true }).click();
    await page.locator('[focusgroup~="menu"] button, [role="menuitem"]').filter({ hasText: /^Draw several…/ }).click();
    const drawPrompt = page.getByRole("dialog", { name: "Library", exact: true });
    await drawPrompt.waitFor();
    assert.equal(await drawPrompt.getByRole("button", { name: "Draw", exact: true }).getAttribute("aria-pressed"), "true");
    await page.keyboard.press("Escape");
    await drawPrompt.waitFor({ state: "detached" });
    await strip.waitFor();
    assert.equal(await strip.locator('[data-place="bottom"] [data-look]').count(), 1);
    const doneWrite = savedAction(page);
    await strip.getByRole("button", { name: "Done", exact: true }).click();
    await doneWrite;
    await strip.waitFor({ state: "detached" });
    const afterLook = (await api("GET")).session.frame.zones.library;
    assert.equal(afterLook.at(-1), library[0], "Done applied the staged bottom placement");
  }

  // ---- 3. Battlefield (1280×800): a crowded board stays inside the field, and a drop lands where it points ----
  {
    await page.setViewportSize({ width: 1280, height: 800 });
    const hand = await setupLanes(56, 2);
    await openTable();
    const { field, cards } = await fieldCards(page);
    for (const c of cards) assert.ok(c.left >= field.left - 1 && c.right <= field.right + 1);
    const target = cards.at(-1);
    await dragFromHand(page, hand[0], target.left + 4, (target.top + target.bottom) / 2);
    const order = (await fieldCards(page)).cards.map((s) => s.id);
    assert.equal(order[order.indexOf(hand[0]) + 1], target.id, "a drop on a card's left edge lands before it");
  }

  assert.deepEqual(errors, []);
  console.log("PASS: playtest table (counters, library look, crowded board, drops).");
} finally {
  await closeBrowser(browser);
}
