#!/usr/bin/env node
// Owner card-control choices, using only exact API-resolved card facts and a
// disposable fixture deck. Membership writes deliberately remain permissive.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { BROWSER_ARGS, VIEWPORTS, axe, newContext, opt, originArg, scrollUntilVisible, settle, shoot, watchPage, closeBrowser } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8871");
const out = opt("out");
if (out) mkdirSync(out, { recursive: true });
const api = async (path, method = "GET", body) => {
  const response = await fetch(origin + path, {
    method,
    headers: { Cookie: "checks_user=1", Origin: origin, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  assert.equal(response.status, 200, `${method} ${path}`);
  return response.json();
};
const cases = [
  ["land", "Plains", false, false],
  ["legendary", "Najeela, the Blade-Blossom", true, false],
  ["companion", "Jegantha, the Wellspring", true, true],
  ["explicit-commander", "Teferi, Temporal Archmage", true, false],
  ["both-controls", "Cid, Timeless Artificer", true, false],
  ["copies-only", "Nazgûl", false, false],
  ["back-face-legendary", "Invasion of Ikoria // Zilortha, Apex of Ikoria", false, false],
];
const created = await api("/api/decks", "POST", { name: "Card controls study", category: "theorycrafted" });
const deck = created.state.deck.id;
const cards = [];
for (const [key, name, commander, companion] of cases) {
  const found = (await api("/api/search?filter=off&q=" + encodeURIComponent(`!"${name}"`))).find((c) => c.name === name);
  assert(found, `${name} resolves exactly in the card database`);
  const response = await api(`/api/decks/${deck}/cards`, "POST", { oracle_id: found.oracle_id });
  const card = response.state.cards.find((c) => c.oracle_id === found.oracle_id);
  assert.equal(card.can_be_commander, commander, name);
  assert.equal(card.can_be_companion, companion, name);
  cards.push({ key, ...card });
}

const browser = await chromium.launch({ args: BROWSER_ARGS });
try {
  const vp = VIEWPORTS[1440];
  const context = await newContext(browser, {
    origin, vp, user: 1, frozenNow: "2026-10-20T17:00:00Z",
    notes: { blocked: new Set(), imageFailures: new Set() },
  });
  const page = await context.newPage(), watch = watchPage(page);
  const panel = page.getByRole("complementary", { name: "Deck panel" });
  await page.goto(`${origin}/deck/${deck}`);
  await settle(page, watch);

  const inspect = async (card) => {
    const hit = page.locator(`[data-deck-list] button[data-oracle-id="${card.oracle_id}"]`).first();
    await scrollUntilVisible(page, hit, vp);
    await hit.click();
    await panel.getByRole("heading", { name: card.name, exact: true }).waitFor();
  };

  for (const card of cards) {
    await inspect(card);
    const board = panel.getByRole("group", { name: "Board", exact: true });
    const expected = ["Main deck", ...(card.can_be_commander ? ["Commander"] : []), ...(card.can_be_companion ? ["Companion"] : [])];
    assert.equal(await board.count(), expected.length > 1 ? 1 : 0, card.name);
    assert.equal(await panel.getByText("Board", { exact: true }).count(), 0, "no redundant visible label");
    if (expected.length > 1) assert.deepEqual(await board.getByRole("button").allTextContents(), expected);
    const copies = panel.getByRole("textbox", { name: `Copies of ${card.name}`, exact: true });
    assert.equal(await copies.count(), card.copy_limit !== 1 ? 1 : 0, card.name);
    if (card.key === "both-controls") {
      for (const key of [null, "Home", "reset"]) {
        if (key === "Home") await page.getByRole("separator", { name: "Resize the deck panel" }).press("Home");
        else if (key === "reset") await page.getByRole("separator", { name: "Resize the deck panel" }).dblclick();
        await settle(page, watch);
        const controls = panel.locator('[class*="_place_"]');
        if (await controls.count()) {
          const geometry = await controls.evaluate((el) => {
            const box = el.getBoundingClientRect();
            return { overflow: el.scrollWidth > el.clientWidth, right: box.right, boxes: [...el.children].map((c) => c.getBoundingClientRect()) };
          });
          assert.equal(geometry.overflow, false, "place controls never clip");
          assert(geometry.boxes.every((b) => b.right <= geometry.right + 1));
        }
      }
      if (out) await shoot(page, join(out, "both-controls-1440.png"), { full: false });
    }
  }

  // A wrong role is still accepted through PATCH and remains offered until repaired.
  const land = cards[0];
  const invalid = (await api(`/api/decks/${deck}/cards/${land.oracle_id}`, "PATCH", { role: "commander" })).state;
  assert.equal(invalid.cards.find((c) => c.oracle_id === land.oracle_id).can_be_commander, false);
  assert(invalid.checks.some((f) => f.key === `commander_ineligible:${land.oracle_id}`));
  await page.reload();
  await settle(page, watch);
  await inspect(land);
  const board = panel.getByRole("group", { name: "Board", exact: true });
  assert.deepEqual(await board.getByRole("button").allTextContents(), ["Main deck", "Commander"]);
  assert.equal(await board.getByRole("button", { name: "Commander", exact: true }).getAttribute("aria-pressed"), "true");
  await scrollUntilVisible(page, board, vp);
  await board.getByRole("button", { name: "Main deck", exact: true }).click();
  await settle(page, watch);
  assert.equal(await board.count(), 0);
  assert.equal((await api(`/api/decks/${deck}`)).state.cards.find((c) => c.oracle_id === land.oracle_id).role, "card");
  assert.deepEqual(await axe(page), []);

  // Archived deck: copies stay read-only while tag filtering keeps working.
  const tag = await api(`/api/decks/${deck}/tags`, "POST", { name: "Owned" });
  const tagId = tag.state.tags.find((item) => item.name === "Owned").id;
  await api(`/api/decks/${deck}/cards/${land.oracle_id}`, "PATCH", { tag_ids: [tagId] });
  await api(`/api/decks/${deck}`, "PATCH", { category: "archived" });
  await page.reload();
  await settle(page, watch);
  for (const card of [cards[0], cards[1], cards[4]]) {
    await inspect(card);
    assert.equal(await panel.getByRole("group", { name: "Board", exact: true }).count(), card.can_be_commander || card.can_be_companion ? 1 : 0);
    assert.equal(await panel.getByRole("textbox", { name: /Copies of/ }).count(), 0, "archived copies stay read-only");
    assert.equal(await panel.getByRole("button", { name: /copy of/ }).count(), 0);
  }
  await page.getByRole("button", { name: /Filter by tags$/ }).click();
  await page.getByRole("checkbox", { name: "Owned", exact: true }).check();
  await page.keyboard.press("Escape");
  await settle(page, watch);
  const filtered = page.locator("[data-deck-list] button[data-oracle-id]");
  assert.equal(await filtered.count(), 1, "archived decks retain tag filtering");
  assert.equal(await filtered.getAttribute("data-oracle-id"), land.oracle_id);
  assert.deepEqual(watch.errors, []);
  await context.close();
  console.log("PASS: card controls (eligibility, permissive wrong-role repair, archived read-only + tag filter, axe).");
} finally {
  await closeBrowser(browser);
}
