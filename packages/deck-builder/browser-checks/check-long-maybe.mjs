#!/usr/bin/env node
// Long-note & filtered Maybe list regressions on the long-note disposable fixture:
// compact shortlist rows across panel widths, full paragraph & linked-card reading
// with preserved Thesis draft & Back focus, search filtering hiding non-matches
// while keeping data-selected="true" across filter/clear, and axe cleanliness.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { CHECKS_ROOT } from "./lib/paths.mjs";
import { BROWSER_ARGS, VIEWPORTS, axe, newContext, opt, originArg, scrollUntilVisible, settle, shoot, watchPage } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8855");
const out = opt("out");
if (out) mkdirSync(out, { recursive: true });
const fixture = JSON.parse(readFileSync(join(CHECKS_ROOT, "long-note-fixture-v1", "coverage.json"), "utf8"));
const deckId = fixture.deck;
const api = async (path, method = "GET", body) => {
  const res = await fetch(origin + path, {
    method,
    headers: { Cookie: "checks_user=1", Origin: origin, "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  assert.equal(res.status, 200, `${method} ${path}`);
  return res.json();
};
const before = (await api(`/api/decks/${deckId}`)).state;
const notes = before.cards.filter((c) => c.maybe);
const long = notes.find((c) => c.mana_cost && c.maybe_note?.includes("\n\n"));
const costless = notes.find((c) => !c.mana_cost && c.maybe_note?.includes("\n\n"));
const main = before.cards.find((c) => !c.maybe && c.role === "card");
assert.equal(notes.length, 20);
assert(long && costless && main);

const browser = await chromium.launch({ args: BROWSER_ARGS });
try {
  const vp = VIEWPORTS[1440];
  const context = await newContext(browser, {
    origin, vp, user: 1, frozenNow: "2026-10-20T17:00:00Z",
    notes: { blocked: new Set(), imageFailures: new Set() },
  });
  const page = await context.newPage(), watch = watchPage(page);
  await page.goto(`${origin}/deck/${deckId}`);
  await settle(page, watch);

  const panel = page.getByRole("complementary", { name: "Deck panel", exact: true });
  const resize = page.getByRole("separator", { name: "Resize the deck panel", exact: true });
  const list = page.locator('[data-deck-list="true"]');
  const maybe = list.getByRole("region", { name: "Maybe list", exact: true });
  const rows = maybe.locator("[data-oracle-id]");
  await rows.first().waitFor();
  const originalOrder = await rows.evaluateAll((nodes) => nodes.map((n) => n.dataset.oracleId));
  const defaultWidth = Math.round((await panel.boundingBox()).width);

  await panel.getByRole("button", { name: "Edit the thesis", exact: true }).click();
  const draft = panel.getByRole("textbox", { name: "Thesis", exact: true });
  await draft.fill("Keep this unsaved brief while browsing long shortlist notes.");

  // Compact rows across min/wide/reset panel widths.
  for (const [key, expected] of [["Home", 340], ["End", 640], ["reset", defaultWidth]]) {
    if (key === "reset") await resize.dblclick();
    else { await resize.focus(); await resize.press(key); }
    await settle(page, watch);
    assert.equal(Math.round((await panel.boundingBox()).width), expected);
    await scrollUntilVisible(page, maybe, vp, { top: true });
    assert.equal(await rows.count(), 20);
    assert.deepEqual(await rows.evaluateAll((nodes) => nodes.map((n) => n.dataset.oracleId)), originalOrder);
    const heights = await rows.evaluateAll((nodes) => nodes.map((n) => n.getBoundingClientRect().height));
    assert(heights.every((h) => h <= 64), "note prose cannot make a shortlist row tall");
    assert.equal(await maybe.locator('[class*="_purpose_"], [class*="_note_"]').count(), 0);
  }

  // Full multi-paragraph Maybe note reading, linked card navigation, Back focus & Thesis draft.
  const longRow = maybe.locator(`[data-oracle-id="${long.oracle_id}"]`);
  const longHit = longRow.getByRole("button", { name: long.name, exact: true });
  await scrollUntilVisible(page, longRow, vp);
  await longHit.focus();
  await longHit.press("Space");
  await settle(page, watch);
  assert.equal(await longHit.evaluate((el) => document.activeElement === el), true, "list keeps keyboard browsing focus");
  const note = panel.getByRole("region", { name: "Maybe note", exact: true });
  await note.waitFor();
  assert.deepEqual(
    await note.locator("p").allTextContents(),
    long.maybe_note.split(/\n\s*\n/).map((p) => p.replace(/\[\[|\]\]/g, "")),
    "all stored paragraphs and card names are readable without edit mode",
  );
  assert.equal(await note.getByRole("textbox").count(), 0);
  if (out) await shoot(page, join(out, "long-maybe-note.png"), { full: false });
  await note.getByRole("button", { name: main.name, exact: true }).click();
  await settle(page, watch);
  await panel.getByRole("heading", { name: main.name, exact: true }).waitFor();
  await panel.getByRole("button", { name: "Back to Brief", exact: true }).click();
  await settle(page, watch);
  assert.equal(await longHit.evaluate((el) => document.activeElement === el), true, "Back returns to the Maybe trigger");
  assert.equal(await draft.inputValue(), "Keep this unsaved brief while browsing long shortlist notes.");

  // Costless Maybe row opens cleanly with Enter.
  const costlessRow = maybe.locator(`[data-oracle-id="${costless.oracle_id}"]`);
  await scrollUntilVisible(page, costlessRow, vp);
  await costlessRow.getByRole("button", { name: costless.name, exact: true }).focus();
  await page.keyboard.press("Enter");
  await settle(page, watch);
  await note.waitFor();
  await panel.getByRole("button", { name: "Back to Brief", exact: true }).click();
  await settle(page, watch);

  // Ctrl-click on Maybe does not open bulk selection; Ctrl-click on main deck does,
  // and that selection (data-selected="true") survives being hidden by deck search.
  await longHit.click({ modifiers: ["Control"] });
  await settle(page, watch);
  assert.equal(await page.getByRole("group", { name: "Selected cards", exact: true }).count(), 0);
  await panel.getByRole("button", { name: "Back to Brief", exact: true }).click();

  const mainRow = list.locator(`button[data-oracle-id="${main.oracle_id}"]`).first();
  await scrollUntilVisible(page, mainRow, vp);
  await mainRow.click({ modifiers: ["Control"] });
  await page.getByRole("group", { name: "Selected cards", exact: true }).waitFor();
  assert.equal(await mainRow.getAttribute("data-selected"), "true");

  await scrollUntilVisible(page, maybe, vp, { top: true });
  const beforeScroll = await list.evaluate((n) => n.scrollTop);
  const normalWidth = (await rows.first().boundingBox()).width;
  const search = page.getByRole("searchbox", { name: "Search this deck", exact: true });
  await search.fill(long.name);
  await settle(page, watch);
  assert.equal(await rows.count(), 1, "nonmatching maybe cards are hidden");
  assert.equal(await list.locator("[data-filter-match]:not(button)").count(), 0, "only native row buttons carry match markers");
  assert.equal(await list.locator("button[data-oracle-id]").count(), 0, "nonmatching main-deck rows are hidden");
  const filteredBox = await rows.first().boundingBox();
  assert(Math.abs(filteredBox.width - normalWidth) <= 1, "single match keeps original column width");
  assert.equal(await maybe.getByText(`1 of ${notes.length} · outside the 100`, { exact: true }).count(), 1);
  // Clicking the price end of the filtered row still opens the Maybe note; ? and Space work on the filtered row.
  await page.mouse.click(filteredBox.x + filteredBox.width - 4, filteredBox.y + filteredBox.height / 2);
  await settle(page, watch);
  await note.waitFor();
  await panel.getByRole("button", { name: "Back to Brief", exact: true }).click();
  await settle(page, watch);
  assert.equal(await draft.inputValue(), "Keep this unsaved brief while browsing long shortlist notes.");
  const filteredHit = rows.first().getByRole("button", { name: long.name, exact: true });
  await filteredHit.focus();
  await filteredHit.press("?");
  await page.getByRole("dialog").waitFor();
  await page.keyboard.press("Escape");
  await page.getByRole("dialog").waitFor({ state: "detached" });
  await filteredHit.press("Space");
  await panel.getByRole("heading", { name: long.name, exact: true }).waitFor();
  await panel.getByRole("button", { name: "Back to Brief", exact: true }).click();

  await search.focus();
  await search.press("Escape");
  await settle(page, watch);
  assert.deepEqual(await rows.evaluateAll((nodes) => nodes.map((n) => n.dataset.oracleId)), originalOrder);
  assert(Math.abs((await list.evaluate((n) => n.scrollTop)) - beforeScroll) <= 1, "clearing search restores scroll");
  assert.equal(
    await list.locator(`button[data-oracle-id="${main.oracle_id}"]`).first().getAttribute("data-selected"),
    "true",
    "selection survives being hidden by search",
  );
  await page.getByRole("group", { name: "Selected cards", exact: true }).getByRole("button", { name: /^Clear/ }).click();

  assert.deepEqual(await axe(page), []);
  assert.deepEqual(watch.errors, []);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
  await context.close();

  assert.deepEqual((await api(`/api/decks/${deckId}`)).state, before, "long & filtered maybe checks are read-only");
  console.log("PASS: long and filtered Maybe list (compact rows, full note/links, search filter, selection preservation, axe).");
} finally {
  await browser.close();
}
