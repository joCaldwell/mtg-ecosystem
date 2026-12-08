import { test } from "node:test";
import assert from "node:assert/strict";
import { ServiceError } from "../src/errors.ts";
import { framesOf, restoreFrame, stepTo } from "../src/playtest/history.ts";
import type { Frame } from "../src/playtest/model.ts";
import { changePlaytest, getPlaytest, readPlaytest, savePlaytestUi, startPlaytest } from "../src/playtest/service.ts";
import type { PlaytestAction, PlaytestView } from "../src/playtest/service.ts";
import type { Database } from "../src/sqlite.ts";
import { OWNER } from "./actors.ts";
import { add, newDeck, testDb } from "./helpers.ts";

/** A small seeded generator, so a failure replays. */
function rng(seed: number) {
  return () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
}

test("a step restores exactly its neighbour's JSON, key order included, after a JSON round trip", () => {
  const r = rng(7);
  const pick = <T>(xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;
  const KEYS = ["a", "b", "c", "d", "__proto__", "constructor", "0", "10", "x y"];
  const value = (depth: number): unknown => {
    const k = r();
    if (depth > 3 || k < 0.3) return pick([0, 1, -2, 3.5, "s", "", true, false, null, undefined]);
    if (k < 0.6) return Array.from({ length: Math.floor(r() * 5) }, () => value(depth + 1));
    const o: Record<string, unknown> = {};
    for (const key of KEYS) if (r() < 0.4) Object.defineProperty(o, key, { value: value(depth + 1), enumerable: true, writable: true, configurable: true });
    return o;
  };
  /** A changed copy: some values replaced, keys added, removed or reordered,
   * list items inserted, removed or changed. */
  const mutate = (v: unknown, depth: number): unknown => {
    if (r() < 0.5) return structuredClone(v);
    if (Array.isArray(v)) {
      const out = v.map((x) => mutate(x, depth + 1));
      if (r() < 0.3) out.splice(Math.floor(r() * (out.length + 1)), 0, value(depth + 1));
      if (r() < 0.3 && out.length) out.splice(Math.floor(r() * out.length), 1 + Math.floor(r() * 2));
      return out;
    }
    if (v && typeof v === "object") {
      let keys = Object.keys(v);
      if (r() < 0.2) keys = keys.reverse();
      const o: Record<string, unknown> = {};
      for (const key of keys) if (r() > 0.15)
        Object.defineProperty(o, key, { value: mutate((v as Record<string, unknown>)[key], depth + 1), enumerable: true, writable: true, configurable: true });
      if (r() < 0.3) Object.defineProperty(o, pick(KEYS), { value: value(depth + 1), enumerable: true, writable: true, configurable: true });
      return o;
    }
    return r() < 0.5 ? v : value(depth);
  };
  for (let i = 0; i < 5000; i++) {
    const a = { frame: value(0) }, b = mutate(a, 0) as { frame: unknown };
    const bJson = JSON.stringify(b);
    const step = JSON.parse(JSON.stringify(stepTo(b as unknown as Frame, a as unknown as Frame)));
    const back = restoreFrame(JSON.parse(bJson), step);
    assert.equal(JSON.stringify(back), JSON.stringify(a), `case ${i}`);
    assert.equal(JSON.stringify(b), bJson, "restoring leaves its neighbour alone");
  }
});

function table(db: Database = testDb()) {
  const deck = newDeck(db), other = newDeck(db, "paper", "Opponent");
  add(db, deck, "id-atraxa", { role: "commander" });
  add(db, deck, "id-forest", { quantity: 30 });
  add(db, deck, "id-solring", { quantity: 1 });
  add(db, other, "id-forest", { quantity: 10 });
  add(db, other, "id-teferi", { role: "commander" });
  return { db, deck, other, view: startPlaytest(db, OWNER, deck, { mode: "commander" }) };
}

/**
 * Plays seeded random actions while keeping its own history as whole frames,
 * the way every build before history steps did: an action pushes the frame
 * before it (stamping every earlier game when it starts a new one) and clears
 * redo, undo and redo move whole frames between the stacks. After every
 * action the stored table, read back, must hold exactly those frames.
 */
function play(t: ReturnType<typeof table>, seed: number, count: number, endUndos = 0) {
  const r = rng(seed);
  const pick = <T>(xs: readonly T[]): T => xs[Math.floor(r() * xs.length)]!;
  let past: string[] = [], future: string[] = [];
  let view = t.view;
  // Frames as a reread gives them: a write's own reply may order keys otherwise.
  const reread = () => { const s = getPlaytest(t.db, OWNER, t.deck)!.session; return { frame: s.frame, ...framesOf(s) }; };
  let current = JSON.stringify(reread().frame);
  let undos = 0, trimmed = false, crossed = 0;
  for (let i = 0; i < count; i++) {
    const f = view.session.frame;
    const mine = (zone: "hand" | "battlefield" | "library") => f.zones[zone];
    let action: PlaytestAction | { ui: object };
    if (undos > 0 || i >= count - endUndos) { undos = Math.max(0, undos - 1); action = { type: "undo" }; }
    else {
      const k = r();
      if (k < 0.05) { undos = Math.floor(r() * 6); action = { type: "undo" }; }
      else if (k < 0.16) action = { type: "redo" };
      else if (k < 0.18) action = { type: "new-game" };
      else if (k < 0.2) action = { type: "opponents", count: pick([0, 1, 2]) };
      else if (k < 0.22) action = { type: "seat-deck", seat: 1, deck_id: pick([t.other, null]) };
      else if (k < 0.3) action = r() < 0.2 ? { type: "mulligan" } : { type: "keep", seat: pick([0, 0, 1, 2]) };
      else if (k < 0.33) action = { type: "draw", count: pick([1, 2]) };
      else if (k < 0.45 && mine("hand").length) action = { type: "move", ids: [pick(mine("hand"))], zone: "battlefield" };
      else if (k < 0.5 && mine("battlefield").length) action = { type: "move", ids: [pick(mine("battlefield"))], zone: pick(["graveyard", "exile", "hand"] as const) };
      else if (k < 0.58 && mine("battlefield").length) action = { type: "tap", ids: [pick(mine("battlefield"))], tapped: r() < 0.5 };
      else if (k < 0.62 && mine("battlefield").length) action = { type: "counter", id: pick(mine("battlefield")), name: pick(["+1/+1", "Charge"]), delta: pick([1, -1, 2]) };
      else if (k < 0.66) action = { type: "token", oracle_id: "id-solring" };
      else if (k < 0.7) action = { type: "life", value: Math.floor(r() * 60) };
      else if (k < 0.73) action = { type: "shuffle" };
      else if (k < 0.8) action = { type: "next-turn" };
      else if (k < 0.83) action = { type: "day-night", value: pick(["day", "night"] as const) };
      else if (k < 0.86) action = { ui: { selected: mine("battlefield").slice(0, 1) } };
      else action = { type: "draw", count: 1 };
    }
    const input = { session_id: view.session.id, expected_version: view.session.version };
    const before = view;
    try {
      view = "ui" in action
        ? savePlaytestUi(t.db, OWNER, t.deck, { ...input, ui: action.ui })
        : changePlaytest(t.db, OWNER, t.deck, { ...input, action });
    } catch (error) {
      if (!(error instanceof ServiceError) || error.status === 422) throw error;
      undos = 0;
      continue;
    }
    if ("ui" in action) {
      // A view setting is not a table change.
    } else if (action.type === "undo" || action.type === "redo") {
      const [from, to] = action.type === "undo" ? [past, future] : [future, past];
      to.push(current);
      const next = from.pop()!;
      // Undo or redo across a new game: the frames' games differ.
      if (JSON.parse(next).game?.step !== JSON.parse(current).game?.step) crossed++;
      current = next;
    } else if (view.session.version !== before.session.version) {
      const frames = [...past, current];
      past = action.type === "new-game"
        ? frames.map((json) => {
          const old = JSON.parse(json);
          old.game ??= { step: 0, deck_revision: before.session.deck_revision };
          return JSON.stringify(old);
        })
        : frames;
      if (past.length > 100) { past.shift(); trimmed = true; }
      future = [];
    }
    const stored = reread();
    if (!("ui" in action) && action.type !== "undo" && action.type !== "redo") current = JSON.stringify(stored.frame);
    assert.equal(JSON.stringify(stored.frame), current, `${i} ${"ui" in action ? "ui" : action.type} restores the exact frame`);
    assert.deepEqual(stored.past.map((x) => JSON.stringify(x)), past, `${i} past`);
    assert.deepEqual(stored.future.map((x) => JSON.stringify(x)), future, `${i} future`);
  }
  return { current, past, future, trimmed, crossed };
}

test("undo and redo restore exactly the frames whole-frame history kept, across new games and the hundred-frame trim", () => {
  for (const seed of [1, 2, 3]) {
    const t = table();
    const { trimmed, crossed } = play(t, seed, 400);
    assert.ok(trimmed && crossed > 0, `seed ${seed} trims its history (${trimmed}) and crosses games (${crossed})`);
  }
});

test("a history step that does not restore is caught where it would be restored, never misread or a server error", () => {
  const t = table();
  const act = (action: PlaytestAction) => {
    const v = getPlaytest(t.db, OWNER, t.deck)!;
    return changePlaytest(t.db, OWNER, t.deck, { session_id: v.session.id, expected_version: v.session.version, action }, "lean");
  };
  act({ type: "keep" });
  act({ type: "draw", count: 1 });
  act({ type: "draw", count: 1 });
  act({ type: "undo" }); // a past and a future
  const row = () => (t.db.prepare("SELECT payload_json FROM playtest_sessions WHERE deck_id = ?").get(t.deck) as { payload_json: string }).payload_json;
  const breakStep = (list: "past" | "future") => {
    const stored = JSON.parse(row());
    stored[list][0] = { s: [9999, 1, []] };
    t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run(JSON.stringify(stored), t.deck);
    return stored as { id: string; version: number };
  };
  const unreadable = (f: () => unknown) => assert.throws(f, (e) => e instanceof ServiceError && e.status === 422);
  const cold = () => (readPlaytest(t.db, OWNER, t.deck) as { playtest: PlaytestView | null }).playtest;
  // A bad redo step: a cold read and a held reread answer without restoring
  // it, redo is refused, and an ordinary action discards it.
  const s = breakStep("future");
  assert.equal(cold()?.session.future.length, 1);
  assert.deepEqual(readPlaytest(t.db, OWNER, t.deck, `${s.id}:${s.version}`), { playtest_held: { id: s.id, version: s.version } });
  unreadable(() => act({ type: "redo" }));
  act({ type: "draw", count: 1 });
  assert.equal(getPlaytest(t.db, OWNER, t.deck)!.session.future.length, 0);
  // A bad undo step: reads answer, undo is refused, and replacing the table
  // checks every frame and keeps the bytes.
  breakStep("past");
  assert.ok(cold());
  unreadable(() => { for (let i = 0; i < 4; i++) act({ type: "undo" }); });
  const bytes = row(), v = getPlaytest(t.db, OWNER, t.deck)!.session;
  startPlaytest(t.db, OWNER, t.deck, { mode: "commander", replace: true, session_id: v.id, expected_version: v.version });
  assert.deepEqual(t.db.prepare("SELECT payload_json FROM playtest_unreadable WHERE deck_id = ?").all(t.deck).map((r) => (r as { payload_json: string }).payload_json), [bytes]);
});

test("a held reread of a row that is not JSON answers as an unreadable table", () => {
  const t = table();
  const s = t.view.session;
  t.db.prepare("UPDATE playtest_sessions SET payload_json = ? WHERE deck_id = ?").run("{not json", t.deck);
  assert.throws(() => readPlaytest(t.db, OWNER, t.deck, `${s.id}:${s.version}`), (e) => e instanceof ServiceError && e.status === 422);
});
