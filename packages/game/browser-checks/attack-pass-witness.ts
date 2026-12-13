// Release witness for docs/self-hosted-server.md: the unpacked download
// connects to a hosted-mode site on localhost with an account, a game starts on
// it from the site's New game flow, and the table opens through the relay
// (client config, manifest, seat grant), names the opening hand from the
// frozen presentation artifact, and the server accepts one human command
// (Keep). The hello's payload digest must match the download's build.json.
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
import { chromium, type Response } from "@playwright/test";
import type { Observation, SeatBootstrap } from "@multiverse/game-server-sdk";
import { gameApplication } from "../server/index.ts";
import { freePort, repository } from "./lib/product-session-fixture.ts";
import { INSTALL_ENV, installedBuild, realDeck } from "./lib/real-deck.ts";
import type { GameIdentity, GameRecord } from "../shared/contracts.ts";
import { schemaSha256, trackedSchema } from "../../game-server/sdk/scripts/protocol-schema.mjs";

const started = Date.now();
const { values } = parseArgs({ options: { out: { type: "string" }, server: { type: "string" }, rtt: { type: "string" }, trace: { type: "boolean" }, casts: { type: "string" } } });
const RTT = Number(values.rtt ?? 100);
if (!values.out || !values.server) throw new Error("Pass --out DIR and --server <unpacked multiverse-server/multiverse-server>");
const out = resolve(values.out); mkdirSync(out, { recursive: true });
const packaged = resolve(values.server), buildRoot = installedBuild(packaged), native = join(buildRoot, "bin/mtg-server");
const work = mkdtempSync(join(process.env.XDG_RUNTIME_DIR ?? "/tmp", "self-hosted-witness-"));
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
    if (faults.length || pageErrors) throw new Error(`${what}: ${pageErrors} page errors; faults ${faults.join(", ")}`);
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
const browserLaunch = chromium.launch();
const profileRead = promisify(execFile)(native, ["lifecycle-profile", download.identity.profile], { encoding: "utf8", maxBuffer: 64 << 20, env: INSTALL_ENV });
const deckRead = realDeck(native);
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
  server = spawn(packaged, ["--site", site, "--data", serverData, "--name", "witness-box"],
    { cwd: work, env: Object.fromEntries(["PATH", "HOME", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"].flatMap(k => process.env[k] ? [[k, process.env[k]]] : [])), stdio: ["ignore", "pipe", "pipe"] });
  server.stdout!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n")));
  server.stderr!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n").map(l => `stderr: ${l}`)));
  // The owner's deck is a real one the download's engine plays (lib/real-deck.ts).
  const profile = JSON.parse((await profileRead).stdout);
  const identity: GameIdentity = { profile: profile.profile, catalog_sha256: profile.catalog_sha256, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };
  check(sameIdentity(download.identity, identity), "download_identity");
  const selected = await deckRead;
  const names = new Map(selected.records.map(c => [c.oracle_id, c.name]));
  ingestCards(db, selected.records as Parameters<typeof ingestCards>[1]);
  const actor = { user_id: owner.user_id, via: "ui" as const, label: "ui" };
  const deck = createDeck(db, actor, "Self-hosted witness");
  applyChanges(db, actor, deck, selected.cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: c.oracle_id === selected.commander ? "commander" : "card" })), { kind: "import" });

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
  // native reads and the one command the table sends.
  const seen = { grants: [] as SeatBootstrap[], clientConfig: 0, manifest: 0, presentations: 0, observation: null as Observation | null, submitted: 0, accepted: 0, lazy: false, statuses: {} as Record<string, number> };
  const see = (observation: Observation | null) => {
    if (!observation) return;
    check(observation.view.viewer === 0, "qualified_observation");
    seen.observation = observation;
  };
  const checkPresentationBody = (value: { catalog_sha256: string; cards: { oracle_id: string; faces: { name: string }[] }[] }) => {
    check(value.catalog_sha256 === seen.grants[0]?.catalog_sha256, "presentation_catalog");
    for (const [oracle_id, name] of names) {
      const found = value.cards.find(row => row.oracle_id === oracle_id);
      check(found && found.faces.map(f => f.name).join(" // ") === name, "presentation_frozen_names");
    }
    seen.presentations++;
  };
  const checkResumePayload = (value: { viewer: number; profile: string; engine_build_id: string; server_build_id: string; catalog_sha256: string; state: { status: string; observation?: Observation } }) => {
    check(value.viewer === 0 && value.profile === identity.profile && value.engine_build_id === identity.engine_build_id
      && value.server_build_id === identity.server_build_id && value.catalog_sha256 === seen.grants[0]?.catalog_sha256, "resume_identity");
    if (value.state.status === "available") see(value.state.observation ?? null);
  };
  const inspect = async (response: Response) => {
    const url = new URL(response.url()), path = url.pathname, status = response.status();
    if (url.origin !== site) return;
    if (/\/assets\/live-game-[^/]+\.js$/.test(path)) seen.lazy = true;
    const method = response.request().method();
    if (method === "POST" && path === "/api/games" && status === 200) {
      const payload = await response.json();
      if (payload.opening) {
        const grant = sdk.parseSeatBootstrap(payload.opening.bootstrap_file);
        check(grant.viewer === 0 && grant.server_origin === humanOrigin && grant.engine_build_id === identity.engine_build_id
          && grant.server_build_id === identity.server_build_id && !!grant.catalog_sha256, "grant_identity");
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
        && grant.server_build_id === identity.server_build_id && !!grant.catalog_sha256, "grant_identity");
      seen.grants.push(grant);
      if (payload.opening) {
        seen.clientConfig++;
        if (payload.opening.presentation_body) checkPresentationBody(JSON.parse(payload.opening.presentation_body));
        checkResumePayload(JSON.parse(payload.opening.resume));
      }
      return;
    }
    if (!/^\/api\/games\/[a-f0-9]{32}\/native\//.test(path)) return;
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
      for (const entry of page?.entries ?? []) if (entry.publication.kind === "view_replaced") see(entry.publication.observation);
    } else if (operation === "submit") {
      seen.submitted++;
      check(value.status === "accepted" && value.command_id === sdk.parsePreparedCommand(response.request().postData()!).envelope.command_id, "human_command_rejected");
      seen.accepted++;
    }
  };
  await bundled;
  const context = await browser.newContext({ viewport: { width: 1280, height: 860 }, serviceWorkers: "block", reducedMotion: "reduce" });
  await context.addCookies([{ name: "better-auth.session_token", value: cookie, url: site, httpOnly: true, sameSite: "Lax" }]);
  context.on("page", page => page.on("pageerror", error => { pageErrors++; console.error(`page error: ${error.message}`); }));
  context.on("response", response => void inspect(response).catch(error => faults.push(error instanceof Error && error.message.startsWith("audit failed: ") ? error.message.slice(14) : `observer: ${error}`)));
  await context.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    const net: Record<string, unknown>[] = []; w.__net = net; w.__click = 0;
    const stops = JSON.stringify({ own: ["precombat_main", "declare_attackers", "postcombat_main"], others: [], stack: "others", attacked: true, idle: true });
    const get = Storage.prototype.getItem;
    Storage.prototype.getItem = function (key: string) { return key.startsWith("multiverse.game.stops.v2:") && !(this as Storage & { __set?: boolean }).__set ? stops : get.call(this, key); };
    const set = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key: string, value: string) { if (key.startsWith("multiverse.game.stops.v2:")) (this as Storage & { __set?: boolean }).__set = true; return set.call(this, key, value); };
    document.addEventListener("click", () => { w.__click = performance.now(); }, true);
    const long: { start: number; ms: number }[] = []; w.__long = long;
    try { new PerformanceObserver(list => { for (const e of list.getEntries()) long.push({ start: e.startTime, ms: Math.round(e.duration) }); }).observe({ type: "longtask", buffered: true }); } catch { /* Firefox */ }
    const original = window.fetch.bind(window);
    window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
      if (!url.includes("/native/")) return original(input, init);
      const path = new URL(url, location.href).pathname;
      const op = (init?.method ?? "GET") + " " + (/\/matches\/[a-f0-9]+\/(.+)$/.exec(path)?.[1] ?? path.split("/").at(-1)!).replace(/[a-f0-9]{16,}/g, "id");
      const entry: Record<string, unknown> = { op, start: performance.now() }; net.push(entry);
      try {
        const response = await original(input, init);
        entry.status = response.status;
        void response.clone().text().then(t => { entry.end = performance.now(); entry.bytes = t.length; if (op.includes("payment-advice")) entry.kind = t.slice(0, 160); if (/draft-check|autopilot/.test(op)) { entry.kind = t.slice(0, 300); entry.body = String(init?.body ?? "").slice(0, 300); } }, () => { entry.end = performance.now(); entry.aborted = true; });
        return response;
      } catch (error) { entry.end = performance.now(); entry.aborted = true; throw error; }
    };
  });
  // Simulated relay distance: half the round trip on the way out, half back.
  if (RTT > 0) await context.route(/\/api\/games\/[a-f0-9]{32}\/native\//, async route => {
    await new Promise(r => setTimeout(r, RTT / 2));
    let response;
    try { response = await route.fetch({ timeout: 0 }); } catch { return route.abort().catch(() => {}); }
    await new Promise(r => setTimeout(r, RTT / 2));
    await route.fulfill({ response }).catch(() => {});
  });
  const page = await context.newPage();

  // New game: the picker offers the connected server; automatic admission enables Start game.
  await page.goto(`${site}/play?deck=${deck}`);
  const picker = page.getByRole("combobox", { name: "Server" });
  await until(async () => (await picker.textContent())?.includes("witness-box"), "picker chooses the connected server");
  const start = page.getByRole("button", { name: "Start game" });
  await until(() => start.isEnabled(), "admitted on the server", 150_000);

  await start.click();
  await page.waitForURL(/\/play\/games\/[a-f0-9]{32}/, { timeout: 150_000 });
  const game = /\/play\/games\/([a-f0-9]{32})/.exec(page.url())![1]!;
  const record = () => (db.prepare("SELECT record_json FROM game_launches WHERE id=? AND user_id=?").all(game, owner.user_id) as { record_json: string }[])
    .map(row => JSON.parse(row.record_json) as GameRecord)[0];
  const active = await until(() => record()?.state === "active" && record(), "game active", 150_000);
  check(active.server === box.id && sameIdentity(active.identity, identity), "game_on_picked_server");
  step(`game ${game} active on ${box.name}, started from New game`);

  // The table loads its grant, client config, artifact and opening
  // observation through the relay without reading manifest, and names the opening hand.
  await until(() => seen.grants.length > 0 && seen.clientConfig > 0 && seen.presentations > 0 && seen.observation?.decision?.reason.reason === "opening_hand", "opening table over the relay", 150_000);
  check(seen.manifest === 0, "browser_no_manifest");
  check(seen.lazy && seen.grants.every(g => g.match_id === game), "table_seat");
  const opening = seen.observation!.view.objects.filter(o => o.owner === 0 && (o.zone.zone === "hand" || o.zone.zone === "command"));
  check(opening.some(o => o.zone.zone === "hand") && opening.some(o => o.zone.zone === "command"), "opening_hand_and_commander");
  const faces = opening.map(o => names.get(o.oracle_id)?.split(" // ")[0]);
  check(faces.every(Boolean), "frozen_card_name");
  await until(async () => (await Promise.all(faces.map(async face => await page.locator(`[aria-label*=${JSON.stringify(face)}]`).count() > 0 || await page.getByText(face!).count() > 0))).every(Boolean), "opening hand named", 20_000);
  step(`table open over the relay: ${faces.length} opening cards named from the frozen artifact`);

  // Measured play: Keep, then each turn play a land and cast what core
  // offers, timing each human click to the table's next ready state.
  const timings: { step: string; ms: number; requests: string[] }[] = [];
  const ready = {
    // Our priority decision is current: the bar's Pass/Resolve is enabled.
    pass: `[...document.querySelectorAll("button")].some(b => /^(Pass|Resolve)/.test(b.textContent.trim()) && !b.disabled) && !document.body.textContent.includes("Auto-paying")`,
    // The payment strip is open; its Pay waits for core's answer on the staged plan.
    strip: `!!document.querySelector('[aria-label="Pay mana"]')`,
    payEnabled: `[...document.querySelectorAll("button")].some(b => /^Pay( ·|$)/.test(b.getAttribute("aria-label") ?? "") && !b.disabled)`,
  };
  // The strip's cost label, which takes core's answer on the staged plan.
  const costLabel = `[...document.querySelectorAll('[role="img"][aria-label]')].map(e => e.getAttribute("aria-label")).find(l => /remaining|covered|checking/.test(l)) ?? ""`;
  const staged = `document.querySelectorAll('[aria-label^="Choosable: Undo "]').length`;
  /** A lit mana source no neighbouring tapped card covers, a basic-typed land (one output) first, or null. */
  const openSource = async () => {
    const lit = page.locator('[aria-label^="Choosable: Activate mana ability"]');
    const open = await lit.evaluateAll(els => {
      const ok = els.map(e => { const r = e.getBoundingClientRect(); return e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)); });
      const basic = els.findIndex((e, i) => ok[i] && /Now: land — /.test(e.getAttribute("aria-label") ?? ""));
      return basic >= 0 ? basic : ok.indexOf(true);
    });
    return open < 0 ? null : lit.nth(open);
  };
  /** Leaves a payment it can't finish: the strip's Cancel, else Escape. */
  const leave = async () => {
    const cancel = page.locator("button:not([disabled])").filter({ hasText: /^Cancel$/ }).first();
    if (await cancel.count()) await cancel.click(); else await page.keyboard.press("Escape");
  };
  const net = () => page.evaluate(() => (window as unknown as { __net: { op: string; start: number; end?: number; status?: number; bytes?: number; aborted?: boolean; kind?: string }[] }).__net);
  async function measure(name: string, click: () => Promise<void>, conditions: Record<string, string>, ms = 30_000) {
    const before = (await net()).length;
    const trace = values.trace && /^(play land 1|auto-pay 1)$/.test(name);
    if (trace) await browser.startTracing(page, { path: join(out, `${name.replaceAll(" ", "-")}.trace.json`), categories: ["devtools.timeline", "disabled-by-default-devtools.timeline", "v8.execute", "blink.user_timing", "loading"] });
    await click();
    const result = await page.evaluate(({ conditions, ms }) => new Promise<Record<string, number>>(resolve => {
      const w = window as unknown as { __click: number };
      const clicked = w.__click, out: Record<string, number> = {};
      const checks = Object.entries(conditions).map(([key, expr]) => [key, new Function(`return (${expr})`)] as const);
      const tick = () => {
        const now = performance.now();
        for (const [key, fn] of checks) if (out[key] === undefined && fn()) out[key] = Math.round(now - clicked);
        if (checks.every(([key]) => out[key] !== undefined) || now - clicked > ms) { resolve(out); return; }
        setTimeout(tick, 2);
      };
      tick();
    }), { conditions, ms });
    const clickedAt = await page.evaluate(() => (window as unknown as { __click: number }).__click);
    const requests = (await net()).slice(before).filter(e => e.start >= clickedAt - 5).map(e => `${e.op} +${Math.round(e.start - clickedAt)}→${e.end ? Math.round(e.end - clickedAt) : "…"}${e.status && e.status !== 200 ? ` [${e.status}]` : ""}${e.aborted ? " (aborted)" : ""}${e.bytes ? ` ${Math.round(e.bytes / 1024)}KiB` : ""}${e.kind ? ` ${e.kind}` : ""}`);
    const long = (await page.evaluate(() => (window as unknown as { __long: { start: number; ms: number }[] }).__long))
      .filter(t => t.start + t.ms >= clickedAt - 5 && t.start <= clickedAt + Math.max(...Object.values(result), 0)).map(t => `+${Math.round(t.start - clickedAt)}:${t.ms}ms`);
    if (long.length) requests.push(`long tasks ${long.join(" ")}`);
    for (const [key, value] of Object.entries(result)) timings.push({ step: `${name}: ${key}`, ms: value, requests });
    if (trace) await browser.stopTracing();
    step(`${name}: ${JSON.stringify(result)}\n    ${requests.join("\n    ")}`);
    return result;
  }
  await until(() => page.getByRole("button", { name: /^Keep/ }).first().isEnabled(), "keep enabled");
  await measure("keep", () => page.getByRole("button", { name: /^Keep/ }).first().click(), { anyChange: `!document.body.textContent.includes("Keep")` });
  const hand = page.locator("body");
  // ATTACK-PASS witness: stop on declare attackers, then check the bar.
  const shot = async (name: string) => { for (const w of [1280, 375]) { await page.setViewportSize({ width: w, height: w === 1280 ? 800 : 900 }); await page.waitForTimeout(250); await page.screenshot({ path: join(out, `${name}-${w}.png`) }); } await page.setViewportSize({ width: 1280, height: 800 }); };
  const button = (name: string) => page.locator("button").filter({ hasText: new RegExp(`^${name}`) });
  const barState = async () => page.evaluate(() => ({
    buttons: [...document.querySelectorAll("button")].map(b => `${b.textContent?.trim()}${(b as HTMLButtonElement).disabled ? " [disabled]" : ""}`).filter(t => /attack|Attack|Pass|Resolve|Clear/.test(t)),
    attackers: document.querySelectorAll('[aria-label^="Choosable: Attack"]').length,
    net: (window as unknown as { __net: Record<string, unknown>[] }).__net.filter(e => /draft-check|autopilot/.test(String(e.op))).slice(-8),
  }));
  const report: Record<string, unknown>[] = [];
  const note = async (what: string) => { const s = await barState(); report.push({ what, ...s }); step(`${what}: ${JSON.stringify(s)}`); return s; };
  let lands = 0, casts = 0, attacks = 0, prioToggled = false, lastSnap = "", lastRound = "";
  const tried = new Set<string>();
  for (let i = 0; i < 900 && attacks < 2; i++) {
    if (await page.getByRole("heading", { name: "Game complete" }).count()) break;
    { const head = (await page.locator("header").first().textContent().catch(() => "")) ?? "";
      const snap = `${head.slice(0, 40)} | lands ${lands} casts ${casts} | ${(await page.locator("button:not([disabled])").evaluateAll(els => els.map(e => e.textContent?.trim()).filter(Boolean).slice(0, 40))).join(", ")} | lit ${(await page.locator('[aria-label^="Choosable"]').evaluateAll(els => els.map(e => e.getAttribute("aria-label")?.slice(0, 40)))).join(" / ")}`;
      if (/Your turn/.test(head) && snap !== lastSnap) { step(`mine: ${snap}`); lastSnap = snap; }
      const round = /Round \d+/.exec(head)?.[0] ?? ""; if (round !== lastRound) { tried.clear(); lastRound = round; } }
    if (i % 40 === 0) step(`state ${i}: ${(await page.locator("header").first().textContent().catch(() => "")).slice(0, 80)} | ${(await page.locator("button").evaluateAll(els => els.map(e => `${e.textContent?.trim()}${(e as HTMLButtonElement).disabled ? "(x)" : ""}`).filter(Boolean).slice(0, 30))).join(", ")}`);
    const floating = page.getByRole("dialog", { name: "Pass with mana floating?" });
    if (await floating.count()) { await floating.getByRole("button", { name: /^Pass/ }).click(); continue; }
    const noAttacks = button("No attacks");
    if (await noAttacks.count() && await page.locator('[aria-label^="Choosable: Attack"]').count()) {
      attacks++;
      await note(`attack ${attacks} open`);
      await page.waitForTimeout(3000);
      const s = await note(`attack ${attacks} after 3s`);
      await shot(`attack-${attacks}-open`);
      if (attacks === 1) {
        // Bug 1: Space with an empty draft, then the decline button.
        await page.keyboard.press("Space"); await page.waitForTimeout(1500);
        await note(`attack 1 after Space`);
        if (await noAttacks.count()) { await noAttacks.first().click({ force: true }).catch(() => {}); await page.waitForTimeout(1500); await note("attack 1 after No attacks click"); }
        if (await noAttacks.count() && await page.locator('[aria-label^="Choosable: Attack"]').count()) { step("bug 1: still open; attacking to leave"); await page.locator('[aria-label^="Choosable: Attack"]').first().click(); await page.waitForTimeout(500); const target = page.locator("button:not([disabled])").filter({ hasText: /^Attack/ }); await target.last().click().catch(() => {}); await page.waitForTimeout(1500); }
      } else {
        // Bug 2: Josh's path: click the top bar's Attack step to drop its stop while the decision is open.
        await page.getByRole("group", { name: /^Steps of your turn/ }).getByRole("button", { name: "Attack", exact: true }).first().click({ timeout: 5000 }).catch((e) => step(`attack dot: ${String(e).slice(0, 120)}`));
        await page.waitForTimeout(3000);
        await note("attack 2 after stop unchecked");
        await shot("attack-2-after-uncheck");
      }
      continue;
    }
    const land = hand.locator('[aria-label*="Choosable: Play"]').first();
    const castable = await page.locator('[aria-label*="Choosable: Cast"]').all();
    const passReady = async () => await page.evaluate(`[...document.querySelectorAll("button")].some(b => /^(Pass|Resolve)/.test(b.textContent.trim()) && !b.disabled) && !document.body.textContent.includes("Auto-paying")`) as boolean;
    if (await passReady() && await land.count() && lands < 8) { lands++; await land.click(); await page.waitForTimeout(600); continue; }
    let spell = null, spellLabel = "";
    for (const card of castable) { const label = await card.getAttribute("aria-label") ?? ""; if (!tried.has(label)) { spell = card; spellLabel = label; break; } }
    if (await passReady() && spell && lands > 0) {
      tried.add(spellLabel);
      await spell.click(); await page.waitForTimeout(1200);
      const target = page.locator("button:not([disabled])").filter({ hasText: /^Target$/ }).first();
      if (await target.count()) { await target.click(); await page.waitForTimeout(800); }
      const auto = page.locator("button:not([disabled])").filter({ hasText: /^Auto$/ }).first();
      if (await auto.count()) { await auto.click(); await page.waitForTimeout(800); }
      const pay = page.locator("button:not([disabled])").filter({ hasText: /^Pay/ }).first();
      if (await pay.count()) { await pay.click(); await page.waitForTimeout(1500); casts++; }
      else { const cancel = page.locator("button:not([disabled])").filter({ hasText: /^Cancel/ }).first(); if (await cancel.count()) await cancel.click(); else await page.keyboard.press("Escape"); await page.waitForTimeout(400); }
      continue;
    }
    if (await passReady()) {
      // Priority case of bug 2, once: uncheck the stop for the step we hold priority in.
      const header = await page.locator("header").first().textContent().catch(() => "");
      if (!prioToggled && casts >= 1 && /Turn/.test(header ?? "")) {
        const mainDot = page.getByRole("group", { name: /^Steps of your turn/ }).getByRole("button", { name: /^Main( 1)?$/ }).first();
        if (await mainDot.count() && await page.evaluate(`document.body.textContent.includes("Main")`)) {
          prioToggled = true;
          await note("priority before uncheck"); await shot("priority-before-uncheck");
          await mainDot.click(); await page.waitForTimeout(3000);
          await note("priority after uncheck"); await shot("priority-after-uncheck");
          await mainDot.click(); await page.waitForTimeout(500);
        }
      }
      await page.locator("button").filter({ hasText: /^(Pass|Resolve)/ }).first().click(); await page.waitForTimeout(200);
      continue;
    }
    const lit = hand.locator('[aria-label*="Choosable"]').last();
    if (await lit.count() && !(await lit.getAttribute("aria-label"))!.startsWith("Chosen")) { await lit.click(); await page.waitForTimeout(100); }
    const confirm = page.locator("button:not([disabled])").filter({ hasText: /^(Discard|Confirm|Done|No blocks)/ }).last();
    if (await confirm.count()) await confirm.click(); else await page.keyboard.press("Space");
    await page.waitForTimeout(300);
  }
  writeFileSync(join(out, "report.json"), JSON.stringify(report, null, 2) + "\n");
  await page.screenshot({ path: join(out, "table.png") });
  writeFileSync(join(out, "steps.json"), JSON.stringify(steps, null, 2) + "\n");
  writeFileSync(join(out, "server.log"), output.join("\n") + "\n");
} catch (error) {
  console.error(output.join("\n"));
  throw error;
} finally {
  await browser.close();
  if (server && server.exitCode === null && server.signalCode === null) { const exited = new Promise(r => server!.once("exit", r)); server.kill("SIGTERM"); await exited; }
  await host.close(); db.close();
  if (process.env.WITNESS_KEEP !== "1") execFileSync("rm", ["-rf", work]);
}
step("pass");
