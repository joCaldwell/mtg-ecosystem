// Isolated origin with real IndexedDB, no account, seed or backend.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { chromium } from "playwright-core";
import { closeBrowser } from "./lib/browser.mjs";

const source = new URL("../../multiverse/web/src/api/guest-library.ts", import.meta.url);
const body = stripTypeScriptTypes(readFileSync(source, "utf8"));
const browser = await chromium.launch();
try {
  const context = await browser.newContext();
  const page = await context.newPage(), other = await context.newPage();
  await context.route("**/*", route => route.abort());
  await context.route("https://guest.invalid/", route => route.fulfill({ contentType: "text/html", body: "<!doctype html>" }));
  await context.route("https://guest.invalid/library.js", route => route.fulfill({ contentType: "text/javascript", body }));
  await page.goto("https://guest.invalid/");
  const card = { oracle_id: "fixture", role: "commander", quantity: 1, maybe: 0, maybe_note: "" };
  const first = await page.evaluate(async card => (await import("/library.js")).createGuestDeck({
    name: "Draft", cards: [{ ...card, cents: 999 }], slug: "private",
  }), card);
  await Promise.all([page.reload(), other.goto(page.url())]);
  const restored = await page.evaluate(async id => (await import("/library.js")).readGuestDeck(id), first.id);
  assert.deepEqual(restored, { id: first.id, revision: 1, name: "Draft", cards: [card] });
  const results = await Promise.all([page, other].map((tab, i) => tab.evaluate(async edit =>
    (await import("/library.js")).saveGuestDeck(edit), { ...restored, name: i ? "Second" : "First" })));
  assert.equal(results.filter(r => r === "conflict").length, 1);
  const winner = results.find(r => r !== "conflict");
  assert.equal(winner.revision, 2);
  assert.deepEqual(await page.evaluate(async () => (await import("/library.js")).listGuestDecks()), [winner]);
} finally {
  await closeBrowser(browser);
}
