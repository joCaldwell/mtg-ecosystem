import { test } from "node:test";
import assert from "node:assert/strict";
import type { LeanPlaytest, PlaytestAction, PlaytestReply, PlaytestUiPatch, PlaytestView } from "../web/src/api/client.ts";
import { PlaytestSync, type SyncIO } from "../web/src/features/playtest/playtestSync.ts";

type Ui = PlaytestView["session"]["ui"];
const blank = (): Ui => ({ selected: [], pinned: null, viewer: null, draft: { text: "", oracle_id: null, request_id: crypto.randomUUID() } });

/** The saved table both tabs share: version-checked UI saves, as the backend's savePlaytestUi. */
class Server {
  version = 10;
  ui = blank();
  /** The cards moved, in order: the table's whole state here. */
  moved: string[] = [];
  view(): PlaytestView {
    return { session: { id: "s", version: this.version, ui: structuredClone(this.ui), deck_revision: 1, cards: {}, past: [], future: [], log: [],
      frame: { objects: { c1: {}, c2: {} }, moved: [...this.moved] } } } as unknown as PlaytestView;
  }
  saveUi(version: number, patch: PlaytestUiPatch) {
    if (version !== this.version) throw new Error("This table changed in another tab");
    this.ui = { ...this.ui, ...structuredClone(patch) } as Ui;
    this.version++;
    return this.view();
  }
  act(version: number, action: PlaytestAction) {
    if (version !== this.version) throw new Error("This table changed in another tab");
    if (action.type === "move") {
      if (action.ids.includes("gone")) throw new Error("This object is no longer on the table");
      this.moved.push(...action.ids);
    }
    this.version++;
    return this.view();
  }
}
/** The server's own step for a move, as the shared reducer predicts; a
 * shuffle only the server can work out. */
function predictMove(held: PlaytestView, action: PlaytestAction): PlaytestView | null {
  if (action.type !== "move") return null;
  const frame = held.session.frame as unknown as { moved: string[] };
  return { ...held, session: { ...held.session, version: held.session.version + 1,
    frame: { ...held.session.frame, moved: [...frame.moved, ...action.ids] } } } as unknown as PlaytestView;
}
const moved = (view: PlaytestView | null) => (view?.session.frame as unknown as { moved: string[] }).moved;

/** How the server answers writes: lean (the change from the table the write
 * was sent against) or whole, when only the whole table says it exactly.
 * Each harness test runs both ways. */
let replies: "lean" | "full" = "lean";
const both = (name: string, run: () => Promise<void>) => {
  for (const mode of ["lean", "full"] as const) test(`${name} (${mode} replies)`, () => { replies = mode; return run(); });
};
/** A stand-in lean reply: the base it was sent against and the saved table. */
type Lean = { base: { id: string; version: number }; whole: PlaytestView };
const answer = (version: number, saved: PlaytestView): PlaytestReply => replies === "full" ? { playtest: saved }
  : { playtest_lean: { base: { id: "s", version }, whole: saved } as unknown as LeanPlaytest };
const expand: SyncIO["expand"] = (held, reply) => {
  const lean = reply as unknown as Lean;
  if (held.session.id !== lean.base.id || held.session.version !== lean.base.version) throw new Error("another table");
  return lean.whole;
};

/** Every request waits until the test serves it (the server applies it) and
 * delivers its response, separately, so any interleaving can be replayed. */
function harness(server: Server, predict: SyncIO["predict"] = () => null, expandReply: SyncIO["expand"] = expand) {
  interface Call { kind: string; body?: unknown; commit(): void; deliver(): void; lose(): void; committed: boolean }
  const calls: Call[] = [];
  const timers: (() => void)[] = [];
  const call = <T>(kind: string, run: () => T, body?: unknown) => new Promise<T>((resolve, reject) => {
    let outcome: { ok: T } | { err: unknown } | null = null;
    const entry: Call = { kind, body, committed: false,
      commit() { entry.committed = true; try { outcome = { ok: run() }; } catch (err) { outcome = { err }; } },
      deliver() { calls.splice(calls.indexOf(entry), 1); if (outcome && "ok" in outcome) resolve(outcome.ok); else reject(outcome?.err); },
      lose() { calls.splice(calls.indexOf(entry), 1); reject(new Error("The connection dropped")); } };
    calls.push(entry);
  });
  const io: SyncIO = {
    get: (held) => call("get", () => replies === "lean" && held?.id === "s" && held.version === server.version
      ? { playtest_held: held } : { playtest: server.view() }, held),
    saveUi: (_id, version, patch) => call("saveUi", () => answer(version, server.saveUi(version, patch)), patch),
    act: (_id, version, action) => call("act", () => answer(version, server.act(version, action)), action),
    predict,
    expand: expandReply,
    start: () => { throw new Error("unused"); },
    observe: () => { throw new Error("unused"); },
    scratch: { read: () => null, write: () => {}, remove: () => {} },
    uuid: () => crypto.randomUUID(),
    later: (run) => { timers.push(run); return timers.length; },
    cancel: (handle) => { timers[(handle as number) - 1] = () => {}; },
  };
  const settle = async () => { for (let i = 0; i < 20; i++) await new Promise((r) => setImmediate(r)); };
  const find = (kind: string) => {
    const found = calls.find((c) => c.kind === kind && !c.committed) ?? calls.find((c) => c.kind === kind);
    assert.ok(found, `a ${kind} request is waiting`);
    return found;
  };
  return {
    io, settle,
    /** The server applies the next waiting request of this kind; its response is held. */
    commit: async (kind: string) => { await settle(); const c = find(kind); c.commit(); return c; },
    respond: async (kind: string) => { await settle(); const c = find(kind); if (!c.committed) c.commit(); c.deliver(); await settle(); return c; },
    /** The response never arrives, whether or not the server applied it. */
    lose: async (kind: string, applied: boolean) => { await settle(); const c = find(kind); if (applied) c.commit(); c.lose(); await settle(); },
    waiting: (kind: string) => calls.filter((c) => c.kind === kind).length,
    /** The save debounce elapses. */
    tick: async () => { const run = timers.splice(0); for (const t of run) t(); await settle(); },
  };
}

async function opened(server: Server, predict?: SyncIO["predict"], expandReply?: SyncIO["expand"]) {
  const h = harness(server, predict, expandReply);
  const tab = new PlaytestSync(1, h.io);
  tab.mount();
  await h.respond("get");
  assert.equal(tab.state.view?.session.version, server.version);
  return { tab, ...h };
}
both("a selection stays local until its own save is acknowledged, then ends where the server does", async () => {
  const server = new Server();
  const { tab, respond, tick, commit, waiting } = await opened(server);
  // A reread starts; then A selects and its save goes out at version 10.
  void tab.reload();
  await commit("get").then(() => {});
  tab.editUi({ selected: ["c1"] });
  await tick();
  assert.equal(waiting("saveUi"), 1);
  // Tab B selects another card first (version 11); A's reread, served before
  // that, lands while A's save is in flight: A's selection stays.
  await respond("get");
  assert.deepEqual(tab.state.ui.selected, ["c1"]);
  server.saveUi(server.version, { selected: ["c2"] });
  // A's save hits the newer table and fails; B's save reaches A as a reread,
  // and A sends its still unacknowledged selection again.
  await respond("saveUi");
  assert.equal(tab.state.status, "failed");
  void tab.reload();
  await respond("get");
  assert.deepEqual(tab.state.ui.selected, ["c1"]);
  await respond("saveUi");
  assert.equal(tab.state.status, "saved");
  assert.deepEqual(server.ui.selected, ["c1"]);
  assert.deepEqual(tab.state.ui.selected, server.ui.selected);
  assert.equal(tab.state.view?.session.version, server.version);
  // Once acknowledged, B's next selection is taken.
  server.saveUi(server.version, { selected: ["c2"] });
  void tab.reload();
  await respond("get");
  assert.deepEqual(tab.state.ui.selected, ["c2"]);
});

both("a delayed acknowledgement never moves the held version back", async () => {
  const server = new Server();
  const { tab, respond, tick, commit } = await opened(server);
  // A reread is under way when A's save commits as version 11, its response held.
  void tab.reload();
  await new Promise((r) => setImmediate(r));
  tab.editUi({ selected: ["c1"] });
  await tick();
  const ack = await commit("saveUi");
  // Tab B saves (version 12); the reread serves it before A's acknowledgement arrives.
  server.saveUi(server.version, { pinned: "c2" });
  await respond("get");
  assert.equal(tab.state.view?.session.version, 12);
  ack.deliver();
  await new Promise((r) => setImmediate(r));
  assert.equal(tab.state.view?.session.version, 12);
  // The next save goes out against version 12 and lands.
  tab.editUi({ pinned: "c1" });
  await tick();
  await respond("saveUi");
  assert.equal(tab.state.status, "saved");
  assert.equal(server.version, 13);
  assert.equal(server.ui.pinned, "c1");
  assert.deepEqual(server.ui.selected, ["c1"]);
});
both("a failed table action is never retried: Reload settles whether it landed, and only UI fields retry", async () => {
  for (const applied of [true, false]) {
    const server = new Server();
    const { tab, respond, lose, waiting, tick } = await opened(server);
    const done = tab.act({ type: "draw", count: 1 });
    await lose("act", applied);
    assert.equal(await done, null);
    assert.deepEqual([tab.state.status, tab.state.failure], ["failed", "action"]);
    // Retry rereads rather than sending the action again.
    void tab.retrySave();
    assert.equal(waiting("act"), 0);
    await respond("get");
    assert.deepEqual([tab.state.error, tab.state.failure, tab.state.landed], [null, null, applied]);
    // A failed UI save is retried as a write.
    tab.editUi({ selected: ["c1"] });
    await tick();
    await lose("saveUi", false);
    assert.equal(tab.state.failure, "ui");
    void tab.retrySave();
    await respond("saveUi");
    assert.deepEqual([tab.state.status, server.ui.selected], ["saved", ["c1"]]);
  }
});
both("a reread that overtakes an action's answer never shows the action twice", async () => {
  const server = new Server();
  const { tab, commit, respond } = await opened(server, predictMove);
  // The reread waits for an idle queue; the move is queued just after it.
  void tab.reload();
  const done = tab.act({ type: "move", ids: ["c2"], zone: "graveyard" });
  await commit("act");
  await respond("get");
  assert.deepEqual(moved(tab.state.view), ["c2"], "the reread already holds the move");
  await respond("act");
  assert.deepEqual(moved((await done)!), ["c2"]);
  assert.deepEqual(moved(tab.state.view), ["c2"]);
  // A reread served before the next selection must not report that it failed.
  void tab.reload();
  await commit("get");
  const selection = tab.act({ type: "bottom", ids: ["c1"] });
  await commit("act");
  await respond("get");
  await respond("act");
  await selection;
  assert.equal(tab.state.landed, null);
});
