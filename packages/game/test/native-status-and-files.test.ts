import test from "node:test";
import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";
import assert from "node:assert/strict";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { GameDiagnosticEvent, GameDiagnosticSink, HostGameRef } from "../shared/contracts.ts";
import { nativeStatus } from "../server/native-status.ts";
import { nativeDiagnostics, nativeFailureCause, type NativeFileDetail } from "../server/native-diagnostics.ts";
import { readPrivate } from "../server/native-private.ts";
import { readNativeBootstrap } from "../server/native-bootstrap.ts";

const identity = { catalog_sha256: "d".repeat(64), profile: "fixture", engine_build_id: "e".repeat(64), server_build_id: "f".repeat(64) };
const game: HostGameRef = { id: "a".repeat(32), identity };
const resumePayload = () => ({ protocol_version: 2, match_id: game.id, viewer: 0, engine_build_id: identity.engine_build_id,
  server_build_id: identity.server_build_id, profile: identity.profile, next: "0", state: { status: "pending" }, lifecycle: null, outcome: null });
const json = (value: unknown) => new Response(JSON.stringify(value), { headers: { "content-type": "application/json" } });
const lstat = fs.lstatSync, readFile = fs.readFileSync;

function fixture(sink?: GameDiagnosticSink) {
  const directory = fs.mkdtempSync(join(tmpdir(), "native-status-files-"));
  const state = { session: "session-" + "1".repeat(32), stopping: false, child: { exitCode: null as number | null, signalCode: null as string | null },
    origin: "http://127.0.0.1:18741", live: true, catalog: identity.catalog_sha256, bots: 3 };
  fs.mkdirSync(join(directory, state.session), { mode: 0o700 });
  const operator = join(directory, "operator.json"), status = join(directory, "status.json");
  fs.writeFileSync(operator, JSON.stringify({ registry_version: 1, match_id: game.id, purpose: "create",
    initial: { seats: ["0", "1", "2", "3"].map(d => d.repeat(64)), operator: "c".repeat(64) } }), { mode: 0o600 });
  const setStatus = (decision_token: string | null, expired: number[] = []) => fs.writeFileSync(status, JSON.stringify({ version: 1, people: [0, 2].map(seat => ({ seat, waiting_since: null, decision_token: seat ? "another-token" : decision_token, clock_expired: expired.includes(seat), out: false })), stalled: false, rule_fault: false, limit_stop: null }), { mode: 0o600 });
  setStatus(null);
  const events: GameDiagnosticEvent[] = [];
  const input = { identity, state,
    operator: (observe?: Parameters<typeof readPrivate>[2]) => readNativeBootstrap(game.identity, identity, () => state, () => directory, observe, "operator"),
    readStatus: (observe?: Parameters<typeof readPrivate>[2]) => readPrivate(status, 65_536, observe),
    diagnostic: nativeDiagnostics(sink ?? (event => { events.push(event); })) };
  return { directory, operator, status, state, setStatus, events, input, read: (signal = new AbortController().signal) => nativeStatus(game, signal, input) };
}
test("readPrivate and status/bootstrap file guards classify failures without leaking secrets", async t => {
  // Real filesystem size, hardlink, symlink guards
  const f = fixture(), observed: NativeFileDetail[] = [];
  fs.writeFileSync(f.status, "x".repeat(65_536));
  assert.equal(readPrivate(f.status, undefined, d => { observed.push(d); }).length, 65_536);
  assert.equal(observed.length, 0);
  fs.writeFileSync(f.operator, "x".repeat(4097));
  assert.throws(() => readPrivate(f.operator, 4096), { message: "Invalid private file" });
  fs.linkSync(f.status, join(f.directory, "hardlink"));
  assert.throws(() => readPrivate(f.status, undefined, d => { observed.push(d); }), { message: "Invalid private file" });
  assert.deepEqual(observed.pop(), { file_step: "metadata", file_check: "links", file_links: "multiple" });
  const symlink = join(f.directory, "symlink"); fs.symlinkSync(f.operator, symlink);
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
  for (const scope of ["operator", "status"] as const) {
    for (const scenario of cases) {
      const fx = fixture(), path = scope === "status" ? fx.status : fx.operator;
      let reads = 0; const before = requests;
      const statMock = t.mock.method(fs, "lstatSync", ((target: fs.PathLike) => {
        const info = lstat(target);
        return target !== path ? info : Object.assign(Object.create(info), scenario.change, scenario.check === "size" && scope === "operator" ? { size: 4097 } : {});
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
    fx.input.operator = observe => readNativeBootstrap(game.identity, guard === "identity" ? { ...identity, profile: "other" } : identity,
      () => { calls.push("state"); return guard === "missing" ? undefined : state; }, () => { calls.push("root"); throw failure; }, observe, "operator");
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
  // With no bots, whoever ran out of time is still named.
  f.state.bots = 0;
  for (const seat of [0, 2]) {
    f.setStatus(null, [seat]);
    assert.deepEqual((await f.read()).people.filter(person => person.clock_expired).map(person => person.seat), [seat]);
  }
  // A stalled game without automated seats is no running game.
  f.setStatus(null);
  fs.writeFileSync(f.status, fs.readFileSync(f.status, "utf8").replace('"stalled":false', '"stalled":true'));
  await assert.rejects(f.read());
  f.state.bots = 3; f.events.length = 0;
  requests = 1;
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
