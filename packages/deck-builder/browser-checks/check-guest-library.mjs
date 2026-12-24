// A browser-only library and its playtests on serve.ts. Use the same origin and storage in both tabs.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { closeBrowser, originArg, stubExternal } from "./lib/browser.mjs";

const origin = originArg();
const browser = await chromium.launch();
try {
  const context = await browser.newContext({ baseURL: origin, reducedMotion: "reduce", viewport: { width: 1440, height: 900 } });
  await stubExternal(context, origin);
  const unexpected = [], guest = [];
  context.on("request", request => {
    const path = new URL(request.url()).pathname;
    if (path.startsWith("/api/") && !/^\/api\/(session$|guest\/deck$|card-images\/public\/|resolve$|search$|public\/|token-printings$|cards\/[^/]+\/table$)/.test(path)) unexpected.push(path);
    if (path === "/api/guest/deck") guest.push(request.postDataJSON().action.kind);
  });
  const page = await context.newPage(), other = await context.newPage();
  const button = (tab, name) => tab.getByRole("button", { name, exact: true }).first();
  await page.goto("/decks");
  await button(page, "Import deck").click();
  await page.locator("dialog textarea").fill("1 Sol Ring\n60 Forest");
  await button(page, "Import 61 cards").click();
  await button(page, "Saved in this browser").waitFor();
  const url = page.url();
  await other.goto(url);
  for (const tab of [page, other]) {
    await button(tab, "Brief").click();
    await button(tab, "Edit the thesis").click();
  }
  await page.locator("textarea").fill("First edit");
  await other.locator("textarea").fill("Second edit");
  await button(page, "Save").click();
  await button(page, "Edit the thesis").waitFor();
  await button(other, "Save").click();
  await button(other, "Keep both").click();
  await other.waitForURL(next => next.href !== url);
  for (const [tab, value] of [[page, "First edit"], [other, "Second edit"]]) {
    await tab.reload();
    await button(tab, "Brief").click();
    await tab.getByText(value, { exact: true }).first().waitFor();
    await tab.getByText("Sol Ring", { exact: true }).first().waitFor();
  }

  // A card added in another tab after the list was read is shown before it is cut.
  await page.goto(url);
  await button(page, "More").click();
  await page.getByRole("menuitem", { name: /^Import/ }).click();
  const list = page.getByRole("dialog");
  await list.locator("textarea").fill("1 Sol Ring\n59 Forest");
  await list.getByRole("button", { name: "Import", exact: true }).click();
  await list.getByText("Cut 1 card?").waitFor();
  await other.goto(url);
  const adding = other.getByPlaceholder("Card name or query…");
  await adding.fill('!"Lightning Bolt"');
  await other.getByRole("option").first().waitFor();
  await adding.press("Enter");
  await page.getByText("61 / 100 cards").or(page.getByText("Lightning Bolt", { exact: true })).first().waitFor({ state: "attached" });
  await list.getByRole("button", { name: "Import", exact: true }).click();
  await list.getByText(/^This deck changed/).waitFor();
  await list.getByText("Lightning Bolt", { exact: true }).waitFor();
  await list.getByRole("button", { name: "Import", exact: true }).click();
  await list.getByText("Cut 2 cards?").waitFor();
  await list.getByRole("button", { name: "Go back" }).click();
  await list.getByRole("button", { name: "Cancel" }).click();

  // Moves stay in this browser, reload resumes them, and a second tab follows.
  const turn = (tab, number) => tab.getByText(`Turn ${number}`, { exact: true }).first().waitFor();
  const table = `${url}/playtest`;
  await page.goto(url);
  await page.getByRole("link", { name: "Playtest", exact: true }).click();
  await page.getByRole("button", { name: /^Keep/ }).click();
  await turn(page, 1);
  const asked = guest.length;
  await page.getByRole("button", { name: /^Next turn/ }).click();
  await turn(page, 2);
  await button(page, "Undo").click();
  await turn(page, 1);
  await page.getByRole("button", { name: /^Next turn/ }).click();
  await turn(page, 2);
  assert.equal(guest.length, asked);
  await other.goto(table);
  await turn(other, 2);
  await other.getByRole("button", { name: /^Next turn/ }).click();
  await turn(page, 3);
  await page.reload();
  await turn(page, 3);

  // Only a list edit makes the table's deck stale; a new game deals the new list.
  await other.goto(url);
  const search = other.getByPlaceholder("Card name or query…");
  await search.fill('!"Counterspell"');
  await other.getByRole("option").first().waitFor();
  await search.press("Enter");
  await button(page, "Deck changed").click();
  await page.getByRole("menuitem", { name: "New game with the saved deck" }).click();
  await page.getByRole("button", { name: /^Keep/ }).click();
  await button(page, "Deck changed").waitFor({ state: "detached" });

  // Deleting the deck takes its table: a move there saves nothing.
  await button(other, "More").click();
  await other.getByText("Delete deck", { exact: true }).click();
  await other.getByRole("dialog").getByRole("button", { name: "Delete deck", exact: true }).click();
  await other.waitForURL("**/decks");
  await button(page, "Not saved").waitFor();
  await page.reload();
  await page.getByRole("heading", { name: "Couldn't load this deck" }).waitFor();
  assert.deepEqual(unexpected, []);
} finally {
  await closeBrowser(browser);
}
