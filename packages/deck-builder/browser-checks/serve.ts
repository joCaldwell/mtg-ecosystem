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

import { CHECKS_ROOT, seedPaths } from "./lib/paths.mjs";
import { copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { createServer, type AddressInfo } from "node:net";
import { DatabaseSync } from "node:sqlite";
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
 * ../web/dist/ from its own location.
 */
export function buildWeb(dir: string): string {
  const dist = join(dir, "web", "dist");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "scripts"), { recursive: true });
  const vite = join(PRODUCT, "node_modules", ".bin", "vite");
  const bin = existsSync(vite) ? vite : join(PKG, "..", "..", "node_modules", ".bin", "vite");
  const r = spawnSync(bin, ["build", "--outDir", dist, "--emptyOutDir", "--logLevel", "warn"], { cwd: PRODUCT, stdio: ["ignore", "inherit", "inherit"] });
  if (r.status !== 0) throw new Error(`vite build failed (${r.status})`);
  cpSync(join(PRODUCT, "scripts", "check-public-bundle.mjs"), join(dir, "scripts", "check-public-bundle.mjs"));
  return dist;
}

if (flag("build-only")) {
  const dir = resolve(arg("build-dir") ?? join(CHECKS_ROOT, "build", randomUUID().slice(0, 8)));
  console.log(buildWeb(dir));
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

for (const rule of Object.values(LIMITS) as { count: number }[]) rule.count = 1_000_000;

const db = openDb(runtimeDb);
installSqliteClock(db as any);
const auth = createHostedAuth(db, process.env);
await auth.ready;

function userFrom(cookie = ""): number | null {
  const m = cookie.match(/(?:^|;\s*)checks_user=(\d+)/);
  const selected = m?.[1] ?? DEFAULT_USER;
  if (selected === undefined) return null;
  const row = db.prepare("SELECT id FROM users WHERE id = ? AND deleted_at IS NULL").get(Number(selected)) as { id: number } | undefined;
  return row ? row.id : null;
}

// The disposable app has no native host. Serve only its read-only setup data
// through the same authenticated application extension as the product.
const sha256 = "0".repeat(64);
const gameReads = new Map<string, unknown>([
  ["/api/games", { games: [] }],
  ["/api/games/history", { games: [] }],
  ["/api/games/servers", { site_host: true, servers: [] }],
  ["/api/games/precons", { precons: [] }],
  ["/api/games/playable", { sha256, oracle_ids: [] }],
  ["/api/games/playable/decks", { sha256, deck_ids: [], blocked: [] }],
]);

const app = createApp(db, {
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
  isApplicationPath: (await import(resolve(PRODUCT, "src", "page-paths.ts"))).isApplicationPath,
  port: PORT,
  resolveUiActor: req => {
    const id = userFrom(req.headers.cookie);
    return id ? { user_id: id, via: "ui", label: "ui" } : null;
  },
});
await new Promise<void>(r => app.server.listen(reserved, r));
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
