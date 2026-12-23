// Release witness for docs/self-hosted-server.md: the unpacked download
// connects to a hosted-mode site on localhost with an account, a game starts on
// it from the site's New game flow with a real deck (lib/real-deck.ts) in all
// four seats, and the table opens through the relay (client config, manifest,
// seat grant on the match's own catalog), names the opening hand from the
// presentation artifact, and the server accepts one human command (Keep). The hello's payload digest must match the download's build.json.
// Disposable data only.
//
//   sh scripts/engine-env.sh node packages/game/browser-checks/self-hosted-witness.ts --out DIR \
//     --server DIR/multiverse-server/multiverse-server
//
// The site bundle is cached under $XDG_CACHE_HOME/mtg-ecosystem/witness-site
// and reused while every file it was built from is unchanged.
import { createHash, createHmac, randomBytes, randomUUID } from "node:crypto";
import { execFile, execFileSync, spawn, spawnSync, type ChildProcess } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";
import { chromium, firefox, type Response } from "@playwright/test";
import type { Observation, SeatBootstrap } from "@multiverse/game-server-sdk";
import { appendFileSync as appendEvents } from "node:fs";
import { gameApplication } from "../server/index.ts";
import { isLazyLiveGameSplit, repository } from "./lib/product-session-fixture.ts";
import { ORACLE_SOURCE, INSTALL_ENV, installedBuild, realDeck } from "./lib/real-deck.ts";
import type { GameIdentity, GameRecord } from "../shared/contracts.ts";
import { schemaSha256, trackedSchema } from "../../game-server/sdk/scripts/protocol-schema.mjs";

let nextPort = Number(process.env.RG_PORT ?? 9360);
const freePort = async () => nextPort++;
const started = Date.now();
const { values } = parseArgs({ options: { out: { type: "string" }, server: { type: "string" } } });
if (!values.out || !values.server) throw new Error("Pass --out DIR and --server <unpacked multiverse-server/multiverse-server>");
const out = resolve(values.out); mkdirSync(out, { recursive: true });
const packaged = resolve(values.server), buildRoot = installedBuild(packaged), native = join(buildRoot, "bin/mtg-server");
mkdirSync(join(process.env.RG!, "../../data"), { recursive: true }); const work = mkdtempSync(join(process.env.RG!, "../../data", "w-"));
const sha256 = (bytes: string | Uint8Array) => createHash("sha256").update(bytes).digest("hex");
const fileHash = (path: string) => sha256(readFileSync(path));
const sameIdentity = (a: GameIdentity, b: GameIdentity) => a.profile === b.profile && a.catalog_sha256 === b.catalog_sha256
  && a.engine_build_id === b.engine_build_id && a.server_build_id === b.server_build_id;
const steps: string[] = [];
const step = (line: string) => { const text = `+${((Date.now() - started) / 1000).toFixed(1)}s ${line}`; steps.push(text); console.log(text); };
/** A failed audit names itself; values never enter the message. */
function check(value: unknown, name: string): asserts value { if (!value) throw new Error(`audit failed: ${name}`); }
const faults: string[] = [];
let pageErrors = 0;
const until = async <T>(read: () => Promise<T | undefined | false> | T | undefined | false, what: string, ms = 60_000): Promise<T> => {
  for (const end = Date.now() + ms; ;) {
    const value = await read();
    if (value !== undefined && value !== false) return value;
    if (Date.now() > end) throw new Error(`Timed out: ${what}`);
    await new Promise(r => setTimeout(r, 100));
  }
};

// The SDK under test; the site bundle binds commands to its protocol.
if (spawnSync(process.execPath, [join(repository, "packages/game-server/sdk/scripts/build.mjs")], { cwd: repository, stdio: ["ignore", "ignore", "inherit"] }).status !== 0) throw new Error("SDK build failed");
const sdkBuild = join(repository, "packages/game-server/sdk/dist/build.json");
const PROTOCOL = JSON.parse(readFileSync(sdkBuild, "utf8")).schema_sha256 as string;
check(PROTOCOL === schemaSha256(readFileSync(trackedSchema.protocol)), "web_sdk_protocol");
const download = JSON.parse(readFileSync(join(buildRoot, "build.json"), "utf8")) as { build: string; release: number; identity: GameIdentity; payload_sha256: string };

// The site bundle: the cached build when every input (each module Vite read,
// the CSS they @import, web/, the config and the lock) hashes the same, else a
// fresh build in the background that becomes the cache unless an input changed
// while it built.
const multiverse = join(repository, "packages/multiverse");
const cache = join(process.env.XDG_CACHE_HOME ?? join(process.env.HOME!, ".cache"), "mtg-ecosystem/witness-site");
const inputHashes = (paths: string[]) => paths.map(path => [path, existsSync(join(repository, path)) ? fileHash(join(repository, path)) : null]);
const cached = (() => {
  try {
    const latest = JSON.parse(readFileSync(join(cache, "latest.json"), "utf8")) as { digest: string; inputs: [string, string][] };
    const dist = join(cache, latest.digest);
    return existsSync(join(dist, ".vite/manifest.json")) && JSON.stringify(inputHashes(latest.inputs.map(([path]) => path))) === JSON.stringify(latest.inputs) ? dist : undefined;
  } catch { return undefined; }
})();
const dist = cached ?? join(work, "web");
mkdirSync(cache, { recursive: true });
/** A CSS file and every relative @import under it (PostCSS inlines those, so Vite never lists them). */
const withImports = (file: string, seen = new Set<string>()): Set<string> => {
  if (seen.has(file) || !existsSync(file)) return seen;
  seen.add(file);
  if (file.endsWith(".css")) for (const [, path] of readFileSync(file, "utf8").matchAll(/@import\s+(?:url\()?["']([./][^"']+)["']/g)) withImports(resolve(file, "..", path!), seen);
  return seen;
};
const bundled = cached ? Promise.resolve() : new Promise<void>((done, fail) => {
  const modules = join(work, "modules.json"), buildStarted = Date.now();
  const build = `import { build } from "vite"; import { writeFileSync } from "node:fs";
    await build({ configFile: "vite.config.ts", logLevel: "warn", build: { outDir: process.env.WITNESS_DIST, emptyOutDir: true },
      plugins: [{ name: "witness-inputs", generateBundle() { writeFileSync(process.env.WITNESS_MODULES, JSON.stringify([...this.getModuleIds()])); } }] });`;
  spawn(process.execPath, ["--input-type=module", "-e", build], { cwd: multiverse, stdio: ["ignore", "inherit", "inherit"], env: { ...process.env, WITNESS_DIST: dist, WITNESS_MODULES: modules } })
    .once("error", fail).once("exit", code => {
      if (code !== 0) return fail(new Error("web build failed"));
      const web = readdirSync(join(multiverse, "web"), { recursive: true, withFileTypes: true }).filter(e => e.isFile()).map(e => join(e.parentPath, e.name));
      const files = [...JSON.parse(readFileSync(modules, "utf8")) as string[]].map(id => id.split("?")[0]!).filter(id => id.startsWith("/")).flatMap(id => [...withImports(id)]);
      const paths = [...new Set([...files, ...web, join(multiverse, "vite.config.ts"), join(multiverse, "package-lock.json")].map(path => relative(repository, path)))].sort();
      const inputs = inputHashes(paths), digest = sha256(JSON.stringify(inputs));
      try {
        if (paths.some(path => existsSync(join(repository, path)) && statSync(join(repository, path)).mtimeMs >= buildStarted)) throw new Error("an input changed during the build");
        if (!existsSync(join(cache, digest))) { const temp = join(cache, `${digest}.${randomUUID()}`); cpSync(dist, temp, { recursive: true }); renameSync(temp, join(cache, digest)); }
        const latest = join(cache, `latest.${randomUUID()}`);
        writeFileSync(latest, JSON.stringify({ digest, inputs })); renameSync(latest, join(cache, "latest.json"));
        // Older bundles go after a day, never one a concurrent run may be serving.
        for (const entry of readdirSync(cache)) if (entry !== digest && entry !== "latest.json" && statSync(join(cache, entry)).mtimeMs < Date.now() - 86_400_000) rmSync(join(cache, entry), { recursive: true, force: true });
      } catch (error) { console.error(`site bundle not cached: ${error}`); }
      done();
    });
});
const browserLaunch = (process.env.RG_BROWSER === "firefox" ? firefox : chromium).launch();
const RG = process.env.RG!, BOARDS = !!process.env.RG_BOARD;
const profileRead = promisify(execFile)(native, ["lifecycle-profile", download.identity.profile], { encoding: "utf8", maxBuffer: 64 << 20, env: INSTALL_ENV });
const readDeck = async (id: number, swapName: string | undefined, adds: string) => {
  const listed = await promisify(execFile)(native, ["playable"], { encoding: "utf8", maxBuffer: 64 << 20, env: INSTALL_ENV });
  const playable = new Set((JSON.parse(listed.stdout) as { oracle_ids: string[] }).oracle_ids);
  const source = (JSON.parse(readFileSync(join(repository, "packages/game-engine/rl/data/poolb-decks.json"), "utf8")).decks as any[]).find(d => d.id === id)!;
  const once = new Set<string>(); let kept = source.cards.filter((c: any) => !c.is_commander && playable.has(c.oracle_id) && !once.has(c.oracle_id) && once.add(c.oracle_id)).map((c: any) => ({ ...c, quantity: /^(Plains|Island|Swamp|Mountain|Forest|Wastes)$/.test(c.name) ? c.quantity : 1 }));
  const rows = JSON.parse(readFileSync(join(process.env.HOME!, ".local/share/mtg-ecosystem/inputs/sha256", ORACLE_SOURCE), "utf8")) as any[];
  const byId = new Map(rows.map(row => [row.oracle_id, row]));
  const own: string[] = source.cards.filter((c: any) => c.is_commander).map((c: any) => c.oracle_id), ci = own.flatMap(o => byId.get(o)?.color_identity ?? []); const swap = swapName ? rows.find(r => r.name === swapName)?.oracle_id : own.every(o => playable.has(o)) ? undefined : kept.map((c: any) => byId.get(c.oracle_id)).find((r: any) => /Legendary.*Creature/.test(r?.type_line ?? '') && ci.every(k => r.color_identity.includes(k)))?.oracle_id; const commanders: string[] = swap ? [swap] : own, commander = commanders[0]!; console.log('deck', id, source.name, commanders.map(o => byId.get(o)?.name).join(' + '), playable.has(commander) ? '' : 'NOT PLAYABLE'); kept = kept.filter((c: any) => !commanders.includes(c.oracle_id));
  const colours = byId.get(commander)?.color_identity ?? [];
  const basics = (colours.length ? colours : ["C"]).map((colour: string) => { const name = ({ W: "Plains", U: "Island", B: "Swamp", R: "Mountain", G: "Forest", C: "Wastes" } as any)[colour]; return rows.find(row => row.name === name && row.type_line?.startsWith("Basic Land"))!.oracle_id; });
  // RG_ADD: named cards (exact Oracle names, playable only) replace basics one for one.
  for (const name of adds.split("|").filter(Boolean)) { const row = rows.find(r => r.name === name); if (!row || !playable.has(row.oracle_id) || kept.some((c: any) => c.oracle_id === row.oracle_id)) { console.log("RG_ADD skipped", name); continue; }
    const basic = kept.filter((c: any) => /^(Plains|Island|Swamp|Mountain|Forest|Wastes)$/.test(c.name)).sort((a: any, b: any) => b.quantity - a.quantity)[0]; if (!basic) { console.log("RG_ADD no basic for", name); continue; }
    basic.quantity--; kept.push({ oracle_id: row.oracle_id, name, quantity: 1 }); console.log("RG_ADD", name, "for", basic.name); }
  const counts = new Map<string, number>([...commanders.map(id => [id, 1] as [string, number]), ...kept.map((c: any) => [c.oracle_id, c.quantity] as [string, number])]);
  const total = kept.reduce((t: number, c: any) => t + c.quantity, 0);
  for (let i = 0, missing = 100 - commanders.length - total; i < missing; i++) counts.set(basics[i % basics.length], (counts.get(basics[i % basics.length]) ?? 0) + 1);
  return { precon: source.name, commander, commanders, cards: [...counts].map(([oracle_id, n]) => ({ oracle_id, count: n })), records: [...counts.keys()].map(id => byId.get(id)), others: [...new Set([...process.env.RG_BOTS!.split(',').flatMap(b => (JSON.parse(readFileSync(join(repository, 'packages/game-engine/rl/data/poolb-decks.json'), 'utf8')).decks as any[]).find(d => d.id === Number(b))!.cards.map((c: any) => c.oracle_id)), ...rows.filter(r => r.type_line?.startsWith('Basic')).map(r => r.oracle_id), ...(JSON.parse(process.env.RG_CARDS ?? '[]') as string[])])].filter(id => !counts.has(id)).map(id => byId.get(id)).filter(Boolean) };
};
const deckRead = (async () => { const mine = await readDeck(Number(process.env.RG_PRECON), process.env.RG_CMD, process.env.RG_ADD ?? ""); return { ...mine, bots: BOARDS ? [] : await Promise.all((process.env.RG_BOTS ?? "").split(",").filter(Boolean).map((b, i) => readDeck(Number(b), (process.env.RG_BOTCMDS ?? "").split("|")[i] || undefined, ""))) }; })();
// Awaited below; these keep an early failure from ending the run unhandled.
for (const job of [bundled, browserLaunch, profileRead, deckRead]) job.catch(() => {});

// Hosted mode, as production: accounts sign in with session cookies. db.ts
// reads these once, so every deck-builder module loads after they are set.
// A named origin, as production's: the browser session must not depend on the
// site being a numeric-loopback host (the SDK's direct-session gate).
const port = await freePort(), site = `http://localhost:${port}`;
const secret = randomBytes(32).toString("hex");
Object.assign(process.env, {
  DECKBUILDER_MODE: "hosted", DECKBUILDER_PUBLIC_ORIGIN: site, DECKBUILDER_DB: join(work, "site.sqlite"), DECKBUILDER_DATA: work,
  DECKBUILDER_OPERATOR_NAME: "Disposable witness", DECKBUILDER_CONTACT_EMAIL: "witness@example.invalid",
  BETTER_AUTH_SECRET: secret, DISCORD_CLIENT_ID: "witness", DISCORD_CLIENT_SECRET: "witness", DECKBUILDER_INVITES_REQUIRED: "0",
});
for (const name of ["DECKBUILDER_CLAIM_CODE", "DECKBUILDER_TRUST_PROXY"]) delete process.env[name];
const { openDb } = await import("../../deck-builder/src/db.ts");
const { beginSignup, createHostedAuth, provisionIdentity } = await import("../../deck-builder/src/auth.ts");
const { createHost } = await import("../../deck-builder/src/host.ts");
const { ingestCards } = await import("../../deck-builder/src/ingest.ts");
const { createDeck } = await import("../../deck-builder/src/deck/service.ts");
const { applyChanges } = await import("../../deck-builder/src/deck/membership.ts");
const { isApplicationPath } = await import("../../multiverse/src/page-paths.ts");
const sdk = await import("@multiverse/game-server-sdk");
const db = openDb(process.env.DECKBUILDER_DB!);
const auth = await createHostedAuth(db).ready;
const id = randomUUID();
const owner = provisionIdentity(db, { id, name: `Witness ${id}` }, beginSignup(db, "", true));
db.prepare("INSERT INTO user(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,?,?)").run(id, "Disposable witness", `${id}@example.invalid`, Date.now(), Date.now());
const session = await auth.internalAdapter.createSession(id);
if (!session) throw new Error("session");
const cookie = encodeURIComponent(`${session.token}.${createHmac("sha256", secret).update(session.token).digest("base64")}`);
const ownerHeaders = { Cookie: `better-auth.session_token=${cookie}`, Origin: site, "Content-Type": "application/json" };
const api = async (path: string, body?: unknown) => {
  const response = await fetch(site + path, { method: body ? "POST" : "GET", headers: ownerHeaders, body: body ? JSON.stringify(body) : undefined });
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return response.json();
};

// The site records every hello's build; the test composition admits it.
const hellos: { identity: GameIdentity; payload_sha256: string | null }[] = [];
const host = await createHost({ mode: "hosted", port, databasePath: process.env.DECKBUILDER_DB, dataDirectory: work, backgroundJobs: false, webDist: dist, isApplicationPath,
  application: gameApplication({ browser_session_qualified: false, operation_timeout_ms: 150_000,
    self_hosted: { build_qualified: (identity, payload_sha256) => { hellos.push({ identity, payload_sha256 }); return true; } } }) });
await host.start();
step(`site ${site} (hosted mode, disposable database, one account); bundle ${cached ? "cached" : "building"}`);

const serverData = join(work, "server");
const output: string[] = [];
const browser = await browserLaunch;
const summary: Record<string, unknown> = {};
let server: ChildProcess | undefined;
try {
  // The first launch retires the flat catalog after selecting the build.
  await Promise.all([profileRead, deckRead]);
  const launchServer = () => { const child = spawn(packaged, ["--site", site, "--data", serverData, "--name", "witness-box"],
    { cwd: work, env: Object.fromEntries(["PATH", "HOME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "MULTIVERSE_NATIVE_EXECUTABLE"].flatMap(k => process.env[k] ? [[k, process.env[k]]] : [])), stdio: ["ignore", "pipe", "pipe"] });
  child.stdout!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n")));
  child.stderr!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n").map(l => `stderr: ${l}`)));
    return child; };
  server = launchServer();
  // The driver stops and starts this run's own server.
  const srv = { data: serverData, work, get running() { return !!server && server.exitCode === null && server.signalCode === null; },
    stop: async (signal: NodeJS.Signals = "SIGTERM") => { if (!srv.running) return "not running"; const exited = new Promise(r => server!.once("exit", (c, s) => r([c, s]))); server!.kill(signal); return await exited; },
    start: async () => { if (srv.running) return "running"; const from = output.length; server = launchServer(); await until(() => output.slice(from).includes("Connected."), "server reconnect", 60_000); return output.slice(from); } };
  // The owner's deck is a real one the download's engine plays, from exact pinned Oracle records.
  const profile = JSON.parse((await profileRead).stdout);
  const identity: GameIdentity = { profile: profile.profile, catalog_sha256: profile.catalog_sha256, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };
  check(sameIdentity(download.identity, identity), "download_identity");
  const selected = await deckRead;
  const names = new Map(selected.records.map(c => [c.oracle_id, c.name]));
  ingestCards(db, [...new Map([...selected.records, ...selected.others, ...selected.bots.flatMap(b => b.records)].map((r: any) => [r.oracle_id, r])).values()] as Parameters<typeof ingestCards>[1]);
  const actor = { user_id: owner.user_id, via: "ui" as const, label: "ui" };
  const deck = createDeck(db, actor, "Self-hosted witness");
  applyChanges(db, actor, deck, selected.cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: selected.commanders.includes(c.oracle_id) ? "commander" : "card" })), { kind: "import" });
  const plain = createDeck(db, actor, "Plain deck");
  applyChanges(db, actor, plain, selected.cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: selected.commanders.includes(c.oracle_id) ? "commander" : "card" })), { kind: "import" });
  const putLook = async (look: unknown) => { const r = await fetch(`${site}/api/preferences/table`, { method: "PUT", headers: ownerHeaders, body: JSON.stringify(look) }); return [r.status, await r.json()]; };
  const idOf = (name: string) => (db.prepare("SELECT oracle_id FROM cards WHERE name=?").get(name) as any)?.oracle_id;
  const LOOKS = { account: { mat: idOf("Forbidden Orchard"), intensity: 80, dice: "Celestial", sleeve: "Eclipse" }, deck: { deck_id: deck, mat: idOf("Dark Depths"), intensity: 80, dice: process.env.RG_DIE ?? "Obsidian", sleeve: "Wildfire" } };
  if (process.env.RG_LOOK) for (const look of [LOOKS.account, LOOKS.deck]) step("look " + JSON.stringify(await putLook(look)).slice(0, 300));
  const plainRevision = (db.prepare("SELECT revision FROM decks WHERE id=?").get(plain) as any).revision;
  const botSeats = BOARDS ? [1, 2, 3].map(() => ({ deck_id: plain, expected_revision: plainRevision })) : selected.bots.map((b, i) => { const id = createDeck(db, actor, `Bot ${i + 1} ${b.precon}`); applyChanges(db, actor, id, b.cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: b.commanders.includes(c.oracle_id) ? "commander" : "card" })), { kind: "import" }); return { deck_id: id, expected_revision: (db.prepare("SELECT revision FROM decks WHERE id=?").get(id) as any).revision }; });

  // The server connects to the owner's account with its printed code.
  const code = await until(() => output.map(l => /enter ([A-Z]{4}-[A-Z]{4})$/.exec(l)?.[1]).find(Boolean), "pairing code");
  const { pairing } = await api("/api/servers/connect/preview", { code }) as { pairing: { code: string; name: string } };
  const { server: box } = await api("/api/servers/connect", { code: pairing.code, name: pairing.name }) as { server: { id: string; name: string } };
  await until(() => output.includes("Connected."), "relay connection");
  const humanOrigin = (JSON.parse(readFileSync(join(serverData, "config.json"), "utf8")) as { human_origin: string }).human_origin;
  // The site saw the download's own digest in hello.
  check(hellos.length > 0 && hellos.every(h => sameIdentity(h.identity, identity) && h.payload_sha256 === download.payload_sha256), "hello_build");
  step(`server ${box.name} connected; hello payload ${hellos[0]!.payload_sha256}`);

  // Read-only observer of the owner's browser: the seat grant, the relayed
  // native reads and the one command the table sends. A match plays on its own
  // catalog, which the site records when the game starts.
  const matchCatalog = (game: string) => (db.prepare("SELECT record_json FROM game_launches WHERE id=?").all(game) as { record_json: string }[])
    .map(row => (JSON.parse(row.record_json) as GameRecord).catalog_sha256)[0];
  const seen = { grants: [] as SeatBootstrap[], clientConfig: 0, manifest: 0, presentations: 0, observation: null as Observation | null, submitted: 0, accepted: 0, lazy: false, statuses: {} as Record<string, number> };
  const see = (observation: Observation | null) => {
    if (!observation) return;
    check(observation.view.viewer === 0, "qualified_observation");
    seen.observation = observation;
  };
  const checkPresentationBody = (value: { catalog_sha256: string; cards: { oracle_id: string; faces: { name: string }[] }[] }) => {
    if (BOARDS) { seen.presentations++; return; } check(value.catalog_sha256 === seen.grants[0]?.catalog_sha256, "presentation_catalog");
    for (const [oracle_id, name] of names) {
      const found = value.cards.find(row => row.oracle_id === oracle_id);
      check(found && found.faces.map(f => f.name).join(" // ") === name, "presentation_frozen_names");
    }
    seen.presentations++;
  };
  const checkResumePayload = (value: { viewer: number; profile: string; engine_build_id: string; server_build_id: string; catalog_sha256: string; state: { status: string; observation?: Observation } }) => {
    if (BOARDS) { if (value.state.status === "available") see(value.state.observation ?? null); return; }
    check(value.viewer === 0 && value.profile === identity.profile && value.engine_build_id === identity.engine_build_id
      && value.server_build_id === identity.server_build_id && (BOARDS || value.catalog_sha256 === seen.grants[0]?.catalog_sha256), "resume_identity");
    if (value.state.status === "available") see(value.state.observation ?? null);
  };
  const inspect = async (response: Response) => {
    const url = new URL(response.url()), path = url.pathname, status = response.status();
    if (url.origin !== site) return;
    if (/\/assets\/live-game-[^/]+\.js$/.test(path)) seen.lazy = true;
    const method = response.request().method();
    if (method === "POST" && /^\/api\/games(\/[a-f0-9]{32}\/resume)?$/.test(path) && status === 200) {
      const payload = await response.json();
      if (payload.opening) {
        const grant = sdk.parseSeatBootstrap(payload.opening.bootstrap_file);
        check(grant.viewer === 0 && grant.server_origin === humanOrigin && grant.engine_build_id === identity.engine_build_id
          && grant.server_build_id === identity.server_build_id && !!grant.catalog_sha256 && grant.catalog_sha256 === matchCatalog(grant.match_id), "grant_identity");
        seen.grants.push(grant);
        seen.clientConfig++;
        if (payload.opening.presentation_body) checkPresentationBody(JSON.parse(payload.opening.presentation_body));
        checkResumePayload(JSON.parse(payload.opening.resume));
      }
      return;
    }
    if (/^\/api\/games\/[a-f0-9]{32}\/seat$/.test(path) && status === 200) {
      const payload = await response.json();
      const grant = sdk.parseSeatBootstrap(payload.bootstrap_file);
      check(grant.viewer === 0 && grant.server_origin === humanOrigin && grant.engine_build_id === identity.engine_build_id
        && grant.server_build_id === identity.server_build_id && !!grant.catalog_sha256 && grant.catalog_sha256 === matchCatalog(grant.match_id), "grant_identity");
      seen.grants.push(grant);
      if (payload.opening) {
        seen.clientConfig++;
        if (payload.opening.presentation_body) checkPresentationBody(JSON.parse(payload.opening.presentation_body));
        checkResumePayload(JSON.parse(payload.opening.resume));
      }
      return;
    }
    if (!/^\/api\/games\/[a-f0-9]{32}\/native\//.test(path)) return;
    if (/payment.advice/.test(path) && status === 200) { const value = await response.json(); const a = value?.advice ?? value; const v = seen.observation?.view, d = seen.observation?.decision;
      appendEvents(join(RG, "advice.jsonl"), JSON.stringify({ at: Date.now(), t: v?.turn.number, kind: a?.kind ?? null, hint: d?.mana_hint ?? null, bytes: JSON.stringify(value).length }) + "\n");
      if (a?.kind !== "plan") { const n = (globalThis as any).adviceNone = ((globalThis as any).adviceNone ?? 0) + 1; writeFileSync(join(RG, `advice-${a?.kind ?? "null"}-${n}.json`), JSON.stringify({ request: response.request().postData(), response: value, observation: seen.observation })); } }
    const tail = /\/matches\/[a-f0-9]+\/(.+)$/.exec(path)?.[1] ?? path.split("/").at(-1)!;
    const operation = /\/presentation\/[a-f0-9]{64}\.json$/.test(path) ? "artifact" : tail === "commands" && method === "POST" ? "submit"
      : /^commands\/[^/]+$/.test(tail) ? "execution" : tail.replace(/[a-f0-9]{16,}/g, "id");
    seen.statuses[`${operation}_${status}`] = (seen.statuses[`${operation}_${status}`] ?? 0) + 1;
    // Transport answers (rate limit, server away) never prove disposition.
    if ([429, 502, 503, 504].includes(status) || (status === 404 && ["presentation", "execution"].includes(operation))) return;
    check(status === 200, `native_${operation}_http`);
    if (operation === "client-config.json") { seen.clientConfig++; return; }
    const value = await response.json();
    if (operation === "manifest") seen.manifest++;
    else if (operation === "artifact") checkPresentationBody(value);
    else if (operation === "resume") checkResumePayload(value);
    else if (operation === "events") {
      // Changes rebuild on the last view seen; a mismatch waits for the app's resume.
      const page = await sdk.resolvePage(seen.observation, value).catch(() => null);
      if (page?.entries?.length) appendEvents(join(RG, "events.jsonl"), JSON.stringify({ t: Date.now(), raw: value }) + "\n");
      for (const entry of page?.entries ?? []) if (entry.publication.kind === "view_replaced") see(entry.publication.observation);
    } else if (operation === "submit") {
      seen.submitted++;
      check(value.status === "accepted" && value.command_id === sdk.parsePreparedCommand(response.request().postData()!).envelope.command_id, "human_command_rejected");
      seen.accepted++;
    }
  };
  await bundled;
  const W = Number(process.env.RG_W ?? 1024);
  const context = await browser.newContext({ viewport: { width: W, height: W >= 2560 ? 1440 : W >= 1920 ? 1080 : W >= 1440 ? 900 : 768 }, serviceWorkers: "block" });
  const BOTS = (process.env.RG_BOTS ?? "").split(",").filter(Boolean).map(Number);
  if (BOTS.length === 3) await context.route(/\/api\/games(\/[a-z-]+)?$/, async route => {
    const req = route.request(); const body = req.postData();
    if (req.method() === "POST" && body && body.includes('"seats"')) {
      const json = JSON.parse(body); if (!Array.isArray(json.seats)) return route.continue(); json.seats = [json.seats[0], ...botSeats];
      console.log("seats rewritten", req.url(), JSON.stringify(json.seats));
      return route.continue({ postData: JSON.stringify(json) });
    }
    return route.continue();
  });
  await context.addCookies([{ name: "better-auth.session_token", value: cookie, url: site, httpOnly: true, sameSite: "Lax" }]);
  const cerr: string[] = []; (globalThis as any).cerr = cerr;
  const { appendFileSync } = await import("node:fs");
  context.on("page", page => { page.on("pageerror", error => { pageErrors++; cerr.push(`${new Date().toISOString()} PAGEERROR ${error.stack}`); console.error(`page error: ${error.message}`); });
    page.on("console", m => { if (m.type() === "error" || m.type() === "warning") { cerr.push(`${new Date().toISOString()} ${m.type()} ${m.text()}`); } }); });
  await context.addInitScript({ path: join(RG, "../instrument.js") }); await context.addInitScript({ path: join(RG, "../looks.js") });
  context.on("response", response => void inspect(response).catch(error => faults.push(error instanceof Error && error.message.startsWith("audit failed: ") ? error.message.slice(14) : `observer: ${error}`)));
  const page = await context.newPage();
  page.on("response", r => { if (/admission/.test(r.url())) void r.text().then(t => console.log("admission", r.status(), t.slice(0, 1500))).catch(() => {}); });

  let firstGame = "";
  if (!BOARDS) {
  // New game: the picker offers the connected server; automatic admission enables Start game.
  await page.goto(`${site}/play?deck=${deck}`);
  const picker = page.getByRole("combobox", { name: "Server" });
  await until(async () => (await picker.textContent())?.includes("witness-box"), "picker chooses the connected server");
  check(await page.getByRole("button", { name: "Check compatibility" }).count() === 0, "no_manual_check_button");
  const start = page.getByRole("button", { name: "Start game" });
  await until(() => start.isEnabled(), "admitted on the server", 150_000);
  check(isLazyLiveGameSplit(dist), "session_lazy_chunk_split");
  if (process.env.RG_LOOK) { const cdp = await context.newCDPSession(page), dir = join(RG, "launch"); mkdirSync(dir, { recursive: true }); (globalThis as any).launchCast = cdp; let k = 0;
    cdp.on("Page.screencastFrame", (f: any) => { if (k++ < 900) writeFileSync(join(dir, `${String(Math.round(f.metadata.timestamp * 1000))}.jpg`), Buffer.from(f.data, "base64")); void cdp.send("Page.screencastFrameAck", { sessionId: f.sessionId }).catch(() => {}); });
    await cdp.send("Page.startScreencast", { format: "jpeg", quality: 60, everyNthFrame: 1 }); }
  await start.click();
  await page.waitForURL(/\/play\/games\/[a-f0-9]{32}/, { timeout: 150_000 });
  const game = /\/play\/games\/([a-f0-9]{32})/.exec(page.url())![1]!; firstGame = game;
  const record = () => (db.prepare("SELECT record_json FROM game_launches WHERE id=? AND user_id=?").all(game, owner.user_id) as { record_json: string }[])
    .map(row => JSON.parse(row.record_json) as GameRecord)[0];
  const active = await until(() => record()?.state === "active" && record(), "game active", 150_000);
  check(active.server === box.id && sameIdentity(active.identity, identity), "game_on_picked_server");
  step(`game ${game} active on ${box.name}, started from New game`);

  // The table loads its grant, client config, artifact and opening
  // observation through the relay without reading manifest, and names the opening hand.
  await until(() => seen.grants.length > 0 && seen.clientConfig > 0 && seen.presentations > 0 && seen.observation?.decision?.reason.reason === "opening_hand", "opening table over the relay", 150_000);
  check(seen.manifest === 0, "browser_no_manifest");
  step("table_seat "+JSON.stringify([seen.lazy, seen.grants.map(g => g.match_id === game)]));
  const opening = seen.observation!.view.objects.filter(o => o.owner === 0 && (o.zone.zone === "hand" || o.zone.zone === "command"));
  check(opening.some(o => o.zone.zone === "hand") && opening.some(o => o.zone.zone === "command"), "opening_hand_and_commander");
  const faces = opening.map(o => names.get(o.oracle_id)?.split(" // ")[0]);
  check(faces.every(Boolean), "frozen_card_name");
  await until(async () => (await Promise.all(faces.map(async face => await page.locator(`[aria-label*=${JSON.stringify(face)}]`).count() > 0 || await page.getByText(face!).count() > 0))).every(Boolean), "opening hand named", 20_000);
  step(`table open over the relay: ${faces.length} opening cards named from the artifact (deck from "${selected.precon}")`);

  if (process.env.RG_LOOK) { await (globalThis as any).launchCast.send("Page.stopScreencast"); writeFileSync(join(RG, "launch.json"), JSON.stringify(await page.evaluate(() => (window as any).__lk), null, 1)); step("launch frames kept"); }
  // One human command: Keep (RG_NOKEEP leaves the opening hand to the driver).
  if (!process.env.RG_NOKEEP) { await page.getByRole("button", { name: /^Keep/ }).first().click();
  await until(() => seen.accepted > 0, "Keep accepted", 60_000); }
  check(seen.submitted === seen.accepted && pageErrors === 0 && faults.length === 0, "table_healthy");
  await page.screenshot({ path: join(out, "table.png") });
  step("Keep accepted by the server");
  }
  // Starts a game from a hand-built board, ending any open one, and opens its table.
  const startBoard = async (board: unknown, opponents: string[], deckId: unknown = deck) => {
    for (const row of ((await api("/api/games")) as any).games) if (!/completed|interrupted/.test(row.state)) await api(`/api/games/${row.id}/end`, {});
    const checked = await api("/api/games/board/check", { board, server_id: box.id }) as any;
    if (checked.admission.state !== "supported") return checked;
    seen.observation = null;
    const got = await api("/api/games", { board, opponents, deck_id: deckId, request_id: randomUUID().replaceAll("-", ""), server_id: box.id }) as any;
    if (!got.game) return got;
    firstGame = got.game.id; await page.goto(`${site}/play/games/${got.game.id}`);
    await until(() => !!seen.observation, "board table", 60_000);
    return { started: got.game.id };
  };

  step("keep done; control server up");
  const { createServer } = await import("node:http");
  const ctl = createServer(async (req, res) => {
    let body = ""; for await (const chunk of req) body += chunk;
    if (body.trim() === "QUIT") { res.end("bye"); ctl.close(); return; }
    try {
      const game = /\/play\/games\/([a-f0-9]{32})/.exec(page.url())?.[1] ?? firstGame;
      const fn = new Function("srv", "context", "deck", "site", "page", "out", "seen", "db", "game", "faults", "pageErrors", "output", "cerr", "startBoard", "X", `return (async () => { ${body} })()`);
      const value = await fn(srv, context, deck, site, page, out, seen, db, game, faults, pageErrors, output, cerr, startBoard, { plain, putLook, LOOKS, idOf });
      res.end(JSON.stringify({ ok: true, value }, null, 1));
    } catch (error) { res.end(JSON.stringify({ ok: false, error: String(error) })); }
  });
  const ctlPort = await freePort();
  ctl.listen(ctlPort, "127.0.0.1");
  writeFileSync(join(RG, "ctl.port"), String(ctlPort));
  await new Promise<void>((done) => { ctl.on("close", () => done()); setTimeout(done, 480 * 60_000); });
} catch (error) {
  console.error(output.join("\n"));
  throw error;
} finally {
  await browser.close();
  if (server && server.exitCode === null && server.signalCode === null) { const exited = new Promise(r => server!.once("exit", r)); server.kill("SIGTERM"); await exited; }
  await host.close(); db.close();
  execFileSync("rm", ["-rf", work]);
}
process.exit(0);
