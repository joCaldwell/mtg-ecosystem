#!/usr/bin/env node
// Inbox proposal clarity, collection colour scale, review shortcuts, and mixed
// Maybe provenance against a disposable serve.ts fixture.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { formatPrice } from "../../multiverse/web/src/domain/price.ts";
import { BROWSER_ARGS, VIEWPORTS, axe, newContext, opt, originArg, scrollUntilVisible, settle, shoot, watchPage, closeBrowser } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8854");
const out = opt("out");
if (out) mkdirSync(out, { recursive: true });
const api = async (path, init) => {
  const res = await fetch(origin + path, {
    headers: { Cookie: "checks_user=1", Origin: origin, "Content-Type": "application/json" },
    ...init,
  });
  assert.equal(res.status, 200, path);
  return res.json();
};
const membership = (state) => state.cards.map((c) => ({
  id: c.oracle_id, maybe: c.maybe, slot: c.slot_id, secondary: c.secondary_slot_ids,
  quantity: c.quantity, role: c.role, note: c.maybe_note,
}));
const before = (await api("/api/decks/2")).state;
const selected = before.proposals.find((p) => p.items.length === 1);
const originNote = "From the pasted list's Sideboard";
const imported = before.cards.filter((c) => c.maybe && c.maybe_note === originNote);
assert(selected && before.proposals.length > 1 && imported.length > 1);

const checkForecastSummary = async (page, state) => {
  const summary = page.locator("summary").filter({ hasText: `Deck impact if all ${state.proposals.length} pending proposals are accepted` });
  await summary.waitFor();
  const text = (await summary.textContent()).replace(/\s+/g, " ");
  assert(text.includes(`Cards ${state.computed.card_count} → ${state.computed.pending.projected_count}`));
  if (state.computed.cost.as_of) {
    assert(text.includes(`Est. ${formatPrice(state.computed.cost.cents, state.computed.cost.currency)} → ${formatPrice(state.computed.pending.projected_cost.cents, state.computed.cost.currency)}`));
  }
  if (state.computed.cost.unpriced || state.computed.pending.projected_cost.unpriced) {
    assert(text.includes(`Unpriced ${state.computed.cost.unpriced} → ${state.computed.pending.projected_cost.unpriced}`));
  }
  return summary;
};

const browser = await chromium.launch({ args: BROWSER_ARGS });
try {
  const vp = VIEWPORTS[1440];
  const context = await newContext(browser, {
    origin, vp, user: 1, frozenNow: "2026-10-20T17:00:00Z",
    notes: { blocked: new Set(), imageFailures: new Set() },
  });
  const page = await context.newPage(), watch = watchPage(page);

  // 1. Inbox proposal scope, aggregate forecast disclosure & keyboard Enter/Space without firing screen shortcuts.
  await page.goto(`${origin}/inbox?entry=proposal-${selected.id}`);
  await settle(page, watch);
  const entry = page.locator(`a[href*="proposal-${selected.id}"]`).first();
  if (await entry.count()) { await entry.click(); await settle(page, watch); }
  const changes = page.getByText("Changes in this proposal", { exact: true });
  await changes.waitFor();
  for (const reason of new Set(selected.items.map((item) => item.reason).filter(Boolean))) {
    const actual = page.getByText(reason.replace(/\[\[|\]\]/g, ""), { exact: true });
    await actual.waitFor();
    assert.equal(await actual.count(), 1);
  }
  const summary = await checkForecastSummary(page, before);
  const aggregate = summary.locator("..");
  assert.equal(await aggregate.getAttribute("open"), null);
  const reason = page.getByRole("textbox", { name: "Reason for this proposal, optional", exact: true });
  await reason.fill("Keep this selected scope");
  await summary.focus();
  await summary.press("Enter");
  await settle(page, watch);
  assert.notEqual(await aggregate.getAttribute("open"), null);
  assert(page.url().includes("/inbox"), "native disclosure Enter does not trigger screen navigation");
  await summary.press("Space");
  await settle(page, watch);
  assert.equal(await aggregate.getAttribute("open"), null);
  assert.equal(await reason.inputValue(), "Keep this selected scope");
  assert.deepEqual(await axe(page), []);
  if (out) await shoot(page, join(out, "inbox-1440.png"), { full: false });

  // 3. Deck review banner j/k cursor navigation & Maybe shared provenance.
  await page.goto(`${origin}/deck/2`);
  await settle(page, watch);
  await page.getByRole("button", { name: /^Review in the list/ }).first().click();
  await settle(page, watch);
  const currentIds = () => page.locator('[data-deck-list="true"] [data-current="true"]').evaluateAll((ns) => ns.map((n) => n.dataset.oracleId));
  const firstIds = await currentIds();
  await page.locator("body").click({ position: { x: 1, y: 1 } });
  await page.keyboard.press("j");
  await settle(page, watch);
  const secondIds = await currentIds();
  assert(secondIds.length > 0 && JSON.stringify(secondIds) !== JSON.stringify(firstIds), "j advances the review cursor");
  await page.keyboard.press("k");
  await settle(page, watch);
  assert.deepEqual(await currentIds(), firstIds, "k returns the review cursor");

  // Mixed Maybe provenance: verify per-card aria-describedby before edits, then custom + blank note.
  const maybeBefore = page.getByRole("region", { name: "Maybe list" });
  await scrollUntilVisible(page, maybeBefore, vp);
  const importedHit = maybeBefore.locator(`[data-oracle-id="${imported[0].oracle_id}"]`).getByRole("button", { name: imported[0].name, exact: true });
  const descId = await importedHit.getAttribute("aria-describedby");
  assert(descId && (await page.locator(`[id="${descId}"]`).textContent()) === originNote, "per-card provenance accessible via aria-describedby");
  const linked = before.cards.find((c) => !c.maybe && c.role === "card");
  await api(`/api/decks/2/cards/${imported[0].oracle_id}`, { method: "PATCH", body: JSON.stringify({ maybe_note: `Consider with [[${linked.name}]].` }) });
  const blankSeed = imported[1];
  await api(`/api/decks/2/cards/${blankSeed.oracle_id}`, { method: "DELETE" });
  await api("/api/decks/2/cards", {
    method: "POST",
    body: JSON.stringify({ oracle_id: blankSeed.oracle_id, maybe: true, slot_id: blankSeed.slot_id, secondary_slot_ids: blankSeed.secondary_slot_ids }),
  });
  const mixedBefore = (await api("/api/decks/2")).state;
  assert.equal(mixedBefore.deck.revision, before.deck.revision, "maybe edits leave deck.revision unchanged");
  await page.goto(`${origin}/deck/2`);
  await settle(page, watch);
  const maybeRegion = page.getByRole("region", { name: "Maybe list" });
  await scrollUntilVisible(page, maybeRegion, vp);
  await maybeRegion.getByText(`${imported.length - 2} from Sideboard`, { exact: true }).waitFor();
  const customRow = maybeRegion.locator(`[data-oracle-id="${imported[0].oracle_id}"]`);
  await customRow.getByRole("button", { name: imported[0].name, exact: true }).click();
  await settle(page, watch);
  await page.getByRole("region", { name: "Maybe note", exact: true }).getByRole("button", { name: linked.name, exact: true }).click();
  await settle(page, watch);
  await page.getByRole("heading", { name: linked.name, exact: true }).waitFor();

  // 4. Rejecting a single proposal affects only that proposal, sends reason & expected_revision, and updates forecast.
  let sent;
  page.on("request", (r) => {
    if (r.method() === "POST" && r.url().includes("/proposals/") && r.url().includes("/rule")) {
      sent = { url: r.url(), body: r.postDataJSON() };
    }
  });
  await page.goto(`${origin}/inbox?entry=proposal-${selected.id}`);
  await settle(page, watch);
  const entry2 = page.locator(`a[href*="proposal-${selected.id}"]`).first();
  if (await entry2.count()) { await entry2.click(); await settle(page, watch); }
  await page.getByRole("textbox", { name: "Reason for this proposal, optional", exact: true }).fill("Selected-only scope check");
  await page.locator("[data-proposal-decision]").getByRole("button", { name: "Reject", exact: true }).click();
  await settle(page, watch);
  const after = (await api("/api/decks/2")).state;
  assert(!after.proposals.some((p) => p.id === selected.id));
  assert.deepEqual(after.proposals, before.proposals.filter((p) => p.id !== selected.id));
  assert.deepEqual(membership(after), membership(mixedBefore));
  assert.equal(after.deck.revision, mixedBefore.deck.revision);
  assert(sent && sent.body.reason === "Selected-only scope check" && sent.body.expected_revision === mixedBefore.deck.revision);
  await page.goto(`${origin}/inbox?entry=proposal-${after.proposals[0].id}`);
  await settle(page, watch);
  await checkForecastSummary(page, after);

  assert.deepEqual(watch.errors, []);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
  await context.close();
  console.log("PASS: review clarity (inbox proposal/forecast/reject, review j/k, mixed Maybe provenance).");
} finally {
  await closeBrowser(browser);
}
