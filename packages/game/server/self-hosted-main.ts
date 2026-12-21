// The self-hosted Multiverse server (docs/self-hosted-server.md). The download
// runs it as `multiverse-server --site <origin>`; from the repository, run
// `npm --prefix packages/game run server -- --site <origin>`. It connects to the
// owner's account once, then hosts the games the owner starts on it over its
// own outbound connection to the site. The download updates itself.
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { homedir, hostname } from "node:os";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import type { GameIdentity } from "../shared/contracts.ts";
import { createNativeLifecycle } from "./native-lifecycle.ts";
import { privateDirectory, readPrivate, writePrivate } from "./native-private.ts";
import { runBridge } from "./self-hosted-bridge.ts";
import { loopbackOrigin, type ServerRelease } from "./relay-protocol.ts";
import { manualUpdate, supervise, type HostMessage } from "./self-hosted-supervisor.ts";
import { installableOffer, markRunning, serverRunning, verifyInstall } from "./self-hosted-update.ts";

// The logical loopback origin seats are bound to. It never changes for a
// data directory, because recovery binds each match to it.
const DEFAULT_HUMAN_ORIGIN = "http://127.0.0.1:8791";
const KEY = /^mvh_[A-Za-z0-9_-]{43}$/;
const PAIRING_PATH = "/api/servers/pairing", RELAY_PATH = "/api/servers/relay";
// scripts/server-release.mjs bundles this file as app/self-hosted-main.mjs
// beside bin/mtg-server, bin/node and build.json.
const packagedRoot = import.meta.url.endsWith(".mjs") ? fileURLToPath(new URL("../", import.meta.url)).replace(/\/$/, "") : undefined;
// Every file is hashed against build.json; the payload digest the site
// qualifies is computed from those files, never taken from configuration.
const packaged = packagedRoot ? (() => { try { return verifyInstall(packagedRoot); } catch (error) { fail(`${error instanceof Error ? error.message : error}. Download Multiverse Server again.`); } })() : undefined;
// The exact build: the download's commit, or "source" from a checkout.
const serverVersion = packaged ? packaged.build.slice(0, 12) : "source";

function fail(message: string): never { console.error(message); process.exit(1); }
const sleep = (ms: number, signal: AbortSignal) => new Promise<void>(done => { const t = setTimeout(done, ms); signal.addEventListener("abort", () => { clearTimeout(t); done(); }, { once: true }); });

// The stable launcher passes its physical directory only to the supervisor.
const install = packagedRoot && !process.send ? process.argv.splice(2, 1)[0] : undefined;
const managed = !!packagedRoot && !!process.send;
const { values, positionals } = parseArgs({ allowPositionals: true, options: {
  site: { type: "string" }, name: { type: "string" }, native: { type: "string" }, data: { type: "string" },
} });
const command = positionals[0] ?? "run";
if (positionals.length > 1 || !["run", "update"].includes(command)) fail("Usage: multiverse-server [update] [--site <origin>] [--name <name>] [--data <dir>]");
if (process.platform !== "linux") fail("Multiverse Server runs on Linux.");
// The engine supervises each game's automated seats as transient units of the
// user's systemd manager (packages/game-server/src/process.rs: systemd-run --user).
if (!process.env.XDG_RUNTIME_DIR) fail("Multiverse Server needs a logged-in systemd user session (XDG_RUNTIME_DIR is not set).");
const data = resolve(values.data ?? join(process.env.XDG_DATA_HOME || join(homedir(), ".local", "share"), "multiverse-server"));
privateDirectory(data);
const pidFile = join(data, "server.pid"), updatePath = join(data, "update.json");
if (command === "update") {
  if (!install || !packagedRoot || !packaged) fail("This server runs from the repository: update it with git and rebuild.");
  try { await manualUpdate(install, packagedRoot, packaged, updatePath); }
  catch (error) { fail(error instanceof Error ? error.message : String(error)); }
  process.exit(0);
}
if (!managed) {
  if (serverRunning(pidFile)) fail(`Multiverse Server is already running from ${data}.`);
  if (install) {
    const unmark = markRunning(install);
    if (!unmark) fail("This install is being updated. Start it again when the update finishes.");
    process.once("exit", unmark);
  }
  writePrivate(pidFile, String(process.pid));
  process.once("exit", () => { try { if (readFileSync(pidFile, "utf8") === String(process.pid)) rmSync(pidFile); } catch { /* already gone */ } });
  if (install && packagedRoot && packaged) {
    try { process.exit(await supervise(install, packagedRoot, packaged, updatePath)); }
    catch (error) { fail(error instanceof Error ? error.message : String(error)); }
  }
}
const quiet = managed && process.env.MULTIVERSE_RESTART === "1";
const configPath = join(data, "config.json");
const saved = existsSync(configPath) ? JSON.parse(readPrivate(configPath)) as { site?: string; human_origin?: string } : {};
const siteText = values.site ?? saved.site ?? fail("Pass --site with the Multiverse address, for example --site https://multiverse.example");
let site: URL;
try { site = new URL(siteText); } catch { fail(`${siteText} is not a web address.`); }
const local = ["127.0.0.1", "localhost", "[::1]"].includes(site.hostname);
if (site.protocol !== "https:" && !(local && site.protocol === "http:")) fail("The site address must start with https://");
const humanOrigin = saved.human_origin ?? DEFAULT_HUMAN_ORIGIN;
if (!loopbackOrigin(humanOrigin)) fail("config.json has an invalid human_origin.");
writePrivate(configPath, JSON.stringify({ site: site.origin, human_origin: humanOrigin }));
// A key is bound to the site it was paired with and is only ever sent there:
// another --site gets its own key and connects afresh.
const keyPath = join(data, `host-key-${createHash("sha256").update(site.origin).digest("hex").slice(0, 16)}`);

const executable = values.native ?? process.env.MULTIVERSE_NATIVE_EXECUTABLE ?? (packagedRoot ? join(packagedRoot, "bin", "mtg-server") : fileURLToPath(new URL("../../../target/engine/release/mtg-server", import.meta.url)));
if (!isAbsolute(executable) || !existsSync(executable)) fail(`No game engine at ${executable}. Build it with: sh scripts/engine-env.sh cargo build --release -p mtg-server --bin mtg-server`);
// A download hosts the profile it was built with; a checkout hosts real
// decks, from the catalog at MULTIVERSE_CATALOG_DIR.
let profile: { catalog_sha256: string; profile: string; engine_build_id: string; server_build_id: string };
try { profile = JSON.parse(execFileSync(executable, ["lifecycle-profile", packaged?.identity.profile ?? "commander-dynamic"], { encoding: "utf8", timeout: 10_000, stdio: ["ignore", "pipe", "ignore"], maxBuffer: 64 * 1024 * 1024 })); }
catch { fail(packaged ? `${executable} could not load its game catalog. Download it again.` : "No card catalog for this engine. Build one with: sh scripts/engine-env.sh target/engine/release/mtg-sim catalog build-ir <scryfall oracle cards> --out <dir>, then set MULTIVERSE_CATALOG_DIR=<dir>."); }
const identity: GameIdentity = { catalog_sha256: profile.catalog_sha256, profile: profile.profile, engine_build_id: profile.engine_build_id, server_build_id: profile.server_build_id };
if (packaged && (Object.keys(identity) as (keyof GameIdentity)[]).some(key => identity[key] !== packaged.identity[key])) fail(`${executable} is not the engine this download was built with. Download it again.`);
const platform = `Linux ${process.arch}`;
if (!quiet) console.log(`Multiverse Server ${serverVersion}  engine ${identity.engine_build_id.slice(0, 7)} · ${platform}`);

// The host key is made here and never leaves this machine except as a bearer
// header to the site, which stores only its SHA-256.
if (!existsSync(keyPath)) writePrivate(keyPath, `mvh_${randomBytes(32).toString("base64url")}`, true);
const key = readPrivate(keyPath, 128).trim();
if (!KEY.test(key)) fail(`${keyPath} is not a server key. Delete it to connect again.`);
const authorization = { Authorization: `Bearer ${key}` };
const stop = new AbortController();
for (const signal of ["SIGINT", "SIGTERM"] as const) process.on(signal, () => stop.abort());
if (managed) process.once("disconnect", () => stop.abort());

async function pairingState(): Promise<{ state: "connected"; server: { name: string }; owner: { display_name: string } } | { state: "pending" } | null> {
  const response = await fetch(new URL(PAIRING_PATH, site), { headers: authorization, signal: AbortSignal.timeout(15_000) });
  if (response.status === 401) return null;
  if (!response.ok) throw new Error(`The site answered ${response.status}`);
  return await response.json();
}
async function connect() {
  for (;;) {
    let state = await pairingState().catch(() => undefined);
    if (stop.signal.aborted) return null;
    if (state === undefined) { console.log("Can't reach the site. Retrying…"); await sleep(5_000, stop.signal); continue; }
    if (state?.state === "connected") return state;
    const response = await fetch(new URL(PAIRING_PATH, site), { method: "POST", headers: { "Content-Type": "application/json" }, signal: AbortSignal.timeout(15_000),
      body: JSON.stringify({ key_sha256: createHash("sha256").update(key).digest("hex"), name: (values.name ?? hostname()).slice(0, 60) || "Linux server", platform, version: serverVersion }) });
    if (!response.ok) fail(`The site refused to connect this server (${response.status}).`);
    const { code, expires_at } = await response.json() as { code: string; expires_at: number };
    // The code rides in the fragment, which browsers never send to a server.
    const page = new URL(`/servers/connect#${code}`, site).href;
    console.log("Opening your browser to connect this server to your account…");
    console.log(`No browser here? Open ${new URL("/servers/connect", site).href} on any device and enter ${code}`);
    if (process.env.DISPLAY || process.env.WAYLAND_DISPLAY) {
      try { spawn("xdg-open", [page], { stdio: "ignore", detached: true }).on("error", () => {}).unref(); } catch { /* the code still works */ }
    }
    while (!stop.signal.aborted && Date.now() < expires_at) {
      await sleep(3_000, stop.signal);
      state = await pairingState().catch(() => undefined);
      if (state?.state === "connected") return state;
      if (state === null) break;
    }
    if (!stop.signal.aborted) console.log("That code expired. Here is a new one.");
  }
}

// Start the resident catalog service immediately in the background so bulk
// catalog loading overlaps with pairing and the relay WebSocket handshake.
// Diagnostics are closed, credential-free causes; failures are worth a line.
const quietCauses = new Set(["cleanup_started", "cleanup_succeeded", "child_exit_during_stop", "status_timing"]);
const adapter = createNativeLifecycle({ executable, identity, directory: join(data, "games"), humanOrigin,
  diagnostic: event => {
    if (event.source !== "adapter" || quietCauses.has(event.cause)) return;
    const exit = event.exit_signal ?? (event.exit_code === undefined ? "" : `code ${event.exit_code}`);
    console.log(`Game ${event.game_id.slice(0, 8)}: ${event.stage} ${event.cause.replaceAll("_", " ")}${exit ? ` (${exit})` : ""}`);
    for (const line of event.stderr_tail ?? []) console.log(`  ${line}`);
  } });

let exitCode: number | undefined;
let failMessage: string | undefined;
try {
  const connected = await connect();
  if (!connected) {
    exitCode = 0;
  } else {
    if (!quiet) console.log(`✓ Connected to ${connected.owner.display_name}'s account as ${connected.server.name}`);
    if (!quiet) console.log("  Games 0 of 2 running");
    let told = "", first = true;
    function notify(message: HostMessage) {
      if (managed && process.connected) process.send!(message);
    }
    function update(required: boolean, release: ServerRelease | null, waiting: boolean) {
      const newer = installableOffer(required, release, packaged);
      first = false;
      notify({ type: "offer", release: newer });
      const said = JSON.stringify([required, release, waiting]);
      if (said === told) return;
      told = said;
      if (!required || newer) return;
      if (!packagedRoot) return console.log("Update required. Pull the repository and rebuild the engine.");
      if (waiting) return console.log("Update waiting for your game to finish.");
      if (!release) return console.log("Update required. No download is published yet.");
      console.log(`The site offers ${release.build.slice(0, 12)}, which is not newer than this build. Keeping this one.`);
    }
    const relay = new URL(RELAY_PATH, site); relay.protocol = site.protocol === "https:" ? "wss:" : "ws:";
    const outcome = await runBridge({
      relay, key, adapter, human_origin: humanOrigin, server_version: serverVersion, platform, log: line => { if (!quiet || !first) console.log(line); }, payload_sha256: packaged?.payload_sha256 ?? null,
      revoked: async () => (await pairingState()) === null, update, withdraw: () => notify({ type: "withdraw" }),
    }, stop.signal);
    if (outcome === "revoked") {
      rmSync(keyPath, { force: true });
      failMessage = "This server was removed from your account. Run it again to connect it.";
    } else if (outcome === "stopped") {
      exitCode = 0;
    }
  }
} finally {
  await adapter.close();
}
if (failMessage) fail(failMessage);
if (exitCode !== undefined) process.exit(exitCode);
