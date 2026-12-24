// Runs only against a disposable loopback browser-checks fixture.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { originArg, stubExternal, closeBrowser } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8873");
const browser = await chromium.launch({ headless: true });
const context = await browser.newContext({ baseURL: origin, viewport: { width: 1440, height: 900 }, reducedMotion: "reduce" });
await context.addCookies([{ name: "checks_user", value: "1", url: origin }]);
await stubExternal(context, origin);
const page = await context.newPage();
const pageErrors = [];
page.on("pageerror", error => pageErrors.push(error.message));
const mutations = [];
page.on("request", request => { if (["POST", "PUT", "PATCH", "DELETE"].includes(request.method())) mutations.push(new URL(request.url()).pathname); });
const frame = () => page.evaluate(() => new Promise(requestAnimationFrame));
const checks = [];
async function check(name, fn) { await fn(); checks.push(name); console.log(`Passed: ${name}`); }
async function openSlots(deckId) {
  await page.goto(`/deck/${deckId}`, { waitUntil: "domcontentloaded" });
  await page.getByRole("button", { name: "More", exact: true }).click();
  await page.locator('[focusgroup~="menu"] button, [role="menuitem"]').filter({ hasText: "Edit slots and tags" }).click();
  return page.getByRole("dialog", { name: "Slots and tags", exact: true });
}
try {
  const summaries = await (await context.request.get("/api/decks")).json();
  let data;
  for (const summary of summaries.filter(deck => deck.category !== "archived")) {
    const candidate = (await (await context.request.get(`/api/decks/${summary.id}`)).json()).state;
    if (candidate.tags.length >= 2 && candidate.computed.slot_deltas.length) { data = candidate; break; }
  }
  assert.ok(data, "Two tags and a slot from source-backed fixture required");

  await check("Empty and whitespace-only deck names reach native validation without a request", async () => {
    await page.goto("/decks", { waitUntil: "domcontentloaded" });
    await page.locator("main").getByRole("button", { name: "New deck", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "New deck", exact: true });
    await dialog.getByRole("button", { name: "Start without a commander", exact: true }).click();
    const name = dialog.getByRole("textbox", { name: "Deck name", exact: true });
    const submit = dialog.getByRole("button", { name: "Create deck", exact: true });
    assert.equal(await submit.isEnabled(), true);
    const before = mutations.length;
    await submit.click();
    assert.equal(await name.evaluate(el => el === document.activeElement && !el.validity.valid), true);
    await name.fill("   "); await submit.click();
    assert.equal(await name.evaluate(el => el.validity.patternMismatch), true);
    await name.fill("Native validation check");
    assert.equal(await name.evaluate(el => el.validity.valid), true);
    await dialog.getByRole("button", { name: "Close", exact: true }).click();
    assert.equal(mutations.length, before);
  });

  await check("Memory budgets validate on blur and autosave with a temporary confirmation", async () => {
    await page.goto("/settings#budgets", { waitUntil: "domcontentloaded" });
    const form = page.getByRole("form", { name: "Memory budgets", exact: true });
    const global = form.getByRole("spinbutton", { name: "Global limit (tokens)", exact: true });
    await global.waitFor();
    assert.equal(await global.getAttribute("aria-invalid"), null);
    const before = mutations.length;
    await global.fill("0");
    assert.equal(await form.getByRole("alert").count(), 0, "Typing does not announce validation errors");
    await global.press("Tab");
    await form.getByRole("alert").waitFor();
    assert.equal(await global.evaluate(el => el.validity.rangeUnderflow), true);
    assert.equal(mutations.length, before);
    await global.fill("4321");
    const notice = page.getByRole("status").getByText("Global limit saved.");
    await notice.waitFor();
    assert.equal((await (await context.request.get("/api/settings")).json()).budgets.global, 4321);
    await notice.waitFor({ state: "hidden", timeout: 3500 });

    // A save triggered by leaving the field can fail after its section is hidden.
    const failure = Promise.withResolvers();
    await page.route("**/api/settings", async route => {
      if (route.request().method() !== "PUT") return route.fallback();
      await failure.promise;
      await route.fulfill({ status: 500 });
    }, { times: 1 });
    await global.fill("3456");
    await page.getByRole("link", { name: "Prices", exact: true }).click();
    await form.waitFor({ state: "hidden" });
    failure.resolve();
    await page.getByRole("alert").getByRole("button", { name: "Review" }).click();
    assert.equal(await global.inputValue(), "3456");
    await form.getByRole("button", { name: "Try again" }).click();
    await notice.waitFor();
    assert.equal((await (await context.request.get("/api/settings")).json()).budgets.global, 3456);
  });

  await check("IME-confirming Enter never saves slot or tag drafts, including Safari keyCode 229", async () => {
    const dialog = await openSlots(data.deck.id);
    for (const [label, original] of [
      [`Name of the slot ${data.computed.slot_deltas[0].name}`, data.computed.slot_deltas[0].name],
      [`Name of the tag ${data.tags[0].name}`, data.tags[0].name],
    ]) {
      const field = dialog.getByRole("textbox", { name: label, exact: true });
      await field.fill(`${original} draft`);
      const before = mutations.length;
      for (const event of [{ isComposing: true, keyCode: 13 }, { isComposing: false, keyCode: 229 }]) {
        await field.dispatchEvent("keydown", { key: "Enter", code: "Enter", bubbles: true, ...event });
        await frame();
      }
      assert.equal(mutations.length, before, "IME confirmation must not write");
      assert.equal(await field.inputValue(), `${original} draft`);
      await field.fill(original);
    }
    await dialog.getByRole("button", { name: "Close", exact: true }).last().click();
  });

  await check("Delayed older mutations cannot roll back a newer server composite", async () => {
    const dialog = await openSlots(data.deck.id);
    const first = data.tags[0], second = data.tags[1];
    let release, arrived, handled;
    const unblock = new Promise(resolve => { release = resolve; });
    const captured = new Promise(resolve => { arrived = resolve; });
    const delivered = new Promise(resolve => { handled = resolve; });
    const pattern = `**/api/decks/${data.deck.id}/tags/${first.id}`;
    await page.route(pattern, async route => {
      const response = await route.fetch();
      arrived(); await unblock;
      try { await route.fulfill({ response }); } finally { handled(); }
    });
    try {
      const one = dialog.getByRole("textbox", { name: `Name of the tag ${first.name}`, exact: true });
      await one.fill(`${first.name} first`); await one.press("Enter"); await captured;
      const two = dialog.getByRole("textbox", { name: `Name of the tag ${second.name}`, exact: true });
      await two.fill(`${second.name} latest`); await two.press("Enter");
      await dialog.getByRole("textbox", { name: `Name of the tag ${second.name} latest`, exact: true }).waitFor();
      release(); await delivered; await frame();
      assert.equal(await dialog.getByRole("textbox", { name: `Name of the tag ${second.name} latest`, exact: true }).inputValue(), `${second.name} latest`);
    } finally { release(); await page.unroute(pattern); }
    await dialog.getByRole("button", { name: "Close", exact: true }).last().click();
  });

  await check("Standalone legal content has one main heading and scrolls by wheel", async () => {
    await page.goto("/privacy", { waitUntil: "domcontentloaded" });
    await page.getByRole("heading", { name: "Privacy", exact: true }).waitFor();
    assert.equal(await page.locator("main#main-content").count(), 1);
    assert.equal(await page.locator("h1").count(), 1);
    await page.mouse.move(900, 500); await page.mouse.wheel(0, 900);
    await page.waitForFunction(() => scrollY > 0);
  });

  await check("Card result actions remain outside options and reachable by Tab", async () => {
    await page.setViewportSize({ width: 720, height: 500 });
    const created = await context.request.post("/api/decks", { headers: { Origin: origin }, data: { name: `Keyboard card search check ${summaries.length}`, category: "theorycrafted" } });
    assert.ok(created.ok(), await created.text());
    const fresh = await created.json();
    const commander = data.cards.find(card => card.role === "commander");
    assert.ok(commander);
    await page.goto(`/deck/${fresh.state.deck.id}`, { waitUntil: "domcontentloaded" });
    const input = page.getByRole("combobox", { name: "Add cards", exact: true });
    await input.fill(commander.name);
    const list = page.getByRole("listbox", { name: "Card search results", exact: true });
    await list.getByRole("option").first().waitFor();
    assert.equal(await list.locator("button, input, select, textarea, a[href]").count(), 0);
    const actions = page.getByRole("group", { name: `Actions for ${commander.name}`, exact: true });
    // With no commander yet, a card that can lead the deck offers that first.
    await actions.getByRole("button", { name: /^Add as commander/ }).waitFor();
    await input.focus();
    // The sort, the card's text, then its actions.
    for (let i = 0; i < 3; i++) await page.keyboard.press("Tab");
    assert.equal(await actions.evaluate(el => el.contains(document.activeElement)), true, "Tab reaches the result actions");
    assert(await actions.evaluate(el => {
      const box = el.getBoundingClientRect();
      return box.top >= 0 && box.bottom <= innerHeight;
    }), "the result actions are visible without scrolling the deck page");
    await page.keyboard.press("Escape");
    assert(await input.evaluate(el => el === document.activeElement));
    assert.equal(await input.getAttribute("aria-expanded"), "false");
    const deckNow = async () => (await (await context.request.get(`/api/decks/${fresh.state.deck.id}`)).json()).state;
    assert.equal((await deckNow()).cards.length, 0);

    // A chosen slot files the card; a long list keeps growing as it scrolls.
    await context.request.post(`/api/decks/${fresh.state.deck.id}/slots`, { headers: { Origin: origin }, data: { name: "ramp" } });
    await page.reload({ waitUntil: "domcontentloaded" });
    await input.fill("sol ring");
    await page.getByRole("radio", { name: /^ramp/ }).check();
    await page.keyboard.press("Enter");
    await page.getByText(/^Added Sol Ring to ramp\./).waitFor();
    const { cards: [added], slots: [ramp] } = await deckNow();
    assert.deepEqual([added.name, added.slot_id], ["Sol Ring", ramp.id]);
    await input.fill("t:creature");
    const options = list.getByRole("option");
    await options.nth(99).scrollIntoViewIfNeeded();
    await options.nth(150).waitFor();
  });
  assert.deepEqual(pageErrors, []);
  console.log(JSON.stringify({ browser: browser.version(), checks }, null, 2));
} finally { await closeBrowser(browser); }
