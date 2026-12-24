#!/usr/bin/env node
// Consolidated read-only deck-workspace regressions against a disposable serve.ts
// fixture: export scope & clipboard safety, add-card search stale-query & colour-scope
// invalidation, and desktop/tablet selection & sidebar collapse.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { BROWSER_ARGS, VIEWPORTS, axe, newContext, opt, originArg, settle, shoot, watchPage, closeBrowser } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8830");
const out = opt("out");
if (out) mkdirSync(out, { recursive: true });
const api = async (path) => {
  const res = await fetch(origin + path, { headers: { Cookie: "checks_user=1" } });
  assert.equal(res.status, 200, path);
  return res.json();
};
const before = (await api("/api/decks/2")).state;
const maybe = before.cards.find((c) => c.maybe);
const [a, b] = before.cards.filter((c) => !c.maybe && c.role === "card").slice(0, 2);
const commander = before.cards.find((c) => !c.maybe && c.role === "commander");
assert(maybe && a && b && commander, "populated fixture deck required");

/** Start monitoring the workspace before navigation on both desktop and tablet. */
async function openWorkspace(context) {
  const page = await context.newPage(), watch = watchPage(page);
  await page.goto(`${origin}/deck/2`);
  return { page, watch };
}

const browser = await chromium.launch({ args: BROWSER_ARGS });
try {
  // ---- Desktop (1440): export scope, add-cards search invalidation, selection & sidebar ----
  {
    const context = await newContext(browser, {
      origin, vp: VIEWPORTS[1440], user: 1, frozenNow: "2026-10-20T17:00:00Z",
      notes: { blocked: new Set(), imageFailures: new Set() },
    });
    await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin });
    const { page, watch } = await openWorkspace(context);
    await settle(page, watch);

    // 1. Export dialog: whole deck, maybe toggle, categories toggle, filtered-maybe default,
    //    and disabling copy while a scope request is in flight.
    const openExport = async () => {
      await page.getByRole("button", { name: "More", exact: true }).click();
      await page.locator('[focusgroup~="menu"] button, [role="menuitem"]').filter({ hasText: /^Export$/ }).click();
      await settle(page, watch);
    };
    await openExport();
    const dialog = page.getByRole("dialog", { name: "Export", exact: true });
    const field = dialog.getByRole("textbox", { name: "Exported list", exact: true });
    const copy = dialog.getByRole("button", { name: "Copy", exact: true });
    const checkExport = async (query, expectedText = true) => {
      await settle(page, watch);
      const expected = await api(`/api/decks/2/export?${query}`);
      if (expectedText) {
        assert.equal(await field.inputValue(), expected.text);
        assert.equal(await copy.isEnabled(), true);
        await copy.click();
        assert.equal(await page.evaluate(() => navigator.clipboard.readText()), expected.text);
      } else {
        assert.equal(expected.text, "");
        assert.equal(await field.count(), 0);
        assert.equal(await copy.isDisabled(), true);
      }
      return { cards: expected.card_count, lines: expected.line_count };
    };
    const whole = await checkExport("");
    if (out) await shoot(page, join(out, "export-whole.png"), { full: false });
    await dialog.getByRole("checkbox", { name: "Include maybe list", exact: true }).check();
    const withMaybe = await checkExport("include_maybe=on");
    assert.equal(withMaybe.cards - whole.cards, before.cards.filter((c) => c.maybe).reduce((n, c) => n + c.quantity, 0));
    await dialog.getByRole("checkbox", { name: "Include categories", exact: true }).uncheck();
    await checkExport("include_maybe=on&categories=off");
    await page.keyboard.press("Escape");

    const deckSearch = page.getByRole("searchbox", { name: "Search this deck", exact: true });
    await deckSearch.fill(maybe.name);
    await settle(page, watch);
    await openExport();
    assert.equal(await dialog.getByRole("checkbox", { name: "Only current filter matches", exact: true }).isChecked(), true);
    assert.equal(await dialog.getByRole("checkbox", { name: "Include categories", exact: true }).isChecked(), false);
    const ids = before.cards.filter((c) => c.name.toLowerCase().includes(maybe.name.toLowerCase())).map((c) => c.oracle_id).sort().join(",");
    const maybeBox = dialog.getByRole("checkbox", { name: "Include maybe list", exact: true });
    assert.equal(await maybeBox.isChecked(), true);
    await checkExport(`categories=off&include_maybe=on&oracle_ids=${ids}`);
    await maybeBox.uncheck();
    await checkExport(`categories=off&oracle_ids=${ids}`, false);
    await dialog.getByText(/^\d+ match(?:es are| is) on the maybe list\.$/).waitFor();
    await maybeBox.check();
    await checkExport(`categories=off&include_maybe=on&oracle_ids=${ids}`);

    let releaseExport, requestedExport;
    const exportHeld = new Promise((r) => { releaseExport = r; });
    const exportRequested = new Promise((r) => { requestedExport = r; });
    await page.route("**/api/decks/2/export?**", async (route) => {
      requestedExport();
      await exportHeld;
      await route.continue();
    }, { times: 1 });
    await dialog.getByRole("checkbox", { name: "Only current filter matches", exact: true }).uncheck();
    await exportRequested;
    assert.equal(await copy.isDisabled(), true, "previous response cannot be copied while scope changes");
    assert.equal(await field.count(), 0);
    releaseExport();
    await checkExport("categories=off&include_maybe=on");
    assert.deepEqual(await axe(page), []);
    await page.keyboard.press("Escape");
    await deckSearch.fill("");
    await settle(page, watch);

    // 2. Add-cards search: changing query or colour scope invalidates stale options before response.
    const input = page.getByRole("combobox", { name: "Add cards", exact: true });
    await input.fill(a.name);
    await page.getByRole("option").filter({ has: page.getByText(a.name, { exact: true }) }).waitFor();
    let releaseSearch, requestedSearch;
    const searchHeld = new Promise((r) => { releaseSearch = r; });
    const searchRequested = new Promise((r) => { requestedSearch = r; });
    await page.route("**/api/search?**", async (route) => {
      requestedSearch();
      await searchHeld;
      await route.continue();
    }, { times: 1 });
    await input.fill(b.name);
    await searchRequested;
    assert.equal(await page.locator("[role=listbox] [role=option]").count(), 0, "changed query clears stale results");
    await input.press("Enter");
    assert.equal(await page.getByRole("button", { name: /^Back to / }).count(), 0, "Enter during loading cannot open a stale card");
    assert.equal(await input.getAttribute("aria-activedescendant"), null);
    await page.getByText("Searching…", { exact: true }).waitFor();
    releaseSearch();
    const newOption = page.getByRole("option").filter({ has: page.getByText(b.name, { exact: true }) });
    await newOption.waitFor();
    await input.press("Enter");
    await settle(page, watch);
    await page.getByRole("heading", { name: b.name, exact: true }).waitFor();
    await page.getByRole("button", { name: /^Back to / }).click();

    await input.focus();
    await newOption.waitFor();
    let releaseScope, requestedScope;
    const scopeHeld = new Promise((r) => { releaseScope = r; });
    const scopeRequested = new Promise((r) => { requestedScope = r; });
    await page.route("**/api/search?**", async (route) => {
      requestedScope();
      await scopeHeld;
      await route.continue();
    }, { times: 1 });
    await page.getByRole("checkbox", { name: "Search every colour", exact: true }).check();
    await scopeRequested;
    assert.equal(await page.locator("[role=listbox] [role=option]").count(), 0);
    await input.press("Shift+Enter");
    assert.equal(await page.getByRole("button", { name: /^Back to / }).count(), 0);
    releaseScope();
    await newOption.waitFor();
    await input.fill("mv<0");
    await page.getByText("No cards match this search.", { exact: true }).waitFor();
    await input.press("Enter");
    assert.equal(await page.getByRole("button", { name: /^Back to / }).count(), 0);
    assert.equal(await input.getAttribute("aria-expanded"), "false");
    await input.fill("");
    await page.keyboard.press("Escape");
    await settle(page, watch);

    // 3. Selection in place, keyboard Shift+Space selection, and sidebar toggle.
    const list = page.getByRole("region", { name: "Deck list", exact: true });
    const row = list.locator(`button[data-oracle-id="${commander.oracle_id}"]`).first();
    const another = list.locator(`button[data-oracle-id]:not([data-oracle-id="${commander.oracle_id}"])`).first();
    const actions = page.getByRole("group", { name: "Selected cards", exact: true });
    const isSelected = async (cardRow) => (await cardRow.getAttribute("data-selected")) === "true";
    assert.equal(await actions.count(), 0);

    await row.click();
    const panel = page.getByRole("complementary", { name: "Deck panel" });
    await panel.getByRole("heading", { name: commander.name, exact: true }).waitFor();
    assert.equal(await row.getAttribute("aria-current"), "true");
    assert.equal(await isSelected(row), false);
    await panel.getByRole("button", { name: /^Back/ }).click();

    const rowBefore = await row.boundingBox();
    assert(rowBefore);
    await row.click({ button: "right" });
    await actions.waitFor();
    assert.deepEqual(await row.boundingBox(), rowBefore, "selecting a row does not shift coordinates");
    assert.equal(await isSelected(row), true);
    assert.equal(await row.getAttribute("aria-description"), "Selected for bulk actions");
    await another.click({ modifiers: ["Control"] });
    assert.equal(await isSelected(another), true);
    assert.equal(await actions.getByRole("status").textContent(), "2 selected");
    await actions.getByRole("button", { name: /^Clear/ }).click();
    assert.equal(await list.locator("[data-selected]").count(), 0);

    await row.press("Shift+Space");
    assert.equal(await isSelected(row), true);
    await row.press("Shift+Space");
    assert.equal(await isSelected(row), false);
    assert.equal(await row.evaluate((el) => el === document.activeElement), true);

    const collapse = page.getByRole("button", { name: "Collapse sidebar", exact: true });
    const expand = page.getByRole("button", { name: "Expand sidebar", exact: true });
    const toggle = await collapse.boundingBox();
    const clickToggle = () => page.mouse.click(toggle.x + toggle.width / 2, toggle.y + toggle.height / 2);
    await clickToggle();
    await expand.waitFor();
    assert.equal(await expand.evaluate((el) => el === document.activeElement), true);
    // The toggle is still under the pointer: a second click there toggles it back.
    await clickToggle();
    await collapse.waitFor();

    assert.deepEqual(await axe(page), []);
    assert.deepEqual(watch.errors, []);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
    await context.close();
  }

  // ---- Tablet (768 touch): direct touch selection & bottom action bar ----
  {
    const context = await newContext(browser, {
      origin, vp: VIEWPORTS[768], user: 1, frozenNow: "2026-10-20T17:00:00Z",
      notes: { blocked: new Set(), imageFailures: new Set() },
    });
    const { page, watch } = await openWorkspace(context);
    const list = page.getByRole("region", { name: "Deck list", exact: true });
    const row = list.locator(`button[data-oracle-id="${commander.oracle_id}"]`).first();
    const another = list.locator(`button[data-oracle-id]:not([data-oracle-id="${commander.oracle_id}"])`).first();
    const actions = page.getByRole("group", { name: "Selected cards", exact: true });
    await row.waitFor();
    await settle(page, watch);
    await row.tap();
    const details = page.getByRole("dialog");
    await details.getByRole("heading", { name: commander.name, exact: true }).waitFor();
    const beforeBox = await row.boundingBox();
    await details.getByRole("button", { name: "Select card", exact: true }).tap();
    await details.getByRole("button", { name: "Close", exact: true }).tap();
    await details.waitFor({ state: "hidden" });
    assert.deepEqual(await row.boundingBox(), beforeBox);
    assert.equal(await row.getAttribute("data-selected"), "true");
    await another.tap();
    assert.equal(await details.count(), 0, "touch adds to an active selection directly");
    assert.equal(await actions.getByRole("status").textContent(), "2 selected");
    assert.deepEqual(watch.errors, []);
    await context.close();
  }

  // ---- What a deck opens on: its slots and Brief, or card types and Stats until it has slots ----
  {
    const context = await newContext(browser, {
      origin, vp: VIEWPORTS[1440], user: 1, frozenNow: "2026-10-20T17:00:00Z",
      notes: { blocked: new Set(), imageFailures: new Set() },
    });
    const page = await context.newPage();
    const slotless = (await api("/api/decks")).find((deck) => deck.name === "Hail Caesar").id;
    const grouping = (name) => page.getByRole("group", { name: "Group the list" }).getByRole("button", { name, exact: true });
    const opens = async (deck, grouped, view) => {
      await page.goto(`${origin}/deck/${deck}`);
      await page.getByRole("region", { name: view, exact: true }).waitFor();
      assert.equal(await grouping(grouped).getAttribute("aria-pressed"), "true", `deck ${deck} opens by ${grouped}`);
    };
    await opens(slotless, "Type", "Stats");
    await opens(2, "Slots", "Brief");
    await opens(slotless, "Type", "Stats");
    await grouping("Slots").click();
    await opens(slotless, "Slots", "Stats");
    await context.close();
  }

  assert.deepEqual((await api("/api/decks/2")).state, before, "all workspace checks are read-only");
  console.log("PASS: deck workspace (export scope, search invalidation, desktop/tablet selection, sidebar collapse).");
} finally {
  await closeBrowser(browser);
}
