import test from "node:test";
import childProcesses from "node:child_process";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import { EventEmitter } from "node:events";
import { PassThrough } from "node:stream";
import assert from "node:assert/strict";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { GameDiagnosticEvent, GameDiagnosticSink, GameRecord } from "../shared/contracts.ts";
import { nativeStatus } from "../server/native-status.ts";
import { nativeDiagnostics, nativeFailureCause, type NativeFileDetail } from "../server/native-diagnostics.ts";
import { readPrivate, privateDirectory } from "../server/native-private.ts";
import { readNativeBootstrap } from "../server/native-bootstrap.ts";
import { createNativeLifecycle } from "../server/native-lifecycle.ts";

const identity = { catalog_sha256: "d".repeat(64), profile: "fixture", engine_build_id: "e".repeat(64), server_build_id: "f".repeat(64) };
const game: GameRecord = { id: "a".repeat(32), identity, deck: { deck_id: 1, revision: 1, cards: [], sha256: "b".repeat(64) }, state: "active", pause: null, outcome: null, created_at: 1, updated_at: 1, human_waiting_since: null, consumers_stopped: false };
const resumePayload = () => ({ protocol_version: 2, match_id: game.id, viewer: 0, engine_build_id: identity.engine_build_id,
  server_build_id: identity.server_build_id, catalog_sha256: identity.catalog_sha256, next: "0", state: { status: "pending" }, lifecycle: null, outcome: null });
const json = (value: unknown) => new Response(JSON.stringify(value), { headers: { "content-type": "application/json" } });
const lstat = fs.lstatSync, readFile = fs.readFileSync, fsync = fs.fsyncSync;
const timingFields = (event: GameDiagnosticEvent) => Object.fromEntries(Object.entries(event).filter(([key]) => key.startsWith("timing_")));
const deferred = <T>() => { let resolve!: (value: T) => void; const promise = new Promise<T>(yes => { resolve = yes; }); return { promise, resolve }; };

function fixture(sink?: GameDiagnosticSink) {
  const directory = fs.mkdtempSync(join(tmpdir(), "native-status-files-"));
  const state = { session: "session-" + "1".repeat(32), stopping: false, child: { exitCode: null as number | null, signalCode: null as string | null },
    origin: "http://127.0.0.1:18741", bots: { status: () => ["running", "running", "running"] as const } };
  fs.mkdirSync(join(directory, state.session), { mode: 0o700 });
  const seat = join(directory, state.session, "seat-0.json"), status = join(directory, "status.json");
  fs.writeFileSync(seat, JSON.stringify({ protocol_version: 2, bootstrap_version: 1, match_id: game.id, viewer: 0,
    engine_build_id: identity.engine_build_id, server_build_id: identity.server_build_id, catalog_sha256: identity.catalog_sha256,
    server_origin: state.origin, capability: "c".repeat(64) }), { mode: 0o600 });
  const setStatus = (human_decision_token: string | null) => fs.writeFileSync(status, JSON.stringify({ version: 1, human_waiting_since: null, human_decision_token }), { mode: 0o600 });
  setStatus(null);
  const events: GameDiagnosticEvent[] = [];
  const input = { identity, state,
    bootstrap: (observe?: Parameters<typeof readPrivate>[2]) => readNativeBootstrap(game.identity, identity, () => state, () => directory, observe),
    readStatus: (observe?: Parameters<typeof readPrivate>[2]) => readPrivate(status, 65_536, observe),
    diagnostic: nativeDiagnostics(sink ?? (event => { events.push(event); })) };
  return { directory, seat, status, state, setStatus, events, input, read: (signal = new AbortController().signal) => nativeStatus(game, signal, input) };
}

test("privateDirectory syncs child then parent, propagates sync errors and resyncs on retry", t => {
  for (const failAt of [null, 0, 1] as const) {
    const parent = fs.mkdtempSync(join(tmpdir(), "multiverse-dir-sync-")), path = join(parent, "game");
    const synced: string[] = [], fds: number[] = [];
    const failure = new Error("directory sync failed");
    t.mock.method(fs, "fsyncSync", (fd: number) => {
      synced.push(fs.readlinkSync("/proc/self/fd/" + fd)); fds.push(fd);
      if (failAt !== null && synced.length === failAt + 1) throw failure;
      fsync(fd);
    });
    syncBuiltinESMExports();
    try {
      if (failAt === null) {
        privateDirectory(path);
        assert.deepEqual(synced, [path, parent]);
        assert.equal(fs.lstatSync(path).mode & 0o777, 0o700);
      } else {
        assert.throws(() => privateDirectory(path), e => e === failure);
        assert.deepEqual(synced, [path, parent].slice(0, failAt + 1));
        for (const fd of fds) assert.throws(() => fs.fstatSync(fd), { code: "EBADF" });
      }
    } finally { t.mock.restoreAll(); syncBuiltinESMExports(); }
    if (failAt !== null) {
      const retried: string[] = [];
      t.mock.method(fs, "fsyncSync", (fd: number) => { retried.push(fs.readlinkSync("/proc/self/fd/" + fd)); fsync(fd); });
      syncBuiltinESMExports();
      try { privateDirectory(path); assert.deepEqual(retried, [path, parent]); }
      finally { t.mock.restoreAll(); syncBuiltinESMExports(); }
    }
  }
});

test("readPrivate and status/bootstrap file guards classify failures without leaking secrets", async t => {
  // Real filesystem size, hardlink, symlink guards
  const f = fixture(), observed: NativeFileDetail[] = [];
  fs.writeFileSync(f.status, "x".repeat(65_536));
  assert.equal(readPrivate(f.status, undefined, d => { observed.push(d); }).length, 65_536);
  assert.equal(observed.length, 0);
  fs.writeFileSync(f.seat, "x".repeat(4097));
  assert.throws(() => readPrivate(f.seat, 4096), { message: "Invalid private file" });
  fs.linkSync(f.status, join(f.directory, "hardlink"));
  assert.throws(() => readPrivate(f.status, undefined, d => { observed.push(d); }), { message: "Invalid private file" });
  assert.deepEqual(observed.pop(), { file_step: "metadata", file_check: "links", file_links: "multiple" });
  const symlink = join(f.directory, "symlink"); fs.symlinkSync(f.seat, symlink);
  assert.throws(() => readPrivate(symlink, undefined, d => { observed.push(d); }), { message: "Invalid private file" });
  assert.deepEqual(observed.pop(), { file_step: "metadata", file_check: "type", file_links: "one" });

  // Synthetic metadata predicates across both scopes without reading file contents
  t.mock.method(performance, "now", () => 100);
  let requests = 0;
  t.mock.method(globalThis, "fetch", async () => { requests++; return json(resumePayload()); });
  const cases = [
    { change: { nlink: 0 }, check: "links", links: "zero" },
    { change: { nlink: 2 }, check: "links", links: "multiple" },
    { change: { nlink: -1 }, check: "links", links: "invalid" },
    { change: { uid: (process.getuid?.() ?? 0) + 1 }, check: "owner", links: "one" },
    { change: { isFile: () => false }, check: "type", links: "one" },
    { change: { mode: 0o100644 }, check: "mode", links: "one" },
    { change: { size: 65_537 }, check: "size", links: "one" },
  ] as const;
  for (const scope of ["bootstrap_seat", "status"] as const) {
    for (const scenario of cases) {
      const fx = fixture(), path = scope === "status" ? fx.status : fx.seat;
      let reads = 0; const before = requests;
      const statMock = t.mock.method(fs, "lstatSync", ((target: fs.PathLike) => {
        const info = lstat(target);
        return target !== path ? info : Object.assign(Object.create(info), scenario.change, scenario.check === "size" && scope === "bootstrap_seat" ? { size: 4097 } : {});
      }) as typeof fs.lstatSync);
      const readMock = t.mock.method(fs, "readFileSync", ((target: fs.PathOrFileDescriptor, ...args: unknown[]) => {
        if (target === path) reads++;
        return Reflect.apply(readFile, fs, [target, ...args]);
      }) as typeof fs.readFileSync);
      syncBuiltinESMExports();
      try {
        await assert.rejects(fx.read(), { message: "Invalid private file" });
        assert.equal(reads, 0); assert.equal(requests - before, scope === "status" ? 1 : 0);
        const ev = fx.events[0] as Extract<GameDiagnosticEvent, { source: "adapter" }>;
        assert.deepEqual([ev.cause, ev.file_scope, ev.file_step, ev.file_check, ev.file_links], ["private_file", scope, "metadata", scenario.check, scenario.links]);
      } finally { statMock.mock.restore(); readMock.mock.restore(); syncBuiltinESMExports(); }
    }
  }

  // Bootstrap guard order precedes filesystem metadata
  for (const guard of ["identity", "missing", "session", "stopping", "exit", "signal", "root"] as const) {
    const fx = fixture(), calls: string[] = [], failure = new Error("unsafe root");
    const state = { ...fx.state, child: { ...fx.state.child } };
    if (guard === "session") state.session = "";
    if (guard === "stopping") state.stopping = true;
    if (guard === "exit") state.child.exitCode = 0;
    if (guard === "signal") state.child.signalCode = "SIGKILL";
    fx.input.bootstrap = observe => readNativeBootstrap(game.identity, guard === "identity" ? { ...identity, profile: "other" } : identity,
      () => { calls.push("state"); return guard === "missing" ? undefined : state; }, () => { calls.push("root"); throw failure; }, observe);
    const statMock = t.mock.method(fs, "lstatSync", (() => { assert.fail("guard must precede lstat"); }) as typeof fs.lstatSync);
    syncBuiltinESMExports();
    try {
      await assert.rejects(fx.read(), err => guard === "root" ? err === failure : err instanceof Error);
      assert.deepEqual(fx.events, [{ source: "adapter", game_id: game.id, stage: "status", cause: "private_file",
        file_scope: "bootstrap_guard", file_step: "guard", file_check: guard === "identity" || guard === "root" ? "identity" : "lifecycle" }]);
    } finally { statMock.mock.restore(); syncBuiltinESMExports(); }
  }
});

test("status distinguishes failure classes, retries token mismatches without leaking tokens, and isolates sinks", async t => {
  // Real SDK transport + 4 token mismatch retries
  const f = fixture(); let requests = 0;
  const fetchMock = t.mock.method(globalThis, "fetch", async (url: string, init: RequestInit) => {
    requests++; assert.ok(url.endsWith(`/v1/matches/${game.id}/resume`));
    assert.equal((init.headers as Record<string, string>).Authorization, `Bearer ${"c".repeat(64)}`);
    return json(resumePayload());
  });
  assert.deepEqual((await f.read()).consumers, ["running", "running", "running"]);
  f.setStatus("private-decision-token");
  await assert.rejects(f.read());
  assert.equal(requests, 5);
  assert.deepEqual(f.events.map(e => [e.cause, "attempt" in e ? e.attempt : undefined]), [
    ["token_mismatch", 1], ["token_mismatch", 2], ["token_mismatch", 3], ["token_mismatch", 4], ["token_mismatch_exhausted", undefined],
  ]);
  assert.ok(!JSON.stringify(f.events).includes("private-decision-token") && !JSON.stringify(f.events).includes("c".repeat(64)));
  fetchMock.mock.restore();

  // Failure classification matrix + preflight guards
  for (const scenario of ["http_failure", "schema_failure", "transport_failure", "identity_failure", "private_file", "status_decode", "child_already_exited", "aborted"] as const) {
    const fx = fixture(), controller = new AbortController();
    const mock = t.mock.method(globalThis, "fetch", async () => {
      if (scenario === "http_failure") return new Response("unsafe raw body", { status: 503 });
      if (scenario === "schema_failure") return json({ unsafe: "payload" });
      if (scenario === "transport_failure") throw Error("unsafe https://private.invalid");
      return json(scenario === "identity_failure" ? { ...resumePayload(), server_build_id: "a".repeat(64) } : resumePayload());
    });
    if (scenario === "private_file") fs.chmodSync(fx.status, 0o644);
    if (scenario === "status_decode") fs.writeFileSync(fx.status, "unsafe invalid JSON");
    if (scenario === "child_already_exited") { fx.input.state.child.signalCode = "SIGKILL"; fx.input.state.stopping = true; }
    if (scenario === "aborted") controller.abort(Error("unsafe reason"));
    await assert.rejects(fx.read(controller.signal));
    assert.deepEqual(fx.events.map(e => [e.stage, e.cause]), [["status", scenario]]);
    assert.ok(!/unsafe|private\.invalid|SIGKILL/.test(JSON.stringify(fx.events)));
    mock.mock.restore();
  }

  // Throwing/rejecting/unsettled sinks & arbitrary getters cannot break status or leak errors
  const okFetch = t.mock.method(globalThis, "fetch", async () => json(resumePayload()));
  const clockMock = t.mock.method(performance, "now", () => { throw Error("unsafe clock"); });
  for (const sink of [() => { throw Error("unsafe sink"); }, async () => { throw Error("unsafe sink"); }, () => new Promise<void>(() => {})]) {
    const fx = fixture(sink);
    assert.equal((await fx.read()).outcome, null);
  }
  okFetch.mock.restore(); clockMock.mock.restore();
  let inspected = false;
  const trapped = Object.defineProperties(new Error(), Object.fromEntries(["message", "name", "stack"].map(k => [k, { get() { inspected = true; throw Error("unsafe"); } }])));
  assert.equal(nativeFailureCause(trapped, new AbortController().signal, "adapter_failure"), "adapter_failure");
  assert.equal(inspected, false);
});

test("status timing marks, deferred abort snapshot, closed sanitation and cleanup failure retention", async t => {
  // Deferred fetch/body abort snapshots without cloning Response
  let clock = 100;
  t.mock.method(performance, "now", () => clock);
  for (const phase of ["fetch", "resume"] as const) {
    const f = fixture(), controller = new AbortController(), entered = deferred<void>(), headers = deferred<Response>(), reading = deferred<void>();
    let body!: ReadableStreamDefaultController<Uint8Array>, fileReads = 0;
    const response = new Response(new ReadableStream<Uint8Array>({ start(c) { body = c; } }), { headers: { "content-type": "application/json" } });
    t.mock.method(response, "clone", () => { assert.fail("must not clone Response"); });
    const origReader = response.body!.getReader.bind(response.body);
    t.mock.method(response.body!, "getReader", (() => { reading.resolve(); return origReader(); }) as typeof origReader);
    f.input.readStatus = () => { fileReads++; assert.fail("no status read before SDK completion"); };
    const mocked = t.mock.method(globalThis, "fetch", (url: string | URL | Request, init?: RequestInit) => {
      assert.equal(init!.signal, controller.signal);
      assert.equal(init!.credentials, "omit");
      assert.equal(init!.redirect, "error");
      assert.equal(init!.cache, "no-store");
      assert.equal(String(url).endsWith(`/v1/matches/${game.id}/resume`), true);
      entered.resolve(); return headers.promise;
    });
    clock = 100;
    const op = f.read(controller.signal), rejected = assert.rejects(op); await entered.promise;
    if (phase === "resume") { clock = 130; headers.resolve(response); await reading.promise; }
    clock = 180; controller.abort();
    const snap = f.events.find(e => e.cause === "status_timing")!;
    assert.deepEqual(timingFields(snap), { timing_attempt: 1, timing_phase: phase, timing_request_ms: 0, ...(phase === "resume" ? { timing_headers_ms: 30 } : {}), timing_elapsed_ms: 80 });
    if (phase === "fetch") headers.resolve(response); else body.close();
    await rejected; assert.equal(fileReads, 0); mocked.mock.restore();
  }

  // Closed sanitation drops nonfinite/out-of-range/extra fields and reads getters once
  const events: GameDiagnosticEvent[] = [], diag = nativeDiagnostics(e => { events.push(e); });
  let reads = 0;
  diag(game.id, "status", "status_timing", undefined, undefined, Object.defineProperties({ timing_attempt: 1, timing_phase: "fetch", timing_headers_ms: Infinity, timing_resume_ms: -1 }, {
    timing_request_ms: { get: () => ++reads === 1 ? 3 : Infinity },
    url: { get: () => { assert.fail("must not read extra fields"); } },
  }) as never);
  assert.equal(reads, 1);
  assert.deepEqual(timingFields(events[0]!), { timing_attempt: 1, timing_phase: "fetch", timing_request_ms: 3 });

  // Adapter startup failure retained before cleanup SIGKILL and subsequent stop failure
  const cEvents: GameDiagnosticEvent[] = [], dir = fs.mkdtempSync(join(tmpdir(), "native-cleanup-"));
  const nativeId = { ...identity, profile: "commander-foundations-v1" };
  const captured: GameRecord = { ...game, identity: nativeId, deck: { ...game.deck, cards: [{ oracle_id: "synthetic-commander", role: "commander", quantity: 1 }] } };
  let spawns = 0;
  const spawnMock = t.mock.method(childProcesses, "spawn", (() => {
    spawns++;
    const child = Object.assign(new EventEmitter(), { stdin: new PassThrough(), stdout: new PassThrough(), exitCode: null, signalCode: null as string | null });
    if (spawns === 1) {
      child.stdin.once("finish", () => { child.signalCode = "SIGKILL"; child.emit("exit", null, "SIGKILL"); child.emit("close", null, "SIGKILL"); });
      queueMicrotask(() => child.stdout.write("unsafe private startup body\n"));
    } else queueMicrotask(() => child.emit("close", 1));
    return child;
  }) as unknown as typeof childProcesses.spawn);
  syncBuiltinESMExports();
  try {
    const adapter = createNativeLifecycle({ executable: "/must-not-run", directory: dir, identity: nativeId, humanOrigin: "http://127.0.0.1:18741", diagnostic: e => { cEvents.push(e); } });
    await assert.rejects(adapter.ensure(captured, new AbortController().signal), /Native lifecycle unavailable/);
    assert.deepEqual(cEvents.map(e => [e.stage, e.cause]), [["ensure", "startup_protocol"], ["ensure_cleanup", "cleanup_started"], ["child", "child_exit_during_stop"], ["ensure_cleanup", "cleanup_succeeded"]]);
    await assert.rejects(adapter.stop(captured, "native_unavailable", new AbortController().signal));
    assert.ok(!/unsafe|SIGKILL/.test(JSON.stringify(cEvents)));
  } finally { spawnMock.mock.restore(); syncBuiltinESMExports(); }
});
