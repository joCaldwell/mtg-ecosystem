#!/usr/bin/env node
// Runs the Multiverse browser regression suite against disposable serve.ts
// fixtures: one web build, shared servers per seed for read-only checks, and
// isolated parallel servers for mutating checks.
//
//   node run.mjs [--dist <dir>] [--concurrency 6] [--only <regex>] [--real-images]
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { availableParallelism } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { CHECKS_ROOT, seedPaths } from "./lib/paths.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 && process.argv[i + 1] && !process.argv[i + 1].startsWith("--") ? process.argv[i + 1] : fallback;
};
const flag = (name) => process.argv.includes(`--${name}`);

// All built by one command: sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts
const { default: defaultSeed, longNotes } = seedPaths();
const SEEDS = { default: defaultSeed, longNotes };

/** @type {Array<{ file: string; seed: keyof typeof SEEDS; mode: "shared" | "isolated"; args?: (ctx: { origin: string; seedPath: string }) => string[] }>} */
const SUITE = [
  // Longest checks first to minimize tail latency across the worker pool.
  { file: "check-product-shell.mjs", seed: "default", mode: "isolated" },
  { file: "check-selects.mjs", seed: "default", mode: "isolated" },
  { file: "check-playtest-table.mjs", seed: "default", mode: "isolated" },
  { file: "check-review-clarity.mjs", seed: "default", mode: "isolated" },
  { file: "check-guest-library.mjs", seed: "default", mode: "shared" },
  { file: "check-panel-inspection.mjs", seed: "default", mode: "shared" },
  { file: "check-copies.mjs", seed: "default", mode: "isolated" },
  { file: "check-feature-modernization.mjs", seed: "default", mode: "isolated" },
  { file: "check-modern-navigation.mjs", seed: "default", mode: "shared" },
  { file: "check-modern-primitives.mjs", seed: "default", mode: "shared" },
  { file: "check-deck-workspace.mjs", seed: "default", mode: "shared" },
  { file: "check-playtest-new-game.mjs", seed: "default", mode: "isolated" },
  { file: "check-playtest-log.mjs", seed: "default", mode: "isolated" },
  { file: "check-playtest-token.mjs", seed: "default", mode: "isolated" },
  { file: "check-playtest-optimistic.mjs", seed: "default", mode: "isolated" },
  { file: "check-agent-workflows.mjs", seed: "default", mode: "isolated" },
  { file: "check-card-controls.mjs", seed: "default", mode: "isolated" },
  { file: "check-long-maybe.mjs", seed: "longNotes", mode: "shared" },
  { file: "check-deck-dialog-workflows.mjs", seed: "default", mode: "isolated" },
  { file: "check-agent-contact.mjs", seed: "default", mode: "isolated" },
];

// Verify every check-*.mjs on disk is registered so nothing is silently skipped.
const onDisk = readdirSync(HERE).filter((f) => /^check-.*\.mjs$/.test(f)).sort();
const registered = SUITE.map((entry) => entry.file).sort();
if (JSON.stringify(onDisk) !== JSON.stringify(registered)) {
  const missing = onDisk.filter((f) => !registered.includes(f));
  const extra = registered.filter((f) => !onDisk.includes(f));
  throw new Error(`Browser-check registry mismatch: missing=[${missing.join(", ")}] extra=[${extra.join(", ")}]`);
}

const only = arg("only") ? new RegExp(arg("only")) : null;
const selected = SUITE.filter((entry) => !only || only.test(entry.file));
if (selected.length === 0) throw new Error(`No browser checks matched --only ${arg("only")}`);
for (const key of new Set(selected.map((e) => e.seed))) {
  if (!existsSync(SEEDS[key])) throw new Error(`Missing required seed (${key}): ${SEEDS[key]}; build the seeds: sh scripts/engine-env.sh node packages/deck-builder/browser-checks/seed.ts`);
}

const concurrency = Math.max(1, Number(arg("concurrency", String(Math.min(4, availableParallelism())))));
const checkTimeoutMs = Math.max(10_000, Number(arg("timeout-ms", "120000")));
const stubImages = !flag("real-images");
const totalStart = performance.now();

let dist = arg("dist") ? resolve(arg("dist")) : null;
let runBuildDir = null;
let buildMs = 0;
if (!dist) {
  const buildStart = performance.now();
  mkdirSync(join(CHECKS_ROOT, "build"), { recursive: true });
  runBuildDir = mkdtempSync(join(CHECKS_ROOT, "build", "run-"));
  const built = spawnSync(process.execPath, [join(HERE, "serve.ts"), "--build-only", "--build-dir", runBuildDir], {
    cwd: HERE,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (built.status !== 0) {
    rmSync(runBuildDir, { recursive: true, force: true });
    throw new Error(`web build failed (${built.status})`);
  }
  dist = built.stdout.trim();
  buildMs = Math.round(performance.now() - buildStart);
  console.log(`Built ${dist} in ${buildMs}ms`);
}

const activeServers = new Set();
const activeBrowsers = new Set();
const BROWSER_SERVER_ARGS = [
  "--disable-smooth-scrolling",
  "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost, EXCLUDE [::1]",
];
/** A server on a port the operating system picks (serve.ts --port 0); its ready line names the origin. */
async function startServer(seedPath, { reusable = false } = {}) {
  const args = [
    join(HERE, "serve.ts"), "--port", "0", "--seed", seedPath, "--dist", dist,
    ...(reusable ? ["--reusable"] : []),
    ...(stubImages ? ["--stub-images"] : []),
  ];
  const proc = spawn(process.execPath, args, {
    cwd: HERE,
    stdio: [reusable ? "pipe" : "ignore", "ignore", "pipe"],
  });
  activeServers.add(proc);
  let err = "";
  let waiter = null;
  const onData = (d) => {
    err += String(d);
    if (waiter) waiter(err);
  };
  proc.stderr.on("data", onData);
  const waitLine = (pattern, label) => new Promise((done, reject) => {
    const check = (buf) => {
      const m = buf.match(pattern);
      if (m) { clearTimeout(timer); waiter = null; done(m); }
    };
    const timer = setTimeout(() => { waiter = null; proc.kill("SIGKILL"); reject(new Error(`serve.ts ${label} timed out: ${err}`)); }, 30_000);
    proc.once("error", (e) => { clearTimeout(timer); waiter = null; reject(e); });
    proc.once("exit", (code) => { clearTimeout(timer); waiter = null; reject(new Error(`serve.ts exited ${code}: ${err}`)); });
    waiter = check;
    check(err);
  });
  const ready = await waitLine(/CHECKS READY (http:\/\/127\.0\.0\.1:\d+) /, "start");
  const origin = ready[1];
  return {
    origin,
    reset: async () => {
      err = "";
      proc.stdin.write("RESET\n");
      await waitLine(/RESET READY http:\/\/127\.0\.0\.1:\d+/, "reset");
    },
    stop: async () => {
      activeServers.delete(proc);
      if (proc.exitCode === null) {
        proc.kill("SIGTERM");
        await new Promise((done) => {
          const killer = setTimeout(() => { if (proc.exitCode === null) proc.kill("SIGKILL"); }, 3000);
          proc.once("close", () => { clearTimeout(killer); done(); });
        });
      }
    },
  };
}

function runCheck(entry, origin, wsEndpoint) {
  const seedPath = SEEDS[entry.seed];
  const cliArgs = entry.args ? entry.args({ origin, seedPath }) : ["--origin", origin];
  const env = {
    ...process.env,
    CHECKS_URL: origin,
    CHECKS_WS_ENDPOINT: wsEndpoint,
    CHECKS_DNS_BLOCKED: "1",
    ...(stubImages ? { CHECKS_STUB_IMAGES: "1", CHECKS_SERVER_STUB_IMAGES: "1" } : {}),
  };
  const start = performance.now();
  return new Promise((done) => {
    const child = spawn(process.execPath, [join(HERE, entry.file), ...cliArgs], {
      cwd: HERE,
      env,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let out = "", err = "", timedOut = false;
    const timer = setTimeout(() => {
      timedOut = true;
      child.kill("SIGTERM");
      setTimeout(() => { if (child.exitCode === null) child.kill("SIGKILL"); }, 3000);
    }, checkTimeoutMs);
    child.stdout.on("data", (d) => { out += String(d); });
    child.stderr.on("data", (d) => { err += String(d); });
    child.once("error", (e) => {
      clearTimeout(timer);
      done({ file: entry.file, ok: false, ms: Math.round(performance.now() - start), out, err: `${err}${e.message}\n` });
    });
    child.once("close", (code) => {
      clearTimeout(timer);
      const suffix = timedOut ? `\nTimed out after ${checkTimeoutMs}ms` : "";
      done({ file: entry.file, ok: !timedOut && code === 0, ms: Math.round(performance.now() - start), out, err: `${err}${suffix}` });
    });
  });
}

const cleanup = () => {
  for (const proc of activeServers) proc.kill("SIGTERM");
  for (const srv of activeBrowsers) void srv.close().catch(() => {});
  if (runBuildDir) {
    rmSync(runBuildDir, { recursive: true, force: true });
    runBuildDir = null;
  }
};
process.on("SIGINT", () => { cleanup(); process.exit(130); });
process.on("SIGTERM", () => { cleanup(); process.exit(143); });

const checksStart = performance.now();
const sharedServers = new Map();
const results = [];
try {
  // Start one shared fixture server per read-only seed, and one reusable Chromium
  // browser server per worker (avoids both 20 cold launches and cross-worker contention).
  const sharedSeeds = [...new Set(selected.filter((e) => e.mode === "shared").map((e) => e.seed))];
  await Promise.all(sharedSeeds.map(async (key) => {
    sharedServers.set(key, await startServer(SEEDS[key]));
  }));

  const queue = [...selected];
  const workerCount = Math.min(concurrency, queue.length);
  const workers = Array.from({ length: workerCount }, async () => {
    const workerServers = new Map();
    const browserServer = await chromium.launchServer({ headless: true, args: BROWSER_SERVER_ARGS });
    activeBrowsers.add(browserServer);
    const wsEndpoint = browserServer.wsEndpoint();
    try {
      while (queue.length) {
        const entry = queue.shift();
        let origin;
        if (entry.mode === "shared") {
          origin = sharedServers.get(entry.seed).origin;
        } else {
          let server = workerServers.get(entry.seed);
          if (!server) {
            server = await startServer(SEEDS[entry.seed], { reusable: true });
            workerServers.set(entry.seed, server);
          } else {
            await server.reset();
          }
          origin = server.origin;
        }
        const result = await runCheck(entry, origin, wsEndpoint);
        results.push(result);
        const status = result.ok ? "PASS" : "FAIL";
        const detail = result.ok ? "" : ` :: ${(result.err || result.out).trim().split("\n").slice(-5).join(" | ")}`;
        console.log(`${status} ${entry.file.padEnd(36)} ${String(result.ms).padStart(5)}ms${detail}`);
      }
    } finally {
      activeBrowsers.delete(browserServer);
      await Promise.all([
        browserServer.close().catch(() => {}),
        ...[...workerServers.values()].map((s) => s.stop()),
      ]);
    }
  });
  await Promise.all(workers);
} finally {
  await Promise.all([...sharedServers.values()].map((s) => s.stop()));
  cleanup();
}

const checksMs = Math.round(performance.now() - checksStart);
const totalMs = Math.round(performance.now() - totalStart);
const failed = results.filter((r) => !r.ok);
console.log(`\nSUMMARY: files=${results.length} pass=${results.length - failed.length} fail=${failed.length} build=${buildMs}ms checks=${checksMs}ms total=${totalMs}ms`);
for (const item of failed) {
  console.error(`\n--- FAIL: ${item.file} ---\n${item.err || item.out}`);
}
process.exit(failed.length ? 1 : 0);
