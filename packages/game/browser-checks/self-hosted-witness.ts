// Audited end-to-end run for docs/self-hosted-server.md: a hosted-mode site
// with owner and foreign accounts, the real server CLI and engine on this
// machine, the browser connect flow, games started from the New game server
// picker and played through the relay, the Servers page, and server restarts
// (process and page action) that resume the same match. Disposable data only.
//
//   sh scripts/engine-env.sh node packages/game/browser-checks/self-hosted-witness.ts --out DIR \
//     --server DIR/multiverse-server/multiverse-server
//
// Self-hosted builds qualify through this audited packaged run: `--server`
// runs an unpacked download (scripts/server-release.mjs) from its own
// directory, the first game plays three turns through visible controls
// (`--deck N` picks the profile deck), and every audit below must hold.
// `--complete` (optional, not part of qualification) plays it to its end.
// Over the relay it checks everything check-product-session.ts checks
// of a live table: no page errors or protocol faults; cookie and bearer
// isolation and denial for a foreign account and for no account; command bytes
// journaled exactly before they are sent; frozen card names in the
// presentation artifact; and paused tables (server absent, human timeout)
// that send nothing. Without `--server` it runs the checkout, which never
// qualifies. The site's build check is the test composition below; the
// hello's payload digest must match the download's build.json.
import { createHash, createHmac, randomBytes, randomUUID } from "node:crypto";
import { execFileSync, spawn, spawnSync, type ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { chromium, firefox, type Browser, type BrowserContext, type Page, type Response } from "@playwright/test";
import type { Observation, SeatBootstrap } from "@multiverse/game-server-sdk";
import { gameApplication } from "../server/index.ts";
import { freePort, repository, OBSERVATION_VERSION } from "./lib/product-session-fixture.ts";
import { ObserverAudit, boundedRetryAfter } from "./lib/product-session-safety.ts";
import type { GameIdentity, GameRecord } from "../shared/contracts.ts";

const ORACLE_SOURCE = "f8cb9da28e34b01dbd72504f059e012bda62db7d332acd2e3b43e75570e92738"; // inputs.lock.json
const { values } = parseArgs({ options: { out: { type: "string" }, native: { type: "string" }, server: { type: "string" }, "oracle-source": { type: "string" },
  complete: { type: "boolean" }, "complete-ms": { type: "string" }, deck: { type: "string" }, browser: { type: "string" } } });
if (!values.out) throw new Error("Pass --out DIR for screenshots and the summary");
const out = resolve(values.out); mkdirSync(out, { recursive: true });
const packaged = values.server ? resolve(values.server) : undefined;
const native = resolve(values.native ?? (packaged ? join(packaged, "../bin/mtg-server") : join(repository, "target/engine/release/mtg-server")));
const oracle = resolve(values["oracle-source"] ?? join(process.env.HOME!, ".local/share/mtg-ecosystem/inputs/sha256", ORACLE_SOURCE));
const browsers = (values.browser ?? "both") === "both" ? ["chromium", "firefox"] as const : [values.browser as "chromium" | "firefox"];
if (!browsers.every(name => name === "chromium" || name === "firefox")) throw new Error("--browser is chromium, firefox or both");
const work = mkdtempSync(join(process.env.XDG_RUNTIME_DIR ?? "/tmp", "self-hosted-witness-"));
const sameIdentity = (a: GameIdentity, b: GameIdentity) => a.profile === b.profile && a.catalog_sha256 === b.catalog_sha256
  && a.engine_build_id === b.engine_build_id && a.server_build_id === b.server_build_id;
const sha256 = (bytes: string | Uint8Array) => createHash("sha256").update(bytes).digest("hex");
const fileHash = (path: string) => sha256(readFileSync(path));
const delay = (ms: number) => new Promise(r => setTimeout(r, ms));
const steps: string[] = [];
const step = (line: string) => { steps.push(line); console.log(line); };
/** A failed audit names itself; values never enter the message. */
function check(value: unknown, name: string): asserts value { if (!value) throw new Error(`audit failed: ${name}`); }
const until = async <T>(read: () => Promise<T | undefined> | T | undefined, what: string, ms = 60_000): Promise<T> => {
  for (const end = Date.now() + ms; ;) {
    const value = await read();
    if (value !== undefined && value !== false) return value;
    if (Date.now() > end) throw new Error(`Timed out: ${what}`);
    await delay(250);
  }
};
/** sha256 over sorted `sha256  path` lines, like the download's payload digest. */
const treeDigest = (root: string) => sha256(readdirSync(root, { recursive: true, withFileTypes: true }).filter(e => e.isFile())
  .map(e => relative(root, join(e.parentPath, e.name))).sort().map(path => `${fileHash(join(root, path))}  ${path}\n`).join(""));

// The SDK and site bundle under test: fresh builds of this checkout, and the
// protocol the bundle binds commands to is the SDK's.
if (spawnSync(process.execPath, [join(repository, "packages/game-server/sdk/scripts/build.mjs")], { cwd: repository, stdio: ["ignore", "ignore", "inherit"] }).status !== 0) throw new Error("SDK build failed");
const dist = join(work, "web");
const built = spawnSync(join(repository, "packages/multiverse/node_modules/.bin/vite"), ["build", "--outDir", dist, "--emptyOutDir", "--logLevel", "warn"],
  { cwd: join(repository, "packages/multiverse"), stdio: "inherit" });
if (built.status !== 0) throw new Error("web build failed");
const sdkBuild = join(repository, "packages/game-server/sdk/dist/build.json");
const PROTOCOL = JSON.parse(readFileSync(sdkBuild, "utf8")).schema_sha256 as string;
check(readFileSync(join(repository, "packages/game/generated/sdk-identity.ts"), "utf8").includes(`'${PROTOCOL}'`), "web_sdk_protocol");
const download = packaged ? JSON.parse(readFileSync(join(packaged, "../build.json"), "utf8")) as { build: string; release: number; identity: GameIdentity; payload_sha256: string } : undefined;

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
const { createHostedAuth, provisionIdentity } = await import("../../deck-builder/src/auth.ts");
const { createHost } = await import("../../deck-builder/src/host.ts");
const { ingestCards } = await import("../../deck-builder/src/ingest.ts");
const { createDeck } = await import("../../deck-builder/src/deck/service.ts");
const { applyChanges } = await import("../../deck-builder/src/deck/membership.ts");
const { isApplicationPath } = await import("../../multiverse/src/page-paths.ts");
const sdk = await import("@multiverse/game-server-sdk");
const db = openDb(process.env.DECKBUILDER_DB!);
const context0 = await createHostedAuth(db).ready;
async function enroll() {
  const id = randomUUID();
  const user = provisionIdentity(db, { id, name: `Witness ${randomUUID()}` }, "");
  db.prepare("INSERT INTO user(id,name,email,emailVerified,createdAt,updatedAt) VALUES(?,?,?,1,?,?)").run(id, "Disposable witness", `${id}@example.invalid`, Date.now(), Date.now());
  const session = await context0.internalAdapter.createSession(id);
  if (!session) throw new Error("session");
  return { user_id: user.user_id, cookie: encodeURIComponent(`${session.token}.${createHmac("sha256", secret).update(session.token).digest("base64")}`) };
}
const owner = await enroll(), foreign = await enroll();

// The owner's deck is the engine profile's, from exact pinned Oracle records.
const profile = JSON.parse(execFileSync(native, ["lifecycle-profile", "commander-foundations-v1"], { encoding: "utf8", maxBuffer: 64 << 20 }));
const identity: GameIdentity = { profile: profile.profile, catalog_sha256: profile.catalog_sha256, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };
if (download) check(sameIdentity(download.identity, identity), "download_identity");
const selected = profile.decks[Number(values.deck ?? 0)] as { commander: string; cards: { oracle_id: string; count: number }[] };
const wanted = new Set(selected.cards.map(c => c.oracle_id));
const sources = (JSON.parse(readFileSync(oracle, "utf8")) as { oracle_id: string; name: string }[]).filter(c => wanted.has(c.oracle_id));
if (sources.length !== wanted.size) throw new Error("Pinned Oracle source lacks the profile deck's cards");
const names = new Map(sources.map(c => [c.oracle_id, c.name]));
ingestCards(db, sources as Parameters<typeof ingestCards>[1]);
{
  const actor = { user_id: owner.user_id, via: "ui" as const, label: "ui" };
  const deck = createDeck(db, actor, "Self-hosted witness");
  applyChanges(db, actor, deck, selected.cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: c.oracle_id === selected.commander ? "commander" : "card" })), { kind: "import" });
  // A second paired server that never connects: the offline row and picker option.
  db.prepare("INSERT INTO game_servers (id, user_id, name, key_hash, platform, version, last_seen_at) VALUES (?, ?, 'Den laptop', ?, 'Linux x64', '0.1.0', ?)")
    .run("0".repeat(31) + "1", owner.user_id, "f".repeat(64), new Date(Date.now() - 3 * 3600_000).toISOString());
}
const record = (id: string) => (db.prepare("SELECT record_json FROM game_launches WHERE id=? AND user_id=?").all(id, owner.user_id) as { record_json: string }[])
  .map(row => JSON.parse(row.record_json) as GameRecord)[0];

// The site records every hello's build; the test composition admits it.
const hellos: { identity: GameIdentity; payload_sha256: string | null }[] = [];
let host: Awaited<ReturnType<typeof createHost>> | undefined;
let epoch = 0;
async function startSite(human_think_time_ms?: number) {
  host = await createHost({ mode: "hosted", port, databasePath: process.env.DECKBUILDER_DB, dataDirectory: work, backgroundJobs: false, webDist: dist, isApplicationPath,
    application: gameApplication({ browser_session_qualified: false, operation_timeout_ms: 150_000, ...(human_think_time_ms ? { human_think_time_ms } : {}),
      self_hosted: { build_qualified: (identity, payload_sha256) => { hellos.push({ identity, payload_sha256 }); return true; } } }) });
  await host.start(); epoch++;
}
await startSite();
step(`site ${site} (hosted mode, disposable database, owner and foreign accounts)`);

const serverData = join(work, "server");
const output: string[] = [];
function runServer(): ChildProcess {
  const args = ["--site", site, "--data", serverData, "--name", "witness-box"];
  const child = spawn(packaged ?? process.execPath, packaged ? args : [join(repository, "packages/game/server/self-hosted-main.ts"), ...args, "--native", native],
    { cwd: packaged ? work : repository, env: Object.fromEntries(["PATH", "HOME", ...(packaged ? [] : ["LD_LIBRARY_PATH"]), "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"].flatMap(k => process.env[k] ? [[k, process.env[k]]] : [])), stdio: ["ignore", "pipe", "pipe"] });
  child.stdout!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n")));
  child.stderr!.setEncoding("utf8").on("data", (text: string) => output.push(...text.trim().split("\n").map(l => `stderr: ${l}`)));
  epoch++;
  return child;
}
const ownerHeaders = { Cookie: `better-auth.session_token=${owner.cookie}`, Origin: site };
const api = async (path: string) => {
  for (;;) {
    await breathe(); ownerRequests.push(Date.now());
    const response = await fetch(site + path, { headers: ownerHeaders });
    if (response.status === 429) { await delay(1000 * Number(response.headers.get("retry-after") ?? 2)); continue; }
    if (!response.ok) throw new Error(`${path} answered ${response.status}`);
    return response.json();
  }
};
// Pacing: the owner's site requests (pages, the table and this harness) stay
// under the default hosted UI budget (240 a minute, deck-builder ratelimit.ts),
// as a person's would; nothing raises the limit.
const ownerRequests: number[] = [];
let rateRetries = 0;
async function breathe(limit = 120) {
  for (;;) {
    while (ownerRequests.length && ownerRequests[0]! < Date.now() - 60_000) ownerRequests.shift();
    if (ownerRequests.length < limit) return;
    await delay(1_000);
  }
}
const shot = async (page: Page, name: string) => { await page.locator("#boot").waitFor({ state: "detached" }); await page.screenshot({ path: join(out, `${name}.png`), fullPage: true }); step(`screenshot ${name}.png`); };
const SIZES = [[1440, 900], [1366, 768]] as const;
const shots = async (page: Page, name: string) => {
  for (const [width, height] of SIZES) { await page.setViewportSize({ width, height }); await page.waitForTimeout(300); await shot(page, `${name}-${width}x${height}`); }
};

/** Read-only observer of one browser context, after check-product-session.ts:
 * it routes every request and reads every response, but never sends one. */
class TableAudit {
  readonly observer = new ObserverAudit();
  readonly sent = new Map<string, string>(); readonly accepted = new Set<string>(); readonly consumed = new Set<string>();
  readonly revisions = new Set<string>(); readonly tokens = new Set<string>();
  readonly grants = new Map<string, SeatBootstrap[]>(); readonly statuses: Record<string, number> = {};
  readonly responses = new Set<Promise<void>>();
  readonly outcomes = new Map<string, unknown>();
  readonly faults: string[] = [];
  /** Names the failed audit (never a value), then fails the observer job. */
  fault(error: unknown): never { this.faults.push(error instanceof Error && error.message.startsWith("audit failed: ") ? error.message.slice(14) : "observer_exception"); throw error; }
  journalBeforeSend = 0; replays = 0; requests = 0; nativeRequests = 0; external = 0; presentations = 0; namedCards = 0; negatives = 0;
  lazyLoaded = false; humanOrigin = ""; artifactPath = ""; observation: Observation | null = null;
  readonly name: string; readonly context: BrowserContext; readonly owner: boolean;
  constructor(name: string, context: BrowserContext, owner: boolean) { this.name = name; this.context = context; this.owner = owner; }
  capabilities() { return [...this.grants.values()].flat().map(b => b.capability); }
  bootstrap(game: string) { return this.grants.get(game)?.at(-1); }
  count(key: string) { this.statuses[key] = (this.statuses[key] ?? 0) + 1; }
  async attach() {
    const { context, observer } = this;
    context.on("page", page => page.on("pageerror", () => { observer.pageErrors++; }));
    context.on("response", response => {
      const job = observer.track(async () => { try { await this.#response(response); } catch (error) { this.fault(error); } });
      this.responses.add(job); void job.finally(() => this.responses.delete(job));
    });
    await this.#route();
  }
  async #response(response: Response) {
    const { observer } = this;
    const url = new URL(response.url()), path = url.pathname, status = response.status();
    if (url.origin !== site) return;
    if (/\/assets\/live-game-[^/]+\.js$/.test(path)) this.lazyLoaded = true;
    const seat = /^\/api\/games\/([a-f0-9]{32})\/seat$/.exec(path);
    if (seat && status === 200) {
      const next = sdk.parseSeatBootstrap((await observer.json(response)).bootstrap_file);
      check(next.viewer === 0 && next.match_id === seat[1] && next.server_origin === this.humanOrigin && next.engine_build_id === identity.engine_build_id
        && next.server_build_id === identity.server_build_id && next.catalog_sha256 === identity.catalog_sha256, "grant_identity");
      const earlier = (this.grants.get(seat[1]!) ?? []).filter(b => (b as SeatBootstrap & { epoch?: number }).epoch === epoch);
      if (earlier.length) check(earlier.every(b => b.capability === next.capability), "regrant_credentials");
      this.grants.set(seat[1]!, [...this.grants.get(seat[1]!) ?? [], Object.assign(next, { epoch })]);
      return;
    }
    const nativePath = /^\/api\/games\/([a-f0-9]{32})\/native\//.exec(path);
    if (!nativePath) return;
    const game = nativePath[1]!;
    if (/\/presentation\/[a-f0-9]{64}\.json$/.test(path)) {
      if (status !== 200) { this.count(`artifact_${status}`); return; }
      const artifact = await observer.json(response);
      check(artifact.catalog_sha256 === identity.catalog_sha256, "presentation_catalog");
      for (const [oracle_id, name] of names) {
        const found = artifact.cards.find((row: { oracle_id: string }) => row.oracle_id === oracle_id);
        check(found && found.faces.map((f: { name: string }) => f.name).join(" // ") === name, "presentation_frozen_names");
      }
      this.artifactPath = path; this.presentations++;
      return;
    }
    const method = response.request().method();
    const tail = /\/matches\/[a-f0-9]+\/(.+)$/.exec(path)?.[1] ?? path.split("/").at(-1)!;
    const operation = ["events", "resume", "presentation", "manifest", "client-config.json"].includes(tail) ? tail.replace(".json", "")
      : tail === "commands" && method === "POST" ? "submit" : /^commands\/[^/]+$/.test(tail) && method === "GET" ? "execution"
      : `other_${method}_${tail.replace(/[a-f0-9]{16,}/g, "id")}`;
    this.count(`${operation}_${status}`);
    // Transport answers (rate limit, server away) never prove disposition;
    // the table retries reads and resends identical command bytes.
    if ([429, 502, 503, 504].includes(status)) {
      if (status !== 429) return;
      // As check-product-session: a refused submission must carry a bounded
      // hint; reads only count whether they had one.
      const hint = await response.headerValue("retry-after");
      this.count(hint === null ? "retry_after_missing" : "retry_after_present");
      if (operation === "submit") check(boundedRetryAfter(hint, Date.now()) !== null, "submit_retry_after_bounded");
      return;
    }
    if (operation === "presentation" && status === 404) return;
    if (operation === "execution" && status === 404 && method === "GET") return;
    check(status === 200, "native_browser_http");
    if (operation === "client-config" || operation.startsWith("other_")) return;
    const value = await observer.json(response);
    const see = (observation: Observation | null) => {
      if (!observation) return;
      check(observation.observation_version === OBSERVATION_VERSION && observation.view.viewer === 0, "qualified_observation");
      this.observation = observation;
      if (observation.decision) this.tokens.add(observation.decision.token);
    };
    if (operation === "resume") {
      check(value.viewer === 0 && value.match_id === game && value.engine_build_id === identity.engine_build_id
        && value.server_build_id === identity.server_build_id && value.catalog_sha256 === identity.catalog_sha256, "resume_identity");
      this.revisions.add(value.next);
      if (value.outcome) this.outcomes.set(game, value.outcome);
      if (value.state.status === "available") see(value.state.observation);
    } else if (operation === "events") {
      this.revisions.add(value.next);
      for (const entry of value.entries) {
        if (entry.publication.kind === "view_replaced") see(entry.publication.observation);
        if (entry.publication.kind === "outcome") this.outcomes.set(game, entry.publication.result);
      }
    } else if (operation === "submit") {
      const id = sdk.parsePreparedCommand(response.request().postData()!).envelope.command_id;
      check(this.sent.has(id) && value.command_id === id && value.status === "accepted", "human_command_rejected");
      this.accepted.add(id);
    } else if (operation === "execution") {
      const id = decodeURIComponent(path.split("/").at(-1)!);
      check(value.command_id === id, "execution_command_identity");
      if (value.status.status === "consumed_by_rules") this.consumed.add(id);
    }
  }
  async #route() {
    const { context, observer } = this;
    await context.route("**/*", route => observer.track(async () => {
      const request = route.request(), url = new URL(request.url()); this.requests++;
      try {
        check(![owner.cookie, foreign.cookie, ...this.capabilities()].some(secret => url.href.includes(secret)), "secret_url");
        if (url.origin !== site) { this.external++; await route.abort(); return; }
        if (this.owner) ownerRequests.push(Date.now());
        const nativePath = /^\/api\/games\/([a-f0-9]{32})\/native\//.exec(url.pathname);
        if (url.pathname.includes("/native/")) {
          check(nativePath, "native_path");
          this.nativeRequests++;
          const headers = await request.allHeaders();
          check(headers.cookie?.includes(`better-auth.session_token=${owner.cookie}`), "native_account_cookie");
          const bootstrap = this.bootstrap(nativePath[1]!);
          if (/\/presentation\/[a-f0-9]{64}\.json$/.test(url.pathname)) check(request.method() === "GET" && !headers.authorization, "artifact_cookie_without_bearer");
          else if (!url.pathname.endsWith("/client-config.json")) check(bootstrap && headers.authorization === `Bearer ${bootstrap.capability}`, "native_human_bearer");
          if (/\/commands$/.test(url.pathname) && request.method() === "POST") {
            // Exact bytes, bound to this seat, sit in the journal before sending.
            const body = request.postData();
            check(body && bootstrap && !this.observer.protocolFailed, "unsolicited_human_post");
            await Promise.race([Promise.allSettled([...this.responses]), delay(5_000)]);
            const envelope = sdk.parsePreparedCommand(body).envelope;
            check(envelope.command.kind === "decision", "decision_command");
            check(this.revisions.has(envelope.expected_revision) && this.tokens.has(envelope.command.token), "observed_command_context");
            const previous = this.sent.get(envelope.command_id);
            if (previous !== undefined) { check(previous === body, "replay_changed_bytes"); this.replays++; }
            else check([...this.sent.keys()].every(id => this.accepted.has(id) && this.consumed.has(id)), "new_intent_while_unresolved");
            const binding = { origin: bootstrap.server_origin, match: nativePath[1]!, seat: "0", engineBuild: identity.engine_build_id,
              serverBuild: identity.server_build_id, catalog: identity.catalog_sha256, protocol: PROTOCOL };
            const stored = await journalDiff(request.frame().page(), body, binding);
            check(stored === true, `durable_exact_bytes_${stored}`);
            this.journalBeforeSend++; this.sent.set(envelope.command_id, body);
          }
        }
        try { await route.continue(); }
        catch (error) { if (!this.observer.expectedAbort(request.failure()?.errorText)) throw error; this.observer.expectedCancellations++; }
      } catch (error) { this.observer.protocolFailed = true; await route.abort().catch(() => {}); this.fault(error); }
    }));
  }
  healthy(what: string) { check(!this.observer.protocolFailed && this.observer.pageErrors === 0, `${what}_protocol_or_page_error`); }
  /** Every command sent was accepted and consumed, and its journal entry resolved. */
  async settled(page: Page) {
    await until(() => [...this.sent.keys()].every(id => this.accepted.has(id) && this.consumed.has(id)) || undefined, "commands consumed", 120_000);
    await until(() => journal(page), "journal resolved", 30_000);
  }
  summary() {
    return { browser: this.name, page_errors: this.observer.pageErrors, protocol_failed: this.observer.protocolFailed, faults: this.faults, requests: this.requests,
      native_requests: this.nativeRequests, external_aborted: this.external, human_commands: this.sent.size, journal_before_send: this.journalBeforeSend,
      replays: this.replays, accepted: this.accepted.size, consumed: this.consumed.size, grants: Object.fromEntries([...this.grants].map(([g, b]) => [g, b.length])),
      presentation_artifacts: this.presentations, named_cards_verified: this.namedCards, negative_checks: this.negatives, native_status_counts: this.statuses };
  }
}

/** The browser's command journal (IndexedDB) holds exactly `body` with
 * `binding` (or nothing): true, else the name of what differs. */
async function journalDiff(page: Page, exactBody?: string, binding?: Record<string, string>) {
  return page.evaluate(async ({ body, binding }) => {
    const db = await new Promise<IDBDatabase>((done, fail) => {
      const open = indexedDB.open("multiverse-command-journal", 1);
      open.onsuccess = () => done(open.result); open.onerror = () => fail(Error("journal_open"));
      open.onupgradeneeded = () => open.result.createObjectStore("commands");
    });
    try {
      return await new Promise<true | string>((done, fail) => {
        const tx = db.transaction("commands", "readonly"), read = tx.objectStore("commands").getAll();
        tx.oncomplete = () => {
          const rows = read.result, row = rows[0];
          if (body === undefined || binding === undefined) return done(rows.length === 0 || `records_${rows.length}`);
          if (rows.length !== 1) return done(`records_${rows.length}`);
          if (row.version !== 1 || Object.keys(row).sort().join() !== "binding,exactBody,version") return done("record_shape");
          if (row.exactBody !== body) return done("exact_body");
          if (Object.keys(row.binding).length !== Object.keys(binding).length) return done("binding_keys");
          done(Object.entries(binding).find(([key, value]) => row.binding[key] !== value)?.[0] ?? true);
        };
        tx.onerror = tx.onabort = () => fail(Error("journal_read"));
      });
    } finally { db.close(); }
  }, { body: exactBody, binding });
}
const journal = async (page: Page, exactBody?: string, binding?: Record<string, string>) => await journalDiff(page, exactBody, binding) === true;

async function newContext(browser: Browser, name: string, cookie?: string) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 860 }, serviceWorkers: "block", reducedMotion: "reduce" });
  if (cookie) await context.addCookies([{ name: "better-auth.session_token", value: cookie, url: site, httpOnly: true, sameSite: "Lax" }]);
  const audit = new TableAudit(name, context, cookie === owner.cookie);
  return audit;
}

const turnOf = async (page: Page) => Number(/Turn\s*(\d+)/.exec(await page.locator("body").innerText())?.[1] ?? 0);
let landTurn = -1, castTurn = -1, casts = 0, picks = 0, taps = 0;
/** One visible control, as an owner who plays every offer would: play a land
 * once a turn (the hand card the table lights with "Play"), cast what the
 * table lights with "Cast", pay with Auto-pay or by tapping lit sources, in a
 * decision (attackers, blockers, targets) pick each offered object before
 * confirming, else pass with the bar's primary button (Space). False when
 * nothing was offered. */
async function act(page: Page): Promise<boolean> {
  await breathe(170);
  // A rate-limited grant: the page's own Try again, after the budget recovers.
  const retry = page.getByRole("button", { name: "Try again" });
  if (await retry.count() && await retry.first().isVisible()) { rateRetries++; await breathe(60); await retry.first().click(); await page.waitForTimeout(2_000); return true; }
  const turn = await turnOf(page);
  const lit = (verb: string) => page.locator(`[role=button][aria-label^="Choosable: ${verb}"]:not([aria-disabled="true"])`);
  const click = async (target: ReturnType<Page["locator"]>) => { await target.first().click(); await page.waitForTimeout(600); return true; };
  if (landTurn !== turn && await lit("Play").count()) { landTurn = turn; return click(lit("Play")); }
  if (castTurn !== turn) casts = 0;
  if (casts < 3 && await lit("Cast").count()) { castTurn = turn; casts++; return click(lit("Cast")); }
  // Mana: the table's Auto-pay when offered; else tap each source the table
  // lights, then finish, undoing it if it fails.
  const auto = page.getByRole("button", { name: /^Auto-pay/ });
  if (await auto.count() && await auto.first().isEnabled()) return click(auto);
  const pay = page.getByRole("button", { name: /^Finish payment and undo/ });
  if (await pay.count() && await pay.first().isEnabled()) {
    if (taps < 8 && await lit("Activate mana").count()) { taps++; return click(lit("Activate mana")); }
    taps = 0; return click(pay);
  }
  // A decision: the seat an armed attacker pairs with, else each object the
  // table lights (an attacker, a blocker, a target; never "Done", which
  // disarms), then confirm. Space may read "No attacks".
  const seat = page.locator('button[aria-pressed="false"][aria-label*=": Seat "]:not([disabled])');
  if (picks < 6 && await seat.count()) { picks++; return click(seat); }
  const offered = page.locator(['Play', 'Cast', 'Activate', 'Pass', 'Turn', 'Done'].reduce((css, verb) => `${css}:not([aria-label^="Choosable: ${verb}"])`, '[role=button][aria-label^="Choosable:"]:not([aria-disabled="true"])'));
  if (picks < 6 && await offered.count()) { picks++; return click(offered); }
  const confirm = page.getByRole("button", { name: "Confirm choice" });
  if (await confirm.count() && await confirm.first().isEnabled()) { picks = 0; return click(confirm); }
  picks = 0;
  const pass = page.locator('button[aria-keyshortcuts="Space"]:not([disabled])');
  if (await pass.count() && await pass.first().isVisible()) return click(pass);
  return false;
}

/** Acts until `done`, failing with a screenshot if no control appears for `idleMs`. */
async function playUntil(page: Page, audit: TableAudit, done: () => Promise<boolean>, what: string, ms: number, idleMs = 300_000) {
  const end = Date.now() + ms;
  let acted = Date.now(), actions = 0, shotTurn = 0;
  while (!await done()) {
    audit.healthy(what);
    if (Date.now() > end || Date.now() - acted > idleMs) { await shot(page, `${what}-timeout`); throw new Error(`Timed out: ${what}`); }
    if (await act(page)) { acted = Date.now(); actions++; } else await page.waitForTimeout(500);
    const turn = await turnOf(page);
    if (turn >= shotTurn + 10) { shotTurn = turn; await shot(page, `${what}-turn-${turn}`); }
  }
  return actions;
}

/** The opening table names cards from the frozen artifact: the commander and each hand card. */
async function namedOpening(page: Page, audit: TableAudit) {
  await until(() => audit.presentations > 0 && audit.observation?.decision || undefined, "opening observation and presentation", 150_000);
  const objects = audit.observation!.view.objects.filter(o => o.owner === 0 && (o.zone.zone === "hand" || o.zone.zone === "command"));
  check(objects.some(o => o.zone.zone === "command"), "native_default_commander");
  for (const object of objects) {
    const name = names.get(object.oracle_id);
    check(name, "frozen_card_name");
    const face = name.split(" // ")[0]!;
    await until(async () => await page.locator(`[aria-label*=${JSON.stringify(face)}]`).count() > 0 || await page.getByText(face).count() > 0 || undefined, `named ${face}`, 20_000);
    audit.namedCards++;
  }
}

/** A paused table: the record's banner and cause, no rules outcome, and no
 * control that could send a command. */
async function inactiveTable(page: Page, audit: TableAudit, state: "paused" | "interrupted", cause: string) {
  await until(() => page.getByRole("heading", { name: state === "paused" ? "Game paused" : "Game interrupted", exact: true }).isVisible(), `${state} banner`, 120_000);
  check(await page.getByRole("status").filter({ hasText: cause }).first().isVisible(), "pause_cause_visible");
  const controls = page.getByRole("button", { name: /^(Confirm choice|Discover actions|Check or retry saved choice|Keep|Mulligan|Auto-pay|Finish payment)/ })
    .or(page.getByRole("region", { name: "Available actions", exact: true }).locator("ol > li > button"))
    .or(page.locator('button[aria-keyshortcuts="Space"]')).or(page.locator('[role=button][aria-label^="Choosable:"]'));
  let count = 0;
  await until(async () => {
    count = await controls.count();
    for (let i = 0; i < count; i++) if (!(await controls.nth(i).isDisabled() || await controls.nth(i).getAttribute("aria-disabled") === "true")) return false;
    return true;
  }, "pause_ui_commands_blocked", 30_000);
  check(await page.getByRole("heading", { name: "Game complete", exact: true }).count() === 0 && await page.getByText(/^Rules outcome:/).count() === 0
    && await page.getByText("You won.", { exact: true }).count() === 0 && await page.getByText("The game ended in a draw.", { exact: true }).count() === 0, "pause_is_not_rules_outcome");
  const before = audit.sent.size;
  check(!await act(page), "paused_table_offers_nothing");
  await delay(1_000);
  check(audit.sent.size === before, "paused_table_sent_nothing");
  return count;
}

/** check-product-session.ts negatives: a foreign account and no account are
 * denied the seat, the native routes even with the owner's bearer, the
 * presentation artifact and the page; the owner's cookie alone is not enough. */
async function negatives(browser: Browser, audit: TableAudit, game: string) {
  await breathe();
  const bootstrap = audit.bootstrap(game)!;
  for (const cookie of [foreign.cookie, undefined]) {
    const other = await newContext(browser, "negative", cookie);
    const status = cookie ? 404 : 401;
    try {
      const denied = await other.context.request.post(`${site}/api/games/${game}/seat`, { data: {}, headers: { Origin: site }, timeout: 5_000 });
      check(denied.status() === status, "foreign_seat_denied");
      const bytes = await denied.text(); check(!bytes.includes(bootstrap.capability) && !bytes.includes("bootstrap_file"), "no_foreign_human_file");
      const access = await other.context.request.get(`${site}/api/games/${game}/native/v1/matches/${game}/resume`, { headers: { Authorization: `Bearer ${bootstrap.capability}` }, timeout: 5_000 });
      check(access.status() === status, "cookie_and_bearer_required");
      const artifact = await other.context.request.get(`${site}${audit.artifactPath}`, { timeout: 5_000 });
      check(artifact.status() === status, "artifact_actor_required");
      const page = await other.context.newPage(); await page.goto(`${site}/play/games/${game}`);
      await until(() => cookie ? page.getByText(/This game (can’t be opened|is no longer available from your account)/).isVisible() : page.getByRole("main", { name: "Sign in", exact: true }).isVisible(), "foreign_route_denied", 20_000);
      check(await page.getByRole("heading", { name: "Connected · Seat 1", exact: true }).count() === 0, "no_foreign_session");
      audit.negatives += 4;
    } finally { await other.context.close(); }
  }
  const noBearer = await audit.context.request.get(`${site}/api/games/${game}/native/v1/matches/${game}/resume`, { timeout: 5_000 });
  check(noBearer.status() === 401, "owner_cookie_without_bearer_denied"); audit.negatives++;
}

/** No secret in storage or the address bar. The table keeps per-viewer
 * settings (stops, display) in localStorage; none may hold a credential. */
async function noSecrets(page: Page, audit: TableAudit) {
  const stored = await page.evaluate(() => ({ search: location.search, hash: location.hash,
    values: [localStorage, sessionStorage].flatMap(s => Object.keys(s).flatMap(k => [k, s.getItem(k) ?? ""])), session: sessionStorage.length }));
  check(stored.search === "" && stored.hash === "" && stored.session === 0, "no_secret_url_or_session_storage");
  check(!stored.values.some(v => [owner.cookie, foreign.cookie, decodeURIComponent(owner.cookie), ...audit.capabilities()].some(secret => v.includes(secret))), "no_secret_storage");
}

/** New game through the picker; returns the game id once the table opens. */
async function startGame(page: Page, audit: TableAudit) {
  const listed = await api("/api/decks") as { id: number; name: string }[] | { decks: { id: number; name: string }[] };
  const deck = (Array.isArray(listed) ? listed : listed.decks).find(d => d.name === "Self-hosted witness")!;
  await breathe(); await page.goto(`${site}/play?deck=${deck.id}`);
  const picker = page.getByRole("combobox", { name: "Server" });
  await until(async () => (await picker.textContent())?.includes("witness-box"), "picker chooses the online server");
  await page.getByRole("button", { name: "Check compatibility" }).click();
  await until(async () => await page.getByRole("button", { name: "Start game" }).isEnabled() || undefined, "admitted on the server", 150_000);
  check(!audit.lazyLoaded, "session_not_loaded_during_setup");
  await page.getByRole("button", { name: "Start game" }).click();
  await page.waitForURL(/\/play\/games\/[a-f0-9]{32}/, { timeout: 150_000 });
  const id = /\/play\/games\/([a-f0-9]{32})/.exec(page.url())![1]!;
  await until(() => audit.grants.get(id)?.length === 1 || undefined, "single initial grant", 60_000);
  check(audit.lazyLoaded, "lazy_session_chunk");
  return { id, deck };
}

const audits: TableAudit[] = [];
const browserA = await (browsers[0] === "firefox" ? firefox : chromium).launch();
const browserB = browsers[1] ? await firefox.launch() : browserA;
let server = runServer();
const summary: Record<string, unknown> = {};
try {
  const code = await until(() => output.map(l => /enter ([A-Z]{4}-[A-Z]{4})$/.exec(l)?.[1]).find(Boolean), "pairing code");
  step(`server printed: ${output.join(" | ")}`);
  const a = await newContext(browserA, browsers[0], owner.cookie); audits.push(a); await a.attach();
  const page = await a.context.newPage();
  await breathe(); await page.goto(`${site}/servers/connect`);
  await page.getByLabel("Code").waitFor();
  await shot(page, "connect-code-entry");
  await breathe(); await page.goto(`${site}/servers/connect#${code}`);
  await page.getByRole("button", { name: "Connect" }).waitFor();
  await shot(page, "connect-approve");
  const phone = await a.context.newPage();
  await phone.setViewportSize({ width: 390, height: 844 });
  await phone.goto(`${site}/servers/connect#${code}`);
  await phone.getByRole("button", { name: "Connect" }).waitFor();
  await shot(phone, "connect-approve-phone");
  await phone.close();
  await page.getByRole("button", { name: "Connect" }).click();
  await page.getByText("Server connected").waitFor();
  if (page.url().includes(code)) throw new Error("The pairing code stayed in the URL");
  await shot(page, "connect-done");
  await until(() => output.some(l => l === "Connected."), "relay connection");
  step(`server printed: ${output.slice(-2).join(" | ")}`);
  const humanOrigin = (JSON.parse(readFileSync(join(serverData, "config.json"), "utf8")) as { human_origin: string }).human_origin;
  a.humanOrigin = humanOrigin;
  // The site saw the download's own digest in hello.
  check(hellos.length > 0 && hellos.every(h => sameIdentity(h.identity, identity) && h.payload_sha256 === (download?.payload_sha256 ?? null)), "hello_build");
  step(`hello: identity matches the engine profile; payload ${hellos[0]!.payload_sha256 ?? "null (checkout)"}`);

  const { servers } = await api("/api/servers") as { servers: { id: string; name: string }[] };
  const box = servers.find(s => s.name === "witness-box")!;
  // A link naming a server that is gone shows it unavailable, never another host.
  const listed = await api("/api/decks") as { id: number; name: string }[] | { decks: { id: number; name: string }[] };
  const deckId = (Array.isArray(listed) ? listed : listed.decks).find(d => d.name === "Self-hosted witness")!.id;
  await breathe(); await page.goto(`${site}/play?deck=${deckId}&server=${"e".repeat(32)}`);
  const picker = page.getByRole("combobox", { name: "Server" });
  await until(async () => (await picker.textContent())?.includes("Removed server"), "missing server stays picked");
  if (await page.getByRole("button", { name: "Start game" }).count()) throw new Error("A missing server offered a launch");
  step("a missing ?server= shows Removed server · Unavailable and offers no launch");
  await breathe(); await page.goto(`${site}/play?deck=${deckId}`);
  await until(async () => (await picker.textContent())?.includes("witness-box"), "picker chooses the online server");
  await shots(page, "new-game-picker");
  await picker.click();
  const offline = page.getByRole("option", { name: /Den laptop/ });
  await offline.waitFor();
  if (await offline.getAttribute("aria-disabled") !== "true" || !(await offline.textContent())?.includes("Offline")) throw new Error("The offline server was pickable");
  await shots(page, "new-game-picker-open");
  await page.keyboard.press("Escape");
  const { id } = await startGame(page, a);
  let last: GameRecord | undefined;
  await until(() => { last = record(id); return last?.state === "active" || undefined; }, "game active", 150_000)
    .catch(error => { console.error(JSON.stringify({ state: last?.state, pause: last?.pause })); throw error; });
  check(last!.server === box.id && sameIdentity(last!.identity, identity), "game_on_picked_server");
  step(`game ${id} active on server ${box.id}, started from New game`);

  // The unchanged table loads its seat, artifact and observations through the relay.
  await namedOpening(page, a);
  step(`opening table names ${a.namedCards} cards from the frozen artifact`);
  await shot(page, "table-over-relay");
  const keep = page.getByRole("button", { name: /^Keep/ });
  if (await keep.count()) { await keep.first().click(); step("human kept the opening hand"); await page.waitForTimeout(3_000); await shot(page, "table-after-keep"); }
  const firstTurns = await playUntil(page, a, async () => await turnOf(page) >= 4, "three turns", 600_000);
  step(`turn 4 began after ${firstTurns} owner actions`);
  await shot(page, "turn-4");
  await a.settled(page);
  // Recovery, unmount and remount, as check-product-session.ts: a reload
  // gets a fresh grant with the same capability; leaving the table stops
  // every native read; returning grants again.
  await breathe(); await page.reload();
  await until(() => a.grants.get(id)!.length === 2 || undefined, "fresh grant after reload");
  check(await journal(page), "recovery_journal_empty");
  await breathe(); await page.getByRole("link", { name: "Back to Play" }).or(page.getByRole("button", { name: "Back to Play" })).first().click();
  await page.waitForURL(url => !url.pathname.startsWith("/play/games/"));
  await a.observer.drain(5_000); await delay(500);
  const readsAfterUnmount = a.nativeRequests; await delay(1_500);
  check(a.nativeRequests === readsAfterUnmount, "old_file_route_unmounted");
  await breathe(); await page.goto(`${site}/play/games/${id}`);
  await until(() => a.grants.get(id)!.length === 3 || undefined, "remount fresh grant");
  step("reload regrants the same capability; Back to Play stops native reads; returning regrants");
  await negatives(browserA, a, id);
  step(`foreign and signed-out access denied (${a.negatives} checks)`);

  // Stopping the server pauses the game without a result; restarting resumes it.
  server.kill("SIGTERM");
  await new Promise(r => server.once("exit", r));
  const paused = await until(() => { const g = record(id); return g?.state === "paused" ? g : undefined; }, "absence pause");
  if (paused.outcome !== null || paused.pause !== "native_unavailable") throw new Error("Absence changed the game result");
  const pausedControls = await inactiveTable(page, a, "paused", "Resume this game from Saved games.");
  await shot(page, "table-server-away");
  step(`server stopped: game paused (${paused.pause}), outcome ${paused.outcome}; table shows Game paused with ${pausedControls} command controls, all disabled`);
  output.length = 0; server = runServer();
  await until(() => output.some(l => l === "Connected."), "reconnect");
  step(`server restarted: ${output.join(" | ")}`);
  const resumed = await until(() => { const g = record(id); return g?.state === "active" ? g : undefined; }, "resume", 150_000);
  step(`game ${resumed.id} active again, absent ${resumed.absent_ms} ms, same match ${resumed.id === id}`);
  await breathe(); await page.reload(); await page.waitForTimeout(4_000);
  await shot(page, "table-after-reconnect");

  // Servers page: one online server running the game, one offline. Restart
  // from the page reconnects the server and the same match resumes.
  await breathe(); await page.goto(`${site}/servers`);
  await page.getByRole("list", { name: "Games on witness-box" }).waitFor();
  await page.getByText(/Last seen/).waitFor();
  await shots(page, "servers");
  output.length = 0;
  await page.getByRole("button", { name: "Actions for witness-box" }).click();
  await page.getByText("Restart", { exact: true }).click();
  await until(() => output.some(l => l === "Restarting…") && output.some(l => l === "Connected."), "restart from the Servers page");
  epoch++;
  // A quick reconnect may beat the absence pause; either way supervision
  // ensures the same match again on the new connection.
  const reconnected = Date.now();
  const restarted = await until(() => { const g = record(id); return g?.state === "active" && g.updated_at > reconnected ? g : undefined; }, "resume after restart", 150_000);
  step(`Servers page restart: ${output.join(" | ")}; game ${restarted.id} active again, absent ${restarted.absent_ms} ms`);
  await breathe(); await page.goto(`${site}/play/games/${id}`); await page.waitForTimeout(4_000);
  await shot(page, "table-after-page-restart");

  // `--complete`: the same match is played to its end in the product browser.
  let completed: GameRecord | undefined;
  let nativeOutcome: string | null = null;
  if (values.complete) {
    const started = Date.now();
    const actions = await playUntil(page, a, async () => {
      completed = record(id);
      if (completed?.state === "paused" || completed?.state === "interrupted") throw new Error(`Game ${completed.state}: ${completed.pause}`);
      return completed?.state === "completed";
    }, "complete", Number(values["complete-ms"] ?? 4 * 60 * 60_000));
    const outcome = completed!.outcome!;
    const expected = outcome.kind === "draw" ? ["Draw", "The game ended in a draw."]
      : [`Seat ${outcome.winner + 1} wins`, outcome.winner === 0 ? "You won." : `Automated seat ${outcome.winner + 1} won.`];
    // As check-product-session: the recorded outcome is visible in either the
    // table's rules note or the saved game's status.
    const visible = async () => {
      const shown: string[] = [];
      for (const text of expected) {
        const matches = page.getByText(text, { exact: true });
        for (let i = 0; i < await matches.count(); i++) if (await matches.nth(i).isVisible()) { shown.push(text); break; }
      }
      return shown.length ? shown : undefined;
    };
    const shown = await until(visible, "terminal outcome visible", 30_000).catch(async error => { await shot(page, "completed-no-outcome"); throw error; });
    const native = a.outcomes.get(id) as { outcome: string; player?: number } | undefined;
    // As check-product-session: a native rules outcome the browser read must
    // match the record; whether it read one before the record completed is
    // reported, not required.
    nativeOutcome = native ? JSON.stringify(native) : null;
    if (native) check(native.outcome === outcome.kind && (outcome.kind !== "win" || native.player === outcome.winner), "native_record_outcome_match");
    await a.settled(page);
    await shot(page, "completed");
    step(`game ${id} completed after ${((Date.now() - started) / 60_000).toFixed(1)} min, ${actions} owner actions, turn ${await turnOf(page)}: ${JSON.stringify(outcome)}; the page shows ${shown.join(" / ")}; native outcome read: ${nativeOutcome ?? "none"}`);
  }
  await a.settled(page);
  await noSecrets(page, a);
  a.healthy("first_game");
  check(a.sent.size > 0 && a.sent.size === a.accepted.size && a.sent.size === a.consumed.size && a.journalBeforeSend === a.sent.size + a.replays, "all_command_proofs");
  await a.context.close();
  step(`${a.name}: ${a.sent.size} commands, each journaled with exact bytes before sending, accepted and consumed; 0 page errors; no protocol fault`);

  // Human timeout, as check-product-session.ts --pause: the site restarts with
  // a 10 s decision limit; a game whose opening hand nobody answers stops,
  // and its table shows why and offers nothing to send.
  await host!.close();
  output.length = 0;
  await startSite(10_000);
  await until(() => output.some(l => l === "Connected."), "server reconnects to the restarted site", 120_000);
  // Without --complete the first game is still live, and an owner may hold one
  // live game. Nobody is at its table, so the 10 s limit interrupts it.
  if (!values.complete) {
    await until(() => { const g = record(id); return g?.state === "interrupted" && g.consumers_stopped || undefined; }, "first game interrupted by the human time limit", 120_000);
    step(`game ${id} interrupted by the human time limit (${record(id)!.pause}); the owner may start another`);
  }
  const b = await newContext(browserB, browsers[1] ?? browsers[0], owner.cookie); audits.push(b); b.humanOrigin = humanOrigin; await b.attach();
  const pausePage = await b.context.newPage();
  const second = await startGame(pausePage, b);
  await namedOpening(pausePage, b);
  check(b.observation?.decision?.reason.reason === "opening_hand" && b.sent.size === 0, "pause_opening_withheld");
  await negatives(browserB, b, second.id);
  await until(() => { const g = record(second.id); return g?.state === "interrupted" && g.pause === "human_timeout" || undefined; }, "human timeout", 60_000);
  const timeoutControls = await inactiveTable(pausePage, b, "interrupted", "The game stopped after the human decision time limit.");
  check(!await pausePage.getByRole("heading", { name: "Game paused", exact: true }).isVisible(), "timeout_banner_contract");
  const keeps = pausePage.getByRole("button", { name: /^Keep/ });
  check(await keeps.count() > 0 && await keeps.first().isDisabled(), "keep_disabled");
  check(record(second.id)!.outcome === null && b.sent.size === 0 && await journal(pausePage), "pause_journal_empty");
  await shot(pausePage, "human-timeout");
  await noSecrets(pausePage, b);
  b.healthy("pause_case");
  step(`${b.name}: human timeout interrupted game ${second.id} at the opening hand; table shows Game interrupted and its cause with ${timeoutControls} command controls, all disabled; no command sent; ${b.negatives} denial checks`);
  await b.context.close();

  Object.assign(summary, { site_mode: "hosted", server: packaged ?? "checkout", download: download ? { build: download.build, release: download.release, payload_sha256: download.payload_sha256 } : null,
    hello_payload_sha256: hellos[0]!.payload_sha256, rate_limited_grant_retries: rateRetries, native, oracle_source: ORACLE_SOURCE, identity, deck: Number(values.deck ?? 0),
    web_dist_sha256: treeDigest(dist), web_manifest_sha256: fileHash(join(dist, ".vite/manifest.json")), sdk_build_sha256: fileHash(sdkBuild), protocol_schema_sha256: PROTOCOL,
    checker_sources: ["self-hosted-witness.ts", "lib/product-session-safety.ts", "lib/product-session-fixture.ts"].map(path => ({ path, sha256: fileHash(fileURLToPath(new URL(path, import.meta.url))) })),
    game: id, outcome: completed?.outcome ?? null, native_outcome_read: nativeOutcome, timeout_game: second.id, audits: audits.map(audit => audit.summary()), steps });
  writeFileSync(join(out, "witness.json"), JSON.stringify(summary, null, 2) + "\n");
} catch (error) {
  console.error(output.join("\n"));
  console.error(JSON.stringify(audits.map(audit => audit.summary())));
  throw error;
} finally {
  await browserA.close(); if (browserB !== browserA) await browserB.close();
  server.kill("SIGTERM"); await new Promise(r => server.exitCode === null ? server.once("exit", r) : r(null));
  await host?.close(); db.close();
  if (existsSync(work) && process.env.WITNESS_KEEP !== "1") execFileSync("rm", ["-rf", work]);
}
