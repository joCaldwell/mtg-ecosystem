// Browser contracts for shared primitives against a disposable loopback fixture.
import assert from "node:assert/strict";
import { chromium, firefox, webkit } from "playwright-core";
import { originArg, stubExternal, closeBrowser } from "./lib/browser.mjs";

const origin = originArg("http://127.0.0.1:8872");
const browserIndex = process.argv.indexOf("--browser");
const browserName = browserIndex < 0 ? "chromium" : process.argv[browserIndex + 1];
assert.ok(["chromium", "firefox", "webkit"].includes(browserName));
const browser = await ({ chromium, firefox, webkit })[browserName].launch({ headless: true });
const passed = [];
async function check(name, run) { await run(); passed.push(name); console.log(`Passed: ${name}`); }
async function absent(locator) { await locator.waitFor({ state: "hidden" }); }
async function focused(locator) { await locator.evaluate(element => element.focus()); assert.ok(await locator.evaluate(element => element === document.activeElement)); }

try {
  for (const fallback of [false, true]) {
    const context = await browser.newContext({ baseURL: origin, viewport: { width: 1440, height: 900 }, reducedMotion: "reduce" });
    await context.addCookies([{ name: "checks_user", value: "1", url: origin }]);
    await stubExternal(context, origin);
    if (fallback) await context.addInitScript(() => {
      // Exercise the retained, no-dependency fallback independently of browser age.
      delete HTMLElement.prototype.popover;
      delete HTMLElement.prototype.focusGroup;
      delete HTMLDialogElement.prototype.closedBy;
      const setAttribute = Element.prototype.setAttribute;
      HTMLDialogElement.prototype.setAttribute = function (name, value) {
        if (name === "closedby") return;
        setAttribute.call(this, name, value);
      };
      const supports = CSS.supports.bind(CSS);
      CSS.supports = (...args) => args.join(":").includes("position-area") ? false : supports(...args);
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.goto("/design");
    await page.getByRole("heading", { name: "Design", exact: true }).waitFor();
    const mode = fallback ? "fallback" : "native";

    await check(`${mode}: modal is native, autofocused, inert outside, and restores focus`, async () => {
      const trigger = page.getByRole("button", { name: "Dialog md", exact: true });
      const overflow = await page.evaluate(() => document.body.style.overflow);
      await trigger.click();
      const dialog = page.getByRole("dialog", { name: "Rename deck", exact: true });
      await dialog.waitFor();
      assert.equal(await dialog.evaluate(element => element.matches("dialog:modal")), true);
      assert.equal(await dialog.getByRole("textbox").evaluate(element => element === document.activeElement), true);
      await trigger.evaluate(element => element.focus());
      assert.equal(await dialog.evaluate(element => element.contains(document.activeElement)), true, "Outside content cannot take focus");
      for (let i = 0; i < 8; i++) {
        await page.keyboard.press("Tab");
        assert.ok(await dialog.evaluate(element => element.contains(document.activeElement) || document.activeElement === document.body));
      }
      await page.keyboard.press("Escape"); await absent(dialog);
      assert.ok(await trigger.evaluate(element => element === document.activeElement));
      assert.equal(await page.evaluate(() => document.body.style.overflow), overflow, "No body overflow mutation");
      await trigger.click(); await dialog.waitFor();
      const field = await dialog.getByRole("textbox").boundingBox();
      await page.mouse.move(field.x + field.width / 2, field.y + field.height / 2);
      await page.mouse.down(); await page.mouse.move(3, 3); await page.mouse.up();
      assert.ok(await dialog.isVisible(), "Dragging a selection onto the backdrop keeps the dialog open");
      await page.mouse.click(3, 3); await absent(dialog);
    });

    await check(`${mode}: toast focus pauses only the toast that still owns focus`, async () => {
      await page.clock.install();
      await page.getByRole("button", { name: "With action", exact: true }).click();
      const region = page.getByRole("status");
      const action = region.getByRole("button", { name: /Undo/ });
      await focused(action);
      await page.mouse.move(0, 0);
      await page.clock.fastForward(6500);
      assert.ok(await action.isVisible(), "Focused toast action remains available beyond its timeout");
      await page.keyboard.press("Enter");
      await absent(action);
      // Keyboard activation leaves the focused DOM node disconnected without
      // guaranteeing a blur event. The next toast must regain its own timer.
      await page.getByRole("button", { name: "Plain toast", exact: true }).click();
      await page.mouse.move(0, 0);
      const message = region.getByText("Deck saved.", { exact: true });
      await message.waitFor();
      await page.clock.fastForward(7500);
      await absent(message);
    });

    await check(`${mode}: destructive confirmation autofocuses the safe action`, async () => {
      await page.getByRole("button", { name: "Confirm, danger", exact: true }).click();
      const dialog = page.getByRole("dialog", { name: "Delete Krenko Goblins?", exact: true });
      await dialog.waitFor();
      assert.ok(await dialog.getByRole("button", { name: "Keep deck", exact: true }).evaluate(element => element === document.activeElement));
      await page.keyboard.press("Escape"); await absent(dialog);
    });

    await check(`${mode}: menu keyboard and pointer contracts`, async () => {
      const trigger = page.getByRole("button", { name: "Actions", exact: true });
      await trigger.click();
      const menu = page.locator('[focusgroup~="menu"]').first();
      await menu.waitFor();
      if (!fallback && browserName === "chromium") {
        // Playwright's old DOM role query does not understand native focusgroup
        // inference yet; verify the browser's actual accessibility tree instead.
        const client = await context.newCDPSession(page);
        const { nodes } = await client.send("Accessibility.getFullAXTree");
        assert.ok(nodes.some(node => node.role?.value === "menu" && node.name?.value === "Actions"));
        assert.ok(nodes.some(node => node.role?.value === "menuitem" && node.name?.value === "Rename"));
        await client.detach();
      }
      assert.ok(await trigger.evaluate(element => element === document.activeElement), "Pointer open stays at trigger");
      await trigger.press("ArrowDown");
      assert.equal(await page.evaluate(() => document.activeElement.textContent.trim()), "Rename");
      await page.keyboard.press("ArrowDown");
      assert.equal(await page.evaluate(() => document.activeElement.textContent.trim()), "Duplicate");
      await page.keyboard.press("ArrowDown");
      assert.equal(await page.evaluate(() => document.activeElement.textContent.trim()), "Delete deck", "Disabled items are skipped");
      await page.keyboard.press("Escape"); await absent(menu);
      assert.ok(await trigger.evaluate(element => element === document.activeElement));
      await trigger.press("ArrowUp"); await menu.waitFor();
      assert.equal(await page.evaluate(() => document.activeElement.textContent.trim()), "Delete deck");
      await page.keyboard.press("r");
      assert.equal(await page.evaluate(() => document.activeElement.textContent.trim()), "Rename");
      await page.keyboard.press("Tab"); await absent(menu);
      assert.ok(await page.evaluate(() => document.activeElement?.isConnected));
    });

    await check(`${mode}: context menu survives a quick right-click`, async () => {
      const trigger = page.getByRole("button", { name: "Right-click for actions", exact: true });
      const menu = page.getByRole("menu", { name: "Example actions", exact: true });
      const copy = menu.getByRole("menuitem", { name: "Copy", exact: true });
      await trigger.click({ button: "right" });
      await copy.hover({ timeout: 3000 });
      await copy.click();
      await absent(menu);
      assert.ok(await page.getByText("Copy selected", { exact: true }).isVisible());

      await trigger.press("Shift+F10");
      await menu.waitFor();
      assert.ok(await copy.evaluate(element => element === document.activeElement));
      await page.keyboard.press("Escape");
      await absent(menu);
      assert.ok(await trigger.evaluate(element => element === document.activeElement));

      await trigger.click({ button: "right" });
      await menu.waitFor();
      await page.mouse.click(2, 2);
      await absent(menu);
    });

    await check(`${mode}: multiselect uses real searchable checkboxes`, async () => {
      const trigger = page.getByRole("button", { name: "Select tags…, Example tags", exact: true });
      await trigger.click();
      const search = page.getByRole("searchbox", { name: "Search example tags", exact: true });
      await search.waitFor();
      await search.fill("Engine");
      const option = page.getByRole("checkbox", { name: "Engine piece", exact: true });
      await option.check();
      assert.ok(await option.isChecked());
      await page.keyboard.press("Escape"); await absent(search);
      assert.ok(await trigger.evaluate(element => element === document.activeElement));
    });

    await check(`${mode}: field preserves explicit ID and existing descriptions`, async () => {
      const field = page.getByRole("textbox", { name: "Explicit field ID", exact: true });
      await field.waitFor();
      const association = await field.evaluate(element => ({
        id: element.id,
        label: element.labels?.[0]?.htmlFor,
        descriptions: element.getAttribute("aria-describedby").split(/\s+/).map(id => document.getElementById(id)?.textContent),
      }));
      assert.equal(association.id, association.label);
      assert.deepEqual(association.descriptions, ["Existing description from the caller.", "The field keeps its own ID and both descriptions."]);
      await page.getByText("Explicit field ID", { exact: true }).click();
      assert.ok(await field.evaluate(element => element === document.activeElement));
    });

    await check(`${mode}: typography scales and focused fields retain contrast`, async () => {
      const field = page.getByRole("textbox", { name: "Explicit field ID", exact: true });
      await focused(field);
      const result = await field.evaluate(element => {
        const root = document.documentElement;
        const baseline = parseFloat(getComputedStyle(document.body).fontSize);
        root.style.fontSize = "200%";
        const enlarged = parseFloat(getComputedStyle(document.body).fontSize);
        root.style.removeProperty("font-size");
        // Let the browser composite translucent fills and resolve CSS color-mix.
        const ctx = document.createElement("canvas").getContext("2d");
        const paint = color => { ctx.fillStyle = color; ctx.fillRect(0, 0, 1, 1); };
        const luminance = () => {
          const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data, byte => byte / 255)
            .map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4);
          return .2126 * r + .7152 * g + .0722 * b;
        };
        const fills = [];
        for (let el = element; el; el = el.parentElement) fills.push(getComputedStyle(el).backgroundColor);
        fills.reverse().forEach(paint);
        const background = luminance();
        const style = getComputedStyle(element);
        if (parseFloat(style.borderTopWidth)) paint(style.borderTopColor);
        const border = luminance();
        return { baseline, enlarged, contrast: (Math.max(border, background) + .05) / (Math.min(border, background) + .05) };
      });
      assert.equal(result.enlarged, result.baseline * 2);
      assert.ok(result.contrast >= 3, `Control boundary contrast ${result.contrast}`);
    });

    await check(`${mode}: combobox remains reachable above a native modal`, async () => {
      await page.goto("/decks");
      await page.locator("main").getByRole("button", { name: "Import deck", exact: true }).click();
      const dialog = page.getByRole("dialog", { name: "Import deck", exact: true });
      await dialog.waitFor();
      const combo = dialog.getByRole("combobox", { name: "Lifecycle", exact: true });
      await combo.click();
      const list = dialog.getByRole("listbox");
      await list.waitFor();
      assert.ok(await list.evaluate(element => {
        const rect = element.getBoundingClientRect();
        return element.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2));
      }), "List paints over the modal");
      await page.keyboard.press("Escape"); await absent(list);
      assert.ok(await dialog.isVisible(), "First Escape dismisses only the dropdown");
      await page.keyboard.press("Escape"); await absent(dialog);
    });
    assert.deepEqual(errors, []);
    await context.close();
  }
  console.log(`Modern primitive checks passed (${passed.length}). ${browserName} ${browser.version()}`);
} finally { await closeBrowser(browser); }
