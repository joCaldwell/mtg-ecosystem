import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import ts from "typescript";

import * as admission from "../web/src/hosted/admission.ts";
import * as statusWords from "../web/src/hosted/status.ts";
import { matchGame, matchScore } from "../shared/match.ts";
import { opened, openGame, REPORT_NOTE_MAX } from "../shared/open-game.ts";

// Execute the actual component/effect with deterministic hooks and deferred API
// responses. These are UI races, not native rules or gameplay acceptance.
const compile = (file: string) => ts.transpileModule(readFileSync(new URL(file, import.meta.url), "utf8"),
  { compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 } }).outputText;
const code = compile("../web/src/hosted/LiveGamePage.tsx");
const launchCode = compile("../web/src/hosted/GameLaunch.tsx");
const gameId = "a".repeat(32);
function deferred() {
  let resolve!: (value: unknown) => void, reject!: (error: unknown) => void;
  const promise = new Promise((done, fail) => { resolve = done; reject = fail; });
  return { promise, resolve, reject };
}
async function flush() { for (let i = 0; i < 25; i++) await Promise.resolve(); }
interface Element { type: string; props: Record<string, any> }
function elements(value: any): Element[] {
  if (Array.isArray(value)) return value.flatMap(elements);
  return value?.props ? [value, ...elements(value.props.children)] : [];
}
function text(value: any): string {
  if (Array.isArray(value)) return value.map(text).join(" ");
  return value?.props ? text(value.props.children) : typeof value === "string" ? value : "";
}
const useBackToPlay = (lobby?: string) => ({ label: "Back", href: lobby ? `/play/lobbies/${lobby}#back` : "/play", go() {} });
const ui = { ...Object.fromEntries(["Button", "ConfirmDialog", "ErrorLine", "ErrorPanel", "Loading"].map(key => [key, key])), useErrorToast: () => () => {} };

function rig(boot = true, final: unknown = null, host: Record<string, unknown> = {}) {
  const forgotten: string[] = [];
  const slots: any[] = [], reads: ReturnType<typeof deferred>[] = [], grants: ReturnType<typeof deferred>[] = [];
  const timers = new Map<number, { at: number; run: () => void }>();
  type Cleanup = () => void;
  const effects = new Map<number, { deps: unknown[]; cleanup?: Cleanup }>();
  const pending = new Map<number, () => Cleanup | void>();
  const budget: ("start" | "release")[] = [];
  let cursor = 0, now = 0, nextTimer = 0;
  const startRequestBudget = () => {
    budget.push("start");
    return () => { budget.push("release"); };
  };
  class ApiError extends Error {
    status: number;
    constructor(status: number) { super("Fixture API error"); this.status = status; }
  }
  const jsx = (type: string, props: Record<string, any>) => ({ type, props });
  const hooks = {
    Suspense: "Suspense",
    useState(initial: unknown) {
      const slot = cursor++;
      if (!(slot in slots)) slots[slot] = initial;
      return [slots[slot], (next: any) => { slots[slot] = typeof next === "function" ? next(slots[slot]) : next; }];
    },
    useMemo(make: () => unknown, deps: unknown[]) {
      const slot = cursor++, was = slots[slot];
      if (!was || deps.some((value, i) => !Object.is(value, was.deps[i]))) slots[slot] = { deps, value: make() };
      return slots[slot].value;
    },
    useRef(initial: unknown) {
      const slot = cursor++;
      if (!(slot in slots)) slots[slot] = { current: initial };
      return slots[slot];
    },
    useEffect(effect: () => Cleanup | void, deps: unknown[]) {
      const slot = cursor++;
      const previous = effects.get(slot);
      if (!previous || deps.length !== previous.deps.length || deps.some((value, index) => !Object.is(value, previous.deps[index]))) {
        effects.set(slot, { ...previous, deps });
        pending.set(slot, effect);
      }
    },
  };
  const flushEffects = () => {
    for (const [slot, effect] of pending) {
      const state = effects.get(slot)!;
      state.cleanup?.();
      const cleanup = effect();
      if (cleanup) state.cleanup = cleanup;
      else delete state.cleanup;
    }
    pending.clear();
  };
  const exported: Record<string, any> = {};
  const context = vm.createContext({
    exports: exported, AbortController, File, TextEncoder,
    setTimeout(run: () => void, ms: number) { const id = ++nextTimer; timers.set(id, { at: now + ms, run }); return id; },
    clearTimeout(id: number) { timers.delete(id); },
    require(name: string) {
      if (name === "react") return hooks;
      if (name === "./LiveGamePage.module.css" || name === "./GameLaunch.module.css") return { default: {} };
      if (name === "./admission.ts") return admission;
      if (name === "./status.ts") return statusWords;
      if (name === "@mtg-ecosystem/deck-builder/formats") return { formatOf: () => ({ life: 40 }) };
      if (name === "../../../shared/match.ts") return { matchGame, matchScore };
      if (name === "../../../shared/open-game.ts") return { opened, openGame, REPORT_NOTE_MAX };
      if (name === "react/jsx-runtime") return { jsx, jsxs: jsx };
      if (name === "../app/session.ts") return { GameSession: "GameSession", LiveTableShell: "LiveTableShell", nameSeats: () => {}, setTable: () => {}, ReportForm: "ReportForm", useReport: () => ({ form: null }), FinalGameTable: "FinalGameTable",
        unpackReplay: (raw: any) => raw?.recording ? raw : null,
        loadFinalGame: () => final, keepFinal: () => {}, forgetFinalGame: (id: string) => forgotten.push(id) };
      if (name === "../../api/client.ts") return { ApiError, api: {
        getGame() { const d = deferred(); reads.push(d); return d.promise; },
        humanGameSeat() { const d = deferred(); grants.push(d); return d.promise; },
      } };
      if (name === "../../app/routes.ts") return { href: () => "/play" };
      if (name === "../../ui/index.ts") return Object.fromEntries(["Button", "ErrorLine", "ErrorPanel", "Loading"].map(key => [key, key]));
      throw new Error(`Unexpected component import: ${name}`);
    },
  });
  const render = () => {
    cursor = 0;
    const view = exported.LiveGamePage({ gameId, TableAppearance: "TableAppearance", host: {
      api: { getGame() { const d = deferred(); reads.push(d); return d.promise; }, humanGameSeat() { const d = deferred(); grants.push(d); return d.promise; }, endGame: host.endGame, leaveGame: host.leaveGame, say: host.say, getReplay: host.getReplay, resumeGame: host.resumeGame }, ApiError,
      useBackToPlay, navigateRecap: () => {}, startRequestBudget, ui, ...host,
    } });
    flushEffects(); return view;
  };
  if (boot) { new vm.Script(code).runInContext(context); render(); }
  return { reads, grants, render, ApiError, budget, forgotten, context, exported, flushEffects, resetCursor: () => { cursor = 0; },
    status(state: string, outcome: unknown = null) { return { game: { id: gameId, viewer: 0, owner: true, shared: false, seats: [], deck: { deck_id: 7 }, state, outcome, pause: state === "paused" ? "human_timeout" : null } }; },
    nextPoll() {
      const entry = [...timers].sort((a, b) => a[1].at - b[1].at)[0];
      assert.ok(entry, "Expected a scheduled status read");
      timers.delete(entry[0]); now = entry[1].at; entry[1].run();
    },
    stop() {
      for (const state of effects.values()) {
        state.cleanup?.();
        delete state.cleanup;
      }
    }, timers,
  };
}
test("account denial fences a late successful grant and exposes no game session", async () => {
  const r = rig();
  try {
    r.reads[0]!.reject(new r.ApiError(404)); await flush();
    r.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); await flush();
    const view = r.render();
    assert.equal(elements(view).some(node => node.type === "GameSession"), false);
    assert.equal(elements(elements(view).find(node => node.type === "LiveTableShell")?.props.body).some(node => node.type === "ErrorPanel"), true);
    assert.equal(r.timers.size, 0);
  } finally { r.stop(); }
});

test("durable outcomes disable only commands; transport failure does not invent an outcome", async () => {
  const r = rig();
  try {
    r.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); await flush();
    assert.equal(elements(r.render()).some(node => node.type === "GameSession"), false, "The table waits to know whose seat it is");
    r.reads[0]!.resolve(r.status("active")); await flush();
    const active = elements(r.render());
    assert.equal(active.find(node => node.type === "TableAppearance")?.props.deckId, 7);
    const originalFile = active.find(node => node.type === "GameSession")!.props.bootstrapFile;
    r.nextPoll(); r.reads[1]!.reject(new Error("network")); await flush();
    assert.equal(elements(r.render()).find(node => node.type === "GameSession")?.props.over, false);
    r.nextPoll(); r.reads[2]!.resolve(r.status("completed", { kind: "win", winner: 0 })); await flush();
    const view = r.render(), session = elements(view).find(node => node.type === "GameSession")!;
    assert.equal(elements(view).some(node => node.props.role === "status"), false, "Only the table announces the result after playback");
    assert.equal(session.props.stopped, "You win");
    assert.equal(session.props.bootstrapFile, originalFile, "Result updates preserve the independent session/journal lifetime");
    assert.equal(r.timers.size, 0);
  } finally { r.stop(); }
});
test("a new game its server is not ready for opens by itself; a server that keeps refusing its seat is not called a lost connection", async () => {
  const r = rig(), waiting = r.status("paused");
  Object.assign(waiting.game, { pause: "native_unavailable", starting: true });
  try {
    r.reads[0]!.resolve(waiting); r.grants[0]!.reject(new r.ApiError(503)); await flush();
    assert.equal(elements(r.render()).find(node => node.type === "LiveTableShell")?.props.status, "Waiting for the game server");
    for (let ask = 1; ask <= 12; ask++) {
      assert.equal(elements(r.render()).some(node => node.type === "ErrorPanel"), false);
      r.nextPoll(); r.reads[ask]!.resolve(r.status("active")); await flush();
      r.grants[ask]!.reject(new r.ApiError(503)); await flush();
    }
    assert.match(text(elements(r.render()).find(node => node.type === "LiveTableShell")?.props.body), /game server isn’t answering/);
  } finally { r.stop(); }
});
test("switching the rules off opens the playtest only once the game has ended; a game from decks has no such way", async () => {
  const went: number[] = [], saved: number[] = [], ends: ReturnType<typeof deferred>[] = [];
  const r = rig(true, null, { onRecap: () => {}, saveReplay: async () => true, endGame() { const d = deferred(); ends.push(d); return d.promise; }, navigatePlaytest: (id: number) => went.push(id), keepBoard: { Dialog: "KeepBoard" } });
  const find = (type: string) => elements(r.render()).find(node => node.type === type);
  const read = async (state: string, from_board = true, pause: string | null = null) => { const { game } = r.status(state); r.reads.at(-1)!.resolve({ game: { ...game, from_board, pause } }); await flush(); };
  const keep = () => elements(r.render()).find(node => node.type === "Button" && /keep this board/.test(text(node)));
  try {
    r.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); await read("active", false);
    assert.equal(find("GameSession")!.props.back.rulesOff, undefined);
    // Stopped by a rules error, a playtest's game alone also offers its last board.
    for (const [board, pause] of [[false, "rule_fault"], [true, "human_timeout"]] as const) { r.nextPoll(); await read("paused", board, pause); assert.equal(keep(), undefined); }
    r.nextPoll(); await read("paused", true, "rule_fault"); keep()!.props.onClick();
    assert.equal(find("KeepBoard")!.props.deckId, 7);
    r.nextPoll(); await read("active");
    find("GameSession")!.props.back.rulesOff();
    find("ConfirmDialog")!.props.onConfirm(); ends[0]!.reject(new Error("network")); await flush();
    assert.match(text(find("ConfirmDialog")), /Couldn't end this game/);
    assert.deepEqual(went, []);
    find("GameSession")!.props.back.keep.current = async () => { saved.push(went.length); };
    find("ConfirmDialog")!.props.onConfirm(); ends[1]!.resolve(r.status("interrupted")); await flush();
    // What the tab saw is saved before the page goes.
    assert.deepEqual([went, saved], [[7], [0]]);
  } finally { r.stop(); }
});
test("keeping the board ends the game once the playtest has it: one already over counts as ended, any other failure is told", async () => {
  const went: number[] = [], saved: number[] = [], ends: ReturnType<typeof deferred>[] = [];
  const r = rig(true, null, { onRecap: () => {}, saveReplay: async () => true, endGame() { const d = deferred(); ends.push(d); return d.promise; }, navigatePlaytest: (id: number) => went.push(id), keepBoard: { Dialog: "KeepBoard" } });
  const find = (type: string) => elements(r.render()).find(node => node.type === type);
  try {
    r.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); const { game } = r.status("active");
    r.reads[0]!.resolve({ game: { ...game, from_board: true } }); await flush();
    const { back } = find("GameSession")!.props; back.keepBoard.ask();
    back.keep.current = async () => { saved.push(went.length); };
    const { props } = find("KeepBoard")!;
    assert.deepEqual([props.deckId, ends.length], [7, 0]);
    const failed = assert.rejects(props.end()); ends[0]!.reject(new Error("network")); await failed;
    const over = props.end(); ends[1]!.reject(new r.ApiError(409)); await over;
    props.onDone();
    assert.deepEqual([went, saved], [[7], [0]]);
  } finally { r.stop(); }
});
test("a reload of a finished game shows the final table this tab kept, read-only, until the tab leaves it", async () => {
  const r = rig(true, { read: { viewer: 0 }, cards: [] });
  r.reads[0]!.resolve(r.status("completed", { kind: "win", winner: 0 })); await flush();
  const view = r.render();
  assert.equal(elements(view).find(node => node.type === "FinalGameTable")?.props.stopped, "You win");
  r.stop(); assert.deepEqual(r.forgotten, [gameId]);
  // Reloaded before the whole replay was saved: the kept end stands over an older archive, and the seat reads on while the host answers.
  const early = rig(true, { read: { viewer: 0, outcome: "kept" }, cards: [] }, { getReplay: async () => ({ recording: {}, cards: [], read: { match_id: gameId, viewer: 0, outcome: null } }) });
  const over = (readable: boolean) => { const { game } = early.status("completed", { kind: "win", winner: 0 }); return { game: { ...game, ...(readable && { readable }) } }; };
  const shown = () => elements(early.render()).find(node => node.type === "FinalGameTable")?.props.final.read.outcome;
  try {
    early.reads[0]!.resolve(over(true)); await flush();
    assert.deepEqual([shown(), early.grants.length], ["kept", 1]);
    early.grants[0]!.reject(new Error("timeout")); await flush();
    early.nextPoll(); early.reads[1]!.resolve(over(false)); await flush(); early.render(); await flush();
    assert.equal(shown(), "kept");
  } finally { early.stop(); }
});
test("a guest of a shared game is told who is away and whose computer is offline, may leave, comes back to a seat passed for, and has their own recap", async () => {
  const left: string[] = [], said: unknown[] = [];
  const r = rig(true, null, { onRecap: () => {}, saveReplay: async () => true, onRename: () => {}, say: async (_id: string, body: unknown) => { said.push(body); return { sent: true }; }, leaveGame: async (id: string) => { left.push(id); return shared("interrupted", { pause: "person_gone", pause_seat: 1 }); } });
  const shared = (state: string, more: Record<string, unknown> = {}, online = true) => ({ game: { ...r.status(state).game, pause: null, viewer: 1, owner: false, shared: true,
    seats: [{ seat: 0, handle: "josh", online, outcome: null, waited_ms: 42_000 }, { seat: 1, handle: "maya", online: true, outcome: null },
      { seat: 2, handle: null, online: null, outcome: null }, { seat: 3, handle: "sam", online: true, outcome: "lost" }], ...more } });
  const find = (type: string) => elements(r.render()).find(node => node.type === type);
  try {
    r.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); r.reads[0]!.resolve(shared("active", { lobby_id: "friends" }, false)); await flush();
    const { viewer, company, back } = find("GameSession")!.props;
    assert.equal(back.href, "/play/lobbies/friends#back");
    assert.deepEqual([viewer, JSON.parse(JSON.stringify(company.people))], [1, [{ seat: 0, online: false, waited_ms: 42_000 }]]);
    assert.equal(await company.say("hello"), true);
    assert.equal(await company.nudge(), true);
    assert.deepEqual(JSON.parse(JSON.stringify(said)), [{ say: "hello" }, { say: "nudge" }]);
    for (const own of ["end", "rename", "report"]) assert.equal(back[own], undefined, own);
    assert.ok(back.recap && back.saveReplay);
    // Passed for meanwhile, this seat is taken back by itself; with the host gone, leaving would leave nobody.
    assert.match(back.leave.words, /A bot plays on/);
    const seats = shared("active").game.seats.map(seat => seat.seat === 0 ? { ...seat, gone: true, played_by: "bot", changes: 1 } : seat.seat === 1 ? { ...seat, played_by: "passive", changes: 1 } : seat);
    // Taken back in another tab, and the first try for the new bearer fails: the next read tries again.
    const elsewhere = { seats: shared("active").game.seats.map(seat => seat.seat === 1 ? { ...seat, changes: 2 } : seat) };
    r.nextPoll(); r.reads[1]!.resolve(shared("active", elsewhere)); await flush();
    r.grants[1]!.reject(new Error("offline")); await flush();
    r.nextPoll(); r.reads[2]!.resolve(shared("active", elsewhere)); await flush();
    r.grants[2]!.resolve({ deck_id: 7, bootstrap_file: "{\"other\":1}" }); await flush();
    r.nextPoll(); r.reads[3]!.resolve(shared("active", { seats })); await flush();
    r.grants[3]!.resolve({ deck_id: 7, bootstrap_file: "{\"new\":1}", back_from: "passive" }); await flush();
    const again = find("GameSession")!.props;
    assert.deepEqual([again.company.back.from, await again.bootstrapFile.text(), r.grants.length], ["passive", "{\"new\":1}", 4]);
    assert.match(again.back.leave.words, /ends without a result/);
    r.reads[4]!.resolve(shared("paused", { pause: "native_unavailable", absent_since: 1, starting: true })); await flush();
    assert.equal(typeof find("GameSession")!.props.company?.say, "function");
    assert.equal(find("GameSession")!.props.company?.nudge, undefined);
    assert.match(text(r.render()), /josh’s computer is offline/);
    const buttons = elements(r.render()).filter(node => node.type === "Button" && text(node) !== "Try again");
    assert.deepEqual(buttons.map(text), ["Leave game"]);
    let saves = 0; again.back.keep.current = async () => { saves++; };
    buttons[0]!.props.onClick(); find("ConfirmDialog")!.props.onConfirm(); await flush();
    assert.deepEqual([left, saves], [[gameId], 1]);
    assert.equal(find("GameSession")!.props.stopped, "Ended");
    assert.match(find("GameSession")!.props.endNote, /You left this game/);
  } finally { r.stop(); }
  // Their place taken away, they keep what they saw like whoever leaves.
  const gone = rig(true, null, { onRecap: () => {}, saveReplay: async () => true });
  try {
    gone.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); gone.reads[0]!.resolve(shared("active")); await flush();
    let saves = 0; elements(gone.render()).find(node => node.type === "GameSession")!.props.back.keep.current = async () => { saves++; };
    gone.nextPoll(); gone.reads[1]!.reject(new gone.ApiError(404)); await flush();
    assert.deepEqual([saves, elements(gone.render()).some(node => node.type === "GameSession")], [1, false]);
  } finally { gone.stop(); }
});
test("ended games without a table lead to recap or replay, and never jump before a replay loads or is saved", async () => {
  const recaps: unknown[] = [], replays: unknown[] = [];
  const baseHost = {
    navigateRecap: (id: string, opts: unknown) => recaps.push([id, opts]),
    navigateReplay: (id: string, cursor: string, opts: unknown) => replays.push([id, cursor, opts]),
  };
  // Completed solo waits for archived replay before going to recap; missing replay redirects replacing history.
  const rep = deferred();
  const c = rig(true, null, { ...baseHost, getReplay: () => rep.promise });
  try {
    c.reads[0]!.resolve(c.status("completed", { kind: "win", winner: 0 })); await flush();
    assert.equal(elements(c.render()).find(n => n.type === "LiveTableShell")?.props.status, "Opening game");
    assert.deepEqual(recaps, []);
    rep.resolve(null); await flush(); c.render();
    assert.deepEqual(JSON.parse(JSON.stringify(recaps)), [[gameId, { replace: true }]]);
  } finally { c.stop(); }
  // One whose host still answers is opened from its seat, to its end; the session gives up only once it doesn't.
  const l = rig(true, null, { ...baseHost, getReplay: async () => { assert.ok(shut, "The seat comes first"); return null; } });
  let shut = false;
  try {
    const over = () => ({ game: { ...l.status("completed", { kind: "win", winner: 0 }).game, readable: true } });
    const session = () => elements(l.render()).find(n => n.type === "GameSession")?.props;
    recaps.length = 0;
    l.reads[0]!.resolve(over()); await flush();
    l.grants[0]!.reject(new Error("timeout")); await flush();
    assert.equal(session(), undefined);
    l.nextPoll(); l.reads[1]!.resolve(over()); await flush();
    l.grants[1]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); await flush();
    assert.deepEqual([session()?.over, session()?.readable, recaps.length], [true, true, 0]);
    // Deleted since, as a practice game soon is: the table stays, and nothing asks any more.
    l.nextPoll(); l.reads[2]!.reject(new l.ApiError(404)); await flush();
    assert.deepEqual([session()?.readable, session()?.result.winner, l.timers.size], [false, 0, 0]);
    // Another tab held the seat to the end: this one goes on to the recap.
    shut = true; session()!.onShutOut(); l.render(); await flush(); l.render();
    assert.equal(recaps.length, 1);
  } finally { l.stop(); }
  // Ending your own solo game saves its replay, then goes to recap, also when the save hangs; practice goes to replay.
  for (const save of ["lands", "hangs"]) {
    const upload = deferred(), end = rig(true, null, { ...baseHost, onRecap: () => {}, saveReplay: () => upload.promise, endGame: async () => end.status("interrupted") });
    try {
      recaps.length = 0;
      end.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{}" }); end.reads[0]!.resolve(end.status("active")); await flush();
      const { back } = elements(end.render()).find(n => n.type === "GameSession")!.props;
      back.keep.current = () => back.saveReplay(() => null); back.end();
      end.timers.clear();
      elements(end.render()).find(n => n.type === "ConfirmDialog")!.props.onConfirm(); await flush();
      assert.deepEqual(recaps, []);
      if (save === "lands") upload.resolve(true); else end.nextPoll();
      await flush();
      assert.deepEqual(JSON.parse(JSON.stringify(recaps)), [[gameId, { replace: true }]]);
    } finally { end.stop(); }
  }
  const sh = rig(true, null, baseHost);
  try {
    sh.reads[0]!.resolve({ game: { ...sh.status("interrupted").game, shared: true, owner: false, lobby_id: "lob1", pause: "owner_ended", updated_at: Date.now(), seats: [{ seat: 0, handle: "josh" }] } });
    sh.grants[0]!.reject(new sh.ApiError(409));
    await flush(); sh.render();
    assert.deepEqual(JSON.parse(JSON.stringify(recaps.at(-1))), [gameId, { replace: true }]);
    assert.equal(sh.timers.size, 0, "opened ended shared game without a live table does not poll");
  } finally { sh.stop(); }
  const pr = rig(true, null, baseHost);
  try {
    pr.reads[0]!.resolve({ game: { ...pr.status("interrupted").game, practice: { game_id: "b".repeat(32), cursor: "9", decision_token: "t" } } }); await flush(); pr.render();
    assert.deepEqual(JSON.parse(JSON.stringify(replays)), [["b".repeat(32), "9", { replace: true }]]);
  } finally { pr.stop(); }
  // Replay address without a replay redirects to recap with noReplay.
  const mr = rig(false);
  new vm.Script(code).runInContext(mr.context);
  const missHost = { ...baseHost, ui, useBackToPlay, ApiError: mr.ApiError, api: { recap() { const d = deferred(); mr.reads.push(d); return d.promise; }, humanGameSeat() { const d = deferred(); mr.grants.push(d); return d.promise; }, getReplay: async () => null } };
  const renderMiss = () => { mr.resetCursor(); const v = mr.exported.LiveGamePage({ gameId, initialReplay: "start", TableAppearance: "TableAppearance", host: missHost }); mr.flushEffects(); return v; };
  try {
    renderMiss(); mr.reads[0]!.resolve(mr.status("completed", { kind: "win", winner: 0 })); await flush(); renderMiss(); await flush(); renderMiss();
    assert.deepEqual(JSON.parse(JSON.stringify(recaps.at(-1))), [gameId, { replace: true, noReplay: true }]);
  } finally { mr.stop(); }
  // Paused and host-left games without a table stay in LiveTableShell.
  const p = rig(true, null, baseHost);
  try {
    p.reads[0]!.resolve({ game: { ...p.status("paused").game, pause: "rule_fault" } }); await flush();
    const shell = elements(p.render()).find(n => n.type === "LiveTableShell")!;
    assert.deepEqual(statusWords.seatNames({ from_board: false, seats: [{ seat: 0, handle: null }, { seat: 1, handle: null }, { seat: 2, handle: null }] as never }), [null, "Bot 1", "Bot 2"]);
    assert.deepEqual(statusWords.seatNames({ from_board: false, seats: [{ seat: 0, handle: "josh" }, { seat: 1, handle: "maya" }, { seat: 2, handle: null }] as never }), ["josh", "maya", "Bot 1"]);
    assert.equal(shell.props.status, "Stopped");
    assert.match(text(shell.props.body), /rules error/);
  } finally { p.stop(); }
});

test("GameLaunch removes manual check, debounces and fences stale admission, and shows refusals inline", async () => {
  const r = rig(false), calls: Array<{ server?: string; signal?: AbortSignal; d: ReturnType<typeof deferred> }> = [];
  const host = { api: { gameAdmission(_f: string, _s: unknown, server?: string, signal?: AbortSignal) { const d = deferred(); calls.push({ server, signal, d }); return d.promise; } }, ui: { Button: "Button", ErrorLine: "ErrorLine", useErrorToast: () => () => {} } };
  new vm.Script(launchCode).runInContext(r.context);
  const render = (server?: string, deck = 1) => { r.resetCursor(); const v = r.exported.GameLaunch({ seats: [{ deck_id: deck, revision: 1 }], server, host }); r.flushEffects(); return v; };
  try {
    assert.deepEqual(elements(render("srv-a", 1)).filter(n => n.type === "Button").map(n => [n.props.children, n.props.disabled]), [["Start game", true]]);
    assert.equal(calls.length, 0);
    render("srv-b", 1); assert.equal(r.timers.size, 1); r.nextPoll();
    assert.equal(calls.length, 1); assert.equal(calls[0]!.server, "srv-b");
    render("srv-b", 2); assert.equal(calls[0]!.signal?.aborted, true);
    calls[0]!.d.resolve({ admission: { state: "supported", launch_ready: true, identity: {} } }); await flush();
    assert.equal(elements(render("srv-b", 2)).find(n => n.type === "Button")!.props.disabled, true);
    r.nextPoll();
    const card = { oracle_id: "o1", name: "Dimir Doppelganger", reasons: ["unsupported_commander_type"] };
    calls[1]!.d.resolve({ admission: { state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 0, unplayable: [card] } }); await flush();
    const refused = render("srv-b", 2);
    assert.equal(elements(refused).find(n => n.type === "Button")!.props.disabled, true);
    assert.equal(elements(refused).some(n => n.type === "ErrorLine"), false);
    assert.ok(text(refused).includes(card.name));
    assert.ok(card.reasons.every(code => !text(refused).includes(code)));
    render("srv-b", 3); r.nextPoll();
    calls[2]!.d.resolve({ admission: { state: "supported", launch_ready: true, identity: {} } }); await flush();
    assert.equal(elements(render("srv-b", 3)).find(n => n.type === "Button")!.props.disabled, false);
  } finally { r.stop(); }
});

test("LiveGameStarting renders immediate table shell, preserves requestId on uncertain retry, and hands off fresh game without immediate status reread", async () => {
  const r = rig(false), retries: Array<{ reqId: string }> = [], navs: Array<{ id: string; hasGame: boolean }> = [];
  const d1 = deferred(), d2 = deferred();
  const host = {
    account: "42", useBackToPlay, ApiError: r.ApiError,
    api: { getGame() { const d = deferred(); r.reads.push(d); return d.promise; }, humanGameSeat() { const d = deferred(); r.grants.push(d); return d.promise; }, listGames: async () => ({ games: [] }) },
    beginLaunch({ requestId: reqId }: { requestId: string }) { retries.push({ reqId }); return true; },
    navigateGame(id: string, _opening: unknown, game: unknown) { navs.push({ id, hasGame: Boolean(game) }); },
    takeLaunch: () => ({ game: r.status("active").game, opening: { bootstrap_file: "{}", client_config: "{}", resume: "{}" } }),
    ui,
  };
  new vm.Script(code).runInContext(r.context);
  const renderStarting = (launch: unknown) => { r.resetCursor(); const v = r.exported.LiveGameStarting({ launch, host, onBack: () => {}, onConflict: () => {} }); r.flushEffects(); return v; };
  try {
    const l1 = { id: 1, format: "commander", seats: [{ deck_id: 1, revision: 1 }], requestId: "req-1", promise: d1.promise };
    assert.equal(elements(renderStarting(l1)).find(n => n.type === "LiveTableShell")?.props.busy, true);
    d1.reject(new Error("network")); await flush();
    const errShell = elements(renderStarting(l1)).find(n => n.type === "LiveTableShell")!;
    assert.equal(errShell.props.busy, false);
    elements(errShell.props.body).find(n => n.type === "ErrorPanel")!.props.onRetry();
    assert.deepEqual(retries, [{ reqId: "req-1" }], "uncertain failure retry keeps exact requestId");
    const l2 = { id: 2, format: "commander", seats: l1.seats, requestId: "req-1", promise: d2.promise };
    renderStarting(l2);
    d2.resolve({ admission: { state: "supported", launch_ready: true }, game: { ...r.status("paused").game, pause: "native_unavailable", starting: true } }); await flush();
    assert.deepEqual(navs, [{ id: gameId, hasGame: true }], "a game its server has no room for yet opens its page too");
  } finally { r.stop(); }
  const p = rig(false);
  new vm.Script(code).runInContext(p.context);
  try {
    const pageHost = {
      ...host, ApiError: p.ApiError,
      api: { ...host.api, getGame() { const d = deferred(); p.reads.push(d); return d.promise; } },
      takeLaunch: () => ({ game: p.status("active").game, opening: { bootstrap_file: "{}", client_config: "{}", resume: "{}" } }),
    };
    const renderPage = () => { p.resetCursor(); const v = p.exported.LiveGamePage({ gameId, TableAppearance: "TableAppearance", host: pageHost }); p.flushEffects(); return v; };
    renderPage();
    assert.equal(p.reads.length, 0, "fresh stashed game skips redundant immediate GET /api/games/:id");
    assert.equal(elements(renderPage()).some(n => n.type === "GameSession"), true);
    assert.equal(p.timers.size, 1, "5s background status poll stays scheduled");
  } finally { p.stop(); }
});

test("a replay opens from one's own record, without a seat, also while the others play on", async () => {
  const replayReq = deferred();
  const r = rig(false);
  new vm.Script(code).runInContext(r.context);
  const host = {
    account: "1", useBackToPlay, ApiError: r.ApiError,
    api: {
      recap() { const d = deferred(); r.reads.push(d); return d.promise; },
      humanGameSeat() { const d = deferred(); r.grants.push(d); return d.promise; },
      getReplay: () => replayReq.promise,
    },
    navigateRecap: () => {}, ui,
  };
  const renderReplay = () => { r.resetCursor(); const v = r.exported.LiveGamePage({ gameId, initialReplay: 2, TableAppearance: "TableAppearance", host }); r.flushEffects(); return v; };
  try {
    renderReplay();
    r.reads[0]!.resolve({ game: { ...r.status("active").game, shared: true, viewer: 1, owner: false } }); await flush();
    assert.equal(elements(renderReplay()).find(n => n.type === "LiveTableShell")?.props.status, "Opening replay");
    const rec = { steps: [{}, {}] };
    replayReq.resolve({ recording: rec, read: { match_id: gameId, outcome: null }, cards: [] }); await flush();
    const table = elements(renderReplay()).find(n => n.type === "FinalGameTable");
    assert.equal(table?.props.recording, rec);
    assert.equal(table?.props.initialReplay, 2);
    assert.equal(table?.props.company, undefined);
    assert.deepEqual([r.grants.length, r.timers.size], [0, 0]);
  } finally { r.stop(); }
  // Live table mounts immediately from resume without waiting on getReplay, exposing loadReplay for background restore,
  // rejects another seat's recording, and saves through keep.current before Resume reopens cleanly.
  const slowReplay = deferred();
  const order: string[] = [];
  const resumeCall = deferred();
  const live = rig(true, null, { onRecap: () => {}, saveReplay: async () => true, getReplay: () => slowReplay.promise, resumeGame: () => { order.push("resume"); return resumeCall.promise; } });
  try {
    live.grants[0]!.resolve({ deck_id: 7, bootstrap_file: "{\"v\":1}" });
    live.reads[0]!.resolve(live.status("active"));
    await flush();
    const session = elements(live.render()).find(n => n.type === "GameSession");
    assert.ok(session, "table is playable immediately while stored replay has not loaded yet");
    assert.equal(typeof session.props.back.loadReplay, "function");
    const loaded = session.props.back.loadReplay(new AbortController().signal);
    slowReplay.resolve({ recording: { steps: [{}, {}] }, read: { match_id: gameId, viewer: 1, outcome: null }, cards: [{ oracle_id: "secret" }] });
    assert.equal(await loaded, null, "another seat's recording is ignored completely");
    session.props.back.keep.current = async () => { order.push("keep"); };
    live.nextPoll(); live.reads[1]!.resolve(live.status("paused")); await flush();
    const resumeBtn = elements(live.render()).find(n => n.type === "Button" && text(n) === "Resume")!;
    resumeBtn.props.onClick(); await flush();
    assert.deepEqual(order, ["keep", "resume"], "Resume saves what the page has before calling resumeGame");
    resumeCall.resolve({ admission: { state: "supported", launch_ready: true }, game: live.status("active").game, opening: { bootstrap_file: "{\"v\":2}", client_config: "{}", resume: "{}" } });
    await flush();
    live.render();
    const reopened = elements(live.render()).find(n => n.type === "GameSession");
    assert.ok(reopened, "Resume reopens the table instead of sticking on Opening game");
    assert.notEqual(reopened.props.bootstrapFile, session.props.bootstrapFile);
  } finally { live.stop(); }
});
