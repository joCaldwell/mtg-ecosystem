#!/usr/bin/env node
// Consolidated playtest table-interaction regressions against a disposable
// fixture server: counter badge & panel, drag from hand onto a crowded
// battlefield, library look count prompt / staging / Escape / Cancel / Done, and
// the stack's button.
import assert from "node:assert/strict";
import { expandView } from "../src/playtest/lean.ts";
import { openBrowser, originArg, stubExternal, closeBrowser } from "./lib/browser.mjs";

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
async function dragFromHand(page, id, x, y, key) {
  const from = await page.locator(`[data-play-hand] [data-play-id="${id}"]`).first().boundingBox();
  assert.ok(from, `hand card ${id}`);
  await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + from.width / 2 + 10, from.y + from.height / 2 - 20, { steps: 3 });
  await page.mouse.move(x, y, { steps: 10 });
  await page.mouse.move(x + 2, y, { steps: 2 });
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  await Promise.all([savedAction(page), page.mouse.up().then(() => key && page.keyboard.press(key))]);
  await page.locator(`[data-play-field] [data-play-id="${id}"]`).waitFor({ timeout: 5000 });
}

const browser = await openBrowser({ args: [] });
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

  // ---- 2. Library look: prompt before cards, quick number, Escape keeps the draft, Cancel drops it, Done applies once ----
  {
    await resetGame();
    const library = view.session.frame.zones.library;
    await openTable();
    const prompt = page.getByRole("dialog", { name: "Library", exact: true });
    const look = (n) => page.getByRole("group", { name: `Look at ${n}`, exact: true });
    const looked = (n) => look(n).locator("[data-stage-card]").evaluateAll((els) => els.map((el) => el.getAttribute("data-stage-card")));
    const button = (name) => page.getByRole("button", { name, exact: true });

    await page.mouse.click(5, 300);
    await page.keyboard.press("s");
    await prompt.waitFor();
    assert.equal(await page.locator("[data-stage-card]").count(), 0, "no card shows before N is chosen");
    assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("type")), "number");
    await prompt.getByRole("spinbutton").fill("1");
    await page.keyboard.press("Enter");
    await look(1).waitFor();
    assert.deepEqual(await looked(1), [library[0]]);
    await button("Cancel").click();
    await look(1).waitFor({ state: "detached" });

    const pile = page.locator('[data-play-pile="library"]');
    await pile.click();
    await prompt.waitFor();
    assert.equal(await prompt.getByRole("spinbutton").inputValue(), "1");
    await prompt.getByRole("button", { name: "3", exact: true }).click();
    await look(3).waitFor();
    assert.deepEqual(await looked(3), library.slice(0, 3));
    await page.keyboard.press("b");
    const staged = [library[1], library[2], library[0]];
    assert.deepEqual(await looked(3), staged, "B stages the focused top card on the bottom");
    await page.keyboard.press("Escape");
    await look(3).waitFor({ state: "hidden" });
    await button("Show cards").click();
    await look(3).waitFor();
    assert.deepEqual(await looked(3), staged, "Escape keeps the staged placement");
    await button("Cancel").click();
    await look(3).waitFor({ state: "detached" });
    await page.waitForFunction(() => document.activeElement?.closest("[data-play-pile]")?.getAttribute("data-play-pile") === "library", null, { timeout: 2000 });
    assert.deepEqual((await api("GET")).session.frame.zones.library, library, "Cancel changes nothing");

    await pile.click();
    await prompt.getByRole("button", { name: "3", exact: true }).click();
    await look(3).waitFor();
    await page.keyboard.press("b");
    await button("Settings").click();
    await page.getByRole("menuitem", { name: "Table actions" }).click();
    await page.getByRole("menuitem", { name: /^Draw several/ }).click();
    await prompt.getByRole("spinbutton").fill("2");
    await page.keyboard.press("Escape");
    await prompt.waitFor({ state: "detached" });
    await button("Show cards").click();
    await look(3).waitFor();
    assert.deepEqual(await looked(3), staged, "a count opened over the look is usable and keeps its placement");
    const doneWrite = savedAction(page);
    await button("Done").click();
    await doneWrite;
    await look(3).waitFor({ state: "detached" });
    assert.deepEqual((await api("GET")).session.frame.zones.library, [...library.slice(1), library[0]], "Done applies the staged bottom placement");

    // A search opens in its box: letters filter, not act as table keys; Escape clears, then closes.
    await pile.click();
    await prompt.getByText("Search the library").click();
    const box = page.getByRole("searchbox", { name: "Search cards" });
    await box.waitFor();
    await page.keyboard.type("zz");
    assert.equal(await box.inputValue(), "zz");
    await page.keyboard.press("Escape");
    assert.equal(await box.inputValue(), "");
    await page.keyboard.press("Escape");
    await box.waitFor({ state: "detached" });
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
    // Lands overlapping beside no other permanents, the Log open: none is cut off by the field's edge.
    await setupLanes(4, 1);
    const spells = nonLands(), lands = view.session.frame.zones.library.filter((id) => !spells.includes(id));
    await act({ type: "move", ids: lands.slice(0, 9), zone: "battlefield", row: "lands" });
    await page.setViewportSize({ width: 1024, height: 640 });
    await openTable();
    await page.getByRole("button", { name: "Log", exact: true }).click();
    await page.getByRole("complementary", { name: "Log", exact: true }).waitFor();
    await page.evaluate(async () => {
      const ending = () => document.getAnimations().filter((a) => a.effect?.getTiming().iterations !== Infinity && a.timeline === document.timeline);
      while (ending().some((a) => a.playState === "running")) await Promise.allSettled(ending().map((a) => a.finished));
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    });
    const tight = await fieldCards(page);
    assert.ok(tight.cards.length > 4 && tight.cards.every((c) => c.bottom <= tight.field.bottom + 1), "a land is cut off");
  }

  // ---- 4. The stack: its button's preview lists and resolves it; its open section stays as it empties ----
  {
    const spells = nonLands().slice(0, 2);
    for (const id of spells) await act({ type: "move", ids: [id], zone: "stack", intent: "cast" });
    await openTable();
    const stack = (count) => page.getByRole("button", { name: new RegExp(`^Stack, ${count}`) });
    const preview = page.getByRole("group", { name: "On the stack" });
    await stack("2 objects").hover();
    await preview.waitFor();
    assert.equal(await preview.getByRole("listitem").count(), 2);
    await preview.getByRole("button", { name: "Resolve top" }).click();
    await stack("1 object").click();
    const section = page.getByRole("region", { name: /^Stack, / });
    await section.getByRole("button", { name: "Resolve top" }).click();
    await stack("empty").waitFor();
    assert.ok(await section.getByText("Nothing on the stack").isVisible(), "the stack closed itself");
  }

  // ---- 5. Play on with rules: closing it changes nothing; a refusal is fixed by its row, then the same table starts a game ----
  {
    const hand = await setupLanes(1, 3);
    await act({ type: "opponents", count: 1 });
    for (const name of ["hexproof", "shroud"]) await act({ type: "toggle-keyword", name, seat: 0 });
    const [stray] = view.session.frame.zones.battlefield, game = "b".repeat(32), sent = { boards: [], launch: null };
    const refused = (board) => {
      const refusals = [...(board.battlefield.some((c) => c.handle === stray) ? [{ at: { card: stray }, code: "zone_not_allowed" }] : []),
        ...board.seats[0].playing.unexplained.map((fact) => ({ at: { player: 0 }, code: { unexplained: { fact } } }))];
      return refusals.length ? { state: "refused", refusals } : { state: "supported", launch_ready: true };
    };
    await page.route("**/api/games/board/check", (route) => {
      const { board } = route.request().postDataJSON();
      sent.boards.push(board);
      return route.fulfill({ json: { admission: refused(board) } });
    });
    await page.route("**/api/games", (route) => {
      if (route.request().method() === "GET") return route.fulfill({ json: { games: [] } });
      sent.launch = route.request().postDataJSON();
      return route.fulfill({ json: { admission: refused(sent.launch.board), game: { id: game, state: "active", deck: { deck_id: DECK, revision: 1 }, bots: null } } });
    });
    await page.route(`**/api/games/${game}/**`, (route) => route.fulfill({ status: 503, json: { error: "No host" } }));
    await openTable();
    const panel = page.getByRole("complementary", { name: "Play on with rules" }), start = panel.getByRole("button", { name: "Start game" });
    const openPanel = async () => {
      await page.getByRole("button", { name: "Settings", exact: true }).click();
      await page.getByRole("menuitem", { name: "Play on with rules…" }).click();
    };
    const before = await api("GET");
    await openPanel();
    const fix = panel.getByRole("button", { name: "Move to graveyard" });
    await fix.waitFor();
    assert.equal(await start.count(), 0, "a table to fix can't start");
    await panel.getByRole("combobox", { name: "Lands played this turn" }).click();
    await page.getByRole("option", { name: "1", exact: true }).click();
    await page.waitForFunction(() => document.querySelector("[aria-label='Lands played this turn']")?.textContent.includes("1"));
    await panel.getByRole("button", { name: "Close" }).click();
    await panel.waitFor({ state: "detached" });
    assert.deepEqual(await api("GET"), before, "closing the panel changes nothing");
    await openPanel();
    // Fix all says what it will do, does it as one step, and shows what is left: the board sends one fact for both keywords.
    await panel.getByRole("button", { name: "Fix all" }).click();
    await panel.getByText(": move to graveyard").waitFor();
    assert.deepEqual((await api("GET")).session.frame, before.session.frame, "the list changes nothing by itself");
    for (const button of [panel.getByRole("button", { name: "Apply" }), panel.getByRole("button", { name: "Clear shroud" })]) {
      const fixed = savedAction(page);
      await button.click();
      await fixed;
    }
    assert.equal((await api("GET")).session.past.length, before.session.past.length + 2);
    await page.evaluate(async () => {
      const read = async (path, init) => (await fetch(path, init)).json();
      const [card] = await read("/api/search?identity=off&q=" + encodeURIComponent('!"Keruga, the Macrosage"')), decks = await read("/api/decks");
      const { id } = (decks.decks ?? decks).find((deck) => deck.name === "Kinnan Midrange");
      await read(`/api/decks/${id}/cards`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ oracle_id: card.oracle_id, role: "companion" }) });
    });
    await panel.getByRole("combobox", { name: "Opponent 1 plays" }).click();
    await page.getByRole("option", { name: "Choose a deck…" }).click();
    const decks = page.getByRole("dialog");
    await decks.getByRole("combobox").click();
    await page.getByRole("option", { name: "Kinnan Midrange" }).click();
    await decks.getByRole("button", { name: "Deal" }).click();
    await panel.getByText("Bot, keeps 40 life and board").waitFor();
    await panel.getByText("Plays without its companion, Keruga, the Macrosage").waitFor();
    await start.and(page.locator(":enabled")).click();
    await page.waitForURL(`**/play/games/${game}`);
    const { board, opponents, deck_id } = sent.launch;
    assert.deepEqual([deck_id, opponents, board.seats[2], board.lands_played], [DECK, ["bot", "passive", "passive"], "unused", 0]);
    assert.equal(board.seats[1].playing.hand.length, 7);
    assert.ok(board.seats[1].playing.library.length > 0);
    assert.deepEqual([board.seats[0].playing.hand.map((c) => c.handle).sort(), board.seats[0].playing.graveyard.map((c) => c.handle)], [[...hand].sort(), [stray]]);
    assert.deepEqual((await api("GET")).session.frame.zones.graveyard, [stray], "the playtest stays as it was");
  }

  // ---- 6. Keys: the graveyard's top card, and a draw as a dropped card still lands ----
  {
    await page.setViewportSize({ width: 1440, height: 900 });
    await resetGame();
    const [dropped, ...rest] = view.session.frame.zones.hand;
    await act({ type: "move", ids: rest.slice(0, 3), zone: "graveyard" });
    await openTable();
    const top = page.locator('[data-play-pile="graveyard"] button');
    await top.hover();
    for (let n = 0; n < 2; n++) await Promise.all([savedAction(page), page.keyboard.press("h")]);
    assert.equal((await api("GET")).session.frame.zones.graveyard.length, 1, "each H takes the card then on top");
    await top.click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Move to/ }).waitFor();
    await page.keyboard.press("Escape");
    const drew = page.waitForResponse((r) => r.request().postData()?.includes('"draw"') && r.ok(), { timeout: 5000 });
    await dragFromHand(page, dropped, 700, 380, "d");
    await drew;
  }

  assert.deepEqual(errors, []);
  console.log("PASS: playtest table (counters, library look, crowded board, drops, the stack, play on with rules, keys).");
} finally {
  await closeBrowser(browser);
}
