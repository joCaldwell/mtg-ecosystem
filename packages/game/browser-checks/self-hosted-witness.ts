// Release witness for docs/self-hosted-server.md: the unpacked download
// connects to a hosted-mode site on localhost with an account, a game starts on
// it from the site's New game flow with a real deck (lib/real-deck.ts) in all
// four seats, then a Pioneer game of two over the API, and each table opens through the relay (client config,
// seat grant), names the opening hand from the cards it was
// sent, and the server accepts one human command (Keep). The hello's payload digest must match the download's build.json.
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
import type { Observation, PrintedCard, SeatBootstrap } from "@multiverse/game-server-sdk";
import { gameApplication } from "../server/index.ts";
import { freePort, isLazyLiveGameSplit, repository } from "./lib/product-session-fixture.ts";
import { DEFAULT_FORMAT, formatOf } from "@mtg-ecosystem/deck-builder/formats";
import { ORACLE_SOURCE, INSTALL_ENV, installedBuild, realDeck } from "./lib/real-deck.ts";
import type { GameIdentity, StoredGame } from "../shared/contracts.ts";
import { schemaSha256, trackedSchema } from "../../game-server/sdk/scripts/protocol-schema.mjs";

const started = Date.now();
const { values } = parseArgs({ options: { out: { type: "string" }, server: { type: "string" } } });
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
const PIONEER = formatOf("pioneer");
const deckRead = Promise.all([DEFAULT_FORMAT, PIONEER].map(format => realDeck(native, format)));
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
  // The owner's deck is a real one the download's engine plays, from exact pinned Oracle records.
  const profile = JSON.parse((await profileRead).stdout);
  const identity: GameIdentity = { profile: profile.profile, catalog_sha256: profile.catalog_sha256, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };
  check(sameIdentity(download.identity, identity), "download_identity");
  const [selected, duel] = await deckRead as [Awaited<ReturnType<typeof realDeck>>, Awaited<ReturnType<typeof realDeck>>];
  const names = new Map([...selected.records, ...duel.records].map(c => [c.oracle_id, c.name]));
  ingestCards(db, [...new Map([...selected.records, ...duel.records].map(c => [c.oracle_id, c])).values()] as Parameters<typeof ingestCards>[1]);
  const actor = { user_id: owner.user_id, via: "ui" as const, label: "ui" };
  const saveDeck = (name: string, format: string, { cards, commander }: typeof selected) => {
    const deck = createDeck(db, actor, name, { format });
    applyChanges(db, actor, deck, cards.map(c => ({ action: "add", oracle_id: c.oracle_id, quantity: c.count, role: c.oracle_id === commander ? "commander" : "card" })), { kind: "import" });
    return deck;
  };
  const deck = saveDeck("Self-hosted witness", DEFAULT_FORMAT.id, selected), duelDeck = saveDeck("Pioneer witness", PIONEER.id, duel);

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
  const seen = { grants: [] as SeatBootstrap[], clientConfig: 0, cards: 0, observation: null as Observation | null, submitted: 0, accepted: 0, lazy: false, statuses: {} as Record<string, number> };
  const see = (observation: Observation | null) => {
    if (!observation) return;
    check(observation.view.viewer === 0, "qualified_observation");
    seen.observation = observation;
  };
  // The seat is told the printed facts of the cards it sees, as the deck's own records have them.
  const checkCards = (cards: readonly PrintedCard[] | undefined) => {
    for (const { oracle_id, faces } of cards ?? []) {
      check(!names.has(oracle_id) || faces.map(f => f.name).join(" // ") === names.get(oracle_id), "printed_names");
      seen.cards++;
    }
  };
  const checkResumePayload = (value: { viewer: number; profile: string; engine_build_id: string; server_build_id: string; cards?: PrintedCard[]; state: { status: string; observation?: Observation } }) => {
    check(value.viewer === 0 && value.profile === identity.profile && value.engine_build_id === identity.engine_build_id
      && value.server_build_id === identity.server_build_id, "resume_identity");
    checkCards(value.cards);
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
          && grant.server_build_id === identity.server_build_id, "grant_identity");
        seen.grants.push(grant);
        seen.clientConfig++;
        checkResumePayload(JSON.parse(payload.opening.resume));
      }
      return;
    }
    if (/^\/api\/games\/[a-f0-9]{32}\/seat$/.test(path) && status === 200) {
      const payload = await response.json();
      const grant = sdk.parseSeatBootstrap(payload.bootstrap_file);
      check(grant.viewer === 0 && grant.server_origin === humanOrigin && grant.engine_build_id === identity.engine_build_id
        && grant.server_build_id === identity.server_build_id, "grant_identity");
      seen.grants.push(grant);
      if (payload.opening) {
        seen.clientConfig++;
        checkResumePayload(JSON.parse(payload.opening.resume));
      }
      return;
    }
    if (!/^\/api\/games\/[a-f0-9]{32}\/native\//.test(path)) return;
    const tail = /\/matches\/[a-f0-9]+\/(.+)$/.exec(path)?.[1] ?? path.split("/").at(-1)!;
    const operation = tail === "commands" && method === "POST" ? "submit"
      : /^commands\/[^/]+$/.test(tail) ? "execution" : tail.replace(/[a-f0-9]{16,}/g, "id");
    seen.statuses[`${operation}_${status}`] = (seen.statuses[`${operation}_${status}`] ?? 0) + 1;
    // Transport answers (rate limit, server away) never prove disposition.
    if ([429, 502, 503, 504].includes(status) || (status === 404 && operation === "execution")) return;
    check(status === 200, `native_${operation}_http`);
    if (operation === "client-config.json") { seen.clientConfig++; return; }
    const value = await response.json();
    if (operation === "resume") checkResumePayload(value);
    else if (operation === "events") {
      checkCards(value.cards);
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
  // Leaving a table cuts off its open reads, whose bodies are then gone.
  context.on("response", response => void inspect(response).catch(error => {
    const message = String(error);
    if (message.includes("No data found for resource") || message.includes("No resource with given identifier found")) return;
    faults.push(error instanceof Error && error.message.startsWith("audit failed: ") ? error.message.slice(14) : `observer: ${message}`);
  }));
  const page = await context.newPage();

  // New game: the picker offers the connected server; automatic admission enables Start game.
  await page.goto(`${site}/play?deck=${deck}`);
  const picker = page.getByRole("combobox", { name: "Server" });
  await until(async () => (await picker.textContent())?.includes("witness-box"), "picker chooses the connected server");
  check(await page.getByRole("button", { name: "Check compatibility" }).count() === 0, "no_manual_check_button");
  const start = page.getByRole("button", { name: "Start game" });
  await until(() => start.isEnabled(), "admitted on the server", 150_000);
  check(isLazyLiveGameSplit(dist), "session_lazy_chunk_split");
  await start.click();
  await page.waitForURL(/\/play\/games\/[a-f0-9]{32}/, { timeout: 150_000 });
  const game = /\/play\/games\/([a-f0-9]{32})/.exec(page.url())![1]!;
  const record = (id: string) => (db.prepare("SELECT record_json FROM game_launches WHERE id=? AND user_id=?").all(id, owner.user_id) as { record_json: string }[])
    .map(row => JSON.parse(row.record_json) as StoredGame)[0];

  // The table loads its grant, client config, artifact and opening observation
  // through the relay, names the opening hand and sends one command: Keep.
  const openTable = async (id: string, format: typeof PIONEER, players: number, source: string) => {
    const active = await until(() => record(id)?.state === "active" && record(id), "game active", 150_000);
    check(active.server === box.id && active.format === format.id && sameIdentity(active.identity, identity), "game_on_picked_server");
    step(`${format.name} game ${id} active on ${box.name}`);
    await until(() => seen.grants.length > 0 && seen.clientConfig > 0 && seen.cards > 0 && seen.observation?.decision?.reason.reason === "opening_hand", "opening table over the relay", 150_000);
    check(seen.lazy && seen.grants.every(g => g.match_id === id), "table_seat");
    const { view } = seen.observation!;
    check(view.players.length === players && view.players.every(player => Number(player.life) === format.life), "players_and_life");
    const opening = view.objects.filter(o => o.owner === 0 && (o.zone.zone === "hand" || o.zone.zone === "command"));
    check(opening.filter(o => o.zone.zone === "hand").length === 7 && opening.some(o => o.zone.zone === "command") === !!format.commanders, "opening_hand_and_commander");
    const faces = opening.map(o => names.get(o.oracle_id)?.split(" // ")[0]);
    check(faces.every(Boolean), "frozen_card_name");
    await until(async () => (await Promise.all(faces.map(async face => await page.locator(`[aria-label*=${JSON.stringify(face)}]`).count() > 0 || await page.getByText(face!).count() > 0))).every(Boolean), "opening hand named", 20_000);
    step(`table open over the relay: ${faces.length} opening cards named from the artifact (deck from "${source}")`);
    const accepted = seen.accepted;
    await page.getByRole("button", { name: /^Keep/ }).first().click();
    await until(() => seen.accepted > accepted, "Keep accepted", 60_000);
    check(seen.submitted === seen.accepted && pageErrors === 0 && faults.length === 0, "table_healthy");
    await page.screenshot({ path: join(out, `table-${format.id}.png`) });
    step("Keep accepted by the server");
  };
  await openTable(game, DEFAULT_FORMAT, 4, selected.precon);

  // The Play page starts no Pioneer games yet, so this one comes from the API.
  await page.goto(`${site}/`);
  await api(`/api/games/${game}/end`, {});
  Object.assign(seen, { grants: [], clientConfig: 0, cards: 0, observation: null });
  const { revision } = db.prepare("SELECT revision FROM decks WHERE id=?").get(duelDeck) as { revision: number };
  const seat = { deck_id: duelDeck, expected_revision: revision };
  const launched = await api("/api/games", { format: PIONEER.id, seats: [seat, seat], request_id: randomUUID(), server_id: box.id }) as { admission: unknown; game?: { id: string } };
  if (!launched.game) throw new Error(`Pioneer game refused: ${JSON.stringify(launched.admission)}`);
  const second = launched.game.id;
  await page.goto(`${site}/play/games/${second}`);
  await openTable(second, PIONEER, 2, duel.precon);

  Object.assign(summary, { site_mode: "hosted", server: packaged, download: { build: download.build, release: download.release, payload_sha256: download.payload_sha256 },
    hello_payload_sha256: hellos[0]!.payload_sha256, native, oracle_source: ORACLE_SOURCE, identity, protocol_schema_sha256: PROTOCOL,
    web_manifest_sha256: fileHash(join(dist, ".vite/manifest.json")), sdk_build_sha256: fileHash(sdkBuild), site_bundle: cached ? "cached" : "built",
    checker_sources: ["self-hosted-witness.ts", "lib/product-session-fixture.ts", "lib/real-deck.ts"].map(path => ({ path, sha256: fileHash(fileURLToPath(new URL(path, import.meta.url))) })),
    games: [game, second], grants: seen.grants.length, human_commands: seen.accepted, native_status_counts: seen.statuses, elapsed_ms: Date.now() - started, steps });
  writeFileSync(join(out, "witness.json"), JSON.stringify(summary, null, 2) + "\n");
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
