import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { cachePrune, digest, engineCheckPlans, isVerboseEnv, measuredCommand, nativeEnvironment, nativeLock, parseCheckArguments, pinnedRust, runCheckPhases, sourceIdentity, withAdvisoryLock } from "./check-engine-driver.ts";
import { changedPaths, runFastCheck, runFastGate } from "./check-engine-fast-gate.ts";

const root = fileURLToPath(new URL("../", import.meta.url));
const { mode, planOnly, help, verbose: verboseFlag } = parseCheckArguments(process.argv.slice(2));
const verbose = verboseFlag || isVerboseEnv(process.env);
const plan = engineCheckPlans[mode];
const { phases, needsCargo } = plan;
if (help) {
  console.log("Usage: npm run check:engine -- [--check|--gate|--slow|--tooling] [--plan] [--verbose]");
  console.log("Default: --check (quiet summary; pass --verbose or MTG_VERBOSE=1 for full output). --plan prints commands and omissions without executing them.");
  for (const [name, value] of Object.entries(engineCheckPlans)) console.log(`${name}: ${value.coverage}\n  Omits: ${value.omitted}`);
  process.exit(0);
}
if (planOnly) {
  console.log(JSON.stringify({ mode, ...plan, phases }, null, 2));
  process.exit(0);
}
const started = performance.now();
if (verbose) console.error(`Engine check mode: ${mode}\n${plan.coverage}\nOmitted: ${plan.omitted}`);
const version = needsCargo ? pinnedRust(root) : null;
const report = process.env.MTG_ENGINE_TIMING_FILE
  ? path.resolve(process.env.MTG_ENGINE_TIMING_FILE)
  : path.join(root, "generated", "engine-check-timing", `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}.jsonl`);
fs.mkdirSync(path.dirname(report), { recursive: true });
const reportFd = fs.openSync(report, "wx");
const record = (value: unknown) => fs.writeSync(reportFd, `${JSON.stringify(value)}\n`);
// Per-worktree target; Cargo profiles choose incrementality unless explicitly set.
const env: NodeJS.ProcessEnv = needsCargo ? nativeEnvironment(root) : { ...process.env };
const options = { cwd: root, record, env, verbose };
const lock = needsCargo ? nativeLock(root, env) : null;
if (verbose) console.error(`Engine timing evidence: ${report}`);
try {
  const run = async (lockFd?: number) => {
    const source = sourceIdentity(root);
    record({ kind: "freeze", mode, coverage: plan.coverage, omitted: plan.omitted, phases, source, driver_sha256: digest(fs.readFileSync(fileURLToPath(import.meta.url))), fast_gate_sha256: digest(fs.readFileSync(fileURLToPath(new URL("check-engine-fast-gate.ts", import.meta.url)))), node: process.version, rust: version, cargo_incremental: env.CARGO_INCREMENTAL ?? "profile default", cargo_build_jobs: env.CARGO_BUILD_JOBS ?? (env.CARGO_MAKEFLAGS ? "shared jobserver" : "cargo default"), cargo_makeflags: env.CARGO_MAKEFLAGS ?? null, cargo_target_dir: env.CARGO_TARGET_DIR ?? path.join(root, "target"), cargo_lock: lock });
    try {
      const result = mode === "gate"
        ? await runFastGate({ ...options, lockFd }, changedPaths(root))
        : mode === "check"
          ? await runFastCheck({ ...options, lockFd })
          : await runCheckPhases(phases, { ...options, lockFd });
      record({ kind: "phases-complete", mode, code: result.code, completed: result.completed, failed: result.failed });
      process.exitCode = result.code;
      if (!verbose) {
        const elapsed = ((performance.now() - started) / 1000).toFixed(1);
        if (result.code === 0) console.log(`check:engine:${mode}: ok (${result.completed.length} phases, ${elapsed}s)`);
        else console.error(`check:engine:${mode}: FAILED in ${result.failed ?? "unknown"} (exit ${result.code}, ${elapsed}s)`);
      }
      // Pass or fail, prune under the held lock; it never changes the exit status.
      if (lockFd !== undefined) {
        await measuredCommand(cachePrune.label, cachePrune.command, [...cachePrune.args], { ...options, lockFd, env: { ...env, MTG_ENGINE_LOCK_FD: "3" } }).catch(() => undefined);
      }
    } finally {
      const finalSource = sourceIdentity(root);
      const unchanged = JSON.stringify(finalSource) === JSON.stringify(source);
      record({ kind: "source-after", source: finalSource, unchanged });
      if (!unchanged) throw new Error("Engine check source changed during execution; the result does not describe one unchanged source inventory.");
    }
  };
  // Own the selected target's lock across nested Node Cargo calls; never wrap
  // check:engine in another acquisition of it. The tooling mode needs no lock.
  if (lock) await withAdvisoryLock(lock, options, run);
  else await run();
} finally { fs.closeSync(reportFd); }
