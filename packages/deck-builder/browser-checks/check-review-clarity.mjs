#!/usr/bin/env node
// The change review (contract §8, §19.1), collection colour scale and mixed
// Maybe provenance against a disposable serve.ts fixture. Najeela (deck 2) is
// brought to 100 cards; its three agent proposals (a swap, an add, a move to
// Maybe) wait beside a playgroup member's suggestion sent from the Suggest
// composer (a swap and a cut). The owner keeps and skips, applies at 101 past
// the warning, undoes, applies again at 100, and reads the receipt, History
// and the Inbox badge. --out <dir> saves 1280 and 390 screenshots.
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { BROWSER_ARGS, VIEWPORTS, axe, newContext, opt, originArg, scrollUntilVisible, settle, shoot, watchPage, closeBrowser } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8854");
const out = opt("out");
if (out) mkdirSync(out, { recursive: true });
const api = async (path, init = {}, user = 1) => {
  const res = await fetch(origin + path, {
    ...init,
    headers: { Cookie: `checks_user=${user}`, Origin: origin, "Content-Type": "application/json" },
  });
  assert.equal(res.status, 200, `${path}: ${await res.clone().text()}`);
  return res.json();
};
const post = (path, body, user = 1) => api(path, { method: "POST", body: JSON.stringify(body) }, user);
const deck = async () => (await api("/api/decks/2")).state;
const oracle = async (name) => (await api(`/api/search?q=${encodeURIComponent(name)}`)).find((c) => c.name === name).oracle_id;
const PHONE = { width: 390, height: 844, touch: true, mobile: true };
const notes = { blocked: new Set(), imageFailures: new Set() };

const before = await deck();
const originNote = "From the pasted list's Sideboard";
const imported = before.cards.filter((c) => c.maybe && c.maybe_note === originNote);
assert(imported.length > 1);

const browser = await chromium.launch({ args: BROWSER_ARGS });
try {
  const vp = VIEWPORTS[1280];
  const context = await newContext(browser, { origin, vp, user: 1, frozenNow: "2026-10-20T17:00:00Z", notes });
  const page = await context.newPage(), watch = watchPage(page);

  // 1. Mixed Maybe provenance: per-card aria-describedby before edits, then custom + blank note.
  await page.goto(`${origin}/deck/2`);
  await settle(page, watch);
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


  // 2. Change review. Najeela to 100 cards, public, shared with Sam in a playgroup.
  for (const name of ["Lightning Bolt", "Counterspell"]) await post("/api/decks/2/cards", { oracle_id: await oracle(name) });
  await api("/api/decks/2/sharing", { method: "PATCH", body: JSON.stringify({ visibility: "public" }) });
  const { slug } = (await deck()).deck;
  assert.equal((await deck()).computed.card_count, 100);
  const group = await post("/api/playgroups", { name: "Thursday" });
  const { link } = await post(`/api/playgroups/${group.id ?? group.playgroup_id}/links`, {});
  await post("/api/playgroups/join", { code: link.code }, 2);

  // Sam suggests from the composer: Path to Exile paired with a searched cut of
  // Swords to Plowshares, and a plain cut of Dark Ritual, each with a reason.
  for (const [ctx, size, name] of [[null, vp, "1280"], ["phone", PHONE, "390"]]) {
    const sam = await newContext(browser, { origin, vp: size, user: 2, frozenNow: "2026-10-20T17:00:00Z", notes });
    const sp = await sam.newPage(), sw = watchPage(sp);
    await sp.goto(`${origin}/d/${slug}`);
    await settle(sp, sw);
    await sp.getByRole("button", { name: "Suggest changes" }).first().click();
    const dialog = sp.getByRole("dialog");
    await dialog.getByPlaceholder("Search for a card").fill("Path to Exile");
    await dialog.getByRole("option", { name: /Path to Exile/ }).first().click();
    await dialog.getByRole("button", { name: "Cut a card for it" }).click();
    await dialog.getByRole("combobox", { name: "Cut which card for Path to Exile?" }).fill("swords to");
    await dialog.getByRole("option", { name: /Swords to Plowshares/ }).click();
    await dialog.getByRole("textbox", { name: /Why add Path to Exile and cut Swords to Plowshares/ }).fill("Same job, and it leaves Swords for the cube.");
    await dialog.getByRole("combobox", { name: "Find a card in the deck" }).fill("dark rit");
    await dialog.getByRole("option", { name: /Dark Ritual/ }).click();
    await dialog.getByRole("textbox", { name: /Why cut Dark Ritual/ }).fill("One-shot mana; the deck wants permanent rocks.");
    await dialog.getByRole("textbox", { name: "Note" }).fill("Two cleanups from Thursday's games.");
    if (out) await shoot(sp, join(out, `suggest-${name}.png`), { full: false });
    if (ctx === null) {
      await dialog.getByRole("button", { name: "Send 2 changes" }).click();
      await settle(sp, sw);
      assert.deepEqual(sw.errors, []);
    }
    await sam.close();
  }
  const waiting = await deck();
  const suggestion = waiting.proposals.find((p) => p.author === "@sam" || /sam/.test(p.agent ?? p.author ?? ""));
  assert(suggestion, "the suggestion waits as a proposal");
  assert.deepEqual(suggestion.items.map((i) => [i.action, i.card_name, i.group_id != null]).sort(),
    [["add", "Path to Exile", true], ["cut", "Dark Ritual", false], ["cut", "Swords to Plowshares", true]]);

  const badge = async () => (await page.locator('nav a[href="/inbox"]').first().textContent()).replace(/\D+/g, " ").trim();
  const row = (name) => page.locator("[data-change]").filter({ hasText: name });
  const bar = page.getByRole("region", { name: "Apply" });
  await page.goto(`${origin}/inbox`);
  await settle(page, watch);
  const badgeBefore = await badge();
  await page.getByRole("main").getByRole("link").filter({ hasText: "Najeela Warriors" }).filter({ hasText: "5 changes waiting" }).first().click();
  await settle(page, watch);
  await page.getByRole("heading", { name: "5 changes waiting" }).waitFor();
  await bar.getByText("0 kept, 0 skipped, 5 open").waitFor();
  if (out) await shoot(page, join(out, "inbox-review-1280.png"), { full: false });

  // Keep some, skip some, Keep the rest; the bar warns at 101 before Apply.
  await row("Pyroblast").getByRole("button", { name: "Keep" }).click();
  await row("Mockingbird").getByRole("button", { name: "Skip" }).click();
  await row("Mockingbird").getByRole("textbox").fill("It is the only flyer that copies Najeela.");
  // Sam's two changes: Keep the rest, then Skip the cut; the last open change from the bar.
  await page.getByRole("group", { name: "Changes from sam" }).getByRole("button", { name: "Keep the rest" }).click();
  await row("Dark Ritual").getByRole("button", { name: "Skip" }).click();
  await bar.getByRole("button", { name: "Keep all open" }).click();
  await bar.getByText("Deck 100 → 101").waitFor();
  await bar.getByText(/One over/).waitFor();
  await bar.getByText("3 kept, 2 skipped, 0 open").waitFor();
  if (out) await shoot(page, join(out, "review-warning-1280.png"), { full: false });
  assert.deepEqual(await axe(page), []);
  await bar.getByRole("button", { name: "Apply 3 kept, skip 2" }).click();
  await settle(page, watch);
  assert.equal((await deck()).computed.card_count, 101);
  const receipt = page.getByLabel("What you applied");
  await receipt.waitFor();
  if (out) await shoot(page, join(out, "receipt-101-1280.png"), { full: false });

  // One Undo puts all five back undecided, deck at 100.
  await receipt.getByRole("button", { name: "Undo" }).click();
  await settle(page, watch);
  const undone = await deck();
  assert.equal(undone.computed.card_count, 100);
  assert.equal(undone.proposals.flatMap((p) => p.items).filter((i) => i.status === "pending").length, 7);
  await page.getByRole("heading", { name: "5 changes waiting" }).waitFor();
  await bar.getByText("0 kept, 0 skipped, 5 open").waitFor();

  // Apply the second pass inside the deck editor, from the folded header.
  await page.goto(`${origin}/deck/2`);
  await settle(page, watch);
  const list = page.getByRole("region", { name: "Deck list" });
  const tabs = page.getByRole("navigation", { name: "Deck panel views" });
  await tabs.getByRole("button", { name: "History" }).click();
  await page.getByRole("combobox", { name: "Group the list" }).click();
  await page.getByRole("option", { name: "Card type" }).click();
  const heroReview = page.locator("[data-deck-hero]").getByRole("button", { name: "Review 5 changes" });
  await heroReview.waitFor();
  if (out) await shoot(page, join(out, "deck-review-header-1280.png"), { full: false });
  await list.evaluate((el) => { el.scrollTop = 250; });
  await page.locator("[data-deck-compact]").getByRole("button", { name: "Review 5 changes" }).click();
  await list.getByRole("button", { name: /Dark Ritual.*Proposed cut/ }).waitFor();
  const instants = list.locator("section").filter({ has: page.getByRole("heading", { name: /^Instant\b/ }) });
  await instants.getByRole("button", { name: /Path to Exile.*Proposed addition/ }).click();
  await page.getByRole("region", { name: "Card details for Path to Exile" }).waitFor();
  await page.getByRole("button", { name: "Back to Review" }).click();
  await page.getByRole("region", { name: "Review changes" }).waitFor();
  assert.equal(await tabs.isVisible(), false);
  assert.equal(new URL(page.url()).pathname, "/deck/2");
  if (out) await shoot(page, join(out, "deck-review-panel-1280.png"), { full: false });

  // Keep all but the Dark Ritual cut; 100 → 100, applied in one act.
  await bar.getByRole("button", { name: "Keep all open" }).click();
  const kept = row("Path to Exile").getByRole("button", { name: "Keep", pressed: true });
  const ink = await kept.evaluate(button => getComputedStyle(button).color);
  await kept.hover();
  assert.equal(await kept.evaluate(button => getComputedStyle(button).color), ink, "selected Keep retains its ink on hover");
  await row("Dark Ritual").getByRole("button", { name: "Skip" }).click();
  await bar.getByText("Deck 100 → 100").waitFor();
  await bar.getByRole("button", { name: "Apply 4 kept, skip 1" }).click();
  await settle(page, watch);
  const done = await deck();
  assert.equal(done.computed.card_count, 100);
  assert.equal(done.proposals.filter((p) => p.status === "open").length, 0);
  assert(done.cards.some((c) => c.name === "Mockingbird" && c.maybe) && done.cards.some((c) => c.name === "Dark Ritual" && !c.maybe), "Mockingbird moved to Maybe; skipped Dark Ritual stays");
  const receipt2 = page.getByLabel("What you applied");
  await receipt2.getByText(/Skipped cutting Dark Ritual/).waitFor();
  assert.notEqual(await badge(), badgeBefore, "the Inbox badge drops once the changes are decided");
  if (out) await shoot(page, join(out, "receipt-deck-1280.png"), { full: false });

  // History says Kept / Skipped with the real pairs, no invented swaps.
  await page.getByRole("button", { name: "Back to History" }).click();
  await settle(page, watch);
  const history = page.getByRole("region", { name: "History" });
  await history.getByText(/Kept/).first().waitFor();
  await history.getByText(/Skipped/).first().waitFor();
  assert.equal(await history.getByText("Unreviewed").count(), 0);
  if (out) await shoot(page, join(out, "history-1280.png"), { full: false });

  assert.deepEqual(watch.errors, []);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
  await context.close();

  // Phone: Kinnan's agent proposals wait; the header leads to the review page.
  const kinnan = (await api("/api/decks")).find((d) => d.name === "Kinnan Midrange").id;
  const phone = await newContext(browser, { origin, vp: PHONE, user: 1, frozenNow: "2026-10-20T17:00:00Z", notes });
  const pp = await phone.newPage(), pw = watchPage(pp);
  await pp.goto(`${origin}/deck/${kinnan}`);
  await settle(pp, pw);
  const phoneReview = pp.getByRole("link", { name: /^Review \d+ changes?$/ });
  await phoneReview.waitFor();
  if (out) await shoot(pp, join(out, "deck-review-header-390.png"), { full: false });
  await phoneReview.click();
  await settle(pp, pw);
  await pp.getByRole("heading", { name: /changes? waiting/ }).waitFor();
  await pp.getByRole("region", { name: "Apply" }).waitFor();
  assert.equal(await pp.evaluate(() => document.documentElement.scrollWidth > innerWidth), false, "long card names wrap or clip at 390");
  const keepAll = pp.getByRole("region", { name: "Apply" }).getByRole("button", { name: "Keep all open" });
  assert(await keepAll.evaluate((b) => { const r = b.getBoundingClientRect(); return b.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); }), "the bottom tabs do not cover the Apply bar");
  if (out) await shoot(pp, join(out, "review-390.png"), { full: true });
  assert.deepEqual(pw.errors, []);
  assert.equal(await pp.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
  await phone.close();
  console.log("PASS: change review (suggest, keep/skip, apply at 101, undo, receipt, History, badge), mixed Maybe provenance.");
} finally {
  await closeBrowser(browser);
}
