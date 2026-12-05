import { test } from "node:test";
import assert from "node:assert/strict";
import type { AddressInfo } from "node:net";
import { createApp } from "../src/app.ts";
import { expandView } from "../src/playtest/change.ts";
import { framedView } from "../src/playtest/history.ts";
import type { LeanPlaytest } from "../src/playtest/lean.ts";
import { changePlaytest, getPlaytest, readPlaytest, savePlaytestUi, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

/** What the browser holds: the JSON the server sent. */
const wire = (v: PlaytestView): PlaytestView => JSON.parse(JSON.stringify(v));
/** JSON with sorted keys: a reread orders keys as the stored format does,
 * which a write's own reply need not. */
const canonical = (v: unknown): string => JSON.stringify(v, (_k, x) =>
  x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, x[k]])) : x);

function table() {
  const db = testDb(), deck = newDeck(db), other = newDeck(db, "paper", "Opponent");
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring");
  add(db, other, "id-forest", { quantity: 10 });
  add(db, other, "id-teferi", { role: "commander" });
  return { db, deck, other, view: startPlaytest(db, OWNER, deck, { mode: "commander" }) };
}

for (const asSteps of [true, false]) test(`a lean reply expands to exactly the table a full reply sends, through every kind of change (${asSteps ? "history steps" : "whole frames, as tabs before steps hold"})`, () => {
  const t = table();
  // A tab before history steps holds and expands whole frames, with the same code.
  const shown = (v: PlaytestView) => (asSteps ? v : framedView(v) as unknown as PlaytestView);
  let view = wire(shown(t.view));
  const f = () => view.session.frame;
  const steps: ((v: PlaytestView) => PlaytestAction | { ui: object })[] = [
    () => ({ type: "opponents", count: 2 }),
    () => ({ type: "seat-deck", seat: 1, deck_id: t.other }),
    () => ({ type: "mulligan" }),
    () => ({ type: "keep" }),
    () => ({ type: "keep", seat: 1 }),
    () => ({ type: "draw", count: 2 }),
    () => ({ type: "move", ids: [f().zones.hand[0]!], zone: "battlefield", row: "lands", intent: "land" }),
    (v) => ({ ui: { selected: [v.session.frame.zones.battlefield[0]!] } }),
    (v) => ({ type: "tap", ids: v.session.frame.zones.battlefield, tapped: true }),
    () => ({ type: "shuffle" }),
    () => ({ type: "token", oracle_id: "id-solring" }),
    () => ({ type: "undo" }),
    () => ({ type: "undo" }),
    () => ({ type: "redo" }),
    () => ({ type: "life", value: 33 }),
    () => ({ ui: { draft: { text: "Sol Ring early", oracle_id: "id-solring", request_id: crypto.randomUUID() } } }),
    () => ({ type: "new-game" }),
    () => ({ type: "mulligan" }),
    () => ({ type: "undo" }),
    () => ({ type: "undo" }),
    () => ({ type: "redo" }),
    () => ({ type: "opponents", count: 2 }), // the same count saves nothing
    () => ({ type: "keep" }),
    () => ({ type: "move", ids: [f().zones.hand[0]!], zone: "battlefield" }),
    () => ({ type: "next-turn" }),
  ];
  // Enough tapping to trim the history past its hundred frames.
  for (let i = 0; i < 105; i++) steps.push((v) => ({ type: "tap", ids: [v.session.frame.zones.battlefield[0]!], tapped: i % 2 === 0 }));
  steps.push(() => ({ type: "new-game" }), () => ({ type: "undo" }));
  let leanBytes = 0, fullBytes = 0;
  for (const step of steps) {
    const change = step(view), input = { session_id: view.session.id, expected_version: view.session.version };
    const reply = "ui" in change
      ? savePlaytestUi(t.db, OWNER, t.deck, { ...input, ui: change.ui }, { steps: asSteps, lean: true })
      : changePlaytest(t.db, OWNER, t.deck, { ...input, action: change }, { steps: asSteps, lean: true });
    const full = canonical(shown(getPlaytest(t.db, OWNER, t.deck)!));
    const label = "ui" in change ? "ui" : change.type;
    assert.ok("playtest_lean" in reply, `${label} answers lean`);
    const sent = JSON.parse(JSON.stringify(reply.playtest_lean)) as LeanPlaytest;
    const before = JSON.stringify(view);
    const expanded = expandView(view, sent);
    assert.equal(canonical(expanded), full, `${label} expands to the saved table`);
    assert.equal(JSON.stringify(view), before, `${label} leaves the held table alone`);
    leanBytes += JSON.stringify(sent).length;
    fullBytes += full.length;
    view = wire(expanded);
  }
  assert.ok(leanBytes * (asSteps ? 3 : 20) < fullBytes, `lean replies are a small part of whole tables (${leanBytes} of ${fullBytes})`);
});

test("a lean reply for another table refuses to expand, and a full reply needs no flag", () => {
  const t = table();
  const held = wire(t.view);
  const reply = changePlaytest(t.db, OWNER, t.deck, { session_id: held.session.id, expected_version: held.session.version, action: { type: "keep" } }, { steps: true, lean: true });
  assert.ok("playtest_lean" in reply);
  const lean = reply.playtest_lean;
  const later = wire(getPlaytest(t.db, OWNER, t.deck)!);
  assert.throws(() => expandView(later, lean), /another table/);
  assert.throws(() => expandView({ ...held, session: { ...held.session, id: "other" } }, lean), /another table/);
  assert.throws(() => expandView(held, { ...lean, frames: [{ at: 99 }] }), /lacks/);
  // A client that never asks gets the whole table, as before.
  const full = changePlaytest(t.db, OWNER, t.deck, { session_id: later.session.id, expected_version: later.session.version, action: { type: "draw", count: 1 } });
  assert.equal(full.session.version, later.session.version + 1);
  assert.ok(Array.isArray(full.session.past));
});

test("a reread naming the saved table is told it holds it; any other gets the table", () => {
  const t = table();
  const s = t.view.session;
  assert.deepEqual(readPlaytest(t.db, OWNER, t.deck, `${s.id}:${s.version}`), { playtest_held: { id: s.id, version: s.version } });
  for (const held of [`${s.id}:${s.version + 1}`, `other:${s.version}`, "nonsense", null, undefined])
    for (const steps of [true, false]) {
      const saved = getPlaytest(t.db, OWNER, t.deck)!;
      assert.equal(JSON.stringify(readPlaytest(t.db, OWNER, t.deck, held, { steps })), JSON.stringify({ playtest: steps ? saved : framedView(saved) }));
    }
});

test("over HTTP: history steps, lean and held are opt-in, and playtest answers are compressed for clients that accept it", async () => {
  const t = table();
  const app = createApp(t.db, {});
  await new Promise<void>((resolve) => app.server.listen(0, "127.0.0.1", resolve));
  const base = `http://127.0.0.1:${(app.server.address() as AddressInfo).port}/api/decks/${t.deck}/playtest`;
  try {
    const headers = { "Content-Type": "application/json" };
    let view = wire(t.view);
    const act = async (query: string, action: PlaytestAction) => {
      const r = await fetch(`${base}/actions${query}`, { method: "POST", headers,
        body: JSON.stringify({ session_id: view.session.id, expected_version: view.session.version, action }) });
      assert.equal(r.status, 200);
      return r.json();
    };
    const old = await act("", { type: "keep" });
    assert.deepEqual(Object.keys(old), ["playtest", "command"]);
    // A tab from before history steps gets whole frames.
    assert.ok(old.playtest.session.past[0].objects && old.playtest.session.past.length === 1);
    view = old.playtest;
    const lean = await act("?reply=lean", { type: "draw", count: 1 });
    assert.ok(lean.playtest_lean);
    view = wire(expandView(view, lean.playtest_lean));
    const ui = await fetch(`${base}/ui?reply=lean`, { method: "PATCH", headers,
      body: JSON.stringify({ session_id: view.session.id, expected_version: view.session.version, ui: { selected: [] } }) });
    view = wire(expandView(view, (await ui.json()).playtest_lean));
    const held = await (await fetch(`${base}?held=${view.session.id}:${view.session.version}`)).json();
    assert.deepEqual(held, { playtest_held: { id: view.session.id, version: view.session.version } });
    // fetch accepts br and decodes it; the raw coding shows in the headers.
    const packed = await fetch(base, { headers: { "Accept-Encoding": "gzip, br" } });
    assert.equal(packed.headers.get("content-encoding"), "br");
    assert.equal(packed.headers.get("vary"), "Accept-Encoding");
    assert.equal(canonical(await packed.json()), canonical({ playtest: view }));
    const gzip = await fetch(base, { headers: { "Accept-Encoding": "gzip, br;q=0" } });
    assert.equal(gzip.headers.get("content-encoding"), "gzip");
    await gzip.arrayBuffer();
    const plain = await fetch(base, { headers: { "Accept-Encoding": "identity" } });
    assert.equal(plain.headers.get("content-encoding"), null);
    assert.equal(plain.headers.get("vary"), "Accept-Encoding");
    assert.equal(canonical(await plain.json()), canonical({ playtest: view }));
    // A tab that takes history steps reads, writes and gets lean answers as steps.
    const read = await (await fetch(`${base}?history=steps`)).json();
    view = read.playtest;
    assert.ok(view.session.past.length === 2 && !("objects" in view.session.past[0]!));
    const stepped = await act("?history=steps&reply=lean", { type: "undo" });
    view = wire(expandView(view, stepped.playtest_lean));
    assert.equal(canonical({ playtest: view }), canonical(await (await fetch(`${base}?history=steps`)).json()));
    assert.equal(canonical(framedView(view)), canonical((await (await fetch(base)).json()).playtest));
    const whole = await act("?history=steps", { type: "redo" });
    assert.equal(canonical(whole.playtest), canonical((await (await fetch(`${base}?history=steps`)).json()).playtest));
  } finally {
    await app.close();
  }
});
