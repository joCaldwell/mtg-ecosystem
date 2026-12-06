import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, readFileSync, readdirSync, lstatSync } from "node:fs";
import { mkdtemp, writeFile, chmod, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { execFileSync, spawn } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { createServer } from "node:net";
import { request as httpRequest } from "node:http";
import { DatabaseSync } from "node:sqlite";
import { createHost } from "@mtg-ecosystem/deck-builder/host";
import { parseSeatBootstrap, parseClientConfig, GameClient, prepareCommand, PROTOCOL_VERSION } from "@multiverse/game-server-sdk";
import { gameApplication } from "../server/index.ts";
import { createNativeAdmission, nativeAdmissionFromEnvironment } from "../server/native-admission.ts";
import { createNativeLifecycle, nativeRouteAllowed } from "../server/native-lifecycle.ts";
import { privateDirectory, readPrivate } from "../server/native-private.ts";
import type { GameDeck, GameIdentity, GameRecord } from "../shared/contracts.ts";

process.umask(0o077);
const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "engine", server_build_id: "server" };
const deck: GameDeck = { deck_id: 1, revision: 2, sha256: "c".repeat(64), cards: [{ oracle_id: "fixture-commander", role: "commander", quantity: 1 }, { oracle_id: "fixture-card", role: "card", quantity: 99 }] };
const readStdin = `let data='';process.stdin.on('data',chunk=>data+=chunk);process.stdin.on('end',()=>{const r=JSON.parse(data);`;
const accepted = `console.log(JSON.stringify({version:1,status:'admitted',profile:r.profile,engine_build_id:r.engine_build_id,server_build_id:r.server_build_id,catalog_sha256:r.catalog_sha256,deck:r.deck}));});`;

async function admissionFixture(source: string) {
  const path = await mkdtemp(join(tmpdir(), "native-admission-"));
  const executable = join(path, "native-fixture");
  await writeFile(executable, `#!${process.execPath}\n${source}`); await chmod(executable, 0o700);
  return { adapter: createNativeAdmission(executable, identity), close: () => rm(path, { recursive: true, force: true }) };
}

test("native admission enforces exact process transport, role rejections, fail-closed errors, abort and env guards", async () => {
  // Real process transport sends exact Commander-included list without inheriting secrets
  const ok = await admissionFixture(readStdin + `if(process.argv[2]!=='admit-client'||r.operation!=='admit'||r.deck.cards.reduce((n,c)=>n+c.count,0)!==100||Object.keys(process.env).some(k=>k!=="LD_LIBRARY_PATH"))process.exit(2);` + accepted);
  try {
    const result = await ok.adapter.admit(deck, new AbortController().signal);
    assert.equal(result.state, "supported");
    if (result.state === "supported") { assert.equal(result.deck_sha256, deck.sha256); assert.equal(result.launch_ready, false); }
    assert.equal(ok.adapter.lifecycle_qualified, false);
    await assert.rejects(ok.adapter.ensure({} as never, new AbortController().signal), /not qualified/);
  } finally { await ok.close(); }

  // Multiple commanders / companion rejected before spawning
  const unused = createNativeAdmission("/does-not-exist", identity), sig = new AbortController().signal;
  assert.deepEqual(await unused.admit({ ...deck, cards: [...deck.cards, { oracle_id: "other", role: "commander", quantity: 1 }] }, sig), { state: "unsupported", code: "multiple_commanders" });
  assert.deepEqual(await unused.admit({ ...deck, cards: [...deck.cards, { oracle_id: "other", role: "companion", quantity: 1 }] }, sig), { state: "unsupported", code: "companion" });

  // Rejection, identity drift, deck substitution, oversized stdout, stderr leakage, malformed JSON
  for (const [source, state] of [
    [`console.log(JSON.stringify({version:1,status:'rejected',reason:'deck',detail:'private-native-detail'}))`, "unsupported"],
    [readStdin + `r.catalog_sha256='wrong';` + accepted, "unavailable"],
    [readStdin + `r.deck.cards[1].count=98;` + accepted, "unavailable"],
    [`process.stdout.write('x'.repeat(70000))`, "unavailable"],
    [`console.error('operator-secret');process.exit(1)`, "unavailable"],
    [`console.log('{bad-json')`, "unavailable"],
  ] as const) {
    const f = await admissionFixture(source);
    try {
      const r = await f.adapter.admit(deck, sig);
      assert.equal(r.state, state);
      assert.ok(!JSON.stringify(r).includes("secret") && !JSON.stringify(r).includes("private-native-detail"));
    } finally { await f.close(); }
  }

  // Abort & partial env config
  const hang = await admissionFixture(`setInterval(()=>{},1000)`), ac = new AbortController();
  try {
    const pending = hang.adapter.admit(deck, ac.signal); ac.abort();
    assert.equal((await pending).state, "unavailable");
    assert.equal(nativeAdmissionFromEnvironment({}), undefined);
    assert.throws(() => nativeAdmissionFromEnvironment({ MULTIVERSE_NATIVE_EXECUTABLE: "/bin/native" }), /incomplete/);
    assert.throws(() => createNativeAdmission("relative", identity), /absolute/);
  } finally { await hang.close(); }
});

test("hosted proxy allowlist, private storage root and logical human origin boundaries", () => {
  const command = `commands/${"a".repeat(32)}`;
  for (const [m, tail] of [["GET", "manifest"], ["GET", "resume"], ["GET", "events"], ["GET", command], ["POST", "commands"], ["POST", `${command}/cancel`], ["POST", "payment-advice"]]) assert.ok(nativeRouteAllowed(m!, tail!));
  for (const [m, tail] of [["GET", "payment-advice"], ["POST", "payment-advice/"], ["PUT", "payment-advice"], ["POST", "resume"], ["POST", command], ["GET", "commands"], ["POST", "actions/query"]]) assert.equal(nativeRouteAllowed(m!, tail!), false);
  assert.throws(() => privateDirectory(tmpdir()), /0700/);
  const directory = mkdtempSync(join(tmpdir(), "multiverse-origin-boundary-"));
  assert.doesNotThrow(() => createNativeLifecycle({ executable: "/unused", directory, identity, humanOrigin: "http://127.0.0.1:80" }));
  for (const humanOrigin of ["http://localhost:8787", "https://127.0.0.1:8787", "http://127.0.0.1:8787/path", "http://127.0.0.1:8787?other=1", "http://user@127.0.0.1:8787"]) {
    assert.throws(() => createNativeLifecycle({ executable: "/unused", directory, identity, humanOrigin }));
  }
});

// ---- Opt-in real native binary lifecycle witnesses (skipped without MULTIVERSE_TEST_NATIVE_EXECUTABLE) ----

const executable = process.env.MULTIVERSE_TEST_NATIVE_EXECUTABLE;
const signal = () => AbortSignal.timeout(150_000);
async function until(predicate: () => boolean, ms = 5000) {
  const end = Date.now() + ms;
  while (!predicate()) { if (Date.now() >= end) throw new Error("Lifecycle condition deadline"); await delay(25); }
}
function nativeFixture() {
  const source = JSON.parse(execFileSync(executable!, ["lifecycle-profile", "commander-foundations-v1"], { encoding: "utf8" }));
  const id: GameIdentity = { profile: source.profile, catalog_sha256: source.catalog_sha256, engine_build_id: source.engine_build_id, server_build_id: source.server_build_id };
  const directory = mkdtempSync(join(process.env.MULTIVERSE_TEST_NATIVE_EVIDENCE_DIRECTORY ?? tmpdir(), "multiverse-native-lifecycle-"));
  const selected = source.decks[0] as { commander: string; cards: { oracle_id: string; count: number }[] };
  const capture = { deck_id: 1, revision: 1, cards: selected.cards.map(c => ({ oracle_id: c.oracle_id, quantity: c.count, role: c.oracle_id === selected.commander ? "commander" as const : "card" as const })).sort((a, b) => a.oracle_id.localeCompare(b.oracle_id)) };
  const game: GameRecord = { id: randomBytes(16).toString("hex"), deck: { ...capture, sha256: createHash("sha256").update(JSON.stringify(capture)).digest("hex") }, identity: id, state: "provisioning", pause: null, outcome: null, created_at: Date.now(), updated_at: Date.now(), human_waiting_since: null, consumers_stopped: false };
  const wrapper = join(directory, "native-0022"), quoted = "'" + executable!.replaceAll("'", String.fromCharCode(39, 92, 39, 39)) + "'";
  writeFileSync(wrapper, ["#!/bin/sh", "umask 0022", `exec ${quoted} "$@"`, ""].join("\n"), { mode: 0o700 });
  return { game, options: { executable: wrapper, directory, identity: id, humanOrigin: "http://127.0.0.1:8787" }, root: join(directory, game.id) };
}
function privateTree(path: string) {
  for (const name of readdirSync(path)) {
    const file = join(path, name), info = lstatSync(file);
    assert.equal(info.isSymbolicLink(), false);
    assert.equal(info.mode & 0o777, info.isDirectory() ? 0o700 : 0o600, file);
    if (info.isDirectory()) privateTree(file);
  }
}

test("real native lifecycle deduplicates, recovers journals/identity, isolates three consumers and fences uncertain ensure", { skip: !executable, timeout: 300_000 }, async () => {
  const f = nativeFixture();
  let adapter = createNativeLifecycle(f.options);
  try {
    await Promise.all([adapter.ensure(f.game, signal()), adapter.ensure(f.game, signal())]);
    const first = parseSeatBootstrap(await adapter.humanBootstrap(f.game, signal()));
    assert.equal(first.viewer, 0); assert.equal(first.server_origin, f.options.humanOrigin);
    assert.equal(adapter.validateHumanBootstrap(JSON.stringify({ ...first, operator: "forbidden" }), f.game), false);
    const session = readdirSync(f.root).find(n => n.startsWith("session-"))!;
    const seats = [0, 1, 2, 3].map(seat => parseSeatBootstrap(readPrivate(join(f.root, session, `seat-${seat}.json`))));
    assert.equal(new Set(seats.map(s => s.capability)).size, 4);
    assert.equal(adapter.validateHumanBootstrap(JSON.stringify({ ...first, capability: seats[1]!.capability }), f.game), false);
    for (const seat of seats.slice(1)) {
      const own = await new GameClient({ baseURL: seat.server_origin, matchId: seat.match_id, capability: seat.capability }).resume();
      assert.equal(own.viewer, seat.viewer);
    }
    assert.deepEqual((await adapter.status(f.game, signal())).consumers, ["running", "running", "running"]);
    privateTree(f.root);
    const config = readFileSync(join(f.root, "registry", "matches", f.game.id, "config.json"));
    const operator = readFileSync(join(f.root, "operator.json"));
    await adapter.stop({ id: f.game.id, identity: f.game.identity }, "shutdown", signal());
    adapter = createNativeLifecycle(f.options);
    await adapter.ensure(f.game, signal());
    assert.deepEqual(readFileSync(join(f.root, "registry", "matches", f.game.id, "config.json")), config);
    assert.deepEqual(readFileSync(join(f.root, "operator.json")), operator);
    await adapter.stop(f.game, "shutdown", signal());
    const uncertain = createNativeLifecycle(f.options), abort = new AbortController(), prior = new Set(readdirSync(f.root));
    const creating = uncertain.ensure(f.game, abort.signal); void creating.catch(() => {});
    await until(() => readdirSync(f.root).some(n => n.startsWith("session-") && !prior.has(n)));
    abort.abort();
    const stopping = uncertain.stop(f.game, "owner_deleted", signal());
    await assert.rejects(creating); await stopping;
    execFileSync(executable!, ["lifecycle-join", f.root], { timeout: 5000 });
    for (const seat of [1, 2, 3]) execFileSync("flock", ["-n", join(f.root, `bot-${seat}`, "lease"), "true"], { timeout: 5000 });
  } finally { await adapter.stop(f.game, "shutdown", signal()); }
});

test("real public host delivers only human bootstrap and proxies exact bytes under disposable Actor DB", { skip: !executable, timeout: 240_000 }, async () => {
  const f = nativeFixture();
  const reservation = createServer();
  await new Promise<void>(resolve => reservation.listen(0, "127.0.0.1", resolve));
  const address = reservation.address(); if (!address || typeof address === "string") throw new Error("No test port");
  const productPort = address.port;
  await new Promise<void>(resolve => reservation.close(() => resolve()));
  f.options.humanOrigin = `http://127.0.0.1:${productPort}`;
  const adapter = createNativeLifecycle(f.options);
  const host = await createHost({ mode: "local", port: productPort, databasePath: join(f.options.directory, "actor.sqlite"), dataDirectory: f.options.directory, backgroundJobs: false, application: gameApplication({ native: { ...adapter, lifecycle_qualified: true }, browser_session_qualified: true, operation_timeout_ms: 150_000, supervision_interval_ms: 1_000_000 }) });
  const db = new DatabaseSync(host.paths.database);
  db.prepare("INSERT INTO game_launches(id,user_id,request_id,input_hash,record_json) VALUES(?,1,?,?,?)").run(f.game.id, "native_fixture_request", "fixture", JSON.stringify(f.game)); db.close();
  try {
    const { port } = await host.start(), base = `http://127.0.0.1:${port}`;
    assert.equal((await fetch(`${base}/api/games/${f.game.id}/resume`, { method: "POST", headers: { "Content-Type": "application/json" }, body: "{}" })).status, 200);
    const seat = parseSeatBootstrap(((await (await fetch(`${base}/api/games/${f.game.id}/seat`, { method: "POST", headers: { "Content-Type": "application/json" }, body: "{}" })).json()) as { bootstrap_file: string }).bootstrap_file);
    const endpoint = `${base}/api/games/${f.game.id}/native`;
    assert.equal(parseClientConfig(await (await fetch(`${endpoint}/client-config.json`)).text()).server_origin, f.options.humanOrigin);
    const client = new GameClient({ baseURL: endpoint, matchId: f.game.id, capability: seat.capability });
    const resume = await client.resume(); assert.equal(resume.viewer, 0);
    if (resume.state.status === "available" && resume.state.observation.decision) {
      const advice = await client.paymentAdvice({ protocol_version: PROTOCOL_VERSION, expected_revision: resume.next, token: resume.state.observation.decision.token });
      assert.equal(advice.kind, "none");
    }
    for (const tail of ["commands/../resume", "%72esume"]) {
      const status = await new Promise<number | undefined>((resolve, reject) => {
        const req = httpRequest({ hostname: "127.0.0.1", port, path: `/api/games/${f.game.id}/native/v1/matches/${f.game.id}/${tail}`, headers: { Authorization: `Bearer ${seat.capability}` } }, res => { res.resume(); res.once("end", () => resolve(res.statusCode)); });
        req.once("error", reject); req.end();
      });
      assert.equal(status, 400);
    }
    const records = await (await fetch(`${base}/api/games`)).text();
    assert.equal(records.includes(seat.capability), false);
    assert.equal(records.includes("operator"), false);
  } finally {
    await host.close();
    execFileSync(executable!, ["lifecycle-join", f.root], { timeout: 5000 });
  }
});

test("SIGKILL of product parent releases native worker and all three bot lifetime leases", { skip: !executable, timeout: 240_000 }, async () => {
  const f = nativeFixture();
  const code = `import {createNativeLifecycle} from ${JSON.stringify(new URL("../server/native-lifecycle.ts", import.meta.url).href)}; const chunks=[]; for await(const c of process.stdin) chunks.push(c); const f=JSON.parse(Buffer.concat(chunks)); const adapter=createNativeLifecycle(f.options); await adapter.ensure(f.game,AbortSignal.timeout(150000)); console.log('ready');`;
  const child = spawn(process.execPath, ["--input-type=module", "-e", code], { stdio: ["pipe", "pipe", "ignore"] });
  try {
    const ready = new Promise<void>((resolve, reject) => { child.stdout.once("data", () => resolve()); child.once("exit", () => reject(new Error("Product fixture died before readiness"))); });
    child.stdin.end(JSON.stringify(f)); await ready;
    child.kill("SIGKILL");
    await new Promise<void>(resolve => child.once("close", () => resolve()));
    await until(() => {
      try {
        execFileSync("flock", ["-n", join(f.root, "owner.lock"), "true"], { timeout: 1000 });
        for (const seat of [1, 2, 3]) execFileSync("flock", ["-n", join(f.root, `bot-${seat}`, "lease"), "true"], { timeout: 1000 });
        return true;
      } catch { return false; }
    }, 15_000);
  } finally { child.kill("SIGKILL"); }
});
