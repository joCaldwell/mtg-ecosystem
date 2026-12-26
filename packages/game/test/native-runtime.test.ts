import { DEFAULT_FORMAT } from "@mtg-ecosystem/deck-builder/formats";
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { mkdir, mkdtemp, writeFile, chmod, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import { createServer } from "node:net";
import { request as httpRequest } from "node:http";
import { DatabaseSync } from "node:sqlite";
import { createHost } from "@mtg-ecosystem/deck-builder/host";
import { parseSeatBootstrap, parseClientConfig, GameClient, PROTOCOL_VERSION } from "@multiverse/game-server-sdk";
import { gameApplication } from "../server/index.ts";
import { catalogEnvironment, createNativeAdmission, nativeAdmissionFromEnvironment } from "../server/native-admission.ts";
import { createNativeCatalogService } from "../server/native-catalog-service.ts";
import { createNativeLifecycle } from "../server/native-lifecycle.ts";
import type { GameDeck, GameDiagnosticEvent, GameIdentity, HostGame, StoredGame } from "../shared/contracts.ts";

process.umask(0o077);
const identity: GameIdentity = { catalog_sha256: "b".repeat(64), profile: "fixture", engine_build_id: "engine", server_build_id: "server" };
const deck: GameDeck = { deck_id: 1, revision: 2, sha256: "c".repeat(64), cards: [{ oracle_id: "fixture-commander", role: "commander", quantity: 1 }, { oracle_id: "fixture-card", role: "card", quantity: 99 }] };
const readStdin = `let data='';process.stdin.on('data',chunk=>data+=chunk);process.stdin.on('end',()=>{const r=JSON.parse(data);`;
const decks = Array.from({ length: 4 }, () => ({ cards: deck.cards, fill: false }));
const answer = (seats: string) => `console.log(JSON.stringify({version:1,status:'answered',profile:r.profile,engine_build_id:r.engine_build_id,server_build_id:r.server_build_id,catalog_sha256:r.catalog_sha256,seats:${seats}}));});`;
const accepted = answer(`r.decks.map(d=>({status:'admitted',deck:{commanders:d.commanders,cards:d.cards},sideboard:d.sideboard}))`);

async function admissionFixture(source: string) {
  const path = await mkdtemp(join(tmpdir(), "native-admission-"));
  const executable = join(path, "native-fixture");
  await writeFile(executable, `#!${process.execPath}\n${source}`); await chmod(executable, 0o700);
  return { executable, adapter: createNativeAdmission(executable, identity), close: () => rm(path, { recursive: true, force: true }) };
}

test("native admission enforces exact process transport, role rejections, fail-closed errors, abort and env guards", { concurrency: true }, async () => {
  // Real process transport sends exact Commander-included list without inheriting secrets
  const ok = await admissionFixture(readStdin + `if(process.argv[2]!=='admit-client'||r.operation!=='admit'||r.decks.some(d=>d.cards.reduce((n,c)=>n+c.count,0)!==100)||Object.keys(process.env).some(k=>k!=="LD_LIBRARY_PATH"))process.exit(2);` + accepted);
  try {
    const result = await ok.adapter.admit(DEFAULT_FORMAT.id, decks, new AbortController().signal);
    assert.deepEqual(result, { state: "supported", identity, decks: decks.map(d => ({ cards: d.cards })) });
    assert.equal(ok.adapter.lifecycle_qualified, false);
    await assert.rejects(ok.adapter.ensure({} as never, new AbortController().signal), /not qualified/);
  } finally { await ok.close(); }

  const trim = await admissionFixture(readStdin + "for(const d of r.decks)d.sideboard[0].count=1;" + accepted);
  try {
    const cards = [{ oracle_id: "spell", role: "card" as const, quantity: 3 }, { oracle_id: "land", role: "card" as const, quantity: 57 }];
    const seat = { cards, sideboard: [{ oracle_id: "spell", quantity: 2 }], fill: true };
    const result = await trim.adapter.admit("pioneer", [seat, seat], new AbortController().signal);
    assert.deepEqual(result.state === "supported" && result.decks[0]!.sideboard, [{ oracle_id: "spell", quantity: 1 }]);
  } finally { await trim.close(); }

  // A third commander / companion rejected before spawning
  const unused = createNativeAdmission("/does-not-exist", identity), sig = new AbortController().signal;
  const seat2 = (role: "commander" | "companion", extra = 1) => decks.map((d, i) => i === 2 ? { ...d, cards: [...d.cards, ...Array.from({ length: extra }, (_, n) => ({ oracle_id: `other-${n}`, role, quantity: 1 }))] } : d);
  assert.deepEqual(await unused.admit(DEFAULT_FORMAT.id, seat2("commander", 2), sig), { state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 2 });
  assert.deepEqual(await unused.admit(DEFAULT_FORMAT.id, seat2("companion"), sig), { state: "unsupported", format: DEFAULT_FORMAT.id, code: "companion", seat: 2 });

  // Rejection, identity drift, deck substitution, oversized stdout, stderr leakage, malformed JSON
  await Promise.all(([
    [readStdin + answer(`r.decks.map((d,i)=>i===1?{status:'rejected',detail:'private-native-detail',inspection:{card_gaps:[{oracle_id:'fixture-card',issues:[{code:'unsupported',reason_code:'effect'}]}]}}:{status:'admitted',deck:d,sideboard:d.sideboard})`), "unsupported"],
    [readStdin + `r.catalog_sha256='wrong';` + accepted, "unavailable"],
    [readStdin + `r.decks[1].cards[1].count=98;` + accepted, "unavailable"],
    [`process.stdout.write('x'.repeat(70000))`, "unavailable"],
    [`console.error('operator-secret');process.exit(1)`, "unavailable"],
    [`console.log('{bad-json')`, "unavailable"],
  ] as const).map(async ([source, state]) => {
    const f = await admissionFixture(source);
    try {
      const r = await f.adapter.admit(DEFAULT_FORMAT.id, decks, sig);
      assert.equal(r.state, state);
      if (r.state === "unsupported") assert.deepEqual(r, { state: "unsupported", format: DEFAULT_FORMAT.id, code: "deck", seat: 1, unplayable: [{ oracle_id: "fixture-card", reasons: ["unsupported:effect"] }] });
      assert.ok(!JSON.stringify(r).includes("secret") && !JSON.stringify(r).includes("private-native-detail"));
    } finally { await f.close(); }
  }));

  // Abort & partial env config
  const hang = await admissionFixture(`setInterval(()=>{},1000)`), ac = new AbortController();
  try {
    const pending = hang.adapter.admit(DEFAULT_FORMAT.id, decks, ac.signal); ac.abort();
    assert.equal((await pending).state, "unavailable");
    assert.equal(nativeAdmissionFromEnvironment({}), undefined);
    assert.throws(() => nativeAdmissionFromEnvironment({ MULTIVERSE_NATIVE_EXECUTABLE: "/bin/native" }), /incomplete/);
    assert.throws(() => createNativeAdmission("relative", identity), /absolute/);
  } finally { await hang.close(); }
});

test("resident catalog service verifies build identity, restarts across crashes, keeps aborts safe, and falls back when unavailable", { concurrency: true }, async () => {
  const dir = await mkdtemp(join(tmpdir(), "native-catalog-svc-"));
  const counterFile = join(dir, "starts");
  const executable = join(dir, "fake-catalog-service");
  // First start crashes on the first request; second start answers cleanly.
  // Also handles `admit-client` fallback when catalog-service refuses/fails.
  const script = `#!${process.execPath}
const fs = require("node:fs");
const id = ${JSON.stringify(identity)};
const answer = req => JSON.stringify({ version: 1, status: "answered", ...id, seats: req.decks.map(d => ({ status: "admitted", deck: { commanders: d.commanders, cards: d.cards }, sideboard: d.sideboard })) });
if (process.argv[2] === "admit-client") {
  let raw = "";
  process.stdin.setEncoding("utf8").on("data", c => { raw += c; }).on("end", () => {
    const req = JSON.parse(raw);
    if (req.engine_build_id !== id.engine_build_id) process.stdout.write(JSON.stringify({ version: 1, status: "rejected", reason: "identity" }) + "\\n");
    else process.stdout.write(answer(req) + "\\n");
  });
  return;
}
if (process.argv[2] !== "catalog-service" || process.env.FAIL_SERVICE === "1") process.exit(2);
const counter = process.env.COUNTER_FILE;
const n = counter ? ((fs.existsSync(counter) ? Number(fs.readFileSync(counter, "utf8")) : 0) + 1) : 2;
if (counter) fs.writeFileSync(counter, String(n));
process.stdout.write(JSON.stringify({ version: 1, status: "ready", ...id, rss_kb: 12345 }) + "\\n");
let buf = "";
process.stdin.setEncoding("utf8").on("data", chunk => {
  buf += chunk;
  let nl;
  while ((nl = buf.indexOf("\\n")) !== -1) {
    const line = buf.slice(0, nl); buf = buf.slice(nl + 1);
    if (n === 1) process.exit(1);
    const req = JSON.parse(line);
    process.stdout.write(answer(req) + "\\n");
  }
});
`;
  await writeFile(executable, script); await chmod(executable, 0o700);
  const service = createNativeCatalogService({ executable, identity, env: () => ({ ...catalogEnvironment(), COUNTER_FILE: counterFile }) });
  const adapter = createNativeAdmission(executable, identity, service);
  const wrongService = createNativeCatalogService({ executable, identity: { ...identity, engine_build_id: "other-build" }, env: () => catalogEnvironment() });
  const wrongAdapter = createNativeAdmission(executable, { ...identity, engine_build_id: "other-build" }, wrongService);
  const brokenService = createNativeCatalogService({ executable, identity, env: () => ({ ...catalogEnvironment(), FAIL_SERVICE: "1" }) });
  const fallbackAdapter = createNativeAdmission(executable, identity, brokenService);
  try {
    const [res, wrongRes, fallbackRes] = await Promise.all([
      adapter.admit(DEFAULT_FORMAT.id, decks, new AbortController().signal),
      wrongAdapter.admit(DEFAULT_FORMAT.id, decks, AbortSignal.timeout(2_000)),
      fallbackAdapter.admit(DEFAULT_FORMAT.id, decks, AbortSignal.timeout(5_000)),
    ]);
    assert.deepEqual(res, { state: "supported", identity, decks: decks.map(d => ({ cards: d.cards })) });
    assert.equal(service.rssKb(), 12345);
    assert.equal(Number(readFileSync(counterFile, "utf8")), 2);
    assert.equal(wrongRes.state, "unavailable");
    assert.deepEqual(fallbackRes, { state: "supported", identity, decks: decks.map(d => ({ cards: d.cards })) });
  } finally {
    await Promise.all([service.close(), wrongService.close(), brokenService.close()]);
    await rm(dir, { recursive: true, force: true });
  }
});
test("a lifecycle child's exit diagnostic carries its exit code and a credential-screened stderr tail; its saved answers still count", { concurrency: true }, async () => {
  const fixture = await admissionFixture(`process.stdin.resume();console.error('GET http://127.0.0.1:9/v1?token=x\\nError: "native resume(0) failed: Busy" at 0123456789abcdef0123456789abcdef');process.exit(3)`);
  const events: GameDiagnosticEvent[] = [], directory = await mkdtemp(join(tmpdir(), "native-exit-"));
  const adapter = createNativeLifecycle({ executable: fixture.executable, identity, directory, humanOrigin: "http://127.0.0.1:8787", diagnostic: event => { events.push(event); } });
  const game = { id: "d".repeat(32), format: DEFAULT_FORMAT.id, modes: ["person", "bot", "bot", "bot"], decks: [deck, deck, deck, deck], deck_sha256: deck.sha256, identity } satisfies HostGame;
  try {
    await assert.rejects(adapter.ensure(game, AbortSignal.timeout(5_000)));
    for (let waited = 0; waited < 2_000 && !events.some(event => event.source === "adapter" && event.stage === "child"); waited += 10) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    assert.deepEqual(events.find(event => event.source === "adapter" && event.stage === "child"), { source: "adapter", game_id: game.id, stage: "child", cause: "child_exit", exit_code: 3, stderr_tail: ['Error: "native resume(0) failed: Busy" at [redacted]'] });
    // What the game does by itself (`advance`) is a record but no answer.
    const worker = join(directory, game.id, "registry", "matches", game.id, "worker");
    await mkdir(worker, { recursive: true });
    const saved = new DatabaseSync(join(worker, "match.sqlite3"));
    saved.exec("CREATE TABLE records(sequence INTEGER PRIMARY KEY,body TEXT NOT NULL)");
    for (const operation of ["advance", "decision", "advance", "go_on", "concede"]) saved.prepare("INSERT INTO records(body) VALUES(?)").run(JSON.stringify({ record: { action: { action: "core", operation: { operation } } } }));
    saved.close();
    assert.equal(await adapter.lastAnswer(game, AbortSignal.timeout(5_000)), 3);
  } finally { await fixture.close(); await rm(directory, { recursive: true, force: true }); }
});
// ---- Opt-in real native binary lifecycle witnesses (skipped without MULTIVERSE_TEST_NATIVE_EXECUTABLE) ----

const executable = process.env.MULTIVERSE_TEST_NATIVE_EXECUTABLE;
function nativeFixture() {
  const source = JSON.parse(execFileSync(executable!, ["lifecycle-profile", "commander-foundations-v1"], { encoding: "utf8" }));
  const id: GameIdentity = { profile: source.profile, catalog_sha256: source.catalog_sha256, engine_build_id: source.engine_build_id, server_build_id: source.server_build_id };
  const directory = mkdtempSync(join(process.env.MULTIVERSE_TEST_NATIVE_EVIDENCE_DIRECTORY ?? tmpdir(), "multiverse-native-lifecycle-"));
  const selected = source.decks[0] as { commanders: string[]; cards: { oracle_id: string; count: number }[] };
  const capture = { deck_id: 1, revision: 1, cards: selected.cards.map(c => ({ oracle_id: c.oracle_id, quantity: c.count, role: selected.commanders.includes(c.oracle_id) ? "commander" as const : "card" as const })).sort((a, b) => a.oracle_id.localeCompare(b.oracle_id)) };
  const human = { ...capture, sha256: createHash("sha256").update(JSON.stringify(capture)).digest("hex") };
  const game: StoredGame = { id: randomBytes(16).toString("hex"), format: DEFAULT_FORMAT.id, modes: ["person", "bot", "bot", "bot"], deck: human, others: [human, human, human], identity: id, state: "provisioning", pause: null, outcome: null, created_at: Date.now(), updated_at: Date.now(), waits: [], consumers_stopped: false };
  const wrapper = join(directory, "native-0022"), quoted = "'" + executable!.replaceAll("'", String.fromCharCode(39, 92, 39, 39)) + "'";
  writeFileSync(wrapper, ["#!/bin/sh", "umask 0022", `exec ${quoted} "$@"`, ""].join("\n"), { mode: 0o700 });
  return { game, options: { executable: wrapper, directory, identity: id, humanOrigin: "http://127.0.0.1:8787" }, root: join(directory, game.id) };
}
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
      assert.equal(advice.advice.kind, "none");
      const start = performance.now();
      const checked = await client.checkDraft({ protocol_version: PROTOCOL_VERSION, expected_revision: resume.next,
        token: resume.state.observation.decision.token, draft: { answer: "pick", picks: [[0]] } });
      console.log("Local draft check through native relay (ms)", performance.now() - start);
      assert.ok(checked.admissible);
      assert.equal((await client.resume()).next, resume.next);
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
