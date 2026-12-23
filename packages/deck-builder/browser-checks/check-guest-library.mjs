// A browser-only library on serve.ts. Use the same origin and storage in both tabs.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { closeBrowser, originArg, stubExternal } from "./lib/browser.mjs";

const origin = originArg();
const browser = await chromium.launch();
try {
  const context = await browser.newContext({ baseURL: origin, reducedMotion: "reduce", viewport: { width: 1440, height: 900 } });
  await stubExternal(context, origin);
  const unexpected = [];
  context.on("request", request => {
    const path = new URL(request.url()).pathname;
    if (path.startsWith("/api/") && !/^\/api\/(session$|guest\/deck$|card-images\/public\/|resolve$|search$|public\/)/.test(path)) unexpected.push(path);
  });
  const page = await context.newPage(), other = await context.newPage();
  const button = (tab, name) => tab.getByRole("button", { name, exact: true }).first();
  await page.goto("/decks");
  await button(page, "Import deck").click();
  await page.locator("dialog textarea").fill("1 Sol Ring\n1 Forest");
  await button(page, "Preview").click();
  await button(page, "Apply the import").click();
  await button(page, "Saved in this browser").waitFor();
  const url = page.url();
  await other.goto(url);
  for (const tab of [page, other]) await button(tab, "Edit the thesis").click();
  await page.locator("textarea").fill("First edit");
  await other.locator("textarea").fill("Second edit");
  await button(page, "Save").click();
  await button(page, "Edit the thesis").waitFor();
  await button(other, "Save").click();
  await button(other, "Keep both").click();
  await other.waitForURL(next => next.href !== url);
  for (const [tab, value] of [[page, "First edit"], [other, "Second edit"]]) {
    await tab.reload();
    await tab.getByText(value, { exact: true }).first().waitFor();
    await tab.getByText("Sol Ring", { exact: true }).first().waitFor();
  }
  assert.deepEqual(unexpected, []);
} finally {
  await closeBrowser(browser);
}
