import { afterEach, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import type { AddressInfo } from "node:net";
import { createApp } from "../src/app.ts";
import { expandView } from "../src/playtest/change.ts";
import type { LeanPlaytest } from "../src/playtest/lean.ts";
import { changePlaytest, getPlaytest, savePlaytestUi, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

const sharedDb = testDb();
beforeEach(() => sharedDb.exec("SAVEPOINT playtest_lean_case"));
afterEach(() => {
  sharedDb.exec("ROLLBACK TO playtest_lean_case");
  sharedDb.exec("RELEASE playtest_lean_case");
});

/** What the browser holds: the JSON the server sent. */
const wire = (v: PlaytestView): PlaytestView => JSON.parse(JSON.stringify(v));
/** JSON with sorted keys: a reread orders keys as the stored format does,
 * which a write's own reply need not. */
const canonical = (v: unknown): string => JSON.stringify(v, (_k, x) =>
  x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, x[k]])) : x);

function table(mode: "commander" | "practice" = "commander") {
  const db = sharedDb, deck = newDeck(db), other = newDeck(db, "paper", "Opponent");
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 20 });
  add(db, deck, "id-solring");
  add(db, other, "id-forest", { quantity: 10 });
  add(db, other, "id-teferi", { role: "commander" });
  return { db, deck, other, view: startPlaytest(db, OWNER, deck, { mode }) };
}

test("a lean reply expands to exactly the table a full reply sends, through every kind of change", () => {
  const t = table();
  let view = wire(t.view);
  const f = () => view.session.frame;
  const distinctSteps: ((v: PlaytestView) => PlaytestAction | { ui: object })[] = [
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
  const steps: Array<{ step: (v: PlaytestView) => PlaytestAction | { ui: object }; verifyFull: boolean }> =
    distinctSteps.map((step) => ({ step, verifyFull: true }));
  // Enough tapping to trim the history past its hundred frames; verify full canonical
  // equivalence before and across the 100-frame trim boundary.
  for (let i = 0; i < 105; i++) {
    steps.push({
      step: (v) => ({ type: "tap", ids: [v.session.frame.zones.battlefield[0]!], tapped: i % 2 === 0 }),
      verifyFull: i < 2 || i >= 80,
    });
  }
  steps.push({ step: () => ({ type: "new-game" }), verifyFull: true }, { step: () => ({ type: "undo" }), verifyFull: true });

  let leanBytes = 0, fullBytes = 0, pastAtCap = 0;
  for (const { step, verifyFull } of steps) {
    const change = step(view), input = { session_id: view.session.id, expected_version: view.session.version };
    const reply = "ui" in change
      ? savePlaytestUi(t.db, OWNER, t.deck, { ...input, ui: change.ui }, "lean")
      : changePlaytest(t.db, OWNER, t.deck, { ...input, action: change }, "lean");
    const label = "ui" in change ? "ui" : change.type;
    assert.ok("playtest_lean" in reply, `${label} answers lean`);
    const sent = JSON.parse(JSON.stringify(reply.playtest_lean)) as LeanPlaytest;
    const before = verifyFull ? JSON.stringify(view) : "";
    const expanded = expandView(view, sent);
    if (expanded.session.past.length === 100) pastAtCap++;
    if (verifyFull) {
      const full = canonical(getPlaytest(t.db, OWNER, t.deck)!);
      assert.equal(canonical(expanded), full, `${label} expands to the saved table`);
      assert.equal(JSON.stringify(view), before, `${label} leaves the held table alone`);
      leanBytes += JSON.stringify(sent).length;
      fullBytes += full.length;
    }
    view = wire(expanded);
  }
  assert.ok(pastAtCap >= 5, `history must reach and shift across the 100-frame cap (saw ${pastAtCap} steps at cap)`);
  assert.ok(leanBytes * 3 < fullBytes, `lean replies are a small part of whole tables (${leanBytes} of ${fullBytes})`);
});
test("over HTTP: a request with no flag gets history steps and lean answers, held rereads, and answers compress", async () => {
  const t = table();
  const app = createApp(t.db, {});
  await new Promise<void>((resolve) => app.server.listen(0, "127.0.0.1", resolve));
  const base = `http://127.0.0.1:${(app.server.address() as AddressInfo).port}/api/decks/${t.deck}/playtest`;
  try {
    const headers = { "Content-Type": "application/json" };
    const steps = (v: PlaytestView) => [...v.session.past, ...v.session.future].every((x) => !("objects" in x));
    // A start and a read send the history as steps.
    let view: PlaytestView = (await (await fetch(base, { method: "POST", headers,
      body: JSON.stringify({ mode: "commander", replace: true, session_id: t.view.session.id, expected_version: t.view.session.version }) })).json()).playtest;
    assert.equal(view.session.past.length, 0);
    /** Two writes in a row, each expanded from the table the last one gave. */
    const act = async (action: PlaytestAction) => {
      const r = await fetch(`${base}/actions`, { method: "POST", headers,
        body: JSON.stringify({ session_id: view.session.id, expected_version: view.session.version, action }) });
      assert.equal(r.status, 200);
      const reply = await r.json();
      assert.ok("playtest_lean" in reply, `${action.type} answers lean`);
      return (view = wire(expandView(view, reply.playtest_lean)));
    };
    await act({ type: "keep" });
    await act({ type: "draw", count: 1 });
    const ui = await fetch(`${base}/ui`, { method: "PATCH", headers,
      body: JSON.stringify({ session_id: view.session.id, expected_version: view.session.version, ui: { selected: [] } }) });
    view = wire(expandView(view, (await ui.json()).playtest_lean));
    const read = (await (await fetch(base)).json()).playtest as PlaytestView;
    assert.ok(read.session.past.length === 2 && steps(read));
    assert.equal(canonical(view), canonical(read));
    await act({ type: "undo" });
    assert.ok(view.session.future.length === 1 && steps(view));
    assert.equal(canonical({ playtest: view }), canonical(await (await fetch(base)).json()));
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
  } finally {
    await app.close();
  }
});
