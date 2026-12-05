import assert from "node:assert/strict";
import test from "node:test";
import { dismisses } from "../src/play-dismiss.ts";

const panel = { name: "menu" }, toggle = { name: "button" }, card = { name: "card" }, table = { name: "table" };
const press = (type, ...path) => ({ type, target: path[0], composedPath: () => path });

test("a menu opened by a right-click on press survives that click's release", () => {
  // Linux: contextmenu fires on mouse down, so the release lands outside the new menu.
  assert.equal(dismisses(press("pointerup", card, table), panel), false);
  assert.equal(dismisses(press("click", card, table), panel), false);
});

test("a press that starts outside closes the menu; one inside or on its popup button does not", () => {
  assert.equal(dismisses(press("pointerdown", card, table), panel), true);
  assert.equal(dismisses(press("pointerdown", { name: "item" }, panel, table), panel), false);
  assert.equal(dismisses(press("pointerdown", toggle, table), panel, { toggle }), false);
  assert.equal(dismisses(press("pointerdown", card, table), panel, { toggle }), true);
});

test("Escape closes the menu unless something already handled it", () => {
  assert.equal(dismisses({ type: "keydown", key: "Escape" }, panel), true);
  assert.equal(dismisses({ type: "keydown", key: "Escape", defaultPrevented: true }, panel), false);
  assert.equal(dismisses({ type: "keydown", key: "Enter" }, panel), false);
});

test("focus leaving for anywhere but the menu or its opener closes it", () => {
  // Tab from the card (a menu with nothing to focus) moves past it: the menu goes.
  assert.equal(dismisses(press("focusin", { name: "next control" }, table), panel, { anchor: card }), true);
  // A press's default focus landing on the opener after the menu opened keeps it.
  assert.equal(dismisses(press("focusin", card, table), panel, { anchor: card }), false);
  assert.equal(dismisses(press("focusin", { name: "item" }, panel, table), panel, { anchor: card }), false);
  assert.equal(dismisses(press("focusin", toggle, table), panel, { toggle, anchor: toggle }), false);
});

test("scrolling what holds the opener closes the menu; scrolling inside it does not", () => {
  const holds = (...inside) => ({ contains: (node) => inside.includes(node) });
  const lane = holds(card), other = holds(), submenu = { ...holds(), name: "submenu" };
  const scroll = (target, ...path) => ({ type: "scroll", target, composedPath: () => [target, ...path] });
  assert.equal(dismisses(scroll(lane, table), panel, { anchor: card }), true);
  assert.equal(dismisses(scroll(other, table), panel, { anchor: card }), false);
  assert.equal(dismisses(scroll(submenu, panel, table), panel, { anchor: card }), false);
  // The document scrolling moves the card too.
  assert.equal(dismisses(scroll(holds(card, table)), panel, { anchor: card }), true);
});

test("a zone viewer closes on an outside press or Escape, never on its pile, a drag out of it or a menu opened from it", async () => {
  const { overlayDismisses } = await import("../src/play-dismiss.ts");
  const viewer = { name: "viewer" }, pile = { name: "pile", keep: true }, menu = { name: "menu", keep: true }, field = { name: "field" };
  const keep = (node) => node?.keep === true;
  assert.equal(overlayDismisses(press("pointerdown", card, field, table), viewer, keep), true);
  // The press that starts a drag out of the viewer is inside it.
  assert.equal(overlayDismisses(press("pointerdown", card, viewer, table), viewer, keep), false);
  // Its own pile, or another, toggles or swaps it on click: no close then reopen.
  assert.equal(overlayDismisses(press("pointerdown", { name: "button" }, pile, table), viewer, keep), false);
  assert.equal(overlayDismisses(press("pointerdown", { name: "item" }, menu, table), viewer, keep), false);
  // Focus and scroll leave a working panel open; only a press's start counts.
  assert.equal(overlayDismisses({ type: "focusin", target: card, composedPath: () => [card, table] }, viewer, keep), false);
  assert.equal(overlayDismisses(press("scroll", table), viewer, keep), false);
  assert.equal(overlayDismisses(press("click", card, table), viewer, keep), false);
  assert.equal(overlayDismisses({ type: "keydown", key: "Escape" }, viewer, keep), true);
  assert.equal(overlayDismisses({ type: "keydown", key: "Escape", defaultPrevented: true }, viewer, keep), false);
});
