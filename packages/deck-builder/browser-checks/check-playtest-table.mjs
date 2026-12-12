#!/usr/bin/env node
// Consolidated playtest table-interaction regressions against a disposable
// fixture server: counter badge & panel placement, battlefield lane centring /
// wrapping / stack drop bands, and library look count prompt / staging / Escape.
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
async function setupLanes(field, hand, stack = 0) {
  await resetGame();
  const all = nonLands();
  assert.ok(all.length >= field + hand + stack, `the deck has ${all.length} non-land cards`);
  await act({ type: "move", ids: view.session.frame.zones.hand, zone: "library" });
  await act({ type: "move", ids: all.slice(0, field), zone: "battlefield", row: "creatures" });
  await act({ type: "move", ids: all.slice(field, field + hand), zone: "hand" });
  if (stack) await act({ type: "move", ids: all.slice(field + hand, field + hand + stack), zone: "stack" });
  return all.slice(field, field + hand);
}
const laneGeometry = (page) => page.evaluate(() => {
  const field = document.querySelector("[data-play-field]").getBoundingClientRect();
  const lanes = [...document.querySelectorAll("[data-play-row]")[0].querySelectorAll(":scope > [data-play-lane]")];
  const rect = (b) => ({ left: b.left, right: b.right, top: b.top, bottom: b.bottom });
  return {
    field: rect(field),
    row: rect(document.querySelectorAll("[data-play-row]")[0].getBoundingClientRect()),
    lanes: lanes.map((l) => ({
      stack: l.hasAttribute("data-stack"),
      box: rect(l.getBoundingClientRect()),
      slots: [...l.querySelectorAll(":scope > [data-play-slot]")].map((s) => ({
        id: s.dataset.playFirst,
        ...rect(s.getBoundingClientRect()),
      })),
    })),
  };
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

  // ---- 1. Counters: + handle inside card, badge opens panel on emptier side, stepping writes ----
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
    const box = await card.boundingBox();
    await card.hover();
    const plus = page.getByRole("button", { name: `Counters on ${name}`, exact: true });
    await plus.waitFor();
    const handle = await plus.boundingBox();
    assert.ok(handle.x >= box.x && handle.y >= box.y && handle.x + handle.width <= box.x + box.width && handle.y + handle.height <= box.y + box.height, "the + handle sits inside the card");
    await page.mouse.move(5, 300);
    const badge = page.getByRole("button", { name: new RegExp(`^Counters on ${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}: `) });
    await badge.click();
    const panel = page.getByRole("dialog", { name: `${name}: counters` });
    await panel.waitFor();
    const at = await panel.boundingBox();
    assert.ok(at.x + at.width <= box.x, "with more cards to its right, the panel opens on the left");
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

  // ---- 3. Battlefield lanes (1280×800): centring, crowded wrap + line drop, stack drop band ----
  {
    await page.setViewportSize({ width: 1280, height: 800 });
    await setupLanes(3, 2);
    await openTable();
    let at = await laneGeometry(page);
    let [creatures] = at.lanes, cards = creatures.slots;
    const beforeGap = cards[0].left - creatures.box.left, afterGap = creatures.box.right - cards.at(-1).right;
    assert.ok(Math.abs(beforeGap - afterGap) <= 2, `three cards centre: ${beforeGap} vs ${afterGap}`);

    let hand = await setupLanes(56, 2);
    await openTable();
    at = await laneGeometry(page);
    [creatures] = at.lanes;
    cards = creatures.slots;
    const lines = [...new Set(cards.map((c) => Math.round(c.bottom)))];
    assert.ok(lines.length >= 2, `56 cards wrap onto ${lines.length} lines`);
    assert.ok(creatures.box.right <= at.field.right + 1 && creatures.box.left >= at.field.left - 1);
    for (const c of cards) assert.ok(c.left >= at.field.left - 1 && c.right <= at.field.right + 1);
    const secondLine = cards.filter((c) => Math.round(c.bottom) === lines[1]);
    const target = secondLine[1];
    await dragFromHand(page, hand[0], target.left + 4, (target.top + target.bottom) / 2);
    let order = (await laneGeometry(page)).lanes[0].slots.map((s) => s.id);
    assert.equal(order[order.indexOf(hand[0]) + 1], target.id, "drop on second line lands before caret target");

    hand = await setupLanes(2, 2, 1);
    await openTable();
    at = await laneGeometry(page);
    const stack = at.lanes.find((l) => l.stack);
    [creatures] = at.lanes;
    assert.ok(stack && !creatures.stack);
    assert.ok(creatures.box.right >= stack.box.left - 12 && creatures.box.left <= at.row.left + 1);
    const first = creatures.slots[0];
    assert.ok(first.left - creatures.box.left > 100, "empty band left of cards");
    await dragFromHand(page, hand[0], creatures.box.left + 30, (first.top + first.bottom) / 2);
    order = (await laneGeometry(page)).lanes[0].slots.map((s) => s.id);
    assert.deepEqual(order.slice(0, 2), [hand[0], first.id]);
  }

  assert.deepEqual(errors, []);
  console.log("PASS: playtest table (counters, library look, lanes/wrap/stack drops).");
} finally {
  await closeBrowser(browser);
}
