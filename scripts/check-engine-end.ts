// Two-level engine verification orchestrator:
// - `engine:end` (per task, before merge): fast compile + test:cards/rules/recovery
//   + format + fast guards + cached-base all-card comparison (also `--cards-only`),
//   plus regen & client-typecheck only when wire/TS changed, and `--identical` for
//   pure rewrites. Writes a verified pass receipt reused by `check:engine:gate`.
// - `engine:batch` (on main after several merges / daily): full workspace tests,
//   clippy, doc-tests, production-check, slow-sim-tests, full-recovery-tests,
//   review-diff, all client typechecks, harness self-tests, all-card comparison
//   against the remembered last good batch commit, seeded games (older + new-card
//   pods), and speed vs last good. Never holds a merge or release.
//
// Both commands keep going after failures and end with one short summary page
// (PASS, FAIL with first real error lines + single-part rerun command + log path,
// cards gained/lost/changed, seconds per part). Raw logs go to files.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import {
  cachePreflight,
  cachePrune,
  digest,
  engineCheckPlans,
  expectedTestTargets,
  nativeEnvironment,
  nativeLock,
  onCancelSignal,
  pinnedRust,
  sourceIdentity,
  testThreads,
  withAdvisoryLock,
  type MeasurementOptions,
} from "./check-engine-driver.ts";
import {
  cargoRuntimeEnv,
  changedPaths,
  parsePackageId,
  parsePassedCount,
  probeRustRuntime,
  RUST_AREA,
  validateHarnessResults,
  type BuiltArtifact,
  type RustRuntime,
  type TestBinaryResult,
} from "./check-engine-fast-gate.ts";

export const COMPILER_AREA = [
  "Cargo.toml", "Cargo.lock",
  "packages/game-engine/crates/de",
  "packages/game-engine/crates/contracts",
  "packages/game-engine/crates/oracle-ast",
  "packages/game-engine/crates/compiler",
  "packages/game-engine/crates/catalog",
  "packages/game-engine/crates/build-id",
  "packages/oracle-parser",
  "inputs.lock.json",
  "packages/game-engine/tests/fixtures/current-archive-header.json",
] as const;

export const WIRE_AREA = [
  "packages/game-server/src/protocol.rs",
  "packages/game-server/src/protocol",
  "packages/game-server/sdk",
  "packages/game-engine/crates/view",
  "packages/game-engine/crates/core/formats",
  "packages/game-engine/crates/core/src/formats.rs",
  "packages/game-engine/crates/core/src/engine/snapshot",
  "packages/game-engine/crates/core/src/engine/work",
] as const;

export const AST_GEN_AREA = [
  "packages/oracle-parser/src",
  "scripts/generate-rust-ast.ts",
  "scripts/generate-rust-step-visitor.ts",
  "scripts/generate-rust-field-inventory.ts",
  "packages/game-engine/crates/oracle-ast/src",
] as const;

export const CLIENT_AREA = [
  ...WIRE_AREA,
  "packages/game",
  "packages/game-ui",
  "packages/multiverse",
  "packages/deck-builder",
  "packages/oracle-parser",
] as const;

export const PARSER_ARCHIVE_AREA = [
  "packages/oracle-parser",
  "scripts/archive-parser.ts",
  "scripts/archive-r7.ts",
  "scripts/lib",
  "scripts/build-paper-evidence.ts",
  "scripts/generate-rust-ast.ts",
  "scripts/ingest-scryfall.ts",
  "scripts/validate-parser.ts",
] as const;

export const END_FAST_TESTS: readonly (readonly [string, string])[] = [
  ["mtg-witness", "cards"],
  ["mtg-core-tests", "rules"],
  ["mtg-core-tests", "recovery"],
];

const FULL_RECOVERY_BINARIES = new Set(["recovery", "rules", "cards", "host", "mtg_env"]);
const SHAPE = ["--locked", "--workspace", "--features", "mtg-core/testkit"];
const CHECK_SHAPE = ["--locked", "--workspace", "--features", "mtg-core/testkit,mtg-witness/scenario-capture"];
const END_CACHE_KEEP = 200;

const NOISE_LINE = /^(?:\s*(?:Compiling|Checking|Fresh|Dirty|Updating|Locking|Downloading|Documenting|Blocking|Finished|Running|Doc-tests)\s+|test .+ \.\.\. (?:ok|ignored)\s*$|running \d+ tests?\s*$|✔ )/;
const ERROR_LINE = /(?:^|\s)(?:error(?:\[E\d+\]|\s+TS\d+)?:|FAIL\b|FAILED\b|AssertionError|panicked at|Diff in |exceed|missing target|missing anchor|not ok\b|✖|fatal runtime error)/;

const within = (file: string, area: readonly string[]) =>
  area.some(entry => file === entry || file.startsWith(`${entry}/`));

export interface StepResult {
  label: string;
  status: "pass" | "fail" | "skip";
  code: number;
  secs: number;
  rerun: string;
  logFile: string | null;
  firstErrors: string[];
  reason?: string;
  stdout?: string;
}

export interface CardCompareSummary {
  skipped: boolean;
  reason?: string | null;
  base: string;
  head: string;
  base_cache?: string;
  main_count: number | null;
  head_count: number | null;
  gained_count: number;
  lost_count: number;
  changed_count: number;
  lost_sample: string[];
  gained_sample: string[];
  bulk_dir: string | null;
  manifest_sha256: string | null;
  secs: number;
  outDir: string;
}

export interface BatchState {
  last_good_commit: string;
  last_good_at: string;
  speed_decisions_per_sec: number | null;
  card_count: number | null;
  archive_sha256: string | null;
  pod_proofs: string[];
}

export function firstErrorLines(text: string, maxLines = 12): string[] {
  const clean = stripVTControlCharacters(text).replaceAll("\r\n", "\n").split("\n")
    .map(line => line.trimEnd())
    .filter(line => line.length > 0 && !NOISE_LINE.test(line));
  if (clean.length <= maxLines) return clean;
  const picked: string[] = [];
  for (let i = 0; i < clean.length && picked.length < maxLines; i++) {
    if (!ERROR_LINE.test(clean[i])) continue;
    for (let j = i; j < Math.min(clean.length, i + 3) && picked.length < maxLines; j++) {
      if (j > i && ERROR_LINE.test(clean[j])) break;
      picked.push(clean[j]);
    }
  }
  return picked.length ? picked : clean.slice(-maxLines);
}

function gitOut(root: string, ...args: string[]): string | null {
  const res = spawnSync("git", ["--no-optional-locks", ...args], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return res.status === 0 ? res.stdout.trim() : null;
}

export function resolveMergeBase(root: string, explicitBase?: string | null): string | null {
  if (explicitBase) {
    const ref = gitOut(root, "rev-parse", "--verify", "--quiet", `${explicitBase}^{commit}`);
    if (ref) return ref;
    throw new Error(`Base ref not found: ${explicitBase}`);
  }
  return gitOut(root, "merge-base", "HEAD", "refs/remotes/origin/main");
}

function changedPathsFromBase(root: string, baseCommit: string | null): string[] | null {
  if (!baseCommit) return null;
  const committed = spawnSync("git", ["--no-optional-locks", "diff", "--name-only", "--no-renames", "-z", baseCommit, "HEAD"], {
    cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024,
  });
  const status = spawnSync("git", ["--no-optional-locks", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"], {
    cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024,
  });
  if (committed.status !== 0 || status.status !== 0) return null;
  const files = [...committed.stdout.split("\0"), ...status.stdout.split("\0").map(e => e.slice(3))].filter(Boolean);
  return [...new Set(files)].sort();
}

function endCacheDir(env: NodeJS.ProcessEnv): string {
  if (env.MTG_ENGINE_GATE_CACHE_DIR) return path.resolve(env.MTG_ENGINE_GATE_CACHE_DIR);
  const base = env.XDG_CACHE_HOME || path.join(os.homedir(), ".cache");
  return path.join(base, "mtg-ecosystem", "gate-cache");
}

/** Exact content key for an `engine:end` / `check:engine:gate` pass on this tree. */
export function endPassCacheKey(root: string, env: NodeJS.ProcessEnv): string | null {
  try {
    const id = sourceIdentity(root);
    const rustc = spawnSync("rustc", ["-vV"], { cwd: root, env, encoding: "utf8" });
    if (rustc.status !== 0 || !rustc.stdout.includes("rustc ")) return null;
    const drivers = ["check-engine.ts", "check-engine-driver.ts", "check-engine-fast-gate.ts", "check-engine-end.ts", "card-compare.py"].map(name => {
      const p = fileURLToPath(new URL(name, import.meta.url));
      return fs.existsSync(p) ? digest(fs.readFileSync(p)) : "";
    });
    const envSnapshot = Object.keys(env)
      .filter(k => k === "MTG_RECOVERY" || k === "UPDATE_FORMATS" || k === "RUSTFLAGS" || k === "CARGO_ENCODED_RUSTFLAGS" || k === "CARGO_BUILD_RUSTFLAGS" || k === "RUSTC_WRAPPER" || k.startsWith("CARGO_PROFILE_"))
      .sort()
      .map(k => [k, env[k] ?? ""]);
    return digest(JSON.stringify({
      version: "engine-end-v1",
      inventory: id.worktree_inventory_sha256,
      rustc: rustc.stdout.trim(),
      node: process.version,
      drivers,
      env: envSnapshot,
    }));
  } catch {
    return null;
  }
}

export function readEndPassCache(env: NodeJS.ProcessEnv, key: string): { passed_at: string; wall_seconds?: number } | null {
  if (env.MTG_ENGINE_GATE_NO_CACHE === "1") return null;
  const file = path.join(endCacheDir(env), `end-${key}.json`);
  try {
    const rec = JSON.parse(fs.readFileSync(file, "utf8"));
    if (rec?.key !== key) return null;
    const now = new Date();
    try { fs.utimesSync(file, now, now); } catch { /* best effort */ }
    return rec;
  } catch {
    return null;
  }
}

export function writeEndPassCache(env: NodeJS.ProcessEnv, key: string, wallSeconds: number): void {
  try {
    const dir = endCacheDir(env);
    fs.mkdirSync(dir, { recursive: true });
    const file = path.join(dir, `end-${key}.json`);
    const tmp = path.join(dir, `.tmp-end-${key.slice(0, 16)}-${process.pid}.json`);
    fs.writeFileSync(tmp, JSON.stringify({ key, passed_at: new Date().toISOString(), wall_seconds: Number(wallSeconds.toFixed(2)) }) + "\n");
    fs.renameSync(tmp, file);
    const entries = fs.readdirSync(dir)
      .filter(name => name.startsWith("end-") && name.endsWith(".json"))
      .map(name => {
        const p = path.join(dir, name);
        try { return { p, mtime: fs.statSync(p).mtimeMs }; } catch { return null; }
      })
      .filter((e): e is { p: string; mtime: number } => e !== null)
      .sort((a, b) => b.mtime - a.mtime);
    for (const stale of entries.slice(END_CACHE_KEEP)) fs.rmSync(stale.p, { force: true });
  } catch { /* best effort */ }
}

function batchStatePath(env: NodeJS.ProcessEnv): string {
  if (env.MTG_ENGINE_BATCH_STATE) return path.resolve(env.MTG_ENGINE_BATCH_STATE);
  return path.join(os.homedir(), ".local/share/mtg-ecosystem/engine-verification/batch-state.json");
}

export function readBatchState(env: NodeJS.ProcessEnv): BatchState | null {
  try {
    const raw = JSON.parse(fs.readFileSync(batchStatePath(env), "utf8"));
    if (typeof raw?.last_good_commit === "string" && raw.last_good_commit.length >= 7) return raw as BatchState;
    return null;
  } catch {
    return null;
  }
}

export function writeBatchState(env: NodeJS.ProcessEnv, state: BatchState): void {
  const file = batchStatePath(env);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.tmp-${process.pid}`;
  fs.writeFileSync(tmp, JSON.stringify(state, null, 2) + "\n", "utf8");
  fs.renameSync(tmp, file);
}

function sanitizeLogName(label: string): string {
  return label.replace(/[^A-Za-z0-9_.-]+/g, "-");
}

function spawnCapture(
  command: string,
  args: readonly string[],
  opts: { cwd: string; env: NodeJS.ProcessEnv; lockFd?: number; onStdoutLine?: (line: string) => void },
): Promise<{ code: number; signal: NodeJS.Signals | null; stdout: string; combined: string; secs: number }> {
  const started = performance.now();
  return new Promise(resolve => {
    const proc = spawn(command, [...args], {
      cwd: opts.cwd,
      env: opts.env,
      detached: true,
      stdio: ["ignore", "pipe", "pipe", ...(opts.lockFd === undefined ? [] : [opts.lockFd])],
    });
    const outChunks: Buffer[] = [];
    const allChunks: Buffer[] = [];
    if (proc.stdout && opts.onStdoutLine) {
      createInterface({ input: proc.stdout }).on("line", opts.onStdoutLine);
    }
    proc.stdout?.on("data", c => { outChunks.push(c); allChunks.push(c); });
    proc.stderr?.on("data", c => { allChunks.push(c); });
    let cancelledSignal: NodeJS.Signals | undefined;
    let escalation: NodeJS.Timeout | undefined;
    const killGroup = (sig: NodeJS.Signals) => {
      if (proc.pid) {
        try { process.kill(-proc.pid, sig); } catch (e: any) { if (e.code !== "ESRCH") throw e; }
      }
    };
    const detach = onCancelSignal(sig => {
      cancelledSignal = sig;
      killGroup(sig);
      escalation ??= setTimeout(() => killGroup("SIGKILL"), 5000);
    });
    proc.once("error", err => {
      clearTimeout(escalation);
      detach();
      resolve({
        code: 1,
        signal: null,
        stdout: "",
        combined: `${err.message}\n`,
        secs: (performance.now() - started) / 1000,
      });
    });
    proc.once("close", (code, signal) => {
      clearTimeout(escalation);
      if (cancelledSignal) killGroup("SIGKILL");
      detach();
      const finalSig = cancelledSignal ?? signal;
      const finalCode = cancelledSignal
        ? 128 + os.constants.signals[cancelledSignal]
        : (code ?? (finalSig ? 128 + os.constants.signals[finalSig] : 1));
      resolve({
        code: finalCode,
        signal: finalSig,
        stdout: Buffer.concat(outChunks).toString("utf8"),
        combined: Buffer.concat(allChunks).toString("utf8"),
        secs: (performance.now() - started) / 1000,
      });
    });
  });
}

async function runStep(
  label: string,
  command: string,
  args: readonly string[],
  rerun: string,
  ctx: { cwd: string; env: NodeJS.ProcessEnv; logDir: string; lockFd?: number; extraEnv?: Record<string, string> },
): Promise<StepResult> {
  const logFile = path.join(ctx.logDir, `${sanitizeLogName(label)}.log`);
  const env = ctx.extraEnv ? { ...ctx.env, ...ctx.extraEnv } : ctx.env;
  const res = await spawnCapture(command, args, { cwd: ctx.cwd, env, lockFd: ctx.lockFd });
  fs.writeFileSync(logFile, res.combined, "utf8");
  return {
    label,
    status: res.code === 0 ? "pass" : "fail",
    code: res.code,
    secs: res.secs,
    rerun,
    logFile,
    firstErrors: res.code === 0 ? [] : firstErrorLines(res.combined),
    stdout: res.stdout,
  };
}

async function runPoolAll<T, R>(items: readonly T[], limit: number, fn: (item: T) => Promise<R>): Promise<R[]> {
  const out: R[] = [];
  let idx = 0;
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, async () => {
    while (idx < items.length) {
      const i = idx++;
      out[i] = await fn(items[i]);
    }
  }));
  return out;
}

async function buildArtifacts(
  label: string,
  cargoArgs: readonly string[],
  rerun: string,
  ctx: { cwd: string; env: NodeJS.ProcessEnv; logDir: string },
): Promise<{ step: StepResult; binaries: BuiltArtifact[] }> {
  const logFile = path.join(ctx.logDir, `${sanitizeLogName(label)}.log`);
  const binaries: BuiltArtifact[] = [];
  const res = await spawnCapture("cargo", [...cargoArgs, "--no-run", "--message-format=json-render-diagnostics"], {
    cwd: ctx.cwd,
    env: { ...ctx.env, MTG_ENGINE_RAW_CARGO: "1" },
    onStdoutLine: line => {
      if (!line.startsWith("{")) return;
      let msg: any;
      try { msg = JSON.parse(line); } catch { return; }
      if (msg.reason !== "compiler-artifact" || typeof msg.executable !== "string" || !msg.profile?.test) return;
      const pkg = typeof msg.package_id === "string" ? parsePackageId(msg.package_id) : null;
      if (!pkg || typeof msg.manifest_path !== "string") return;
      binaries.push({
        name: msg.target.name,
        kind: Array.isArray(msg.target?.kind) ? msg.target.kind : [],
        pkgName: pkg.name,
        pkgVersion: pkg.version,
        executable: msg.executable,
        manifestPath: msg.manifest_path,
      });
    },
  });
  const diagnosticLines = res.combined.split("\n").filter(l => !l.startsWith('{"reason":')).join("\n");
  fs.writeFileSync(logFile, diagnosticLines || res.combined, "utf8");
  return {
    step: {
      label,
      status: res.code === 0 ? "pass" : "fail",
      code: res.code,
      secs: res.secs,
      rerun,
      logFile,
      firstErrors: res.code === 0 ? [] : firstErrorLines(diagnosticLines || res.combined),
    },
    binaries,
  };
}

async function runTestBinaryDirect(
  bin: BuiltArtifact,
  threads: number,
  runtime: RustRuntime,
  ctx: { env: NodeJS.ProcessEnv; logDir: string; labelPrefix?: string; extraEnv?: Record<string, string> },
): Promise<{ step: StepResult; raw: TestBinaryResult }> {
  const label = `${ctx.labelPrefix ?? "test"}:${bin.name}`;
  const logFile = path.join(ctx.logDir, `${sanitizeLogName(label)}.log`);
  const env: NodeJS.ProcessEnv = { ...ctx.env, ...cargoRuntimeEnv(bin, runtime, ctx.env), ...(ctx.extraEnv ?? {}) };
  const res = await spawnCapture(bin.executable, [`--test-threads=${threads}`, "-q"], {
    cwd: path.dirname(bin.manifestPath),
    env,
  });
  fs.writeFileSync(logFile, res.combined, "utf8");
  const passed = parsePassedCount(res.stdout);
  const effectiveCode = res.code !== 0 ? res.code : (passed > 0 ? 0 : 1);
  const rerunFlag = bin.kind.includes("lib") ? "--lib" : `--test ${bin.name}`;
  const prefix = ctx.extraEnv?.MTG_RECOVERY ? `MTG_RECOVERY=${ctx.extraEnv.MTG_RECOVERY} ` : "";
  const rerun = `${prefix}sh scripts/engine-env.sh npm run engine:dev -- test -p ${bin.pkgName} ${rerunFlag}`;
  const firstErrors = effectiveCode === 0
    ? []
    : (res.code === 0 ? [`${bin.pkgName}/${bin.name}: expected passing tests, got 0`] : firstErrorLines(res.combined));
  return {
    step: {
      label,
      status: effectiveCode === 0 ? "pass" : "fail",
      code: effectiveCode,
      secs: res.secs,
      rerun,
      logFile,
      firstErrors,
    },
    raw: {
      name: bin.name,
      pkgName: bin.pkgName,
      kind: bin.kind,
      code: effectiveCode,
      signal: res.signal,
      passed,
      wallSeconds: res.secs,
    },
  };
}

function fastGuardsList(): { label: string; command: string; args: readonly string[]; rerun: string }[] {
  return [
    { label: "format", command: "python3", args: ["-B", "scripts/check-cached.py", "format"], rerun: "sh scripts/engine-env.sh python3 -B scripts/check-cached.py format" },
    { label: "docs", command: "python3", args: ["-B", "scripts/check-docs.py"], rerun: "npm run check:docs" },
    { label: "test-budget", command: "python3", args: ["-B", "scripts/check-test-budget.py"], rerun: "npm run check:tests" },
    { label: "structure", command: "python3", args: ["-B", "scripts/engine-structure-check.py"], rerun: "python3 -B scripts/engine-structure-check.py" },
    { label: "seats", command: "python3", args: ["-B", "scripts/check-seats.py"], rerun: "python3 -B scripts/check-seats.py" },
    { label: "formats", command: "python3", args: ["-B", "scripts/check-formats.py"], rerun: "python3 -B scripts/check-formats.py" },
    { label: "boundaries", command: "sh", args: ["-ec", "node packages/game/scripts/check-boundaries.ts && node packages/game-ui/scripts/check-boundaries.mjs"], rerun: "node packages/game/scripts/check-boundaries.ts && node packages/game-ui/scripts/check-boundaries.mjs" },
    { label: "image-files", command: "node", args: ["packages/deck-builder/scripts/check-image-files.mjs"], rerun: "node packages/deck-builder/scripts/check-image-files.mjs" },
  ];
}

function relPath(root: string, file: string | null): string {
  if (!file) return "";
  const rel = path.relative(root, file);
  return rel && !rel.startsWith("..") ? rel : file;
}

function printSummaryPage(params: {
  title: string;
  headerMeta: string;
  commits?: string[];
  steps: StepResult[];
  cards: CardCompareSummary | null;
  gamesLines?: string[];
  extraFooter?: string[];
  root: string;
  wallSecs: number;
  logDir: string;
}) {
  const { title, headerMeta, commits, steps, cards, gamesLines, extraFooter, root, wallSecs, logDir } = params;
  const passed = steps.filter(s => s.status === "pass");
  const failed = steps.filter(s => s.status === "fail");
  const skipped = steps.filter(s => s.status === "skip");
  const lines: string[] = [];
  lines.push(`${title}  ${headerMeta}  wall=${wallSecs.toFixed(1)}s  logs=${relPath(root, logDir)}`);
  if (commits && commits.length > 0) {
    lines.push(`COMMITS (${commits.length}):`);
    for (const c of commits.slice(0, 10)) lines.push(`  ${c}`);
    if (commits.length > 10) lines.push(`  ... (+${commits.length - 10} more)`);
  }
  lines.push(`PASS (${passed.length}): ${passed.map(s => `${s.label} (${s.secs.toFixed(1)}s)`).join(", ") || "none"}`);
  if (skipped.length) {
    lines.push(`SKIP (${skipped.length}): ${skipped.map(s => `${s.label}${s.reason ? ` [${s.reason}]` : ""}`).join(", ")}`);
  }
  if (failed.length) {
    lines.push(`FAIL (${failed.length}):`);
    for (const f of failed) {
      lines.push(`  ${f.label} (${f.secs.toFixed(1)}s, exit ${f.code}) — rerun: ${f.rerun}`);
      for (const err of f.firstErrors.slice(0, 8)) lines.push(`    ${err}`);
      if (f.logFile) lines.push(`    log: ${relPath(root, f.logFile)}`);
    }
  }
  if (cards) {
    if (cards.skipped) {
      lines.push(`CARDS vs ${cards.base.slice(0, 10)}: unchanged (${cards.reason ?? "compiler inputs unchanged"}${cards.main_count !== null ? `, ${cards.main_count} compiled` : ""})`);
    } else {
      lines.push(`CARDS vs ${cards.base.slice(0, 10)} (${cards.secs.toFixed(1)}s, base=${cards.base_cache ?? "cache"}): ${cards.main_count} -> ${cards.head_count} (+${cards.gained_count} gained, -${cards.lost_count} lost, ~${cards.changed_count} changed)`);
      if (cards.lost_sample.length) {
        lines.push(`  LOST (${cards.lost_count}): ${cards.lost_sample.join(", ")}${cards.lost_count > cards.lost_sample.length ? ` (+${cards.lost_count - cards.lost_sample.length} more)` : ""}`);
      }
      if (cards.gained_sample.length) {
        lines.push(`  GAINED (${cards.gained_count}): ${cards.gained_sample.join(", ")}${cards.gained_count > cards.gained_sample.length ? ` (+${cards.gained_count - cards.gained_sample.length} more)` : ""}`);
      }
      lines.push(`  files: ${relPath(root, path.join(cards.outDir, "gained.txt"))}, ${relPath(root, path.join(cards.outDir, "lost.txt"))}, ${relPath(root, path.join(cards.outDir, "changed.txt"))}`);
    }
  }
  if (gamesLines && gamesLines.length) {
    for (const g of gamesLines) lines.push(g);
  }
  if (extraFooter && extraFooter.length) {
    for (const e of extraFooter) lines.push(e);
  }
  const out = `${lines.join("\n")}\n`;
  if (failed.length) process.stderr.write(out);
  else process.stdout.write(out);
}

async function runCardCompare(
  baseRef: string,
  simBin: string,
  cardsDir: string,
  opts: { cwd: string; env: NodeJS.ProcessEnv; logDir: string; force: boolean; keepBulk: boolean },
): Promise<{ step: StepResult; summary: CardCompareSummary | null }> {
  const args = ["-B", "scripts/card-compare.py", "compare", "--base", baseRef, "--sim", simBin, "--out", cardsDir];
  if (opts.force) args.push("--force");
  if (opts.keepBulk) args.push("--keep-bulk");
  const rerun = `sh scripts/engine-env.sh npm run engine:end -- --cards-only --base ${baseRef}`;
  const step = await runStep("card-compare", "python3", args, rerun, { cwd: opts.cwd, env: opts.env, logDir: opts.logDir });
  let summary: CardCompareSummary | null = null;
  if (step.status === "pass" && step.stdout) {
    try {
      const parsed = JSON.parse(step.stdout.trim().split("\n").at(-1)!);
      summary = { ...parsed, outDir: cardsDir };
    } catch { /* keep null */ }
  }
  return { step, summary };
}

// ---------- `npm run engine:end` (per-task fast check & gate) ----------------

export function parseEndArgs(argv: string[]) {
  const o = {
    cardsOnly: false,
    forceCards: false,
    noRegen: false,
    identical: false,
    verbose: false,
    base: null as string | null,
    outDir: null as string | null,
    planOnly: false,
    help: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--cards-only") o.cardsOnly = true;
    else if (a === "--cards") o.forceCards = true;
    else if (a === "--no-regen") o.noRegen = true;
    else if (a === "--identical") o.identical = true;
    else if (a === "--verbose" || a === "-v") o.verbose = true;
    else if (a === "--plan") o.planOnly = true;
    else if (a === "-h" || a === "--help") o.help = true;
    else if (a === "--base") { if (++i >= argv.length) throw new Error("--base requires a ref"); o.base = argv[i]; }
    else if (a === "--out") { if (++i >= argv.length) throw new Error("--out requires a directory"); o.outDir = argv[i]; }
    else throw new Error(`Unknown engine:end argument: ${a}`);
  }
  return o;
}

export async function runEngineEnd(
  argv: string[],
  root: string,
  extra: { fromGate?: boolean } = {},
): Promise<number> {
  const started = performance.now();
  let opts: ReturnType<typeof parseEndArgs>;
  try { opts = parseEndArgs(argv); } catch (err) {
    console.error(`engine:end: ${(err as Error).message}`);
    return 2;
  }
  if (opts.help) {
    console.log("Usage: npm run engine:end -- [--cards-only] [--cards] [--no-regen] [--identical] [--base REF] [--out DIR] [--plan]");
    console.log("Per-task end check (<3 min): cached-base card compare, compile, test:cards/rules/recovery, format, fast guards; regen & client typecheck only if wire/TS changed.");
    console.log("  --cards-only  Run only the cached-base all-card comparison and write gained.txt/lost.txt (first step before reviews).");
    console.log("  --identical   Pure rewrite check: also run seeded games and zero-diff compiler/wire check (review_diff.py --identical).");
    return 0;
  }
  const noRegen = opts.noRegen || Boolean(extra.fromGate);
  const branch = gitOut(root, "branch", "--show-current") || "(detached)";
  const baseCommit = resolveMergeBase(root, opts.base);
  const changed = opts.base ? changedPathsFromBase(root, baseCommit) : (baseCommit ? changedPaths(root) : null);
  const touches = (area: readonly string[]) => changed === null || changed.some(f => within(f, area));

  const rustChanged = touches(RUST_AREA);
  const compilerChanged = touches(COMPILER_AREA);
  const wireChanged = touches(WIRE_AREA);
  const astChanged = touches(AST_GEN_AREA);
  const clientChanged = touches(CLIENT_AREA);
  const parserChanged = touches(["packages/oracle-parser"]);
  const scriptsChanged = touches(["scripts", "tsconfig.base.json", "package.json", "package-lock.json"]);

  if (opts.planOnly) {
    console.log(JSON.stringify({
      mode: opts.cardsOnly ? "cards-only" : (extra.fromGate ? "gate" : "end"),
      branch,
      base: baseCommit,
      changed_count: changed?.length ?? null,
      rustChanged,
      compilerChanged,
      wireChanged,
      astChanged,
      clientChanged,
      parserChanged,
      scriptsChanged,
      noRegen,
      identical: opts.identical,
      fast_tests: rustChanged && !opts.cardsOnly ? END_FAST_TESTS.map(([p, t]) => `${p}/${t}`) : [],
    }, null, 2));
    return 0;
  }

  const env = nativeEnvironment(root);
  // Fast reuse when called as `check:engine:gate` (or unchanged re-check) right after `engine:end`.
  if (extra.fromGate && !opts.cardsOnly && !opts.identical && !opts.forceCards) {
    const preKey = endPassCacheKey(root, env);
    if (preKey) {
      const hit = readEndPassCache(env, preKey);
      if (hit) {
        const secs = (performance.now() - started) / 1000;
        console.log(`check:engine:gate: ok (reused verified engine:end pass ${preKey.slice(0, 12)}, ${secs.toFixed(1)}s)`);
        return 0;
      }
    }
  }

  pinnedRust(root);
  const stamp = `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}`;
  const logDir = opts.outDir
    ? path.resolve(root, opts.outDir)
    : path.join(root, "generated", "engine-end", opts.cardsOnly ? `cards-${stamp}` : stamp);
  fs.mkdirSync(logDir, { recursive: true });
  const targetDir = env.CARGO_TARGET_DIR ?? path.join(root, "target/engine");
  const lock = nativeLock(root, env);
  const noopRecord: MeasurementOptions = { cwd: root, env, record: () => {} };

  const steps: StepResult[] = [];
  let cardsSummary: CardCompareSummary | null = null;
  let exitCode = 0;

  await withAdvisoryLock(lock, noopRecord, async lockFd => {
    const preflight = await runStep(
      cachePreflight.label, cachePreflight.command, cachePreflight.args,
      "sh scripts/engine-env.sh python3 -B scripts/engine-cache.py check",
      { cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" } },
    );
    steps.push(preflight);
    if (preflight.status === "fail") {
      exitCode = preflight.code;
      return;
    }

    const simBin = path.join(targetDir, "debug/mtg-sim");
    const serverBin = path.join(targetDir, "debug/mtg-server");
    const cardsDir = path.join(logDir, "cards");

    // Fast path: `--cards-only` (first step before launching reviewers).
    if (opts.cardsOnly) {
      if (!baseCommit) {
        steps.push({ label: "card-compare", status: "fail", code: 1, secs: 0, rerun: "git fetch origin main", logFile: null, firstErrors: ["No merge base with origin/main; run `git fetch origin main`"] });
        exitCode = 1;
        return;
      }
      const needSim = compilerChanged || opts.forceCards || !fs.existsSync(simBin);
      if (needSim) {
        const b = await runStep(
          "build-sim", "cargo", ["build", ...SHAPE, "--bin", "mtg-sim"],
          "sh scripts/engine-env.sh cargo build --locked --workspace --features mtg-core/testkit --bin mtg-sim",
          { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir },
        );
        steps.push(b);
        if (b.status === "fail") { exitCode = b.code; return; }
      }
      const cmp = await runCardCompare(baseCommit, simBin, cardsDir, {
        cwd: root, env, logDir, force: opts.forceCards || compilerChanged, keepBulk: false,
      });
      steps.push(cmp.step);
      cardsSummary = cmp.summary;
      exitCode = cmp.step.status === "fail" ? cmp.step.code : 0;
      await runStep(cachePrune.label, cachePrune.command, cachePrune.args, "python3 -B scripts/engine-cache.py prune", {
        cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" },
      }).catch(() => undefined);
      return;
    }

    // Stage 0a: `.rs` code generators (only if AST/generator inputs changed).
    if (astChanged) {
      const gens: { label: string; checkArgs: string[]; genArgs: string[]; cmd: string; rerun: string }[] = [
        { label: "generated-ast", cmd: "node", checkArgs: ["scripts/generate-rust-ast.ts", "--check"], genArgs: ["scripts/generate-rust-ast.ts"], rerun: "node scripts/generate-rust-ast.ts" },
        { label: "generated-step-visitor", cmd: "node", checkArgs: ["scripts/generate-rust-step-visitor.ts", "--check"], genArgs: ["scripts/generate-rust-step-visitor.ts"], rerun: "node scripts/generate-rust-step-visitor.ts" },
        { label: "generated-field-inventory", cmd: "node", checkArgs: ["scripts/generate-rust-field-inventory.ts", "--check"], genArgs: ["scripts/generate-rust-field-inventory.ts"], rerun: "node scripts/generate-rust-field-inventory.ts" },
      ];
      for (const g of gens) {
        const chk = await runStep(g.label, g.cmd, g.checkArgs, g.rerun, { cwd: root, env, logDir });
        if (chk.status === "fail" && !noRegen) {
          const regen = await runStep(`${g.label}-regen`, g.cmd, g.genArgs, g.rerun, { cwd: root, env, logDir });
          steps.push(regen);
        } else {
          steps.push(chk);
        }
      }
    }

    // Stage 0: ONE unified Cargo build (only needed targets!) IN PARALLEL with fast guards.
    const guardSpecs = fastGuardsList();
    if (parserChanged) {
      guardSpecs.push({ label: "parser-typecheck", command: "python3", args: ["-B", "scripts/check-cached.py", "parser-typecheck"], rerun: "sh scripts/engine-env.sh python3 -B scripts/check-cached.py parser-typecheck" });
    }
    if (scriptsChanged) {
      guardSpecs.push({ label: "gate-typecheck", command: "node", args: ["node_modules/typescript/bin/tsc", "-p", "scripts/tsconfig.json"], rerun: "node node_modules/typescript/bin/tsc -p scripts/tsconfig.json" });
    }

    let builtTests: BuiltArtifact[] = [];
    let buildOk = !rustChanged;
    const needSimForCards = Boolean(baseCommit && (compilerChanged || opts.forceCards));
    const needServerForRegen = Boolean(wireChanged && !noRegen);

    const runStage0Build = async () => {
      if (!rustChanged) return;
      const testBuild = await buildArtifacts(
        "build-fast-tests",
        ["test", ...SHAPE, "--test", "cards", "--test", "rules", "--test", "recovery"],
        "sh scripts/engine-env.sh cargo test --locked --workspace --features mtg-core/testkit --test cards --test rules --test recovery --no-run",
        { cwd: root, env, logDir },
      );
      steps.push(testBuild.step);
      builtTests = testBuild.binaries;
      buildOk = testBuild.step.status === "pass";
      if (buildOk && (needSimForCards || needServerForRegen)) {
        const binArgs = ["build", ...SHAPE];
        if (needSimForCards) binArgs.push("--bin", "mtg-sim");
        if (needServerForRegen) binArgs.push("--bin", "mtg-server");
        const binBuild = await runStep(
          "build-bins", "cargo", binArgs,
          `sh scripts/engine-env.sh cargo ${binArgs.join(" ")}`,
          { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir },
        );
        steps.push(binBuild);
        if (binBuild.status === "fail") buildOk = false;
      }
    };

    const runStage0Guards = async () => {
      const guardResults = await runPoolAll(guardSpecs, 6, g => runStep(g.label, g.command, g.args, g.rerun, { cwd: root, env, logDir }));
      steps.push(...guardResults);
    };

    await Promise.all([runStage0Build(), runStage0Guards()]);

    // Stage 0.5: Post-build regen ONLY if wire/save changed and regen is allowed.
    if (wireChanged && !noRegen && buildOk) {
      if (fs.existsSync(serverBin)) {
        const refSchema = await runStep(
          "regen-schema", process.execPath, ["packages/game-server/sdk/scripts/refresh-schema.mjs"],
          "node packages/game-server/sdk/scripts/refresh-schema.mjs",
          { cwd: root, env, logDir, extraEnv: { MTG_SERVER_BIN: serverBin } },
        );
        steps.push(refSchema);
      }
      const recoveryBin = builtTests.find(b => b.pkgName === "mtg-core-tests" && b.name === "recovery");
      if (recoveryBin) {
        const runtime = probeRustRuntime(env);
        const shapeStep = await runStep(
          "regen-shapes", recoveryBin.executable, ["shape_fingerprint", "--exact"],
          "UPDATE_FORMATS=1 sh scripts/engine-env.sh npm run engine:dev -- test -p mtg-core-tests --test recovery shape_fingerprint",
          { cwd: path.dirname(recoveryBin.manifestPath), env: { ...env, ...cargoRuntimeEnv(recoveryBin, runtime, env), UPDATE_FORMATS: "1" }, logDir },
        );
        steps.push(shapeStep);
      }
    }

    // Stage 1: ALL IN PARALLEL, KEEP GOING AFTER ANY FAILURE.
    const stage1Tasks: Promise<void>[] = [];

    // 1. Direct fast tests (`test:cards`, `test:rules`, `test:recovery`) — NO Cargo lock.
    if (rustChanged && buildOk) {
      stage1Tasks.push((async () => {
        const runtime = probeRustRuntime(env);
        const wanted = END_FAST_TESTS.map(([pkg, name]) => builtTests.find(b => b.pkgName === pkg && b.name === name)).filter((b): b is BuiltArtifact => Boolean(b));
        const missing = END_FAST_TESTS.filter(([pkg, name]) => !wanted.some(b => b.pkgName === pkg && b.name === name));
        if (missing.length) {
          steps.push({
            label: "fast-tests-inventory",
            status: "fail",
            code: 1,
            secs: 0,
            rerun: "sh scripts/engine-env.sh npm run engine:end",
            logFile: null,
            firstErrors: [`missing built test targets: ${missing.map(([p, n]) => `${p}/${n}`).join(", ")}`],
          });
        }
        const totalThreads = Math.min(os.availableParallelism(), 16);
        const results = await Promise.all(wanted.map(bin => {
          const t = bin.name === "cards" ? totalThreads : Math.min(8, totalThreads);
          return runTestBinaryDirect(bin, t, runtime, { env, logDir });
        }));
        for (const r of results) steps.push(r.step);
      })());
    }

    // 2. Workspace compile check (proves ALL crates/bins/tests/examples compile) — runs in parallel with direct tests.
    if (rustChanged) {
      stage1Tasks.push((async () => {
        const chk = await runStep(
          "workspace-compile", "cargo", ["check", ...SHAPE, "--lib", "--bins", "--tests", "--examples"],
          "sh scripts/engine-env.sh npm run engine:dev -- check --workspace",
          { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir },
        );
        steps.push(chk);
      })());
    } else {
      steps.push({ label: "rust", status: "skip", code: 0, secs: 0, rerun: "", logFile: null, firstErrors: [], reason: "no Rust files changed" });
    }

    // 3. Cached-base all-card comparison with main (in parallel with tests & compile).
    if (baseCommit && (compilerChanged || opts.forceCards)) {
      if (buildOk || !rustChanged) {
        stage1Tasks.push((async () => {
          const cmp = await runCardCompare(baseCommit, simBin, cardsDir, {
            cwd: root, env, logDir, force: opts.forceCards, keepBulk: false,
          });
          steps.push(cmp.step);
          cardsSummary = cmp.summary;
        })());
      }
    } else if (baseCommit) {
      steps.push({ label: "card-compare", status: "skip", code: 0, secs: 0, rerun: "npm run engine:end -- --cards-only", logFile: null, firstErrors: [], reason: "compiler inputs unchanged" });
    }

    // 4. Client typecheck + SDK qualification ONLY when wire or TS/client changed.
    // Run client-typecheck first so fresh worktrees auto-install missing locked node_modules
    // and build the SDK before sdk-qualification verifies it.
    if (clientChanged) {
      stage1Tasks.push((async () => {
        const ct = await runStep(
          "client-typecheck", process.execPath, ["scripts/check-client-typecheck.ts", "--all"],
          "sh scripts/engine-env.sh node scripts/check-client-typecheck.ts --all",
          { cwd: root, env, logDir },
        );
        steps.push(ct);
        if (wireChanged || touches(["packages/game", "packages/multiverse"])) {
          const sdkq = await runStep(
            "sdk-qualification", process.execPath, ["packages/game/scripts/check-sdk-qualification.mjs"],
            "sh scripts/engine-env.sh node packages/game/scripts/check-sdk-qualification.mjs",
            { cwd: root, env, logDir },
          );
          steps.push(sdkq);
        }
      })());
    } else {
      steps.push({ label: "client-typecheck", status: "skip", code: 0, secs: 0, rerun: "sh scripts/engine-env.sh node scripts/check-client-typecheck.ts --all", logFile: null, firstErrors: [], reason: "wire and client TS unchanged" });
    }

    await Promise.all(stage1Tasks);

    // 5. Optional `--identical` for pure rewrites (runs after Stage 1 so Cargo locks don't fight).
    if (opts.identical) {
      const ident = await runStep(
        "identical", "python3", ["-B", "scripts/review_diff.py", "--identical"],
        "sh scripts/engine-env.sh python3 -B scripts/review_diff.py --identical",
        { cwd: root, env, logDir },
      );
      steps.push(ident);
    }

    // Prune cache under held lock (never changes exit status).
    await runStep(cachePrune.label, cachePrune.command, cachePrune.args, "python3 -B scripts/engine-cache.py prune", {
      cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" },
    }).catch(() => undefined);

    const anyFailed = steps.some(s => s.status === "fail");
    exitCode = anyFailed ? 1 : 0;
    if (!anyFailed && !opts.base) {
      const postKey = endPassCacheKey(root, env);
      if (postKey) writeEndPassCache(env, postKey, (performance.now() - started) / 1000);
    }
  });

  const wallSecs = (performance.now() - started) / 1000;
  if (process.env.MTG_ENGINE_TIMING_FILE) {
    const tf = path.resolve(process.env.MTG_ENGINE_TIMING_FILE);
    fs.mkdirSync(path.dirname(tf), { recursive: true });
    const recs = steps.map(s => JSON.stringify({ kind: "command", label: s.label, code: s.code, status: s.status, dispatch_wall_seconds: s.secs }));
    recs.push(JSON.stringify({ kind: "phases-complete", mode: extra.fromGate ? "gate" : "end", code: exitCode, wall_seconds: wallSecs }));
    fs.writeFileSync(tf, `${recs.join("\n")}\n`, "utf8");
  }
  printSummaryPage({
    title: extra.fromGate ? "check:engine:gate" : (opts.cardsOnly ? "engine:end (cards-only)" : "engine:end"),
    headerMeta: `branch=${branch}  base=${baseCommit ? baseCommit.slice(0, 10) : "none"}`,
    steps,
    cards: cardsSummary,
    root,
    wallSecs,
    logDir,
  });
  return exitCode;
}

// ---------- `npm run engine:batch` (main batch verification) -----------------

export function parseBatchArgs(argv: string[]) {
  const o = {
    base: null as string | null,
    noRecord: false,
    cutArchive: false,
    verbose: false,
    outDir: null as string | null,
    planOnly: false,
    help: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--no-record") o.noRecord = true;
    else if (a === "--cut-archive") o.cutArchive = true;
    else if (a === "--verbose" || a === "-v") o.verbose = true;
    else if (a === "--plan") o.planOnly = true;
    else if (a === "-h" || a === "--help") o.help = true;
    else if (a === "--base") { if (++i >= argv.length) throw new Error("--base requires a ref"); o.base = argv[i]; }
    else if (a === "--out") { if (++i >= argv.length) throw new Error("--out requires a directory"); o.outDir = argv[i]; }
    else throw new Error(`Unknown engine:batch argument: ${a}`);
  }
  return o;
}

function summarizePodRun(rawStdout: string): { games: number; decisions: number; secs: number; decisionsPerSec: number; proofs: string[]; errors: string[] } {
  const report = JSON.parse(rawStdout);
  const rows: any[] = report.rows ?? [];
  const proofsRaw: any[] = report.proofs ?? [];
  const proofs: string[] = proofsRaw.map(p => `${p.state_sha256 ?? ""}:${p.journal_sha256 ?? ""}`);
  const decisions = Number(report.decisions ?? rows.reduce((acc, r) => acc + Number(r.decisions ?? 0), 0));
  const secs = typeof report.wall_ns === "number" ? report.wall_ns / 1e9 : 0;
  const decisionsPerSec = typeof report.decisions_per_second === "number"
    ? report.decisions_per_second
    : (secs > 0 ? decisions / secs : 0);
  const errors: string[] = [];
  for (const p of proofsRaw) {
    if (p?.error) errors.push(`proof ${JSON.stringify(p.case ?? "")}: ${p.error}`);
  }
  for (const r of rows) {
    const out = String(r.outcome ?? "").toLowerCase();
    if (r.error || (out && !["win", "draw", "finished", "turn_limit", "decision_limit", "step_limit", "budget_capped"].includes(out))) {
      errors.push(`case ${JSON.stringify(r.case ?? "")}: ${r.error ?? r.outcome}${r.detail ? ` (${r.detail})` : ""}`);
    }
  }
  return { games: Number(report.games ?? rows.length), decisions, secs, decisionsPerSec, proofs, errors };
}

export async function runEngineBatch(argv: string[], root: string): Promise<number> {
  const started = performance.now();
  let opts: ReturnType<typeof parseBatchArgs>;
  try { opts = parseBatchArgs(argv); } catch (err) {
    console.error(`engine:batch: ${(err as Error).message}`);
    return 2;
  }
  if (opts.help) {
    console.log("Usage: npm run engine:batch -- [--base REF] [--no-record] [--cut-archive] [--out DIR] [--plan]");
    console.log("Runs everything slow once on main after several merges (full tests, clippy, doc-tests, production-check, slow tier,");
    console.log("review-diff, all client typechecks, tooling tests, archive-cut check, all-card diff, seeded games + new-card pods, speed).");
    console.log("Compares with the last good batch commit it remembers and lists all faults on one page. Never holds a merge or release.");
    return 0;
  }

  const prevState = readBatchState(process.env);
  const head = gitOut(root, "rev-parse", "HEAD") ?? "HEAD";
  const branch = gitOut(root, "branch", "--show-current") || "(detached)";

  let baseCommit: string | null = null;
  if (opts.base) {
    baseCommit = resolveMergeBase(root, opts.base);
  } else if (prevState && gitOut(root, "cat-file", "-e", `${prevState.last_good_commit}^{commit}`) !== null) {
    baseCommit = prevState.last_good_commit;
  } else {
    baseCommit = gitOut(root, "merge-base", "HEAD", "refs/remotes/origin/main") ?? gitOut(root, "rev-parse", "--verify", "--quiet", "HEAD~1") ?? head;
  }

  const commitsRaw = baseCommit && baseCommit !== head ? gitOut(root, "log", "--oneline", `${baseCommit}..HEAD`) : "";
  const commits = commitsRaw ? commitsRaw.split("\n").filter(Boolean) : [];
  const diffFilesRaw = baseCommit && baseCommit !== head
    ? gitOut(root, "diff", "--name-only", "--no-renames", baseCommit, "HEAD")
    : "";
  const diffFiles = diffFilesRaw ? diffFilesRaw.split("\n").filter(Boolean) : [];
  const parserChangedSinceBatch = diffFiles.some(f => within(f, PARSER_ARCHIVE_AREA));

  if (opts.planOnly) {
    console.log(JSON.stringify({
      mode: "batch",
      branch,
      head,
      last_good_commit: prevState?.last_good_commit ?? null,
      compare_base: baseCommit,
      commits_since_base: commits,
      parser_changed_since_base: parserChangedSinceBatch,
      state_file: batchStatePath(process.env),
      will_record: !opts.noRecord,
    }, null, 2));
    return 0;
  }

  const env = nativeEnvironment(root);

  pinnedRust(root);
  const stamp = `${new Date().toISOString().replaceAll(":", "-")}-${process.pid}`;
  const logDir = opts.outDir
    ? path.resolve(root, opts.outDir)
    : path.join(root, "generated", "engine-batch", stamp);
  fs.mkdirSync(logDir, { recursive: true });
  const targetDir = env.CARGO_TARGET_DIR ?? path.join(root, "target/engine");
  const lock = nativeLock(root, env);
  const noopRecord: MeasurementOptions = { cwd: root, env, record: () => {} };

  const steps: StepResult[] = [];
  let cardsSummary: CardCompareSummary | null = null;
  const gamesLines: string[] = [];
  let measuredSpeed: number | null = null;
  let measuredProofs: string[] = [];
  let exitCode = 0;

  await withAdvisoryLock(lock, noopRecord, async lockFd => {
    const preflight = await runStep(
      cachePreflight.label, cachePreflight.command, cachePreflight.args,
      "sh scripts/engine-env.sh python3 -B scripts/engine-cache.py check",
      { cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" } },
    );
    steps.push(preflight);
    if (preflight.status === "fail") { exitCode = preflight.code; return; }

    // Stage 0: ONE unified build of ALL test binaries + mtg-sim + mtg-server, IN PARALLEL with guards, parser checks, and all tooling suites.
    let builtTests: BuiltArtifact[] = [];
    let buildOk = false;
    const simBin = path.join(targetDir, "debug/mtg-sim");

    const nonCargoSpecs: { label: string; command: string; args: readonly string[]; rerun: string }[] = [
      ...fastGuardsList(),
      { label: "generated-ast", command: "python3", args: ["-B", "scripts/check-cached.py", "generated-ast"], rerun: "node scripts/generate-rust-ast.ts --check" },
      { label: "generated-step-visitor", command: "node", args: ["scripts/generate-rust-step-visitor.ts", "--check"], rerun: "node scripts/generate-rust-step-visitor.ts --check" },
      { label: "generated-field-inventory", command: "node", args: ["scripts/generate-rust-field-inventory.ts", "--check"], rerun: "node scripts/generate-rust-field-inventory.ts --check" },
      { label: "parser-typecheck", command: "python3", args: ["-B", "scripts/check-cached.py", "parser-typecheck"], rerun: "sh scripts/engine-env.sh python3 -B scripts/check-cached.py parser-typecheck" },
      { label: "archive-parser", command: "node", args: ["--test", "packages/oracle-parser/test/engine-archive-agreement.test.ts"], rerun: "node --test packages/oracle-parser/test/engine-archive-agreement.test.ts" },
      ...engineCheckPlans.tooling.phases
        .filter(p => !["structure-guard", "documentation-guard", "test-budget-guard", "generated-ast-guard", "generated-step-visitor-guard", "generated-field-inventory-guard", "sdk-qualification-guard"].includes(p.label))
        .map(p => ({ label: p.label, command: p.command, args: p.args, rerun: `${p.command} ${p.args.join(" ")}` })),
    ];

    const runStage0Build = async () => {
      const testBuild = await buildArtifacts(
        "build-all-tests",
        ["test", ...SHAPE, "--tests"],
        "sh scripts/engine-env.sh cargo test --locked --workspace --features mtg-core/testkit --tests --no-run",
        { cwd: root, env, logDir },
      );
      steps.push(testBuild.step);
      builtTests = testBuild.binaries;
      buildOk = testBuild.step.status === "pass";
      if (buildOk) {
        const binBuild = await runStep(
          "build-bins", "cargo", ["build", ...SHAPE, "--bin", "mtg-sim", "--bin", "mtg-server"],
          "sh scripts/engine-env.sh cargo build --locked --workspace --features mtg-core/testkit --bin mtg-sim --bin mtg-server",
          { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir },
        );
        steps.push(binBuild);
        if (binBuild.status === "fail") buildOk = false;
      }
    };

    const runStage0NonCargo = async () => {
      const res = await runPoolAll(nonCargoSpecs, 6, s => runStep(s.label, s.command, s.args, s.rerun, { cwd: root, env, logDir }));
      steps.push(...res);
    };

    await Promise.all([runStage0Build(), runStage0NonCargo()]);

    // Archive cut check / optional build when parser changed since last batch.
    if (parserChangedSinceBatch) {
      if (opts.cutArchive) {
        const cutName = `batch-${new Date().toISOString().slice(0, 10).replaceAll("-", "")}`;
        const cutStep = await runStep(
          "archive-cut", "python3", ["-B", "scripts/archive-cut.py", "build", cutName],
          `python3 -B scripts/archive-cut.py build ${cutName}`,
          { cwd: root, env, logDir },
        );
        steps.push(cutStep);
      } else {
        steps.push({
          label: "archive-cut",
          status: "skip",
          code: 0,
          secs: 0,
          rerun: "npm run engine:batch -- --cut-archive",
          logFile: null,
          firstErrors: [],
          reason: "parser changed since last batch; pass --cut-archive to build a cut",
        });
      }
    }

    // Stage 1: ALL IN PARALLEL, KEEP GOING AFTER EVERY FAILURE.
    const runtime = probeRustRuntime(env);
    const totalThreads = Math.min(os.availableParallelism(), 16);
    const cardsDir = path.join(logDir, "cards");
    let cardCompareDone: Promise<void> = Promise.resolve();

    // 1. All 10 workspace test binaries, then full-recovery on MTG_RECOVERY-reading binaries (NO Cargo lock!).
    const runAllTestsLane = async () => {
      if (!buildOk) return;
      const missingTargets = expectedTestTargets.filter(([pkg, name]) => !builtTests.some(b => b.pkgName === pkg && b.name === name));
      if (missingTargets.length) {
        steps.push({
          label: "test-inventory",
          status: "fail",
          code: 1,
          secs: 0,
          rerun: "sh scripts/engine-env.sh npm run engine:batch",
          logFile: null,
          firstErrors: [`missing test binaries: ${missingTargets.map(([p, n]) => `${p}/${n}`).join(", ")}`],
        });
      }
      const priority: Record<string, number> = { cards: 100, mtg_sim: 90, recovery: 80, rules: 70, host: 60, mtg_env: 55, mtg_compiler: 40 };
      const sorted = [...builtTests].sort((a, b) => (priority[b.name] ?? 10) - (priority[a.name] ?? 10));
      const cardsBins = sorted.filter(b => b.name === "cards");
      const restBins = sorted.filter(b => b.name !== "cards");
      const restConc = Math.min(4, Math.max(1, Math.floor(os.availableParallelism() / 4)));
      const threadsFor = (name: string) => Math.min(totalThreads, ["recovery", "rules", "mtg_sim"].includes(name) ? 8 : 4);
      const [cRes, rRes] = await Promise.all([
        Promise.all(cardsBins.map(b => runTestBinaryDirect(b, totalThreads, runtime, { env, logDir }))),
        runPoolAll(restBins, restConc, b => runTestBinaryDirect(b, threadsFor(b.name), runtime, { env, logDir })),
      ]);
      const allRes = [...cRes, ...rRes];
      for (const r of allRes) steps.push(r.step);
      const validation = validateHarnessResults(builtTests, allRes.map(r => r.raw), expectedTestTargets);
      if (!validation.ok && validation.reason) {
        steps.push({ label: "test-inventory-check", status: "fail", code: 1, secs: 0, rerun: "npm run engine:batch", logFile: null, firstErrors: [validation.reason] });
      }
      // Full recovery pass directly on the already-built binaries that read MTG_RECOVERY.
      const recBins = sorted.filter(b => FULL_RECOVERY_BINARIES.has(b.name));
      const recRes = await runPoolAll(recBins, 3, b => runTestBinaryDirect(b, Math.min(8, totalThreads), runtime, {
        env, logDir, labelPrefix: "full-recovery", extraEnv: { MTG_RECOVERY: "full" },
      }));
      for (const r of recRes) steps.push(r.step);
    };

    // 2. Cargo lane (sequential under Cargo lock, running concurrently with test binaries & card-compare).
    const runCargoLane = async () => {
      const cargoSteps: { label: string; args: string[]; rerun: string }[] = [
        { label: "clippy", args: ["clippy", ...CHECK_SHAPE, "--lib", "--bins", "--tests", "--examples", "--", "-D", "warnings"], rerun: "sh scripts/engine-env.sh npm run engine:dev -- clippy --workspace --all-targets -- -D warnings" },
        { label: "doc-tests", args: ["test", "--locked", "-p", "mtg-core", "--features", "mtg-core/testkit", "--doc", "--", testThreads], rerun: "sh scripts/engine-env.sh cargo test --locked -p mtg-core --features mtg-core/testkit --doc" },
        { label: "production-check", args: ["check", "--locked", "-p", "mtg-server", "-p", "mtg-sim"], rerun: "sh scripts/engine-env.sh cargo check --locked -p mtg-server -p mtg-sim" },
        { label: "slow-sim-tests", args: ["test", "--locked", "-p", "mtg-sim", "--features", "testkit,mtg-core/testkit", "--lib", "--bins", "--", "--ignored", testThreads], rerun: "sh scripts/engine-env.sh cargo test --locked -p mtg-sim --features testkit,mtg-core/testkit --lib --bins -- --ignored" },
      ];
      for (const cs of cargoSteps) {
        const res = await runStep(cs.label, "cargo", cs.args, cs.rerun, { cwd: root, env: { ...env, MTG_ENGINE_RAW_CARGO: "1" }, logDir });
        steps.push(res);
      }
    };

    // 3. All 4 client typechecks (auto-installing missing node_modules first), sdk-qualification, and review-diff.
    const runClientAndDiffLane = async () => {
      const ct = await runStep(
        "client-typecheck", process.execPath, ["scripts/check-client-typecheck.ts", "--all"],
        "sh scripts/engine-env.sh node scripts/check-client-typecheck.ts --all",
        { cwd: root, env, logDir },
      );
      steps.push(ct);
      const sdkq = await runStep(
        "sdk-qualification", process.execPath, ["packages/game/scripts/check-sdk-qualification.mjs"],
        "sh scripts/engine-env.sh node packages/game/scripts/check-sdk-qualification.mjs",
        { cwd: root, env, logDir },
      );
      steps.push(sdkq);
      if (buildOk) {
        const rd = await runStep(
          "review-diff", "python3", ["-B", "scripts/review_diff.py", "--built"],
          "sh scripts/engine-env.sh python3 -B scripts/review_diff.py --built",
          { cwd: root, env, logDir },
        );
        steps.push(rd);
      }
    };

    // 4. All-card comparison against last good batch + seeded games (older pods + new-card pods) + speed!
    const runCardsAndGamesLane = async () => {
      if (!buildOk || !fs.existsSync(simBin)) return;
      if (baseCommit) {
        const cmp = await runCardCompare(baseCommit, simBin, cardsDir, {
          cwd: root, env, logDir, force: true, keepBulk: true,
        });
        steps.push(cmp.step);
        cardsSummary = cmp.summary;
      }

      // Older fixed pods + speed measurement.
      const basePodsStep = await runStep(
        "seeded-games-base", simBin, ["bench-pods", "commander-foundations-v1", "--games", "4", "--threads", "2", "--seed-start", "0"],
        `${simBin} bench-pods commander-foundations-v1 --games 4 --threads 2 --seed-start 0`,
        { cwd: root, env, logDir },
      );
      if (basePodsStep.status === "pass" && basePodsStep.stdout) {
        try {
          const parsed = summarizePodRun(basePodsStep.stdout);
          measuredSpeed = parsed.decisionsPerSec > 0 ? Number(parsed.decisionsPerSec.toFixed(1)) : null;
          measuredProofs = parsed.proofs;
          if (parsed.errors.length) {
            basePodsStep.status = "fail";
            basePodsStep.code = 1;
            basePodsStep.firstErrors = parsed.errors;
          }
          const deltaStr = prevState?.speed_decisions_per_sec && measuredSpeed
            ? ` (${((measuredSpeed / prevState.speed_decisions_per_sec - 1) * 100 >= 0 ? "+" : "")}${((measuredSpeed / prevState.speed_decisions_per_sec - 1) * 100).toFixed(1)}% vs last good ${prevState.speed_decisions_per_sec}/s)`
            : "";
          gamesLines.push(`SEEDED GAMES (base): ${parsed.games} games, ${parsed.decisions} decisions in ${parsed.secs.toFixed(1)}s (${measuredSpeed ?? "?"}/s${deltaStr})`);
        } catch (err) {
          basePodsStep.status = "fail";
          basePodsStep.code = 1;
          basePodsStep.firstErrors = [`failed to parse bench-pods output: ${(err as Error).message}`];
        }
      }
      steps.push(basePodsStep);

      // New-card pods built from newly gained cards (if any gained cards exist).
      if (cardsSummary && cardsSummary.gained_count > 0 && cardsSummary.bulk_dir && cardsSummary.manifest_sha256) {
        const podsDir = path.join(logDir, "new-card-pods");
        const mkPods = await runStep(
          "make-new-card-pods", "python3",
          ["-B", "scripts/card-compare.py", "make-new-card-pods", "--bulk", cardsSummary.bulk_dir, "--compare", path.join(cardsDir, "compare.json"), "--out-dir", podsDir, "--pods", "2"],
          `python3 -B scripts/card-compare.py make-new-card-pods --bulk ${cardsSummary.bulk_dir} --compare ${path.join(cardsDir, "compare.json")} --out-dir ${podsDir}`,
          { cwd: root, env, logDir },
        );
        steps.push(mkPods);
        if (mkPods.status === "pass" && mkPods.stdout) {
          const info = JSON.parse(mkPods.stdout.trim().split("\n").at(-1)!) as { pods: string[]; gained_included: number; total_gained: number };
          let totalNewGames = 0;
          const podErrors: string[] = [];
          for (let i = 0; i < info.pods.length; i++) {
            const podFile = info.pods[i];
            const podStep = await runStep(
              `seeded-games-new-${i}`, simBin,
              ["bench-pods", "--bulk-artifact", cardsSummary.bulk_dir, "--manifest-sha", cardsSummary.manifest_sha256, "--pod-decks", podFile, "--games", "2", "--threads", "2", "--seed-start", String(i * 10)],
              `${simBin} bench-pods --bulk-artifact ${cardsSummary.bulk_dir} --manifest-sha ${cardsSummary.manifest_sha256} --pod-decks ${podFile} --games 2 --threads 2`,
              { cwd: root, env, logDir },
            );
            if (podStep.status === "pass" && podStep.stdout) {
              const parsed = summarizePodRun(podStep.stdout);
              totalNewGames += parsed.games;
              if (parsed.errors.length) {
                podStep.status = "fail";
                podStep.code = 1;
                podStep.firstErrors = parsed.errors;
                podErrors.push(...parsed.errors);
              }
            } else {
              podErrors.push(`pod ${i} failed (exit ${podStep.code})`);
            }
            steps.push(podStep);
          }
          gamesLines.push(`SEEDED GAMES (new cards): ${totalNewGames} games across ${info.pods.length} pods (${info.gained_included}/${info.total_gained} gained cards included)${podErrors.length ? ` — ${podErrors.length} FAULTS` : " — ok"}`);
        }
      } else {
        gamesLines.push(`SEEDED GAMES (new cards): skipped (0 newly gained cards since ${baseCommit ? baseCommit.slice(0, 10) : "base"})`);
      }

      // Remove large bulk dir after new-card pods finish so log dir stays small.
      if (cardsSummary?.bulk_dir) {
        fs.rmSync(cardsSummary.bulk_dir, { recursive: true, force: true });
      }
    };

    cardCompareDone = runCardsAndGamesLane();
    await Promise.all([runAllTestsLane(), runCargoLane(), runClientAndDiffLane(), cardCompareDone]);

    await runStep(cachePrune.label, cachePrune.command, cachePrune.args, "python3 -B scripts/engine-cache.py prune", {
      cwd: root, env, logDir, lockFd, extraEnv: { MTG_ENGINE_LOCK_FD: "3" },
    }).catch(() => undefined);

    const anyFailed = steps.some(s => s.status === "fail");
    exitCode = anyFailed ? 1 : 0;
  });

  const extraFooter: string[] = [];
  const isClean = !gitOut(root, "status", "--porcelain=v1");
  if (exitCode === 0 && !opts.noRecord && isClean) {
    const archiveRes = spawnSync("python3", ["-B", "scripts/inputs.py", "current-archive"], { cwd: root, encoding: "utf8" });
    const archiveSha = archiveRes.status === 0 && fs.existsSync(archiveRes.stdout.trim())
      ? path.basename(archiveRes.stdout.trim())
      : null;
    const finalCards = cardsSummary as CardCompareSummary | null;
    writeBatchState(env, {
      last_good_commit: head,
      last_good_at: new Date().toISOString(),
      speed_decisions_per_sec: measuredSpeed,
      card_count: finalCards?.head_count ?? null,
      archive_sha256: archiveSha,
      pod_proofs: measuredProofs,
    });
    extraFooter.push(`BATCH STATE: recorded last_good_commit=${head.slice(0, 12)} (${batchStatePath(env)})`);
  } else if (exitCode === 0) {
    extraFooter.push(`BATCH STATE: unchanged (${opts.noRecord ? "--no-record" : "dirty working tree"})`);
  } else {
    extraFooter.push(`BATCH STATE: kept last_good_commit=${prevState?.last_good_commit?.slice(0, 12) ?? "none"} (batch had failures)`);
  }

  const wallSecs = (performance.now() - started) / 1000;
  if (process.env.MTG_ENGINE_TIMING_FILE) {
    const tf = path.resolve(process.env.MTG_ENGINE_TIMING_FILE);
    fs.mkdirSync(path.dirname(tf), { recursive: true });
    const recs = steps.map(s => JSON.stringify({ kind: "command", label: s.label, code: s.code, status: s.status, dispatch_wall_seconds: s.secs }));
    recs.push(JSON.stringify({ kind: "phases-complete", mode: "batch", code: exitCode, wall_seconds: wallSecs }));
    fs.writeFileSync(tf, `${recs.join("\n")}\n`, "utf8");
  }
  printSummaryPage({
    title: "engine:batch",
    headerMeta: `branch=${branch}  head=${head.slice(0, 10)}  vs=${baseCommit ? baseCommit.slice(0, 10) : "none"}`,
    commits,
    steps,
    cards: cardsSummary,
    gamesLines,
    extraFooter,
    root,
    wallSecs,
    logDir,
  });
  return exitCode;
}
