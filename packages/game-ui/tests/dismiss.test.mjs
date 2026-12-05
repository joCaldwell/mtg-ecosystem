import assert from "node:assert/strict";
import test from "node:test";
import { dismisses } from "../src/play-dismiss.ts";

const panel = { name: "menu" }, toggle = { name: "button" }, card = { name: "card" }, table = { name: "table" };
const press = (type, ...path) => ({ type, composedPath: () => path });

test("a menu opened by a right-click on press survives that click's release", () => {
  // Linux: contextmenu fires on mouse down, so the release lands outside the new menu.
  assert.equal(dismisses(press("pointerup", card, table), panel), false);
  assert.equal(dismisses(press("click", card, table), panel), false);
});

test("a press that starts outside closes the menu; one inside or on its popup button does not", () => {
  assert.equal(dismisses(press("pointerdown", card, table), panel), true);
  assert.equal(dismisses(press("pointerdown", { name: "item" }, panel, table), panel), false);
  assert.equal(dismisses(press("pointerdown", toggle, table), panel, toggle), false);
  assert.equal(dismisses(press("pointerdown", card, table), panel, toggle), true);
});

test("Escape closes the menu unless something already handled it", () => {
  assert.equal(dismisses({ type: "keydown", key: "Escape" }, panel), true);
  assert.equal(dismisses({ type: "keydown", key: "Escape", defaultPrevented: true }, panel), false);
  assert.equal(dismisses({ type: "keydown", key: "Enter" }, panel), false);
});
