import { test } from "node:test";
import assert from "node:assert/strict";
import type { PlaytestUiPatch, PlaytestView } from "../web/src/api/client.ts";
import { PlaytestSync, type SyncIO } from "../web/src/features/playtest/playtestSync.ts";
import { isStale, mergeUi, tableUi } from "../web/src/features/playtest/uiSync.ts";

type Ui = PlaytestView["session"]["ui"];
const blank = (): Ui => ({ selected: [], pinned: null, viewer: null, draft: { text: "", oracle_id: null, request_id: crypto.randomUUID() } });

/** The saved table both tabs share: version-checked UI saves, as the backend's savePlaytestUi. */
class Server {
  version = 10;
  ui = blank();
  view(): PlaytestView {
    return { session: { id: "s", version: this.version, ui: structuredClone(this.ui), deck_revision: 1, cards: {},
      frame: { objects: { c1: {}, c2: {} } } } } as unknown as PlaytestView;
  }
  saveUi(version: number, patch: PlaytestUiPatch) {
    if (version !== this.version) throw new Error("This table changed in another tab");
    this.ui = { ...this.ui, ...structuredClone(patch) } as Ui;
    this.version++;
    return this.view();
  }
  act(version: number) {
    if (version !== this.version) throw new Error("This table changed in another tab");
    this.version++;
    return this.view();
  }
}

/** Every request waits until the test serves it (the server applies it) and
 * delivers its response, separately, so any interleaving can be replayed. */
function harness(server: Server) {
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
    get: () => call("get", () => ({ playtest: server.view() })),
    saveUi: (_id, version, patch) => call("saveUi", () => ({ playtest: server.saveUi(version, patch) }), patch),
    act: (_id, version, action) => call("act", () => ({ playtest: server.act(version) }), action),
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

async function opened(server: Server) {
  const h = harness(server);
  const tab = new PlaytestSync(1, h.io);
  tab.mount();
  await h.respond("get");
  assert.equal(tab.state.view?.session.version, server.version);
  return { tab, ...h };
}

test("a tab never writes back a draft it did not change over another tab's note", async () => {
  const server = new Server();
  const { tab, respond, tick } = await opened(server);
  // Tab A selects; its save waits on the debounce.
  tab.editUi({ selected: ["c1"] });
  // Tab B saves a note meanwhile, and A rereads it from the change stream.
  server.saveUi(server.version, { draft: { text: "B's note", oracle_id: null, request_id: crypto.randomUUID() } });
  void tab.reload();
  await respond("get");
  assert.equal(tab.state.ui.draft.text, "B's note");
  assert.deepEqual(tab.state.ui.selected, ["c1"]);
  // A's save sends its selection only.
  await tick();
  const save = await respond("saveUi");
  assert.deepEqual(Object.keys(save.body as object), ["selected"]);
  assert.equal(server.ui.draft.text, "B's note");
  assert.deepEqual(server.ui.selected, ["c1"]);
});

test("a selection stays local until its own save is acknowledged, then ends where the server does", async () => {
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

test("a delayed acknowledgement never moves the held version back", async () => {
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

test("rereads merge per field and never go back; the open viewer is never saved UI", () => {
  const at = (version: number, id = "s") => ({ id, version });
  assert.equal(isStale(at(6), at(5)), true);
  assert.equal(isStale(at(5), at(5)), false);
  assert.equal(isStale(null, at(1)), false);
  assert.equal(isStale(at(9), at(1, "t")), false);
  const local = { selected: ["a", "gone"], pinned: "gone", draft: { text: "mine", oracle_id: null, request_id: "r" } };
  const saved = { selected: ["b"], pinned: "b", draft: { text: "theirs", oracle_id: null, request_id: "q" } };
  assert.deepEqual(mergeUi(local, saved, (f) => f === "selected", { a: {}, b: {} }),
    { selected: ["a"], pinned: "b", draft: saved.draft });
  assert.equal("viewer" in tableUi({ ...local, viewer: "graveyard" }), false);
});

test("a failed table action is never retried: Reload settles whether it landed, and only UI fields retry", async () => {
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
