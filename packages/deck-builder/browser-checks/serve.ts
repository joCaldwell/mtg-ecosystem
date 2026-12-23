#!/usr/bin/env node
// Serves the app for capture: createApp with no background jobs, in hosted
// mode, against a fresh copy of the seed database, serving a web build made
// outside the repository.
//
//   node serve.ts [--port 8830] [--seed <seed.db>] [--dist <dir>]
//   node serve.ts --build-only [--build-dir <dir>]     prints the dist path
//
// --port 0 takes a free port from the operating system; the ready line names
// the origin. --seed defaults to this checkout's seed (lib/paths.mjs).
//
// A seed at another schema than this checkout's is refused before anything
// starts; rebuild the seeds with seed.ts.
//
// Sessions are mocked the way test/sharing-http.test.ts and
// test/permissions.test.ts do it, through createApp's resolveUiActor seam: the
// cookie `checks_user=<id>` signs that user in, and no cookie is signed out.
// Hosted auth is still configured, so the sign-in page, legal footer and
// signed-out public pages render as they do in production.
//
// Rate limits are raised in-process: a check makes hundreds of requests a
// minute as one user, which a real person never does.

import { CHECKS_ROOT, privateName, pruneWebBuilds, publish, seedPaths } from "./lib/paths.mjs";
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, utimesSync } from "node:fs";
import { dirname, extname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { createServer, type AddressInfo } from "node:net";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { computeBuildInputs, hasDotenvExpansion } from "../../multiverse/scripts/build-web.mjs";
import { ensureSdkBuilt } from "../../game-server/sdk/scripts/build.mjs";
import { FROZEN_NOW, installClock, installRandom, installSqliteClock } from "./lib/determinism.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const PKG = resolve(HERE, "..");
const PRODUCT = resolve(PKG, "..", "multiverse");

function arg(name: string, fallback?: string): string | undefined {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 && process.argv[i + 1] && !process.argv[i + 1].startsWith("--") ? process.argv[i + 1] : fallback;
}
const flag = (name: string) => process.argv.includes(`--${name}`);

/**
 * vite build into <dir>/web/dist, never the repository's web/dist. The bundle
 * check script is copied beside it as <dir>/scripts/, because it resolves
 * ../web/dist/ from its own location. Precompression is skipped because
 * browser checks serve uncompressed local assets.
 */
export function buildWeb(dir: string): string {
  ensureSdkBuilt({ force: process.env.MTG_ENGINE_GATE_NO_CACHE === "1", quiet: true });
  const dist = join(dir, "web", "dist");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "scripts"), { recursive: true });
  const vite = join(PRODUCT, "node_modules", ".bin", "vite");
  const bin = existsSync(vite) ? vite : join(PKG, "..", "..", "node_modules", ".bin", "vite");
  const env = { ...process.env, MULTIVERSE_SKIP_PRECOMPRESS: "1" };
  const r = spawnSync(bin, ["build", "--outDir", dist, "--emptyOutDir", "--logLevel", "warn"], { cwd: PRODUCT, env, stdio: ["ignore", "inherit", "inherit"] });
  if (r.status !== 0) throw new Error(`vite build failed (${r.status})`);
  cpSync(join(PRODUCT, "scripts", "check-public-bundle.mjs"), join(dir, "scripts", "check-public-bundle.mjs"));
  return dist;
}

/** Content-addressed cached web build under CHECKS_ROOT/build/web-<hash>/web/dist. */
export function cachedWebBuild(): string {
  const noCache = process.env.MTG_ENGINE_GATE_NO_CACHE === "1";
  ensureSdkBuilt({ force: noCache, quiet: true });
  if (noCache || hasDotenvExpansion(PRODUCT)) {
    return buildWeb(join(CHECKS_ROOT, "build", randomUUID().slice(0, 8)));
  }
  const buildEnv = { ...process.env, MULTIVERSE_SKIP_PRECOMPRESS: "1" };
  const key = createHash("sha256").update(JSON.stringify(computeBuildInputs(PRODUCT, buildEnv))).digest("hex").slice(0, 16);
  const name = `web-${key}`;
  const target = join(CHECKS_ROOT, "build", name);
  const dist = join(target, "web", "dist");
  if (existsSync(join(dist, ".vite", "manifest.json"))) {
    const now = new Date();
    try { utimesSync(target, now, now); } catch { /* ignore */ }
    return dist;
  }
  mkdirSync(join(CHECKS_ROOT, "build"), { recursive: true });
  const partial = privateName(target);
  buildWeb(partial);
  publish(partial, target);
  pruneWebBuilds(name);
  return dist;
}

if (flag("build-only")) {
  const explicitDir = arg("build-dir");
  console.log(explicitDir ? buildWeb(resolve(explicitDir)) : cachedWebBuild());
  process.exit(0);
}

// The port is bound here, before the origin, auth and work folder are made from
// it, and the app later listens on this same socket: nothing else can take the
// port in between.
const reserved = createServer();
await new Promise<void>((done, fail) => {
  reserved.once("error", fail);
  reserved.listen(Number(arg("port", "8830")), "127.0.0.1", done);
});
const PORT = (reserved.address() as AddressInfo).port;
const DEFAULT_USER = arg("default-user");
if (DEFAULT_USER !== undefined && !/^[1-9]\d*$/.test(DEFAULT_USER)) throw new Error("Invalid fixture default user");
const SEED = resolve(arg("seed") ?? seedPaths().default);
const REBUILD = "sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts";
if (!existsSync(SEED)) throw new Error(`No seed database at ${SEED}; build the seeds: ${REBUILD}`);
const ORIGIN = `http://127.0.0.1:${PORT}`;
const work = join(CHECKS_ROOT, "serve", String(PORT));
rmSync(work, { recursive: true, force: true });
mkdirSync(join(work, "data"), { recursive: true });
const runtimeDb = join(work, "runtime.db");
const env = {
  DECKBUILDER_MODE: "hosted",
  DECKBUILDER_PUBLIC_ORIGIN: ORIGIN,
  DECKBUILDER_DATA: join(work, "data"),
  DECKBUILDER_DB: runtimeDb,
  DECKBUILDER_OPERATOR_NAME: "Deck builder operator",
  DECKBUILDER_CONTACT_EMAIL: "operator@example.invalid",
  BETTER_AUTH_SECRET: "checks-only-auth-secret-0123456789-abcdef",
  DISCORD_CLIENT_ID: "checks-fixture",
  DISCORD_CLIENT_SECRET: "checks-fixture",
  GOOGLE_CLIENT_ID: "checks-fixture",
  GOOGLE_CLIENT_SECRET: "checks-fixture",
};
Object.assign(process.env, env);
delete process.env.DECKBUILDER_CLAIM_CODE;
delete process.env.DECKBUILDER_INVITES_REQUIRED;
delete process.env.DECKBUILDER_TRUST_PROXY;

// src/db.ts reads DECKBUILDER_DATA at import, so it is imported only now.
const { SCHEMA_VERSION } = await import("../src/db.ts");
// openDb upgrades a seed at schema 21 in place without a word (src/db.ts
// assertOurs), so the seed's own version is checked here instead.
{
  const seed = new DatabaseSync(SEED, { readOnly: true });
  let found: string | null = null;
  try {
    found = (seed.prepare("SELECT value FROM meta WHERE key = 'schema_version'").get() as { value: string } | undefined)?.value ?? null;
  } catch { /* no meta table */ } finally { seed.close(); }
  if (found !== String(SCHEMA_VERSION))
    throw new Error(`${SEED} is at schema ${found ?? "unknown"}, not ${SCHEMA_VERSION}; rebuild the seeds: ${REBUILD}`);
}

const dist = arg("dist") ? resolve(arg("dist")!) : buildWeb(join(work, "build"));
copyFileSync(SEED, runtimeDb);

installClock(); // frozen at FROZEN_NOW: writes made during capture read "just now"
installRandom(0x5e7e);

const { openDb } = await import("../src/db.ts");
const { createApp } = await import("../src/app.ts");
const { createHostedAuth } = await import("../src/auth.ts");
const { LIMITS } = await import("../src/ratelimit.ts");
const { isApplicationPath } = await import(resolve(PRODUCT, "src", "page-paths.ts"));

for (const rule of Object.values(LIMITS) as { count: number }[]) rule.count = 1_000_000;

// The disposable app has no native host. Serve only its read-only setup data
// through the same authenticated application extension as the product.
const sha256 = "0".repeat(64);
const gameReads = new Map<string, unknown>([
  ["/api/games", { games: [] }],
  ["/api/games/servers", { site_host: true, servers: [] }],
  ["/api/games/precons", { precons: [] }],
  ["/api/games/playable", { sha256, oracle_ids: [] }],
  ["/api/games/playable/decks", { sha256, deck_ids: [] }],
]);

let db: ReturnType<typeof openDb>;
let app: ReturnType<typeof createApp>;

function userFrom(cookie = ""): number | null {
  const m = cookie.match(/(?:^|;\s*)checks_user=(\d+)/);
  const selected = m?.[1] ?? DEFAULT_USER;
  if (selected === undefined) return null;
  const row = db.prepare("SELECT id FROM users WHERE id = ? AND deleted_at IS NULL").get(Number(selected)) as { id: number } | undefined;
  return row ? row.id : null;
}

const PIXEL_PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=", "base64");
const STUB_IMAGES = flag("stub-images");
const ASSET_MIME: Record<string, string> = {
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".png": "image/png",
  ".webp": "image/webp",
  ".json": "application/json; charset=utf-8",
};
const assetsRoot = resolve(dist, "assets");
const assetCache = new Map<string, { type: string; body: Buffer } | null>();
function cachedAsset(pathname: string) {
  if (assetCache.has(pathname)) return assetCache.get(pathname)!;
  const full = resolve(dist, pathname.slice(1));
  if (!full.startsWith(assetsRoot + sep) || pathname.endsWith(".br") || pathname.endsWith(".gz") || !existsSync(full) || !statSync(full).isFile()) {
    assetCache.set(pathname, null);
    return null;
  }
  const entry = { type: ASSET_MIME[extname(full)] ?? "application/octet-stream", body: readFileSync(full) };
  assetCache.set(pathname, entry);
  return entry;
}

async function startInstance(socket?: ReturnType<typeof createServer>) {
  for (const suffix of ["-wal", "-shm", "-journal"]) rmSync(`${runtimeDb}${suffix}`, { force: true });
  copyFileSync(SEED, runtimeDb);
  installClock();
  installRandom(0x5e7e);
  db = openDb(runtimeDb);
  installSqliteClock(db as any);
  const auth = createHostedAuth(db, process.env);
  await auth.ready;
  app = createApp(db, {
    mode: "hosted",
    auth,
    application: () => ({
      matches: url => gameReads.has(url.pathname),
      async handle({ req, url, json }) {
        if (req.method !== "GET") return json(405, { error: "GET required" });
        json(200, gameReads.get(url.pathname));
      },
      start() {},
      async close() {},
    }),
    webDist: dist,
    isApplicationPath,
    port: PORT,
    resolveUiActor: req => {
      const id = userFrom(req.headers.cookie);
      return id ? { user_id: id, via: "ui", label: "ui" } : null;
    },
  });
  const [existing] = app.server.listeners("request") as Array<(req: any, res: any) => void>;
  app.server.removeAllListeners("request");
  app.server.on("request", (req, res) => {
    const method = req.method;
    const rawUrl = req.url ?? "";
    const pathname = rawUrl.split("?")[0];
    if (method === "GET" || method === "HEAD") {
      if (STUB_IMAGES && pathname.startsWith("/api/card-images/")) {
        res.writeHead(200, { "Content-Type": "image/png", "Cache-Control": "public, max-age=31536000, immutable", "Content-Length": String(PIXEL_PNG.length) });
        res.end(method === "GET" ? PIXEL_PNG : undefined);
        return;
      }
      if (pathname.startsWith("/assets/")) {
        const hit = cachedAsset(pathname);
        if (hit) {
          res.writeHead(200, { "Content-Type": hit.type, "Cache-Control": "public, max-age=31536000, immutable", "Content-Length": String(hit.body.length) });
          res.end(method === "GET" ? hit.body : undefined);
          return;
        }
      }
    }
    existing(req, res);
  });
  await new Promise<void>(r => socket ? app.server.listen(socket, r) : app.server.listen(PORT, "127.0.0.1", r));
}

await startInstance(reserved);
// Work folders of servers that have stopped, removed before the ready line so
// a check never waits on the deletion. A folder is removed only while
// this process holds its port, so no server can be using it or start on it
// meanwhile; a port still held is skipped.
for (const name of readdirSync(dirname(work))) {
  if (!/^\d+$/.test(name) || name === String(PORT)) continue;
  const probe = createServer();
  const held = await new Promise<boolean>(done => {
    probe.once("error", () => done(false));
    probe.listen(Number(name), "127.0.0.1", () => done(true));
  });
  if (!held) continue;
  rmSync(join(dirname(work), name), { recursive: true, force: true });
  await new Promise(done => probe.close(done));
}
process.stderr.write(`CHECKS READY ${ORIGIN} dist=${dist} now=${FROZEN_NOW}\n`);

if (flag("reusable")) {
  const rl = createInterface({ input: process.stdin });
  rl.on("line", async (line) => {
    if (line.trim() !== "RESET" || closing) return;
    try {
      await app.close();
      db.close();
      await startInstance();
      process.stderr.write(`RESET READY ${ORIGIN}\n`);
    } catch (error) {
      process.stderr.write(`RESET FAILED ${String(error)}\n`);
      process.exit(1);
    }
  });
}

let closing = false;
async function shutdown() {
  if (closing) return;
  closing = true;
  await app.close();
  db.close();
  process.exit(0);
}
process.on("SIGINT", shutdown);
process.on("SIGTERM", shutdown);
